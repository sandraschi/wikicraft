//! Keep a vault's index in step with edits made by any program. One process per vault
//! watches, chosen by an exclusive lock on a file beside the index; the others rely on it
//! (and on the per-note refresh every read does).

use crate::error::VaultError;
use crate::index::VaultIndex;
use crate::naming::skipped_dir;
use crate::sync::{is_note, safe_rel};
use notify::event::{EventKind, ModifyKind};
use notify::RecursiveMode;
use notify_debouncer_full::{new_debouncer, DebounceEventResult, DebouncedEvent};
use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{channel, Receiver, RecvTimeoutError};
use std::sync::Arc;
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

/// A full reconcile also runs this often, since file watchers can drop events.
const FULL_SYNC_EVERY: Duration = Duration::from_secs(600);
const DEBOUNCE: Duration = Duration::from_millis(300);

type Debouncer = notify_debouncer_full::Debouncer<
    notify::RecommendedWatcher,
    notify_debouncer_full::RecommendedCache,
>;

/// A running watcher. Dropping it stops the thread and releases the vault's watch lock.
pub struct WatchHandle {
    stop: Arc<AtomicBool>,
    debouncer: Option<Debouncer>,
    thread: Option<JoinHandle<()>>,
    _lock: std::fs::File,
}

impl Drop for WatchHandle {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        // Dropping the debouncer closes the event channel, which wakes the thread.
        drop(self.debouncer.take());
        if let Some(t) = self.thread.take() {
            let _ = t.join();
        }
    }
}

fn lock_path(index_path: &Path) -> PathBuf {
    PathBuf::from(format!("{}.watch.lock", index_path.display()))
}

/// Start watching `root` and keeping the index at `index_path` in step with it.
/// `Ok(None)` when another process (or another handle) already watches this vault.
pub fn start_watcher(index_path: &Path, root: &Path) -> Result<Option<WatchHandle>, VaultError> {
    if !root.is_dir() {
        return Err(VaultError::RootMissing(root.to_path_buf()));
    }
    if let Some(parent) = index_path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    let lock = std::fs::File::options()
        .create(true)
        .truncate(false)
        .write(true)
        .open(lock_path(index_path))?;
    match lock.try_lock() {
        Ok(()) => {}
        Err(std::fs::TryLockError::WouldBlock) => return Ok(None),
        Err(std::fs::TryLockError::Error(e)) => return Err(VaultError::Io(e)),
    }

    let (tx, rx) = channel::<DebounceEventResult>();
    let mut debouncer = new_debouncer(DEBOUNCE, None, tx)
        .map_err(|e| VaultError::Config(format!("file watcher: {e}")))?;
    debouncer
        .watch(root, RecursiveMode::Recursive)
        .map_err(|e| VaultError::Config(format!("file watcher on {}: {e}", root.display())))?;

    let stop = Arc::new(AtomicBool::new(false));
    let (index_path, root_buf, stop2) =
        (index_path.to_path_buf(), root.to_path_buf(), stop.clone());
    let thread = std::thread::Builder::new()
        .name("wikicraft-vault-watch".into())
        .spawn(move || run(&index_path, &root_buf, &rx, &stop2))?;
    Ok(Some(WatchHandle {
        stop,
        debouncer: Some(debouncer),
        thread: Some(thread),
        _lock: lock,
    }))
}

fn log(root: &Path, what: impl std::fmt::Display) {
    eprintln!("[wikicraft vault watch {}] {what}", root.display());
}

fn full_sync(ix: &mut VaultIndex) {
    if let Err(e) = ix.reconcile() {
        log(ix.root(), format!("sync failed: {e}"));
    }
}

/// Notes embedded per pass, so a stop request or a file event is never far away.
const EMBED_BATCH: usize = 64;

/// Bring the vectors up to date, a batch at a time, but only in a vault that already has
/// vectors: a vault opts in with `vault embed` or a first `rag` call, never by being
/// watched, so starting a server never downloads a model on its own.
fn embed_backlog(
    ix: &mut VaultIndex,
    stop: &AtomicBool,
    mut pass: impl FnMut(&mut VaultIndex) -> Result<crate::semantic::EmbedReport, VaultError>,
) {
    match ix.embed_status() {
        Ok(s) if s.model.is_some() && s.embedded < s.notes => {}
        _ => return,
    }
    while !stop.load(Ordering::Relaxed) {
        match pass(ix) {
            Ok(r) if r.remaining == 0 || r.notes == 0 => break,
            Ok(_) => {}
            Err(e) => {
                log(ix.root(), format!("embedding stopped: {e}"));
                break;
            }
        }
    }
}

fn embed_in_background(ix: &mut VaultIndex, stop: &AtomicBool) {
    if !crate::semantic::SEMANTIC_BUILT || std::env::var_os("WIKICRAFT_NO_EMBED").is_some() {
        return;
    }
    embed_backlog(ix, stop, |ix| {
        crate::semantic::with_default_embedder(|e| ix.embed_pending(e, EMBED_BATCH))
    });
}

/// What a batch of events asks for: single notes to refresh, or a full reconcile.
fn plan(root: &Path, events: &[DebouncedEvent]) -> (BTreeSet<String>, bool) {
    let mut notes = BTreeSet::new();
    let mut full = false;
    for ev in events {
        if matches!(ev.kind, EventKind::Access(_)) {
            continue;
        }
        // A rename is reconciled as a whole so the note keeps its identity (move detection).
        let rename = matches!(ev.kind, EventKind::Modify(ModifyKind::Name(_)));
        for p in &ev.paths {
            let Ok(rel) = p.strip_prefix(root) else {
                continue;
            };
            let rel = rel.to_string_lossy().replace('\\', "/");
            if rel.is_empty() {
                full = true;
                continue;
            }
            if rel.split('/').any(skipped_dir) {
                continue;
            }
            if rename {
                full = true;
            } else if is_note(p) && safe_rel(&rel) {
                notes.insert(rel);
            } else if !p.is_file() {
                // A folder appeared, vanished or changed: its notes are not listed one by one.
                full = true;
            }
        }
    }
    (notes, full)
}

fn run(index_path: &Path, root: &Path, rx: &Receiver<DebounceEventResult>, stop: &AtomicBool) {
    let mut ix = match VaultIndex::open(index_path, root) {
        Ok(ix) => ix,
        Err(e) => {
            log(root, format!("cannot open the index: {e}"));
            return;
        }
    };
    full_sync(&mut ix);
    embed_in_background(&mut ix, stop);
    let mut last_full = Instant::now();
    while !stop.load(Ordering::Relaxed) {
        match rx.recv_timeout(Duration::from_millis(250)) {
            Ok(Ok(events)) => {
                let (notes, full) = plan(root, &events);
                if full {
                    full_sync(&mut ix);
                    last_full = Instant::now();
                } else {
                    for rel in &notes {
                        if let Err(e) = ix.refresh_note(rel) {
                            log(root, format!("{rel}: {e}"));
                        }
                    }
                }
                if full || !notes.is_empty() {
                    let _ = ix.record_event();
                    embed_in_background(&mut ix, stop);
                }
            }
            Ok(Err(errors)) => {
                log(root, format!("watcher errors, syncing in full: {errors:?}"));
                full_sync(&mut ix);
                last_full = Instant::now();
            }
            Err(RecvTimeoutError::Timeout) => {
                if last_full.elapsed() >= FULL_SYNC_EVERY {
                    full_sync(&mut ix);
                    embed_in_background(&mut ix, stop);
                    last_full = Instant::now();
                }
            }
            Err(RecvTimeoutError::Disconnected) => break,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::index::VaultIndex;
    use crate::sync::tests::{fx, put};
    use std::time::{Duration, Instant};

    fn wait_for(mut cond: impl FnMut() -> bool) -> bool {
        let end = Instant::now() + Duration::from_secs(10);
        while Instant::now() < end {
            if cond() {
                return true;
            }
            std::thread::sleep(Duration::from_millis(100));
        }
        false
    }

    fn notes(db: &std::path::Path, root: &std::path::Path) -> usize {
        VaultIndex::open(db, root).unwrap().status().unwrap().notes
    }

    struct Flat;
    impl crate::semantic::Embedder for Flat {
        fn model_id(&self) -> String {
            "flat".into()
        }
        fn embed(&mut self, texts: &[String]) -> Result<Vec<Vec<f32>>, VaultError> {
            Ok(texts.iter().map(|_| vec![1.0, 0.0]).collect())
        }
    }

    #[test]
    fn a_vault_without_vectors_is_not_embedded_by_the_watcher() {
        let f = fx(&[("a.md", "x"), ("b.md", "y")]);
        let mut ix = VaultIndex::open(&f.db, &f.root).unwrap();
        ix.reconcile().unwrap();
        let mut passes = 0;
        embed_backlog(&mut ix, &AtomicBool::new(false), |ix| {
            passes += 1;
            ix.embed_pending(&mut Flat, 1)
        });
        assert_eq!(passes, 0);
        assert!(ix.embed_status().unwrap().model.is_none());
    }

    #[test]
    fn an_opted_in_vault_is_embedded_in_batches_until_done() {
        let f = fx(&[("a.md", "x"), ("b.md", "y"), ("c.md", "z")]);
        let mut ix = VaultIndex::open(&f.db, &f.root).unwrap();
        ix.reconcile().unwrap();
        ix.embed_pending(&mut Flat, 1).unwrap();
        let mut passes = 0;
        embed_backlog(&mut ix, &AtomicBool::new(false), |ix| {
            passes += 1;
            ix.embed_pending(&mut Flat, 1)
        });
        assert_eq!(passes, 2);
        let s = ix.embed_status().unwrap();
        assert_eq!((s.embedded, s.notes), (3, 3));
    }

    #[test]
    fn a_stop_request_ends_the_embedding_backlog() {
        let f = fx(&[("a.md", "x"), ("b.md", "y"), ("c.md", "z")]);
        let mut ix = VaultIndex::open(&f.db, &f.root).unwrap();
        ix.reconcile().unwrap();
        ix.embed_pending(&mut Flat, 1).unwrap();
        let mut passes = 0;
        embed_backlog(&mut ix, &AtomicBool::new(true), |ix| {
            passes += 1;
            ix.embed_pending(&mut Flat, 1)
        });
        assert_eq!(passes, 0);
    }

    #[test]
    fn watcher_syncs_at_start_and_indexes_a_file_written_by_another_program() {
        let f = fx(&[("a.md", "x")]);
        let h = start_watcher(&f.db, &f.root)
            .unwrap()
            .expect("first watcher gets the lock");
        assert!(wait_for(|| notes(&f.db, &f.root) == 1), "initial sync");
        put(&f.root, "sub/new.md", b"---\ntitle: New One\n---\nhello\n");
        assert!(wait_for(|| notes(&f.db, &f.root) == 2), "new file indexed");
        let ix = VaultIndex::open(&f.db, &f.root).unwrap();
        assert_eq!(ix.resolve("New One").unwrap(), "sub/new.md");
        assert!(ix.status().unwrap().last_event.is_some());
        drop(h);
    }

    #[test]
    fn watcher_removes_a_deleted_file_and_follows_a_rename() {
        let f = fx(&[("a.md", "x"), ("b.md", "---\ntitle: Bee\n---\ny")]);
        let _h = start_watcher(&f.db, &f.root).unwrap().unwrap();
        assert!(wait_for(|| notes(&f.db, &f.root) == 2));
        std::fs::remove_file(f.root.join("a.md")).unwrap();
        assert!(wait_for(|| notes(&f.db, &f.root) == 1), "deletion seen");
        std::fs::create_dir_all(f.root.join("moved")).unwrap();
        std::fs::rename(f.root.join("b.md"), f.root.join("moved/b.md")).unwrap();
        assert!(wait_for(|| {
            VaultIndex::open(&f.db, &f.root)
                .unwrap()
                .resolve("Bee")
                .map(|p| p == "moved/b.md")
                .unwrap_or(false)
        }));
    }

    #[test]
    fn events_in_skipped_folders_are_ignored() {
        let f = fx(&[("a.md", "x")]);
        let _h = start_watcher(&f.db, &f.root).unwrap().unwrap();
        assert!(wait_for(|| notes(&f.db, &f.root) == 1));
        put(&f.root, ".trash/gone.md", b"x");
        put(&f.root, "visible.md", b"x");
        assert!(wait_for(|| notes(&f.db, &f.root) == 2));
        std::thread::sleep(Duration::from_millis(800));
        assert_eq!(notes(&f.db, &f.root), 2);
    }

    #[test]
    fn second_watcher_on_the_same_vault_gets_none_and_the_lock_is_released_on_drop() {
        let f = fx(&[("a.md", "x")]);
        let h = start_watcher(&f.db, &f.root).unwrap();
        assert!(h.is_some());
        assert!(start_watcher(&f.db, &f.root).unwrap().is_none());
        drop(h);
        assert!(start_watcher(&f.db, &f.root).unwrap().is_some());
    }

    #[test]
    fn a_missing_root_is_an_error_not_a_watcher() {
        let f = fx(&[]);
        std::fs::remove_dir_all(&f.root).unwrap();
        assert!(start_watcher(&f.db, &f.root).is_err());
    }
}

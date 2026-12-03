//! Keeping the index in step with the files: full reconcile and single-note refresh.
//! Nothing here writes to the vault folder.

use crate::error::VaultError;
use crate::index::{self, FileStamp, VaultIndex};
use crate::note::{decode, parse_note};
use rusqlite::{OptionalExtension, Transaction, TransactionBehavior};
use serde::Serialize;
use std::collections::{HashMap, HashSet};
use std::path::{Component, Path, PathBuf};

/// What one reconcile pass did.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
pub struct SyncReport {
    /// Note files found on disk.
    pub scanned: usize,
    /// Notes parsed and written to the index (new or changed).
    pub indexed: usize,
    /// Notes recognised as moved or renamed; their content was not re-indexed.
    pub moved: usize,
    /// Notes whose file is gone.
    pub removed: usize,
    pub unchanged: usize,
    /// Files that could not be read, plus notes indexed with a warning in this pass.
    pub warnings: usize,
}

struct Found {
    rel: String,
    abs: PathBuf,
    mtime_ns: i64,
    size: i64,
}

pub(crate) struct Loaded {
    pub(crate) stamp: FileStamp,
    pub(crate) text: String,
    pub(crate) lossy: bool,
}

fn skipped_dir(name: &str) -> bool {
    name.starts_with('.') || name == "target" || name == "node_modules"
}

pub(crate) fn is_note(path: &Path) -> bool {
    path.extension()
        .and_then(|e| e.to_str())
        .map(|e| e.eq_ignore_ascii_case("md") || e.eq_ignore_ascii_case("markdown"))
        .unwrap_or(false)
}

pub(crate) fn mtime_ns(meta: &std::fs::Metadata) -> i64 {
    meta.modified()
        .ok()
        .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
        .map(|d| i64::try_from(d.as_nanos()).unwrap_or(i64::MAX))
        .unwrap_or(0)
}

pub(crate) fn file_size(meta: &std::fs::Metadata) -> i64 {
    i64::try_from(meta.len()).unwrap_or(i64::MAX)
}

/// Walk the vault. Entries that cannot be read are counted in `problems` and skipped.
fn scan(root: &Path, problems: &mut usize) -> Vec<Found> {
    let mut out = Vec::new();
    let walker = walkdir::WalkDir::new(root)
        .follow_links(false)
        .into_iter()
        .filter_entry(|e| {
            e.depth() == 0
                || !(e.file_type().is_dir() && skipped_dir(&e.file_name().to_string_lossy()))
        });
    for entry in walker {
        let entry = match entry {
            Ok(e) => e,
            Err(_) => {
                *problems += 1;
                continue;
            }
        };
        if !entry.file_type().is_file() || !is_note(entry.path()) {
            continue;
        }
        let rel = match entry.path().strip_prefix(root) {
            Ok(r) => r.to_string_lossy().replace('\\', "/"),
            Err(_) => continue,
        };
        match entry.metadata() {
            Ok(meta) => out.push(Found {
                rel,
                abs: entry.path().to_path_buf(),
                mtime_ns: mtime_ns(&meta),
                size: file_size(&meta),
            }),
            Err(_) => *problems += 1,
        }
    }
    out
}

pub(crate) fn load(abs: &Path, mtime_ns: i64, size: i64) -> std::io::Result<Loaded> {
    let bytes = std::fs::read(abs)?;
    let hash = blake3::hash(&bytes).to_hex().to_string();
    let (text, lossy) = decode(&bytes);
    Ok(Loaded {
        stamp: FileStamp {
            mtime_ns,
            size,
            hash,
        },
        text,
        lossy,
    })
}

fn combined_warning(lossy: bool, parse_warning: Option<String>) -> Option<String> {
    let lossy_msg = "file is not valid UTF-8; unreadable bytes were replaced in the index";
    match (lossy, parse_warning) {
        (true, Some(w)) => Some(format!("{lossy_msg}; {w}")),
        (true, None) => Some(lossy_msg.to_string()),
        (false, w) => w,
    }
}

/// A path inside the vault: relative, forward slashes, no `..`, no drive or root.
pub(crate) fn safe_rel(rel: &str) -> bool {
    !rel.is_empty()
        && !rel.contains('\\')
        && !rel.contains(':')
        && Path::new(rel)
            .components()
            .all(|c| matches!(c, Component::Normal(_)))
}

impl VaultIndex {
    /// Bring the index in line with the files on disk. Reads files, never writes them.
    ///
    /// Fails without touching the index when the vault folder is missing, so an unplugged
    /// drive or a renamed folder cannot empty the index.
    pub fn reconcile(&mut self) -> Result<SyncReport, VaultError> {
        if !self.root.is_dir() {
            return Err(VaultError::RootMissing(self.root.clone()));
        }
        // Take the write lock before looking at the files or the index. A scan taken before
        // the lock could miss a note another process writes and indexes while this one waits,
        // and the pass would then delete that note's row as gone.
        let tx = self
            .conn
            .transaction_with_behavior(TransactionBehavior::Immediate)?;
        let mut report = SyncReport::default();
        let files = scan(&self.root, &mut report.warnings);
        report.scanned = files.len();
        let mut existing: HashMap<String, (i64, i64, i64, String)> = HashMap::new();
        {
            let mut st = tx.prepare("SELECT path, id, mtime_ns, size, content_hash FROM notes")?;
            let rows = st.query_map([], |r| {
                Ok((
                    r.get::<_, String>(0)?,
                    (r.get(1)?, r.get(2)?, r.get(3)?, r.get::<_, String>(4)?),
                ))
            })?;
            for row in rows {
                let (path, rest) = row?;
                existing.insert(path, rest);
            }
        }

        let mut seen: HashSet<&str> = HashSet::new();
        let mut fresh: Vec<(&Found, Loaded)> = Vec::new();

        for f in &files {
            seen.insert(f.rel.as_str());
            match existing.get(&f.rel) {
                Some((_, m, s, _)) if *m == f.mtime_ns && *s == f.size => report.unchanged += 1,
                Some((id, _, _, hash)) => match load(&f.abs, f.mtime_ns, f.size) {
                    Ok(loaded) if loaded.stamp.hash == *hash => {
                        index::touch_note(&tx, *id, &loaded.stamp)?;
                        report.unchanged += 1;
                    }
                    Ok(loaded) => {
                        let note = parse_note(&f.rel, &loaded.text);
                        let warning = combined_warning(loaded.lossy, note.warning.clone());
                        index::write_note(
                            &tx,
                            Some(*id),
                            &f.rel,
                            &loaded.stamp,
                            &note,
                            warning.as_deref(),
                        )?;
                        report.indexed += 1;
                        report.warnings += usize::from(warning.is_some());
                    }
                    // Unreadable right now (locked, permissions): keep the row we have.
                    Err(_) => report.warnings += 1,
                },
                None => match load(&f.abs, f.mtime_ns, f.size) {
                    Ok(loaded) => fresh.push((f, loaded)),
                    Err(_) => report.warnings += 1,
                },
            }
        }

        // Rows whose file is gone, grouped by content so a move can be recognised.
        let mut gone: HashMap<&str, Vec<i64>> = HashMap::new();
        for (path, (id, _, _, hash)) in &existing {
            if !seen.contains(path.as_str()) {
                gone.entry(hash.as_str()).or_default().push(*id);
            }
        }

        for (f, loaded) in &fresh {
            let note = parse_note(&f.rel, &loaded.text);
            let moved_from = match gone.get(loaded.stamp.hash.as_str()) {
                Some(ids) if ids.len() == 1 => ids.first().copied(),
                _ => None,
            };
            if let Some(id) = moved_from {
                gone.remove(loaded.stamp.hash.as_str());
                index::move_note(&tx, id, &f.rel, &note.title, &loaded.stamp)?;
                report.moved += 1;
            } else {
                let warning = combined_warning(loaded.lossy, note.warning.clone());
                index::write_note(&tx, None, &f.rel, &loaded.stamp, &note, warning.as_deref())?;
                report.indexed += 1;
                report.warnings += usize::from(warning.is_some());
            }
        }

        for ids in gone.values() {
            for id in ids {
                index::delete_note(&tx, *id)?;
                report.removed += 1;
            }
        }

        if report.indexed + report.moved + report.removed > 0 {
            crate::query::resolve_links(&tx)?;
        }
        index::set_meta(&tx, "last_full_scan", &chrono::Utc::now().to_rfc3339())?;
        tx.commit()?;
        Ok(report)
    }

    /// Reconcile once if this index has never been synced (a new or rebuilt index), so the
    /// first query does not answer from an empty index. `None` when nothing was needed.
    pub fn ensure_scanned(&mut self) -> Result<Option<SyncReport>, VaultError> {
        let scanned: Option<String> = self
            .conn
            .query_row(
                "SELECT value FROM meta WHERE key = 'last_full_scan'",
                [],
                |r| r.get(0),
            )
            .optional()?;
        if scanned.is_some() {
            return Ok(None);
        }
        self.reconcile().map(Some)
    }

    /// Check one note against its file and update the index if they differ. Returns true when
    /// the index changed. Used before single-note answers so they are never stale.
    pub fn refresh_note(&mut self, rel_path: &str) -> Result<bool, VaultError> {
        if !safe_rel(rel_path) {
            return Err(VaultError::NotFound(format!(
                "{rel_path:?} is not a path inside the vault"
            )));
        }
        if !self.root.is_dir() {
            return Err(VaultError::RootMissing(self.root.clone()));
        }
        let root = self.root.clone();
        let tx = self
            .conn
            .transaction_with_behavior(TransactionBehavior::Immediate)?;
        let changed = refresh_locked(&tx, &root, rel_path, false)?;
        tx.commit()?;
        Ok(changed)
    }
}

/// The body of `refresh_note`, for callers that already hold the index write lock. With
/// `force` the file is re-read even when its mtime and size look unchanged.
pub(crate) fn refresh_locked(
    tx: &Transaction<'_>,
    root: &Path,
    rel_path: &str,
    force: bool,
) -> Result<bool, VaultError> {
    {
        let abs = root.join(rel_path);
        let row: Option<(i64, i64, i64, String)> = tx
            .query_row(
                "SELECT id, mtime_ns, size, content_hash FROM notes WHERE path = ?1",
                [rel_path],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)),
            )
            .optional()?;

        let meta = match std::fs::metadata(&abs) {
            Ok(m) if m.is_file() && is_note(&abs) => m,
            Ok(_) => {
                return Err(VaultError::NotFound(format!(
                    "{rel_path:?} is not a note file"
                )))
            }
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
                return match row {
                    Some((id, ..)) => {
                        index::delete_note(tx, id)?;
                        crate::query::resolve_links(tx)?;
                        Ok(true)
                    }
                    None => Ok(false),
                };
            }
            Err(e) => return Err(VaultError::Io(e)),
        };

        let (m, s) = (mtime_ns(&meta), file_size(&meta));
        if let Some((_, rm, rs, _)) = &row {
            if !force && *rm == m && *rs == s {
                return Ok(false);
            }
        }
        let loaded = load(&abs, m, s)?;
        let changed = match &row {
            Some((id, _, _, hash)) if *hash == loaded.stamp.hash => {
                index::touch_note(tx, *id, &loaded.stamp)?;
                false
            }
            _ => {
                let note = parse_note(rel_path, &loaded.text);
                let warning = combined_warning(loaded.lossy, note.warning.clone());
                index::write_note(
                    tx,
                    row.as_ref().map(|r| r.0),
                    rel_path,
                    &loaded.stamp,
                    &note,
                    warning.as_deref(),
                )?;
                crate::query::resolve_links(tx)?;
                true
            }
        };
        Ok(changed)
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use crate::error::VaultError;
    use crate::index::VaultIndex;
    use std::collections::BTreeMap;
    use std::path::{Path, PathBuf};

    pub(crate) struct Fx {
        pub _dir: tempfile::TempDir,
        pub root: PathBuf,
        pub db: PathBuf,
    }

    pub(crate) fn put(root: &Path, rel: &str, bytes: &[u8]) {
        let p = root.join(rel);
        std::fs::create_dir_all(p.parent().unwrap()).unwrap();
        std::fs::write(p, bytes).unwrap();
    }

    pub(crate) fn fx(files: &[(&str, &str)]) -> Fx {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().join("vault");
        std::fs::create_dir_all(&root).unwrap();
        for (p, c) in files {
            put(&root, p, c.as_bytes());
        }
        let db = dir.path().join("idx").join("v.db");
        Fx {
            _dir: dir,
            root,
            db,
        }
    }

    pub(crate) fn open(f: &Fx) -> VaultIndex {
        VaultIndex::open(&f.db, &f.root).unwrap()
    }

    fn paths(ix: &VaultIndex) -> Vec<String> {
        let mut st = ix
            .conn
            .prepare("SELECT path FROM notes ORDER BY path")
            .unwrap();
        let rows = st.query_map([], |r| r.get::<_, String>(0)).unwrap();
        rows.map(|r| r.unwrap()).collect()
    }

    fn field(ix: &VaultIndex, path: &str, col: &str) -> String {
        ix.conn
            .query_row(
                &format!("SELECT CAST({col} AS TEXT) FROM notes WHERE path = ?1"),
                [path],
                |r| r.get(0),
            )
            .unwrap()
    }

    fn snapshot(root: &Path) -> BTreeMap<String, Vec<u8>> {
        walkdir::WalkDir::new(root)
            .into_iter()
            .map(|e| e.unwrap())
            .filter(|e| e.file_type().is_file())
            .map(|e| {
                (
                    e.path().to_string_lossy().into_owned(),
                    std::fs::read(e.path()).unwrap(),
                )
            })
            .collect()
    }

    #[test]
    fn reconcile_indexes_new_files() {
        let f = fx(&[
            ("a.md", "---\ntitle: Alpha\ntags: [x, y]\n---\nhello"),
            ("sub/b.markdown", "# Beta\n"),
            ("sub/UPPER.MD", "x"),
            ("notes.txt", "not a note"),
        ]);
        let mut ix = open(&f);
        let rep = ix.reconcile().unwrap();
        assert_eq!(rep.scanned, 3);
        assert_eq!(rep.indexed, 3);
        assert_eq!(paths(&ix), vec!["a.md", "sub/UPPER.MD", "sub/b.markdown"]);
        assert_eq!(field(&ix, "a.md", "title"), "Alpha");
        assert_eq!(field(&ix, "sub/b.markdown", "title"), "Beta");
        let tags: i64 = ix
            .conn
            .query_row("SELECT COUNT(*) FROM tags", [], |r| r.get(0))
            .unwrap();
        assert_eq!(tags, 2);
    }

    #[test]
    fn reconcile_skips_dot_and_target_dirs() {
        let f = fx(&[
            ("keep.md", "x"),
            (".obsidian/x.md", "x"),
            (".trash/y.md", "x"),
            ("target/z.md", "x"),
            ("a/node_modules/w.md", "x"),
        ]);
        let mut ix = open(&f);
        ix.reconcile().unwrap();
        assert_eq!(paths(&ix), vec!["keep.md"]);
    }

    #[test]
    fn reconcile_second_pass_is_all_unchanged() {
        let f = fx(&[("a.md", "one"), ("b.md", "two")]);
        let mut ix = open(&f);
        ix.reconcile().unwrap();
        let rep = ix.reconcile().unwrap();
        assert_eq!(
            (
                rep.scanned,
                rep.indexed,
                rep.moved,
                rep.removed,
                rep.unchanged
            ),
            (2, 0, 0, 0, 2)
        );
    }

    #[test]
    fn reconcile_reindexes_changed_content() {
        let f = fx(&[("a.md", "# Old\n")]);
        let mut ix = open(&f);
        ix.reconcile().unwrap();
        put(&f.root, "a.md", b"# New title here\n\nmore text\n");
        let rep = ix.reconcile().unwrap();
        assert_eq!(rep.indexed, 1);
        assert_eq!(field(&ix, "a.md", "title"), "New title here");
        let n: i64 = ix
            .conn
            .query_row("SELECT COUNT(*) FROM notes_fts", [], |r| r.get(0))
            .unwrap();
        assert_eq!(n, 1, "the old FTS row is replaced, not kept");
    }

    #[test]
    fn reconcile_removes_deleted() {
        let f = fx(&[("a.md", "one [[b]]"), ("b.md", "two")]);
        let mut ix = open(&f);
        ix.reconcile().unwrap();
        std::fs::remove_file(f.root.join("a.md")).unwrap();
        let rep = ix.reconcile().unwrap();
        assert_eq!(rep.removed, 1);
        assert_eq!(paths(&ix), vec!["b.md"]);
        for table in ["notes_fts", "links"] {
            let n: i64 = ix
                .conn
                .query_row(&format!("SELECT COUNT(*) FROM {table}"), [], |r| r.get(0))
                .unwrap();
            assert_eq!(n, if table == "links" { 0 } else { 1 }, "{table}");
        }
    }

    #[test]
    fn reconcile_detects_move_without_reindex() {
        let f = fx(&[
            ("a.md", "---\ntitle: A\n---\nbody [[x]]"),
            ("other.md", "o"),
        ]);
        let mut ix = open(&f);
        ix.reconcile().unwrap();
        let id = field(&ix, "a.md", "id");
        let indexed_at = field(&ix, "a.md", "indexed_at");
        std::fs::create_dir_all(f.root.join("sub")).unwrap();
        std::fs::rename(f.root.join("a.md"), f.root.join("sub/b.md")).unwrap();
        let rep = ix.reconcile().unwrap();
        assert_eq!((rep.moved, rep.indexed, rep.removed), (1, 0, 0));
        assert_eq!(paths(&ix), vec!["other.md", "sub/b.md"]);
        assert_eq!(field(&ix, "sub/b.md", "id"), id);
        assert_eq!(field(&ix, "sub/b.md", "indexed_at"), indexed_at);
        assert_eq!(field(&ix, "sub/b.md", "title"), "A");
    }

    #[test]
    fn move_updates_a_title_that_came_from_the_file_name() {
        let f = fx(&[("old.md", "just text")]);
        let mut ix = open(&f);
        ix.reconcile().unwrap();
        assert_eq!(field(&ix, "old.md", "title"), "old");
        std::fs::rename(f.root.join("old.md"), f.root.join("new.md")).unwrap();
        let rep = ix.reconcile().unwrap();
        assert_eq!(rep.moved, 1);
        assert_eq!(field(&ix, "new.md", "title"), "new");
    }

    #[test]
    fn reconcile_missing_root_errors_and_keeps_rows() {
        let f = fx(&[("a.md", "one"), ("b.md", "two")]);
        let mut ix = open(&f);
        ix.reconcile().unwrap();
        std::fs::remove_dir_all(&f.root).unwrap();
        let err = ix.reconcile().unwrap_err();
        assert!(matches!(err, VaultError::RootMissing(_)), "{err:?}");
        assert_eq!(
            paths(&ix).len(),
            2,
            "a vanished root must not empty the index"
        );
    }

    #[test]
    fn reconcile_non_utf8_file_indexed_with_warning() {
        let f = fx(&[("ok.md", "fine")]);
        put(&f.root, "bad.md", b"caf\xE9 latte");
        let mut ix = open(&f);
        let rep = ix.reconcile().unwrap();
        assert_eq!(rep.indexed, 2);
        assert_eq!(rep.warnings, 1);
        assert!(field(&ix, "bad.md", "body").contains("latte"));
        assert!(field(&ix, "bad.md", "warning").contains("UTF-8"));
    }

    #[test]
    fn no_touch() {
        let f = fx(&[
            ("a.md", "---\ntitle: A\n---\nbody [[b]]"),
            ("sub/b.md", "---\nbroken: [\n---\nx"),
            ("sub/c.txt", "other"),
        ]);
        put(&f.root, "bin.md", b"\xFF\xFE\x00");
        let before = snapshot(&f.root);
        let mut ix = open(&f);
        ix.reconcile().unwrap();
        ix.reconcile().unwrap();
        ix.refresh_note("a.md").unwrap();
        drop(ix);
        assert_eq!(
            snapshot(&f.root),
            before,
            "the vault folder must be untouched"
        );
    }

    #[test]
    fn refresh_note_picks_up_edit() {
        let f = fx(&[("a.md", "# One\n")]);
        let mut ix = open(&f);
        ix.reconcile().unwrap();
        assert!(!ix.refresh_note("a.md").unwrap(), "nothing changed yet");
        put(&f.root, "a.md", b"# Two, longer\n");
        assert!(ix.refresh_note("a.md").unwrap());
        assert_eq!(field(&ix, "a.md", "title"), "Two, longer");
    }

    #[test]
    fn refresh_note_indexes_a_file_it_has_never_seen() {
        let f = fx(&[]);
        let mut ix = open(&f);
        put(&f.root, "new.md", b"# Fresh\n");
        assert!(ix.refresh_note("new.md").unwrap());
        assert_eq!(paths(&ix), vec!["new.md"]);
    }

    #[test]
    fn refresh_note_removes_missing() {
        let f = fx(&[("a.md", "x")]);
        let mut ix = open(&f);
        ix.reconcile().unwrap();
        std::fs::remove_file(f.root.join("a.md")).unwrap();
        assert!(ix.refresh_note("a.md").unwrap());
        assert!(paths(&ix).is_empty());
    }

    #[test]
    fn refresh_note_with_missing_root_errors_and_keeps_the_row() {
        let f = fx(&[("a.md", "x")]);
        let mut ix = open(&f);
        ix.reconcile().unwrap();
        std::fs::remove_dir_all(&f.root).unwrap();
        assert!(matches!(
            ix.refresh_note("a.md"),
            Err(VaultError::RootMissing(_))
        ));
        assert_eq!(paths(&ix), vec!["a.md"]);
    }

    #[test]
    fn two_processes_can_reconcile_the_same_vault_at_once() {
        let f = fx(&[]);
        for i in 0..150 {
            put(&f.root, &format!("n{i}.md"), format!("note {i}").as_bytes());
        }
        drop(open(&f));
        let handles: Vec<_> = (0..2)
            .map(|_| {
                let (db, root) = (f.db.clone(), f.root.clone());
                std::thread::spawn(move || {
                    let mut ix = VaultIndex::open(&db, &root).unwrap();
                    ix.reconcile().map(|r| r.indexed + r.unchanged)
                })
            })
            .collect();
        for h in handles {
            let seen = h.join().unwrap();
            assert_eq!(
                seen.unwrap(),
                150,
                "each pass must finish and see every note"
            );
        }
        assert_eq!(paths(&open(&f)).len(), 150);
    }

    #[test]
    fn open_rebuilds_an_index_written_by_another_schema_version() {
        let f = fx(&[("a.md", "x")]);
        let mut ix = open(&f);
        ix.reconcile().unwrap();
        ix.conn
            .execute_batch("PRAGMA user_version = 999; ALTER TABLE notes RENAME TO old_notes;")
            .unwrap();
        drop(ix);
        let mut ix = open(&f);
        assert!(paths(&ix).is_empty(), "a foreign index is thrown away");
        assert_eq!(
            ix.reconcile().unwrap().indexed,
            1,
            "and rebuilt from the files"
        );
    }

    #[test]
    fn many_processes_opening_a_new_index_at_once_do_not_wreck_it() {
        for round in 0..5 {
            let f = fx(&[("a.md", "x")]);
            let barrier = std::sync::Arc::new(std::sync::Barrier::new(8));
            let handles: Vec<_> = (0..8)
                .map(|k| {
                    let (db, root, b) = (f.db.clone(), f.root.clone(), barrier.clone());
                    std::thread::spawn(move || -> Result<(), String> {
                        b.wait();
                        let mut ix = VaultIndex::open(&db, &root).map_err(|e| e.to_string())?;
                        ix.ensure_scanned().map_err(|e| e.to_string())?;
                        put(&root, &format!("t{k}.md"), b"y");
                        ix.refresh_note(&format!("t{k}.md"))
                            .map_err(|e| e.to_string())?;
                        Ok(())
                    })
                })
                .collect();
            for h in handles {
                assert_eq!(h.join().unwrap(), Ok(()), "round {round}");
            }
            assert_eq!(paths(&open(&f)).len(), 9, "round {round}");
        }
    }

    #[test]
    fn ensure_scanned_syncs_a_new_index_once() {
        let f = fx(&[("a.md", "x")]);
        let mut ix = open(&f);
        assert_eq!(ix.ensure_scanned().unwrap().map(|r| r.indexed), Some(1));
        put(&f.root, "b.md", b"y");
        assert!(ix.ensure_scanned().unwrap().is_none(), "already scanned");
        assert_eq!(paths(&ix), vec!["a.md"]);
    }

    #[test]
    fn refresh_note_refuses_paths_outside_the_vault() {
        let f = fx(&[("a.md", "x")]);
        let mut ix = open(&f);
        for bad in ["../escape.md", "/abs.md", "C:\\x.md", "sub/../../x.md"] {
            assert!(
                matches!(ix.refresh_note(bad), Err(VaultError::NotFound(_))),
                "{bad}"
            );
        }
    }
}

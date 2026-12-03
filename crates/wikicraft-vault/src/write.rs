//! Writing notes. Every operation returns only after the file is on disk and the index row
//! matches it. WikiCraft processes take the index write lock for the whole read-modify-write,
//! so they cannot lose each other's edits; a hash check covers other programs.

use crate::error::VaultError;
use crate::index::{self, VaultIndex};
use crate::naming::{clean_folder, generate_permalink, note_rel_path};
use crate::note::{decode, parse_note, split_raw};
use crate::sync::{file_size, is_note, load, mtime_ns, refresh_locked, safe_rel};
use rusqlite::{OptionalExtension, TransactionBehavior};
use serde::Serialize;
use std::io::Write;
use std::path::Path;
use std::sync::atomic::{AtomicU64, Ordering};

const BOM: &[u8] = b"\xEF\xBB\xBF";
const EDIT_ATTEMPTS: usize = 3;

/// What a write operation did.
#[derive(Debug, Clone, Serialize)]
pub struct WriteOutcome {
    pub path: String,
    pub title: String,
    pub permalink: Option<String>,
    /// False when an existing note was replaced or changed.
    pub created: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EditMode {
    Append,
    Prepend,
    ReplaceSection,
    FindReplace,
}

impl EditMode {
    pub fn parse(s: &str) -> Option<EditMode> {
        match s.trim().to_lowercase().as_str() {
            "append" => Some(EditMode::Append),
            "prepend" => Some(EditMode::Prepend),
            "replace_section" => Some(EditMode::ReplaceSection),
            "find_replace" => Some(EditMode::FindReplace),
            _ => None,
        }
    }
}

#[cfg(test)]
thread_local! {
    static BEFORE_RENAME: std::cell::RefCell<Option<Box<dyn FnMut()>>> =
        const { std::cell::RefCell::new(None) };
}

/// Test hook: runs between computing an edit and the check-then-rename, to play the part of
/// another program changing the file.
#[cfg(test)]
pub(crate) fn set_before_rename_hook(hook: Option<Box<dyn FnMut()>>) {
    BEFORE_RENAME.with(|h| *h.borrow_mut() = hook);
}

fn run_before_rename_hook() {
    #[cfg(test)]
    BEFORE_RENAME.with(|h| {
        if let Some(f) = h.borrow_mut().as_mut() {
            f();
        }
    });
}

/// A string that YAML 1.1 readers (PyYAML, so memops) would not read back as a string.
fn yaml11_ambiguous(s: &str) -> bool {
    let first_is_numberish = s
        .chars()
        .next()
        .is_some_and(|c| c.is_ascii_digit() || matches!(c, '+' | '-' | '.'));
    first_is_numberish
        || matches!(
            s.to_lowercase().as_str(),
            "yes" | "no" | "on" | "off" | "y" | "n" | "true" | "false" | "null" | "~"
        )
}

/// One YAML scalar for a string, quoted whenever a reader could take it for something else.
fn yaml_scalar(s: &str) -> Result<String, VaultError> {
    let rendered = serde_yaml_ng::to_string(s).map_err(|e| VaultError::Config(e.to_string()))?;
    let rendered = rendered.trim_end_matches('\n');
    let plain = !rendered.starts_with('\'') && !rendered.starts_with('"');
    if rendered.contains('\n') || (plain && yaml11_ambiguous(s)) {
        return Ok(format!("'{}'", s.replace('\'', "''")));
    }
    Ok(rendered.to_string())
}

fn one_line(s: &str) -> String {
    s.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn clean_tags(tags: &[String]) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for t in tags {
        let t = one_line(t.trim_start_matches('#'));
        if !t.is_empty() && !out.contains(&t) {
            out.push(t);
        }
    }
    out
}

/// The full text of a new note: memops frontmatter, a blank line, the content.
fn render_note(
    title: &str,
    permalink: &str,
    tags: &[String],
    content: &str,
) -> Result<String, VaultError> {
    let mut s = String::from("---\n");
    s.push_str(&format!("title: {}\n", yaml_scalar(title)?));
    s.push_str("type: note\n");
    s.push_str(&format!("permalink: {}\n", yaml_scalar(permalink)?));
    if !tags.is_empty() {
        s.push_str("tags:\n");
        for t in tags {
            s.push_str(&format!("- {}\n", yaml_scalar(t)?));
        }
    }
    s.push_str("---\n\n");
    s.push_str(&content.replace("\r\n", "\n"));
    if !s.ends_with('\n') {
        s.push('\n');
    }
    Ok(s)
}

static TMP_COUNTER: AtomicU64 = AtomicU64::new(0);

/// Write `bytes` to `target` so that a reader sees either the old file or the new one:
/// temporary file in the same folder, flush to disk, rename over the target.
fn atomic_write(target: &Path, bytes: &[u8]) -> std::io::Result<()> {
    let parent = target.parent().unwrap_or_else(|| Path::new("."));
    std::fs::create_dir_all(parent)?;
    let name = target
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default();
    let tmp = parent.join(format!(
        "{name}.{}.{}.wikicraft.tmp",
        std::process::id(),
        TMP_COUNTER.fetch_add(1, Ordering::Relaxed)
    ));
    let written = (|| {
        let mut f = std::fs::File::create(&tmp)?;
        f.write_all(bytes)?;
        f.sync_all()
    })();
    if let Err(e) = written {
        let _ = std::fs::remove_file(&tmp);
        return Err(e);
    }
    // On Windows a rename fails while another program has the target open; that passes quickly.
    let mut last = None;
    for attempt in 0..10 {
        match std::fs::rename(&tmp, target) {
            Ok(()) => return Ok(()),
            Err(e) if e.kind() == std::io::ErrorKind::PermissionDenied && attempt < 9 => {
                last = Some(e);
                std::thread::sleep(std::time::Duration::from_millis(20));
            }
            Err(e) => {
                last = Some(e);
                break;
            }
        }
    }
    let _ = std::fs::remove_file(&tmp);
    Err(last.unwrap_or_else(|| std::io::Error::other("rename failed")))
}

fn to_newline(s: &str, nl: &str) -> String {
    let lf = s.replace("\r\n", "\n");
    if nl == "\n" {
        lf
    } else {
        lf.replace('\n', nl)
    }
}

/// `(level, text)` of a markdown ATX heading line.
fn heading(line: &str) -> Option<(usize, &str)> {
    let t = line.trim_start_matches(' ');
    if line.len() - t.len() > 3 {
        return None;
    }
    let level = t.chars().take_while(|c| *c == '#').count();
    if level == 0 || level > 6 {
        return None;
    }
    let rest = &t[level..];
    if !rest.is_empty() && !rest.starts_with(' ') && !rest.starts_with('\t') {
        return None;
    }
    Some((level, rest.trim().trim_end_matches('#').trim()))
}

const EOL: [char; 2] = ['\r', '\n'];

fn replace_section(
    body: &str,
    section: &str,
    content: &str,
    nl: &str,
) -> Result<String, VaultError> {
    let want = section.trim().trim_start_matches('#').trim().to_lowercase();
    let mut offset = 0usize;
    let mut in_fence = false;
    // (start of the heading line, end of the heading line, level)
    let mut found: Option<(usize, usize, usize)> = None;
    let mut end = body.len();
    for line in body.split_inclusive('\n') {
        let bare = line.trim_end_matches(EOL);
        if bare.trim_start().starts_with("```") {
            in_fence = !in_fence;
        } else if !in_fence {
            if let Some((level, text)) = heading(bare) {
                match found {
                    None if text.to_lowercase() == want => {
                        found = Some((offset, offset + line.len(), level));
                    }
                    Some((_, _, lvl)) if level <= lvl => {
                        end = offset;
                        break;
                    }
                    _ => {}
                }
            }
        }
        offset += line.len();
    }
    let (start, heading_end, _) =
        found.ok_or_else(|| VaultError::NotFound(format!("section {section:?} in the note")))?;

    let content = content.trim_matches(EOL);
    let brings_heading = content.lines().next().and_then(heading).is_some();
    let mut rep = String::new();
    if !brings_heading {
        rep.push_str(body[start..heading_end].trim_end_matches(EOL));
        rep.push_str(nl);
        rep.push_str(nl);
    }
    rep.push_str(content);
    rep.push_str(nl);
    if end < body.len() {
        rep.push_str(nl);
    }
    Ok(format!("{}{}{}", &body[..start], rep, &body[end..]))
}

fn apply_edit(
    mode: EditMode,
    body: &str,
    content: &str,
    section: Option<&str>,
    find: Option<&str>,
    nl: &str,
) -> Result<String, VaultError> {
    match mode {
        EditMode::Append => {
            let base = body.trim_end_matches(EOL);
            let mut s = String::with_capacity(body.len() + content.len() + 4);
            if !base.is_empty() {
                s.push_str(base);
                s.push_str(nl);
            }
            s.push_str(content);
            if !s.ends_with('\n') {
                s.push_str(nl);
            }
            Ok(s)
        }
        EditMode::Prepend => {
            let lead = body.len() - body.trim_start_matches(EOL).len();
            Ok(format!(
                "{}{}{}{}",
                &body[..lead],
                content.trim_end_matches(EOL),
                nl,
                &body[lead..]
            ))
        }
        EditMode::FindReplace => {
            let find = find.unwrap_or_default();
            if !body.contains(find) {
                return Err(VaultError::NotFound(format!("text {find:?} in the note")));
            }
            Ok(body.replace(find, content))
        }
        EditMode::ReplaceSection => replace_section(body, section.unwrap_or_default(), content, nl),
    }
}

fn check_note_path(path: &str) -> Result<(), VaultError> {
    if safe_rel(path) && is_note(Path::new(path)) {
        Ok(())
    } else {
        Err(VaultError::NotFound(format!(
            "{path:?} is not a note path inside the vault"
        )))
    }
}

fn missing(path: &str) -> VaultError {
    VaultError::NotFound(format!("note {path:?}"))
}

impl VaultIndex {
    /// A vanished vault folder (unplugged drive) must fail a write, not be recreated by it.
    fn ensure_root(&self) -> Result<(), VaultError> {
        if self.root.is_dir() {
            Ok(())
        } else {
            Err(VaultError::RootMissing(self.root.clone()))
        }
    }

    /// Like `write_note`, but fails with `Exists` instead of replacing a file.
    pub fn create_note(
        &mut self,
        title: &str,
        content: &str,
        folder: &str,
        tags: &[String],
    ) -> Result<WriteOutcome, VaultError> {
        self.put_note(title, content, folder, tags, false)
    }

    /// Create a note, or replace the note that already lives at the path this title maps to.
    pub fn write_note(
        &mut self,
        title: &str,
        content: &str,
        folder: &str,
        tags: &[String],
    ) -> Result<WriteOutcome, VaultError> {
        self.put_note(title, content, folder, tags, true)
    }

    fn put_note(
        &mut self,
        title: &str,
        content: &str,
        folder: &str,
        tags: &[String],
        replace: bool,
    ) -> Result<WriteOutcome, VaultError> {
        self.ensure_root()?;
        let title = one_line(title);
        if title.is_empty() {
            return Err(VaultError::Config("a note needs a title".to_string()));
        }
        let rel = note_rel_path(folder, &title)?;
        let permalink = generate_permalink(&rel);
        let text = render_note(&title, &permalink, &clean_tags(tags), content)?;
        let root = self.root.clone();
        let abs = root.join(&rel);

        let tx = self
            .conn
            .transaction_with_behavior(TransactionBehavior::Immediate)?;
        let created = !abs.exists();
        if !created && !replace {
            return Err(VaultError::Exists(format!("note {rel:?}")));
        }
        atomic_write(&abs, text.as_bytes())?;
        refresh_locked(&tx, &root, &rel, true)?;
        tx.commit()?;
        Ok(WriteOutcome {
            path: rel,
            title,
            permalink: Some(permalink),
            created,
        })
    }

    /// Change the body of an existing note. The frontmatter block is carried over byte for
    /// byte and the note keeps its line-ending style.
    pub fn edit_note(
        &mut self,
        path: &str,
        mode: EditMode,
        content: &str,
        section: Option<&str>,
        find_text: Option<&str>,
    ) -> Result<WriteOutcome, VaultError> {
        self.ensure_root()?;
        check_note_path(path)?;
        match mode {
            EditMode::ReplaceSection if section.is_none_or(|s| s.trim().is_empty()) => {
                return Err(VaultError::Config(
                    "replace_section needs the section heading to replace".to_string(),
                ));
            }
            EditMode::FindReplace if find_text.is_none_or(str::is_empty) => {
                return Err(VaultError::Config(
                    "find_replace needs the text to find".to_string(),
                ));
            }
            _ => {}
        }
        let root = self.root.clone();
        let abs = root.join(path);
        let tx = self
            .conn
            .transaction_with_behavior(TransactionBehavior::Immediate)?;

        for _ in 0..EDIT_ATTEMPTS {
            let bytes = match std::fs::read(&abs) {
                Ok(b) => b,
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Err(missing(path)),
                Err(e) => return Err(VaultError::Io(e)),
            };
            let seen = blake3::hash(&bytes);
            let (text, lossy) = decode(&bytes);
            if lossy {
                return Err(VaultError::Config(format!(
                    "note {path:?} is not valid UTF-8; it is not edited so no bytes are lost"
                )));
            }
            let (prefix, body) = split_raw(&text);
            let nl = if text.contains("\r\n") { "\r\n" } else { "\n" };
            let find = find_text.map(|f| to_newline(f, nl));
            let new_body = apply_edit(
                mode,
                body,
                &to_newline(content, nl),
                section,
                find.as_deref(),
                nl,
            )?;
            let mut out = Vec::with_capacity(bytes.len() + content.len() + 8);
            if bytes.starts_with(BOM) {
                out.extend_from_slice(BOM);
            }
            out.extend_from_slice(prefix.as_bytes());
            out.extend_from_slice(new_body.as_bytes());

            run_before_rename_hook();
            // Another program may have saved the file since it was read. If so, start over
            // from its version instead of writing over it.
            match std::fs::read(&abs) {
                Ok(now) if blake3::hash(&now) == seen => {}
                _ => continue,
            }
            atomic_write(&abs, &out)?;
            refresh_locked(&tx, &root, path, true)?;
            tx.commit()?;
            let note = parse_note(path, &String::from_utf8_lossy(&out[..]));
            return Ok(WriteOutcome {
                path: path.to_string(),
                title: note.title,
                permalink: note.permalink,
                created: false,
            });
        }
        Err(VaultError::Config(format!(
            "note {path:?} kept changing while it was being edited; nothing was written"
        )))
    }

    /// Move a note into the vault's `.trash` folder (never unlinked) and drop it from the
    /// index. Returns the path inside the trash.
    pub fn delete_note_file(&mut self, path: &str) -> Result<String, VaultError> {
        self.ensure_root()?;
        check_note_path(path)?;
        let root = self.root.clone();
        let abs = root.join(path);
        let stem = path.rsplit_once('.').map(|(s, _)| s).unwrap_or(path);
        let stamp = chrono::Local::now().format("%Y%m%d-%H%M%S");

        let tx = self
            .conn
            .transaction_with_behavior(TransactionBehavior::Immediate)?;
        if !abs.is_file() {
            return Err(missing(path));
        }
        let mut trash_rel = format!(".trash/{stem}.{stamp}.md");
        let mut n = 1;
        while root.join(&trash_rel).exists() {
            trash_rel = format!(".trash/{stem}.{stamp}-{n}.md");
            n += 1;
        }
        let trash_abs = root.join(&trash_rel);
        if let Some(parent) = trash_abs.parent() {
            std::fs::create_dir_all(parent)?;
        }
        std::fs::rename(&abs, &trash_abs)?;
        refresh_locked(&tx, &root, path, true)?;
        tx.commit()?;
        Ok(trash_rel)
    }

    /// Move a note to another folder, keeping its file name. The file content is not touched.
    pub fn move_note_file(
        &mut self,
        path: &str,
        destination_folder: &str,
    ) -> Result<WriteOutcome, VaultError> {
        self.ensure_root()?;
        check_note_path(path)?;
        let folder = clean_folder(destination_folder)?;
        let name = path.rsplit('/').next().unwrap_or(path);
        let new_rel = if folder.is_empty() {
            name.to_string()
        } else {
            format!("{folder}/{name}")
        };
        let root = self.root.clone();
        let (abs, new_abs) = (root.join(path), root.join(&new_rel));

        let tx = self
            .conn
            .transaction_with_behavior(TransactionBehavior::Immediate)?;
        if !abs.is_file() {
            return Err(missing(path));
        }
        if new_rel == path || new_abs.exists() {
            return Err(VaultError::Config(format!(
                "cannot move {path:?}: {new_rel:?} already exists"
            )));
        }
        if let Some(parent) = new_abs.parent() {
            std::fs::create_dir_all(parent)?;
        }
        std::fs::rename(&abs, &new_abs)?;

        let meta = std::fs::metadata(&new_abs)?;
        let loaded = load(&new_abs, mtime_ns(&meta), file_size(&meta))?;
        let note = parse_note(&new_rel, &loaded.text);
        let id: Option<i64> = tx
            .query_row("SELECT id FROM notes WHERE path = ?1", [path], |r| r.get(0))
            .optional()?;
        match id {
            Some(id) => {
                index::move_note(&tx, id, &new_rel, &note.title, &loaded.stamp)?;
                crate::query::resolve_links(&tx)?;
            }
            None => {
                refresh_locked(&tx, &root, &new_rel, true)?;
            }
        }
        tx.commit()?;
        Ok(WriteOutcome {
            path: new_rel,
            title: note.title,
            permalink: note.permalink,
            created: false,
        })
    }

    /// Capture a thought with no ceremony: title from the first line, folder `inbox`.
    pub fn quick_note(
        &mut self,
        content: &str,
        tags: &[String],
    ) -> Result<WriteOutcome, VaultError> {
        let content = content.trim();
        let first = content.lines().next().unwrap_or_default().trim();
        let (title, rest) = if first.starts_with('#') {
            let rest = content.split_once('\n').map(|(_, r)| r).unwrap_or_default();
            (
                first.trim_start_matches('#').trim().to_string(),
                rest.trim(),
            )
        } else {
            let words: Vec<&str> = first.split_whitespace().collect();
            let mut t = words.iter().take(6).copied().collect::<Vec<_>>().join(" ");
            if words.len() > 6 {
                t.push_str("...");
            }
            (t, content)
        };
        let now = chrono::Local::now();
        let mut all = tags.to_vec();
        all.push("quick-capture".to_string());
        all.push(now.format("%Y-%m-%d").to_string());
        let body = format!(
            "# {title}\n\n**Captured:** {}\n\n{rest}",
            now.format("%Y-%m-%d %H:%M")
        );
        self.write_note(&title, &body, "inbox", &all)
    }

    /// Add a timestamped entry to today's journal note, creating it on the first call.
    pub fn daily_note(
        &mut self,
        content: &str,
        tags: &[String],
    ) -> Result<WriteOutcome, VaultError> {
        self.ensure_root()?;
        let now = chrono::Local::now();
        let date = now.format("%Y-%m-%d").to_string();
        let time = now.format("%H:%M");
        let rel = note_rel_path("journal", &date)?;
        let entry = format!("\n## {time}\n\n{}\n\n---", content.trim());
        if self.root.join(&rel).is_file() {
            return self.edit_note(&rel, EditMode::Append, &entry, None, None);
        }
        let mut all = tags.to_vec();
        for t in ["daily", "journal"] {
            all.push(t.to_string());
        }
        all.push(now.format("%Y").to_string());
        all.push(now.format("%Y-%m").to_string());
        let body = format!(
            "# Daily Note: {date}\n\n## {time}\n\n{}\n\n---",
            content.trim()
        );
        // Another process may create today's note between the check above and this write.
        match self.create_note(&date, &body, "journal", &all) {
            Err(VaultError::Exists(_)) => {
                self.edit_note(&rel, EditMode::Append, &entry, None, None)
            }
            other => other,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::error::VaultError;
    use crate::index::VaultIndex;
    use crate::naming::generate_permalink;
    use crate::note::parse_note;
    use crate::query::SearchType;
    use crate::sync::tests::{fx, open, put, Fx};
    use std::path::Path;

    fn rw(files: &[(&str, &str)]) -> (Fx, VaultIndex) {
        let f = fx(files);
        let mut ix = open(&f);
        ix.reconcile().unwrap();
        (f, ix)
    }

    fn text(f: &Fx, rel: &str) -> String {
        std::fs::read_to_string(f.root.join(rel)).unwrap()
    }

    fn all_files(root: &Path) -> Vec<String> {
        let mut v: Vec<String> = walkdir::WalkDir::new(root)
            .into_iter()
            .map(|e| e.unwrap())
            .filter(|e| e.file_type().is_file())
            .map(|e| {
                e.path()
                    .strip_prefix(root)
                    .unwrap()
                    .to_string_lossy()
                    .replace('\\', "/")
            })
            .collect();
        v.sort();
        v
    }

    fn tags(t: &[&str]) -> Vec<String> {
        t.iter().map(|s| s.to_string()).collect()
    }

    #[test]
    fn write_creates_file_with_memops_frontmatter() {
        let (f, mut ix) = rw(&[]);
        let out = ix
            .write_note("My Note", "Hello\nworld", "inbox", &tags(&["a", "b", "a"]))
            .unwrap();
        assert_eq!(out.path, "inbox/My_Note.md");
        assert_eq!(out.permalink.as_deref(), Some("inbox/my-note"));
        assert!(out.created);
        assert_eq!(
            text(&f, "inbox/My_Note.md"),
            "---\ntitle: My Note\ntype: note\npermalink: inbox/my-note\ntags:\n- a\n- b\n---\n\nHello\nworld\n"
        );
    }

    #[test]
    fn write_without_tags_omits_the_tags_key() {
        let (f, mut ix) = rw(&[]);
        ix.write_note("Plain", "x\n", "", &[]).unwrap();
        assert_eq!(
            text(&f, "Plain.md"),
            "---\ntitle: Plain\ntype: note\npermalink: plain\n---\n\nx\n"
        );
    }

    #[test]
    fn write_tricky_title_reads_back_the_same() {
        let (f, mut ix) = rw(&[]);
        let title = "Robofang & Yahboom: The Mesh #1 'quoted'";
        let out = ix
            .write_note(
                title,
                "body",
                "robotics",
                &tags(&["x y", "C++", "2026-12-03"]),
            )
            .unwrap();
        assert_eq!(out.path, "robotics/Robofang_Yahboom-_The_Mesh_1_quoted.md");
        let n = parse_note(&out.path, &text(&f, &out.path));
        assert_eq!(n.title, title);
        assert_eq!(n.tags, vec!["x y", "C++", "2026-12-03"]);
        assert_eq!(
            n.permalink.as_deref(),
            Some(generate_permalink(&out.path).as_str())
        );
        assert!(n.warning.is_none());
    }

    #[test]
    fn write_is_indexed_before_it_returns() {
        let (_f, mut ix) = rw(&[]);
        let out = ix
            .write_note("Indexed", "contains zebracorn", "inbox", &tags(&["t1"]))
            .unwrap();
        let hits = ix.search("zebracorn", SearchType::Text, 5, 0).unwrap();
        assert_eq!(hits.len(), 1);
        assert_eq!(hits[0].path, out.path);
        assert_eq!(ix.get(&out.path).unwrap().tags, vec!["t1"]);
        assert_eq!(ix.resolve("inbox/indexed").unwrap(), out.path);
    }

    #[test]
    fn write_same_title_replaces_and_reports_not_created() {
        let (f, mut ix) = rw(&[]);
        ix.write_note("Same", "first", "inbox", &[]).unwrap();
        let out = ix.write_note("Same", "second", "inbox", &[]).unwrap();
        assert!(!out.created);
        assert!(text(&f, "inbox/Same.md").ends_with("\nsecond\n"));
        assert_eq!(all_files(&f.root), vec!["inbox/Same.md"]);
        assert_eq!(ix.status().unwrap().notes, 1);
    }

    #[test]
    fn write_refuses_folder_outside_vault() {
        let (f, mut ix) = rw(&[]);
        for bad in ["../x", "C:\\x", ".git", "a/.trash"] {
            let err = ix.write_note("T", "c", bad, &[]).unwrap_err();
            assert!(matches!(err, VaultError::Config(_)), "{bad}: {err:?}");
        }
        assert!(all_files(&f.root).is_empty());
        assert!(!f.root.parent().unwrap().join("x").exists());
    }

    #[test]
    fn write_refuses_when_root_is_missing_and_does_not_recreate_it() {
        let (f, mut ix) = rw(&[]);
        std::fs::remove_dir_all(&f.root).unwrap();
        let err = ix.write_note("T", "c", "inbox", &[]).unwrap_err();
        assert!(matches!(err, VaultError::RootMissing(_)), "{err:?}");
        assert!(!f.root.exists());
    }

    #[test]
    fn writes_leave_no_temp_files() {
        let (f, mut ix) = rw(&[]);
        for i in 0..5 {
            ix.write_note(&format!("N{i}"), "x", "inbox", &[]).unwrap();
            ix.edit_note(
                &format!("inbox/N{i}.md"),
                EditMode::Append,
                "more",
                None,
                None,
            )
            .unwrap();
        }
        assert!(all_files(&f.root).iter().all(|p| p.ends_with(".md")));
        assert_eq!(all_files(&f.root).len(), 5);
    }

    const NOTE: &str = "---\ntitle:   Odd spacing  \nextra: [1, 2]\n---\n\n# Head\n\nintro\n\n## Status\n\nold status\n\n### Detail\n\nd\n\n## Next\n\nlater\n";

    #[test]
    fn edit_append() {
        let (f, mut ix) = rw(&[("n.md", NOTE)]);
        ix.edit_note("n.md", EditMode::Append, "appended line", None, None)
            .unwrap();
        assert!(text(&f, "n.md").ends_with("\nlater\nappended line\n"));
        assert_eq!(
            ix.search("appended", SearchType::Text, 5, 0).unwrap().len(),
            1
        );
    }

    #[test]
    fn edit_prepend_goes_after_the_frontmatter() {
        let (f, mut ix) = rw(&[("n.md", NOTE)]);
        ix.edit_note("n.md", EditMode::Prepend, "first!", None, None)
            .unwrap();
        assert!(text(&f, "n.md").contains("\n---\n\nfirst!\n# Head\n"));
    }

    #[test]
    fn edit_replace_section_with_heading_in_content() {
        let (f, mut ix) = rw(&[("n.md", NOTE)]);
        ix.edit_note(
            "n.md",
            EditMode::ReplaceSection,
            "## Status\n\nnew status",
            Some("status"),
            None,
        )
        .unwrap();
        let t = text(&f, "n.md");
        assert!(
            t.contains("intro\n\n## Status\n\nnew status\n\n## Next\n\nlater\n"),
            "{t}"
        );
        assert!(!t.contains("old status"));
        assert!(
            !t.contains("### Detail"),
            "subsections belong to the section"
        );
    }

    #[test]
    fn edit_replace_section_keeps_the_heading_when_content_has_none() {
        let (f, mut ix) = rw(&[("n.md", NOTE)]);
        ix.edit_note(
            "n.md",
            EditMode::ReplaceSection,
            "just body",
            Some("## Next"),
            None,
        )
        .unwrap();
        assert!(text(&f, "n.md").ends_with("## Next\n\njust body\n"));
    }

    #[test]
    fn edit_find_replace_replaces_every_occurrence() {
        let (f, mut ix) = rw(&[("n.md", "a cat and a cat\n")]);
        ix.edit_note("n.md", EditMode::FindReplace, "dog", None, Some("cat"))
            .unwrap();
        assert_eq!(text(&f, "n.md"), "a dog and a dog\n");
    }

    #[test]
    fn edit_keeps_frontmatter_bytes() {
        let (f, mut ix) = rw(&[("n.md", NOTE)]);
        ix.edit_note("n.md", EditMode::Append, "x", None, None)
            .unwrap();
        ix.edit_note("n.md", EditMode::Prepend, "y", None, None)
            .unwrap();
        assert!(text(&f, "n.md").starts_with("---\ntitle:   Odd spacing  \nextra: [1, 2]\n---\n"));
    }

    #[test]
    fn edit_crlf_note_stays_crlf() {
        let (f, mut ix) = rw(&[]);
        put(
            &f.root,
            "w.md",
            b"---\r\ntitle: Win\r\n---\r\n\r\nline one\r\n",
        );
        ix.reconcile().unwrap();
        ix.edit_note("w.md", EditMode::Append, "two\nthree", None, None)
            .unwrap();
        let t = text(&f, "w.md");
        assert!(t.ends_with("line one\r\ntwo\r\nthree\r\n"), "{t:?}");
        assert_eq!(t.matches('\n').count(), t.matches("\r\n").count());
    }

    #[test]
    fn edit_missing_section_or_text_errors_and_leaves_file() {
        let (f, mut ix) = rw(&[("n.md", NOTE)]);
        let e1 = ix.edit_note("n.md", EditMode::ReplaceSection, "x", Some("Nope"), None);
        let e2 = ix.edit_note("n.md", EditMode::FindReplace, "x", None, Some("absent"));
        let e3 = ix.edit_note("n.md", EditMode::FindReplace, "x", None, None);
        let e4 = ix.edit_note("n.md", EditMode::ReplaceSection, "x", None, None);
        assert!(matches!(e1, Err(VaultError::NotFound(_))));
        assert!(matches!(e2, Err(VaultError::NotFound(_))));
        assert!(matches!(e3, Err(VaultError::Config(_))));
        assert!(matches!(e4, Err(VaultError::Config(_))));
        assert_eq!(text(&f, "n.md"), NOTE);
        assert!(matches!(
            ix.edit_note("gone.md", EditMode::Append, "x", None, None),
            Err(VaultError::NotFound(_))
        ));
    }

    #[test]
    fn edit_refuses_a_note_that_is_not_utf8() {
        let (f, mut ix) = rw(&[]);
        put(&f.root, "bad.md", b"caf\xE9");
        ix.reconcile().unwrap();
        let err = ix.edit_note("bad.md", EditMode::Append, "x", None, None);
        assert!(matches!(err, Err(VaultError::Config(_))));
        assert_eq!(std::fs::read(f.root.join("bad.md")).unwrap(), b"caf\xE9");
    }

    #[test]
    fn edit_reapplies_when_file_changed_underneath() {
        let (f, mut ix) = rw(&[("n.md", "original\n")]);
        let target = f.root.join("n.md");
        let mut fired = false;
        set_before_rename_hook(Some(Box::new(move || {
            if !fired {
                fired = true;
                std::fs::write(&target, "changed by another program\n").unwrap();
            }
        })));
        let r = ix.edit_note("n.md", EditMode::Append, "ours", None, None);
        set_before_rename_hook(None);
        r.unwrap();
        assert_eq!(text(&f, "n.md"), "changed by another program\nours\n");
    }

    #[test]
    fn edit_gives_up_when_the_file_keeps_changing_and_does_not_overwrite() {
        let (f, mut ix) = rw(&[("n.md", "original\n")]);
        let target = f.root.join("n.md");
        let mut n = 0;
        set_before_rename_hook(Some(Box::new(move || {
            n += 1;
            std::fs::write(&target, format!("external {n}\n")).unwrap();
        })));
        let r = ix.edit_note("n.md", EditMode::Append, "ours", None, None);
        set_before_rename_hook(None);
        assert!(matches!(r, Err(VaultError::Config(_))), "{r:?}");
        assert_eq!(text(&f, "n.md"), "external 3\n");
    }

    #[test]
    fn delete_moves_to_trash_and_unindexes() {
        let (f, mut ix) = rw(&[("a/n.md", "bye\n"), ("keep.md", "[[n]]\n")]);
        let trash = ix.delete_note_file("a/n.md").unwrap();
        assert!(trash.starts_with(".trash/a/n."), "{trash}");
        assert!(trash.ends_with(".md"));
        assert_eq!(text(&f, &trash), "bye\n");
        assert!(!f.root.join("a/n.md").exists());
        assert!(matches!(ix.get("a/n.md"), Err(VaultError::NotFound(_))));
        ix.reconcile().unwrap();
        assert_eq!(ix.status().unwrap().notes, 1, "the trash is not indexed");
    }

    #[test]
    fn move_keeps_id_and_refuses_existing_target() {
        let (f, mut ix) = rw(&[("a/n.md", "---\ntitle: N\n---\nx\n"), ("b/n.md", "other\n")]);
        let id: i64 = ix
            .conn
            .query_row("SELECT id FROM notes WHERE path = 'a/n.md'", [], |r| {
                r.get(0)
            })
            .unwrap();
        assert!(matches!(
            ix.move_note_file("a/n.md", "b"),
            Err(VaultError::Config(_))
        ));
        let out = ix.move_note_file("a/n.md", "c/deep").unwrap();
        assert_eq!(out.path, "c/deep/n.md");
        assert!(f.root.join("c/deep/n.md").exists());
        assert!(!f.root.join("a/n.md").exists());
        let id2: i64 = ix
            .conn
            .query_row("SELECT id FROM notes WHERE path = 'c/deep/n.md'", [], |r| {
                r.get(0)
            })
            .unwrap();
        assert_eq!(id, id2);
        assert!(matches!(
            ix.move_note_file("c/deep/n.md", "../out"),
            Err(VaultError::Config(_))
        ));
    }

    #[test]
    fn quick_note_title_rules() {
        let (f, mut ix) = rw(&[]);
        let a = ix
            .quick_note("# Heading Title\nrest of it", &tags(&["mine"]))
            .unwrap();
        assert_eq!(a.title, "Heading Title");
        assert_eq!(a.path, "inbox/Heading_Title.md");
        let t = text(&f, &a.path);
        assert!(t.contains("\n# Heading Title\n\n**Captured:** 20"), "{t}");
        assert!(t.ends_with("\n\nrest of it\n"));
        let n = parse_note(&a.path, &t);
        assert_eq!(&n.tags[..2], ["mine", "quick-capture"]);
        assert_eq!(n.tags.len(), 3);

        let b = ix
            .quick_note("one two three four five six seven eight", &[])
            .unwrap();
        assert_eq!(b.title, "one two three four five six...");
        let c = ix.quick_note("short thought", &[]).unwrap();
        assert_eq!(c.title, "short thought");
    }

    #[test]
    fn daily_note_creates_then_appends() {
        let (f, mut ix) = rw(&[]);
        let a = ix.daily_note("first entry", &[]).unwrap();
        assert!(a.created);
        assert!(a.path.starts_with("journal/20") && a.path.len() == "journal/2026-12-03.md".len());
        let b = ix.daily_note("second entry", &[]).unwrap();
        assert!(!b.created);
        assert_eq!(a.path, b.path);
        let t = text(&f, &a.path);
        let n = parse_note(&a.path, &t);
        assert_eq!(&n.tags[..2], ["daily", "journal"]);
        assert!(n.body.contains("# Daily Note: 20"));
        assert!(
            t.contains("\ntitle: '20"),
            "a date title is quoted so YAML 1.1 readers keep it a string"
        );
        assert_eq!(n.title.len(), 10);
        assert_eq!(t.matches("\n## ").count(), 2);
        let (i, j) = (
            t.find("first entry").unwrap(),
            t.find("second entry").unwrap(),
        );
        assert!(i < j);
        assert!(t.ends_with("second entry\n\n---\n"));
    }

    #[test]
    fn create_note_never_replaces_an_existing_file() {
        let (f, mut ix) = rw(&[]);
        ix.create_note("Once", "first", "inbox", &[]).unwrap();
        let err = ix.create_note("Once", "second", "inbox", &[]).unwrap_err();
        assert!(matches!(err, VaultError::Exists(_)), "{err:?}");
        assert!(text(&f, "inbox/Once.md").ends_with("\nfirst\n"));
    }

    #[test]
    fn concurrent_first_daily_entries_are_all_kept() {
        let (f, ix) = rw(&[]);
        drop(ix);
        let handles: Vec<_> = (0..6)
            .map(|k| {
                let (db, root) = (f.db.clone(), f.root.clone());
                std::thread::spawn(move || {
                    let mut ix = VaultIndex::open(&db, &root).unwrap();
                    ix.daily_note(&format!("entry-{k}."), &[]).unwrap();
                })
            })
            .collect();
        for h in handles {
            h.join().unwrap();
        }
        let files = all_files(&f.root);
        assert_eq!(files.len(), 1);
        let t = text(&f, &files[0]);
        for k in 0..6 {
            assert_eq!(t.matches(&format!("entry-{k}.")).count(), 1, "{t}");
        }
    }

    #[test]
    fn concurrent_writers_lose_nothing() {
        let (f, mut ix) = rw(&[]);
        ix.write_note("Shared", "start", "s", &[]).unwrap();
        drop(ix);
        let handles: Vec<_> = (0..4)
            .map(|k| {
                let (db, root) = (f.db.clone(), f.root.clone());
                std::thread::spawn(move || {
                    let mut ix = VaultIndex::open(&db, &root).unwrap();
                    for i in 0..50 {
                        ix.write_note(&format!("t{k} n{i}"), &format!("body {k} {i}"), "p", &[])
                            .unwrap();
                        ix.edit_note(
                            "s/Shared.md",
                            EditMode::Append,
                            &format!("line-{k}-{i}."),
                            None,
                            None,
                        )
                        .unwrap();
                    }
                })
            })
            .collect();
        for h in handles {
            h.join().unwrap();
        }
        let files = all_files(&f.root);
        assert_eq!(files.len(), 201);
        assert!(files.iter().all(|p| p.ends_with(".md")), "no temp files");
        let shared = text(&f, "s/Shared.md");
        for k in 0..4 {
            for i in 0..50 {
                assert_eq!(
                    shared.matches(&format!("line-{k}-{i}.")).count(),
                    1,
                    "{k}-{i}"
                );
            }
        }
        // The live index equals one rebuilt from the files.
        let live = open(&f);
        let rows = |ix: &VaultIndex| -> Vec<(String, String)> {
            let mut st = ix
                .conn
                .prepare("SELECT path, content_hash FROM notes ORDER BY path")
                .unwrap();
            let v = st
                .query_map([], |r| Ok((r.get(0)?, r.get(1)?)))
                .unwrap()
                .map(|r| r.unwrap())
                .collect();
            v
        };
        let mut fresh = VaultIndex::open(&f.db.with_extension("fresh.db"), &f.root).unwrap();
        fresh.reconcile().unwrap();
        assert_eq!(rows(&live), rows(&fresh));
    }
}

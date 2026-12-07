//! The per-vault index database. Disposable: it can be deleted and rebuilt from the files.

use crate::error::VaultError;
use crate::naming::generate_permalink;
use crate::note::{file_stem, ParsedNote};
use rusqlite::{params, Connection, Transaction, TransactionBehavior};
use std::path::{Path, PathBuf};
use std::time::Duration;

const SCHEMA: &str = "

CREATE TABLE IF NOT EXISTS notes (
    id INTEGER PRIMARY KEY,
    path TEXT NOT NULL UNIQUE,
    stem_lc TEXT NOT NULL,
    title TEXT NOT NULL,
    title_lc TEXT NOT NULL,
    permalink TEXT,
    auto_permalink TEXT NOT NULL,
    note_type TEXT,
    mtime_ns INTEGER NOT NULL,
    size INTEGER NOT NULL,
    content_hash TEXT NOT NULL,
    frontmatter_json TEXT NOT NULL,
    body TEXT NOT NULL,
    warning TEXT,
    indexed_at TEXT NOT NULL,
    -- content_hash of the version whose chunks are in `chunks` (semantic search)
    embedded_hash TEXT
);
CREATE INDEX IF NOT EXISTS notes_title_lc ON notes(title_lc);
CREATE INDEX IF NOT EXISTS notes_stem_lc ON notes(stem_lc);
CREATE INDEX IF NOT EXISTS notes_permalink ON notes(permalink);
CREATE INDEX IF NOT EXISTS notes_auto_permalink ON notes(auto_permalink);
CREATE INDEX IF NOT EXISTS notes_hash ON notes(content_hash);

CREATE VIRTUAL TABLE IF NOT EXISTS notes_fts USING fts5(title, body, tags);

CREATE TABLE IF NOT EXISTS tags (
    note_id INTEGER NOT NULL,
    tag TEXT NOT NULL,
    tag_lc TEXT NOT NULL,
    PRIMARY KEY (note_id, tag)
);
CREATE INDEX IF NOT EXISTS tags_tag_lc ON tags(tag_lc);

CREATE TABLE IF NOT EXISTS links (
    source_id INTEGER NOT NULL,
    target_raw TEXT NOT NULL,
    target_id INTEGER,
    PRIMARY KEY (source_id, target_raw)
);
CREATE INDEX IF NOT EXISTS links_target ON links(target_id);

CREATE TABLE IF NOT EXISTS chunks (
    note_id INTEGER NOT NULL,
    idx INTEGER NOT NULL,
    text TEXT NOT NULL,
    vec BLOB NOT NULL,
    PRIMARY KEY (note_id, idx)
);

CREATE TABLE IF NOT EXISTS meta (
    key TEXT PRIMARY KEY,
    value TEXT NOT NULL
);
";

/// Bump when the tables change. An index with any other version is discarded on open.
const SCHEMA_VERSION: i32 = 3;

fn drop_all_tables(conn: &Connection) -> Result<(), VaultError> {
    let names = {
        // Virtual tables first: dropping one removes its shadow tables.
        let mut st = conn.prepare(
            "SELECT name FROM sqlite_master
             WHERE type = 'table' AND name NOT LIKE 'sqlite_%'
             ORDER BY (sql LIKE 'CREATE VIRTUAL%') DESC",
        )?;
        let rows = st
            .query_map([], |r| r.get::<_, String>(0))?
            .collect::<Result<Vec<_>, _>>()?;
        rows
    };
    for name in names {
        conn.execute_batch(&format!(
            "DROP TABLE IF EXISTS \"{}\";",
            name.replace('"', "\"\"")
        ))?;
    }
    Ok(())
}

/// Switch the index to WAL. SQLite does not apply the busy timeout to this switch, so a
/// process that loses the race to another one opening the same new file retries briefly.
fn enable_wal(conn: &Connection) -> Result<(), VaultError> {
    let mut last = None;
    for _ in 0..250 {
        match conn.query_row("PRAGMA journal_mode = WAL", [], |r| r.get::<_, String>(0)) {
            Ok(_) => return Ok(()),
            Err(rusqlite::Error::SqliteFailure(f, m))
                if matches!(
                    f.code,
                    rusqlite::ErrorCode::DatabaseBusy | rusqlite::ErrorCode::DatabaseLocked
                ) =>
            {
                last = Some(rusqlite::Error::SqliteFailure(f, m));
                std::thread::sleep(Duration::from_millis(20));
            }
            Err(e) => return Err(e.into()),
        }
    }
    Err(last
        .map(VaultError::Db)
        .unwrap_or_else(|| VaultError::Config("could not switch the index to WAL".to_string())))
}

/// An open index for one vault.
pub struct VaultIndex {
    pub(crate) conn: Connection,
    pub(crate) root: PathBuf,
}

/// What identifies the state of a file on disk.
pub(crate) struct FileStamp {
    pub mtime_ns: i64,
    pub size: i64,
    pub hash: String,
}

impl VaultIndex {
    /// Open (and create if needed) the index at `index_path` for the vault folder `root`.
    /// Only the index file and its folder are created; `root` is not touched.
    pub fn open(index_path: &Path, root: &Path) -> Result<VaultIndex, VaultError> {
        if let Some(parent) = index_path.parent() {
            std::fs::create_dir_all(parent)?;
        }
        let mut conn = Connection::open(index_path)?;
        // Writers hold the lock across a flushed file write. Under heavy parallel load a
        // waiter can lose several rounds in a row, so wait long rather than fail the call.
        conn.busy_timeout(Duration::from_secs(30))?;
        enable_wal(&conn)?;
        // Several processes may open a new index at the same moment. Checking the version and
        // (re)creating the tables under the write lock means exactly one of them builds the
        // schema and the others find it finished.
        let tx = conn.transaction_with_behavior(TransactionBehavior::Immediate)?;
        let version: i32 = tx.query_row("PRAGMA user_version", [], |r| r.get(0))?;
        if version > SCHEMA_VERSION {
            // A newer wikicraft built this index. Rebuilding it here would wipe work this
            // version cannot redo (vectors), and the newer one would wipe it back.
            return Err(VaultError::Config(format!(
                "the index {} was written by a newer wikicraft (index version {version}, \
                 this one reads {SCHEMA_VERSION}); update wikicraft",
                index_path.display()
            )));
        }
        if version != SCHEMA_VERSION {
            // Written by another version of this crate (or empty). The index holds nothing
            // that is not in the files, so it is thrown away and rebuilt by the next sync.
            drop_all_tables(&tx)?;
            tx.execute_batch(SCHEMA)?;
            tx.execute_batch(&format!("PRAGMA user_version = {SCHEMA_VERSION};"))?;
        }
        tx.commit()?;
        Ok(VaultIndex {
            conn,
            root: root.to_path_buf(),
        })
    }

    /// The vault folder this index describes.
    pub fn root(&self) -> &Path {
        &self.root
    }

    /// Remember when the file watcher last handled a change (shown by `status`).
    pub(crate) fn record_event(&mut self) -> Result<(), VaultError> {
        self.conn.execute(
            "INSERT INTO meta (key, value) VALUES ('last_event', ?1)
             ON CONFLICT(key) DO UPDATE SET value = excluded.value",
            [chrono::Utc::now().to_rfc3339()],
        )?;
        Ok(())
    }
}

pub(crate) fn stem_lc(rel: &str) -> String {
    file_stem(rel).to_lowercase()
}

/// Insert a note (`id` is `None`) or replace everything stored for an existing one.
pub(crate) fn write_note(
    tx: &Transaction<'_>,
    id: Option<i64>,
    rel: &str,
    stamp: &FileStamp,
    note: &ParsedNote,
    warning: Option<&str>,
) -> Result<i64, VaultError> {
    let now = chrono::Utc::now().to_rfc3339();
    let id = match id {
        Some(id) => {
            tx.execute(
                "UPDATE notes SET path = ?2, stem_lc = ?3, title = ?4, title_lc = ?5,
                    permalink = ?6, note_type = ?7, mtime_ns = ?8, size = ?9, content_hash = ?10,
                    frontmatter_json = ?11, body = ?12, warning = ?13, indexed_at = ?14,
                    auto_permalink = ?15
                 WHERE id = ?1",
                params![
                    id,
                    rel,
                    stem_lc(rel),
                    note.title,
                    note.title.to_lowercase(),
                    note.permalink,
                    note.note_type,
                    stamp.mtime_ns,
                    stamp.size,
                    stamp.hash,
                    note.frontmatter_json,
                    note.body,
                    warning,
                    now,
                    generate_permalink(rel)
                ],
            )?;
            tx.execute("DELETE FROM notes_fts WHERE rowid = ?1", [id])?;
            tx.execute("DELETE FROM tags WHERE note_id = ?1", [id])?;
            tx.execute("DELETE FROM links WHERE source_id = ?1", [id])?;
            id
        }
        None => {
            tx.execute(
                "INSERT INTO notes (path, stem_lc, title, title_lc, permalink, note_type,
                    mtime_ns, size, content_hash, frontmatter_json, body, warning, indexed_at,
                    auto_permalink)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14)",
                params![
                    rel,
                    stem_lc(rel),
                    note.title,
                    note.title.to_lowercase(),
                    note.permalink,
                    note.note_type,
                    stamp.mtime_ns,
                    stamp.size,
                    stamp.hash,
                    note.frontmatter_json,
                    note.body,
                    warning,
                    now,
                    generate_permalink(rel)
                ],
            )?;
            tx.last_insert_rowid()
        }
    };
    tx.execute(
        "INSERT INTO notes_fts (rowid, title, body, tags) VALUES (?1, ?2, ?3, ?4)",
        params![id, note.title, note.body, note.tags.join(" ")],
    )?;
    for tag in &note.tags {
        tx.execute(
            "INSERT OR IGNORE INTO tags (note_id, tag, tag_lc) VALUES (?1, ?2, ?3)",
            params![id, tag, tag.to_lowercase()],
        )?;
    }
    for link in &note.links {
        tx.execute(
            "INSERT OR IGNORE INTO links (source_id, target_raw, target_id) VALUES (?1, ?2, NULL)",
            params![id, link],
        )?;
    }
    Ok(id)
}

/// Remove everything stored for a note. Links that pointed at it become unresolved.
pub(crate) fn delete_note(tx: &Transaction<'_>, id: i64) -> Result<(), VaultError> {
    tx.execute("DELETE FROM notes WHERE id = ?1", [id])?;
    tx.execute("DELETE FROM notes_fts WHERE rowid = ?1", [id])?;
    tx.execute("DELETE FROM tags WHERE note_id = ?1", [id])?;
    tx.execute("DELETE FROM links WHERE source_id = ?1", [id])?;
    tx.execute("DELETE FROM chunks WHERE note_id = ?1", [id])?;
    tx.execute(
        "UPDATE links SET target_id = NULL WHERE target_id = ?1",
        [id],
    )?;
    Ok(())
}

/// A file with the same content appeared under a new path: keep the row, change where it lives.
/// The body is not re-indexed; only the title can differ (when it came from the file name).
pub(crate) fn move_note(
    tx: &Transaction<'_>,
    id: i64,
    rel: &str,
    title: &str,
    stamp: &FileStamp,
) -> Result<(), VaultError> {
    tx.execute(
        "UPDATE notes SET path = ?2, stem_lc = ?3, title = ?4, title_lc = ?5,
            mtime_ns = ?6, size = ?7, auto_permalink = ?8 WHERE id = ?1",
        params![
            id,
            rel,
            stem_lc(rel),
            title,
            title.to_lowercase(),
            stamp.mtime_ns,
            stamp.size,
            generate_permalink(rel)
        ],
    )?;
    tx.execute(
        "UPDATE notes_fts SET title = ?2 WHERE rowid = ?1",
        params![id, title],
    )?;
    Ok(())
}

/// The content is the same but the file's mtime or size stamp differs: remember the new stamp.
pub(crate) fn touch_note(
    tx: &Transaction<'_>,
    id: i64,
    stamp: &FileStamp,
) -> Result<(), VaultError> {
    tx.execute(
        "UPDATE notes SET mtime_ns = ?2, size = ?3 WHERE id = ?1",
        params![id, stamp.mtime_ns, stamp.size],
    )?;
    Ok(())
}

pub(crate) fn set_meta(tx: &Transaction<'_>, key: &str, value: &str) -> Result<(), VaultError> {
    tx.execute(
        "INSERT INTO meta (key, value) VALUES (?1, ?2)
         ON CONFLICT(key) DO UPDATE SET value = excluded.value",
        params![key, value],
    )?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sync::tests::fx;

    /// An older wikicraft still running (say, a server an editor started before an update)
    /// must not throw away an index a newer one built, vectors included.
    #[test]
    fn an_index_from_a_newer_wikicraft_is_refused_not_wiped() {
        let f = fx(&[("a.md", "x")]);
        let mut ix = VaultIndex::open(&f.db, &f.root).unwrap();
        ix.reconcile().unwrap();
        ix.conn
            .execute_batch(&format!("PRAGMA user_version = {};", SCHEMA_VERSION + 1))
            .unwrap();
        drop(ix);
        let err = VaultIndex::open(&f.db, &f.root)
            .err()
            .expect("a newer index is refused");
        assert!(err.to_string().contains("newer"), "{err}");
        let conn = rusqlite::Connection::open(&f.db).unwrap();
        let n: i64 = conn
            .query_row("SELECT COUNT(*) FROM notes", [], |r| r.get(0))
            .unwrap();
        assert_eq!(n, 1, "the index was kept");
    }
}

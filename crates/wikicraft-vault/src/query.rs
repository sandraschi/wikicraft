//! Reading from the index: identifier resolution, search, backlinks, status.

use crate::error::VaultError;
use crate::index::VaultIndex;
use rusqlite::{params, Connection, OptionalExtension};
use serde::Serialize;

/// What a search looks at.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SearchType {
    /// Full text (FTS5, boolean syntax allowed).
    Text,
    /// Case-insensitive substring of the title.
    Title,
    /// Case-insensitive substring of the permalink.
    Permalink,
    /// Exact tag, case-insensitive.
    Tag,
}

impl SearchType {
    pub fn parse(s: &str) -> Option<SearchType> {
        match s.trim().to_lowercase().as_str() {
            "text" => Some(SearchType::Text),
            "title" => Some(SearchType::Title),
            "permalink" => Some(SearchType::Permalink),
            "tag" => Some(SearchType::Tag),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, Serialize)]
pub struct NoteHit {
    pub path: String,
    pub title: String,
    pub permalink: Option<String>,
    pub snippet: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct NoteRecord {
    pub path: String,
    pub title: String,
    pub permalink: Option<String>,
    pub note_type: Option<String>,
    pub tags: Vec<String>,
    pub body: String,
    pub mtime_ns: i64,
    pub warning: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
pub struct VaultStatus {
    pub notes: usize,
    /// Distinct tags, ignoring case.
    pub tags: usize,
    pub links: usize,
    pub unresolved_links: usize,
    /// Notes indexed with a warning (unreadable frontmatter, invalid UTF-8).
    pub warnings: usize,
    pub last_full_scan: Option<String>,
    /// When the file watcher last handled a change, if one has run.
    pub last_event: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
pub struct NoteSummary {
    pub path: String,
    pub title: String,
    pub mtime_ns: i64,
}

/// One level of the vault's folder tree.
#[derive(Debug, Clone, Serialize)]
pub struct DirListing {
    pub folders: Vec<String>,
    pub notes: Vec<NoteSummary>,
}

fn summary(r: &rusqlite::Row<'_>) -> rusqlite::Result<NoteSummary> {
    Ok(NoteSummary {
        path: r.get(0)?,
        title: r.get(1)?,
        mtime_ns: r.get(2)?,
    })
}

fn count(conn: &Connection, sql: &str) -> Result<usize, VaultError> {
    let n: i64 = conn.query_row(sql, [], |r| r.get(0))?;
    Ok(usize::try_from(n).unwrap_or(0))
}

/// All notes an identifier could mean, at the first level that matches anything:
/// exact path, permalink (written, or derived from the path when none is written), title,
/// file stem (the last two ignoring case). A `memory://` URL
/// is tried as written and then without its first segment (the project name).
pub(crate) fn lookup(
    conn: &Connection,
    identifier: &str,
) -> Result<Vec<(i64, String)>, VaultError> {
    let ident = identifier.trim();
    let mut candidates: Vec<String> = Vec::new();
    match ident.strip_prefix("memory://") {
        Some(rest) => {
            let rest = rest.trim_matches('/');
            candidates.push(rest.to_string());
            if let Some((_, tail)) = rest.split_once('/') {
                candidates.push(tail.to_string());
            }
        }
        None => candidates.push(ident.to_string()),
    }
    for cand in candidates.iter().filter(|c| !c.is_empty()) {
        let lc = cand.to_lowercase();
        let levels: [(&str, &str); 5] = [
            ("path = ?1", cand),
            ("permalink = ?1", cand),
            // memops gives every note a permalink from its path when the file names none.
            ("permalink IS NULL AND auto_permalink = ?1", cand),
            ("title_lc = ?1", &lc),
            ("stem_lc = ?1", &lc),
        ];
        for (cond, arg) in levels {
            let mut st = conn.prepare_cached(&format!(
                "SELECT id, path FROM notes WHERE {cond} ORDER BY path"
            ))?;
            let rows = st
                .query_map([arg], |r| Ok((r.get::<_, i64>(0)?, r.get::<_, String>(1)?)))?
                .collect::<Result<Vec<_>, _>>()?;
            if !rows.is_empty() {
                return Ok(rows);
            }
        }
    }
    Ok(Vec::new())
}

/// Point every wiki-link at the note it names, when exactly one note matches.
/// A link with no match or several stays unresolved and is picked up on a later pass.
pub(crate) fn resolve_links(conn: &Connection) -> Result<(), VaultError> {
    let links = {
        let mut st = conn.prepare("SELECT source_id, target_raw, target_id FROM links")?;
        let rows = st
            .query_map([], |r| {
                Ok((
                    r.get::<_, i64>(0)?,
                    r.get::<_, String>(1)?,
                    r.get::<_, Option<i64>>(2)?,
                ))
            })?
            .collect::<Result<Vec<_>, _>>()?;
        rows
    };
    for (source, raw, old) in links {
        let found = lookup(conn, &raw)?;
        let new = match found.as_slice() {
            [(id, _)] => Some(*id),
            _ => None,
        };
        if new != old {
            conn.execute(
                "UPDATE links SET target_id = ?3 WHERE source_id = ?1 AND target_raw = ?2",
                params![source, raw, new],
            )?;
        }
    }
    Ok(())
}

/// SQLite's generic error code is what a malformed FTS5 query produces.
fn is_query_error(e: &rusqlite::Error) -> bool {
    matches!(e, rusqlite::Error::SqliteFailure(f, _) if f.code == rusqlite::ErrorCode::Unknown)
}

fn like_pattern(text: &str) -> String {
    let escaped = text
        .to_lowercase()
        .replace('\\', "\\\\")
        .replace('%', "\\%")
        .replace('_', "\\_");
    format!("%{escaped}%")
}

fn hit(r: &rusqlite::Row<'_>) -> rusqlite::Result<NoteHit> {
    Ok(NoteHit {
        path: r.get(0)?,
        title: r.get(1)?,
        permalink: r.get(2)?,
        snippet: r.get(3)?,
    })
}

impl VaultIndex {
    /// The path of the one note an identifier names.
    pub fn resolve(&self, identifier: &str) -> Result<String, VaultError> {
        let mut found = lookup(&self.conn, identifier)?;
        match found.len() {
            0 => Err(VaultError::NotFound(format!(
                "note {:?}",
                identifier.trim()
            ))),
            1 => Ok(found.remove(0).1),
            _ => Err(VaultError::Ambiguous {
                identifier: identifier.trim().to_string(),
                candidates: found.into_iter().map(|(_, p)| p).collect(),
            }),
        }
    }

    /// The indexed record of a note, by exact path.
    pub fn get(&self, path: &str) -> Result<NoteRecord, VaultError> {
        let row = self
            .conn
            .query_row(
                "SELECT id, path, title, permalink, note_type, body, mtime_ns, warning
                 FROM notes WHERE path = ?1",
                [path],
                |r| {
                    Ok((
                        r.get::<_, i64>(0)?,
                        NoteRecord {
                            path: r.get(1)?,
                            title: r.get(2)?,
                            permalink: r.get(3)?,
                            note_type: r.get(4)?,
                            tags: Vec::new(),
                            body: r.get(5)?,
                            mtime_ns: r.get(6)?,
                            warning: r.get(7)?,
                        },
                    ))
                },
            )
            .optional()?;
        let (id, mut record) = row.ok_or_else(|| VaultError::NotFound(format!("note {path:?}")))?;
        let mut st = self
            .conn
            .prepare_cached("SELECT tag FROM tags WHERE note_id = ?1 ORDER BY tag")?;
        record.tags = st
            .query_map([id], |r| r.get::<_, String>(0))?
            .collect::<Result<Vec<_>, _>>()?;
        Ok(record)
    }

    fn fts(&self, query: &str, limit: i64, offset: i64) -> rusqlite::Result<Vec<NoteHit>> {
        let mut st = self.conn.prepare_cached(
            "SELECT n.path, n.title, n.permalink,
                    snippet(notes_fts, 1, '[', ']', ' ... ', 16)
             FROM notes_fts JOIN notes n ON n.id = notes_fts.rowid
             WHERE notes_fts MATCH ?1
             ORDER BY rank, n.path LIMIT ?2 OFFSET ?3",
        )?;
        let rows = st.query_map(params![query, limit, offset], hit)?;
        rows.collect()
    }

    /// Search the vault. Text search accepts FTS5 boolean syntax; text that is not valid
    /// query syntax (`c++`, an unbalanced quote) is searched as a plain phrase instead of
    /// failing.
    pub fn search(
        &self,
        text: &str,
        kind: SearchType,
        limit: usize,
        offset: usize,
    ) -> Result<Vec<NoteHit>, VaultError> {
        let q = text.trim();
        if q.is_empty() {
            return Ok(Vec::new());
        }
        let limit = i64::try_from(limit).unwrap_or(i64::MAX);
        let offset = i64::try_from(offset).unwrap_or(i64::MAX);
        match kind {
            SearchType::Text => match self.fts(q, limit, offset) {
                Ok(hits) => Ok(hits),
                Err(e) if is_query_error(&e) => {
                    let phrase = format!("\"{}\"", q.replace('"', "\"\""));
                    match self.fts(&phrase, limit, offset) {
                        Ok(hits) => Ok(hits),
                        Err(e) if is_query_error(&e) => Ok(Vec::new()),
                        Err(e) => Err(e.into()),
                    }
                }
                Err(e) => Err(e.into()),
            },
            SearchType::Title | SearchType::Permalink => {
                let col = if kind == SearchType::Title {
                    "n.title_lc"
                } else {
                    "lower(n.permalink)"
                };
                let mut st = self.conn.prepare_cached(&format!(
                    "SELECT n.path, n.title, n.permalink, substr(n.body, 1, 160)
                     FROM notes n WHERE {col} LIKE ?1 ESCAPE '\\'
                     ORDER BY n.path LIMIT ?2 OFFSET ?3"
                ))?;
                let rows = st.query_map(params![like_pattern(q), limit, offset], hit)?;
                Ok(rows.collect::<Result<Vec<_>, _>>()?)
            }
            SearchType::Tag => {
                let mut st = self.conn.prepare_cached(
                    "SELECT n.path, n.title, n.permalink, substr(n.body, 1, 160)
                     FROM tags t JOIN notes n ON n.id = t.note_id
                     WHERE t.tag_lc = ?1
                     ORDER BY n.path LIMIT ?2 OFFSET ?3",
                )?;
                let rows = st.query_map(params![q.to_lowercase(), limit, offset], hit)?;
                Ok(rows.collect::<Result<Vec<_>, _>>()?)
            }
        }
    }

    /// Paths of the notes that link to the note at `path`.
    pub fn backlinks(&self, path: &str) -> Result<Vec<String>, VaultError> {
        let mut st = self.conn.prepare_cached(
            "SELECT DISTINCT s.path FROM links l
             JOIN notes t ON t.id = l.target_id
             JOIN notes s ON s.id = l.source_id
             WHERE t.path = ?1 ORDER BY s.path",
        )?;
        let rows = st.query_map([path], |r| r.get::<_, String>(0))?;
        Ok(rows.collect::<Result<Vec<_>, _>>()?)
    }

    /// The folders and notes directly inside `folder` (`""` or `"/"` is the vault root).
    pub fn list_dir(&self, folder: &str) -> Result<DirListing, VaultError> {
        let folder = folder.replace('\\', "/");
        let folder = folder.trim_matches('/');
        let prefix = if folder.is_empty() {
            String::new()
        } else {
            format!("{folder}/")
        };
        let mut st = self
            .conn
            .prepare_cached("SELECT path, title, mtime_ns FROM notes ORDER BY path")?;
        let rows = st.query_map([], summary)?;
        let mut folders = std::collections::BTreeSet::new();
        let mut notes = Vec::new();
        for row in rows {
            let note = row?;
            let Some(rest) = note.path.strip_prefix(&prefix) else {
                continue;
            };
            match rest.split_once('/') {
                Some((dir, _)) => {
                    folders.insert(dir.to_string());
                }
                None => notes.push(note),
            }
        }
        Ok(DirListing {
            folders: folders.into_iter().collect(),
            notes,
        })
    }

    /// Notes whose file changed at or after `since_ns` (Unix nanoseconds), newest first.
    pub fn recent(
        &self,
        since_ns: i64,
        limit: usize,
        offset: usize,
    ) -> Result<Vec<NoteSummary>, VaultError> {
        let mut st = self.conn.prepare_cached(
            "SELECT path, title, mtime_ns FROM notes WHERE mtime_ns >= ?1
             ORDER BY mtime_ns DESC, path LIMIT ?2 OFFSET ?3",
        )?;
        let rows = st.query_map(
            params![
                since_ns,
                i64::try_from(limit).unwrap_or(i64::MAX),
                i64::try_from(offset).unwrap_or(i64::MAX)
            ],
            summary,
        )?;
        Ok(rows.collect::<Result<Vec<_>, _>>()?)
    }

    /// Paths of the notes that the note at `path` links to (resolved links only).
    pub fn outgoing(&self, path: &str) -> Result<Vec<String>, VaultError> {
        let mut st = self.conn.prepare_cached(
            "SELECT DISTINCT t.path FROM links l
             JOIN notes s ON s.id = l.source_id
             JOIN notes t ON t.id = l.target_id
             WHERE s.path = ?1 ORDER BY t.path",
        )?;
        let rows = st.query_map([path], |r| r.get::<_, String>(0))?;
        Ok(rows.collect::<Result<Vec<_>, _>>()?)
    }

    /// Counts and the time of the last full reconcile.
    pub fn status(&self) -> Result<VaultStatus, VaultError> {
        let c = &self.conn;
        Ok(VaultStatus {
            notes: count(c, "SELECT COUNT(*) FROM notes")?,
            tags: count(c, "SELECT COUNT(DISTINCT tag_lc) FROM tags")?,
            links: count(c, "SELECT COUNT(*) FROM links")?,
            unresolved_links: count(c, "SELECT COUNT(*) FROM links WHERE target_id IS NULL")?,
            warnings: count(c, "SELECT COUNT(*) FROM notes WHERE warning IS NOT NULL")?,
            last_full_scan: c
                .query_row(
                    "SELECT value FROM meta WHERE key = 'last_full_scan'",
                    [],
                    |r| r.get(0),
                )
                .optional()?,
            last_event: c
                .query_row("SELECT value FROM meta WHERE key = 'last_event'", [], |r| {
                    r.get(0)
                })
                .optional()?,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::error::VaultError;
    use crate::index::VaultIndex;
    use crate::sync::tests::{fx, open, put, Fx};

    fn sample() -> (Fx, VaultIndex) {
        let f = fx(&[
            (
                "robotics/Robofang_Mesh.md",
                "---\ntitle: 'Robofang: The Mesh'\npermalink: robotics/robofang-mesh\ntags: [RoboFang, Bumi]\n---\nThe mesh links [[Bumi MCP]] and [[nowhere]].\n",
            ),
            (
                "robotics/bumi.md",
                "---\ntitle: Bumi MCP\ntags: [Bumi]\n---\nHumanoid actuator gateway written in C++.\n",
            ),
            ("journal/2026-12-01.md", "Daily log. See [[robotics/robofang-mesh]].\n"),
            ("a/dup.md", "---\ntitle: Twin\n---\none\n"),
            ("b/dup.md", "---\ntitle: Twin\n---\ntwo\n"),
        ]);
        let mut ix = open(&f);
        ix.reconcile().unwrap();
        (f, ix)
    }

    #[test]
    fn resolve_by_path_permalink_title_stem() {
        let (_f, ix) = sample();
        let p = "robotics/Robofang_Mesh.md";
        assert_eq!(ix.resolve(p).unwrap(), p);
        assert_eq!(ix.resolve("robotics/robofang-mesh").unwrap(), p);
        assert_eq!(ix.resolve("robofang: the mesh").unwrap(), p);
        assert_eq!(ix.resolve("ROBOFANG_MESH").unwrap(), p);
        assert_eq!(ix.resolve("  Bumi MCP ").unwrap(), "robotics/bumi.md");
    }

    #[test]
    fn resolve_by_permalink_derived_from_the_path_when_frontmatter_has_none() {
        let (f, mut ix) = sample();
        assert_eq!(
            ix.resolve("journal/2026-12-01").unwrap(),
            "journal/2026-12-01.md"
        );
        assert_eq!(
            ix.resolve("memory://main/journal/2026-12-01").unwrap(),
            "journal/2026-12-01.md"
        );
        std::fs::create_dir_all(f.root.join("x")).unwrap();
        std::fs::rename(
            f.root.join("journal/2026-12-01.md"),
            f.root.join("x/Moved_Note.md"),
        )
        .unwrap();
        ix.reconcile().unwrap();
        assert_eq!(ix.resolve("x/moved-note").unwrap(), "x/Moved_Note.md");
        assert!(ix.resolve("journal/2026-12-01").is_err());
    }

    #[test]
    fn resolve_memory_url() {
        let (_f, ix) = sample();
        let p = "robotics/Robofang_Mesh.md";
        assert_eq!(ix.resolve("memory://robotics/robofang-mesh").unwrap(), p);
        assert_eq!(
            ix.resolve("memory://depot/robotics/robofang-mesh").unwrap(),
            p
        );
    }

    #[test]
    fn resolve_ambiguous_title_lists_candidates() {
        let (_f, ix) = sample();
        let candidates = match ix.resolve("Twin") {
            Err(VaultError::Ambiguous { candidates, .. }) => candidates,
            _ => Vec::new(),
        };
        assert_eq!(candidates, vec!["a/dup.md", "b/dup.md"]);
        assert_eq!(ix.resolve("a/dup.md").unwrap(), "a/dup.md");
    }

    #[test]
    fn resolve_not_found() {
        let (_f, ix) = sample();
        assert!(matches!(
            ix.resolve("no such"),
            Err(VaultError::NotFound(_))
        ));
        assert!(matches!(ix.resolve("   "), Err(VaultError::NotFound(_))));
    }

    #[test]
    fn get_returns_the_record() {
        let (_f, ix) = sample();
        let n = ix.get("robotics/Robofang_Mesh.md").unwrap();
        assert_eq!(n.title, "Robofang: The Mesh");
        assert_eq!(n.permalink.as_deref(), Some("robotics/robofang-mesh"));
        assert_eq!(n.tags, vec!["Bumi", "RoboFang"]);
        assert!(n.body.starts_with("The mesh links"));
        assert!(matches!(ix.get("nope.md"), Err(VaultError::NotFound(_))));
    }

    #[test]
    fn search_text_finds_body_word() {
        let (_f, ix) = sample();
        let hits = ix.search("actuator", SearchType::Text, 10, 0).unwrap();
        assert_eq!(hits.len(), 1);
        assert_eq!(hits[0].path, "robotics/bumi.md");
        assert_eq!(hits[0].title, "Bumi MCP");
        assert!(
            hits[0].snippet.contains("[actuator]"),
            "{}",
            hits[0].snippet
        );
    }

    #[test]
    fn search_text_supports_boolean_syntax() {
        let (_f, ix) = sample();
        let hits = ix
            .search("mesh NOT daily", SearchType::Text, 10, 0)
            .unwrap();
        let paths: Vec<_> = hits.iter().map(|h| h.path.as_str()).collect();
        assert_eq!(paths, vec!["robotics/Robofang_Mesh.md"]);
    }

    #[test]
    fn search_special_characters_do_not_error() {
        let (_f, ix) = sample();
        for q in [
            "c++",
            "\"unbalanced",
            "AND",
            "a:b",
            "(",
            "*",
            "",
            "   ",
            "NEAR(",
        ] {
            let r = ix.search(q, SearchType::Text, 10, 0);
            assert!(r.is_ok(), "{q:?} gave {r:?}");
        }
        let hits = ix.search("c++", SearchType::Text, 10, 0).unwrap();
        assert_eq!(
            hits.len(),
            1,
            "c++ should still find the note that says C++"
        );
    }

    #[test]
    fn search_by_tag() {
        let (_f, ix) = sample();
        let hits = ix.search("bumi", SearchType::Tag, 10, 0).unwrap();
        let paths: Vec<_> = hits.iter().map(|h| h.path.as_str()).collect();
        assert_eq!(paths, vec!["robotics/Robofang_Mesh.md", "robotics/bumi.md"]);
        assert!(ix.search("bum", SearchType::Tag, 10, 0).unwrap().is_empty());
    }

    #[test]
    fn search_by_title_substring() {
        let (_f, ix) = sample();
        let hits = ix.search("the mesh", SearchType::Title, 10, 0).unwrap();
        assert_eq!(hits.len(), 1);
        assert!(ix.search("%", SearchType::Title, 10, 0).unwrap().is_empty());
    }

    #[test]
    fn search_by_permalink_substring() {
        let (_f, ix) = sample();
        let hits = ix
            .search("robofang-", SearchType::Permalink, 10, 0)
            .unwrap();
        assert_eq!(hits.len(), 1);
    }

    #[test]
    fn search_pagination() {
        let (_f, ix) = sample();
        let all = ix.search("twin", SearchType::Title, 10, 0).unwrap();
        assert_eq!(all.len(), 2);
        let first = ix.search("twin", SearchType::Title, 1, 0).unwrap();
        let second = ix.search("twin", SearchType::Title, 1, 1).unwrap();
        assert_eq!(first[0].path, "a/dup.md");
        assert_eq!(second[0].path, "b/dup.md");
    }

    #[test]
    fn search_type_parse() {
        assert_eq!(SearchType::parse("TAG"), Some(SearchType::Tag));
        assert_eq!(SearchType::parse("text"), Some(SearchType::Text));
        assert_eq!(SearchType::parse("nope"), None);
    }

    #[test]
    fn backlinks_resolved_by_title_and_permalink_links() {
        let (_f, ix) = sample();
        assert_eq!(
            ix.backlinks("robotics/bumi.md").unwrap(),
            vec!["robotics/Robofang_Mesh.md"]
        );
        assert_eq!(
            ix.backlinks("robotics/Robofang_Mesh.md").unwrap(),
            vec!["journal/2026-12-01.md"]
        );
    }

    #[test]
    fn a_link_resolves_when_its_target_appears_later() {
        let (f, mut ix) = sample();
        assert_eq!(ix.status().unwrap().unresolved_links, 1);
        put(&f.root, "nowhere.md", b"now it exists\n");
        ix.reconcile().unwrap();
        assert_eq!(ix.status().unwrap().unresolved_links, 0);
        assert_eq!(
            ix.backlinks("nowhere.md").unwrap(),
            vec!["robotics/Robofang_Mesh.md"]
        );
    }

    #[test]
    fn list_dir_shows_child_folders_and_notes_of_one_level() {
        let (_f, ix) = sample();
        let top = ix.list_dir("").unwrap();
        assert_eq!(top.folders, vec!["a", "b", "journal", "robotics"]);
        assert!(top.notes.is_empty());
        let r = ix.list_dir("/robotics/").unwrap();
        assert!(r.folders.is_empty());
        let names: Vec<_> = r.notes.iter().map(|n| n.path.as_str()).collect();
        assert_eq!(names, vec!["robotics/Robofang_Mesh.md", "robotics/bumi.md"]);
        assert_eq!(r.notes[1].title, "Bumi MCP");
        assert!(
            ix.list_dir("robot").unwrap().notes.is_empty(),
            "a prefix is not a folder"
        );
        assert!(ix.list_dir("no/such").unwrap().folders.is_empty());
    }

    #[test]
    fn recent_lists_newest_first_since_a_cutoff() {
        let (f, mut ix) = sample();
        let before = ix.recent(0, 100, 0).unwrap();
        assert_eq!(before.len(), 5);
        let cutoff = before.iter().map(|n| n.mtime_ns).max().unwrap();
        std::thread::sleep(std::time::Duration::from_millis(30));
        put(&f.root, "fresh.md", b"new\n");
        ix.reconcile().unwrap();
        let after = ix.recent(cutoff + 1, 100, 0).unwrap();
        assert_eq!(after.len(), 1);
        assert_eq!(after[0].path, "fresh.md");
        assert_eq!(ix.recent(0, 2, 0).unwrap()[0].path, "fresh.md");
        assert_eq!(ix.recent(0, 2, 5).unwrap().len(), 1);
    }

    #[test]
    fn outgoing_lists_resolved_link_targets() {
        let (_f, ix) = sample();
        assert_eq!(
            ix.outgoing("robotics/Robofang_Mesh.md").unwrap(),
            vec!["robotics/bumi.md"]
        );
        assert!(ix.outgoing("robotics/bumi.md").unwrap().is_empty());
    }

    #[test]
    fn status_counts() {
        let (f, mut ix) = sample();
        put(&f.root, "bad.md", b"---\nx: [\n---\n");
        ix.reconcile().unwrap();
        let s = ix.status().unwrap();
        assert_eq!(s.notes, 6);
        assert_eq!(s.tags, 2);
        assert_eq!(s.links, 3);
        assert_eq!(s.unresolved_links, 1);
        assert_eq!(s.warnings, 1);
        assert!(s.last_full_scan.is_some());
    }
}

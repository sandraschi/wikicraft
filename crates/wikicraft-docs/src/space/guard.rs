//! Several programs on one space (Tier 7 D7): the window, the CLI and the MCP
//! server can each open the same space. Rules:
//!
//! - Every operation first reloads the database if another program saved it
//!   ([`DocSpace::refresh`]), so a window left open sees CLI imports.
//! - A save is refused with [`DocsError::Changed`] when `db.age` changed since
//!   this handle last read or wrote it. Nothing is overwritten; the next
//!   operation reloads and can be tried again.
//! - Agents (MCP) open the space read-only and never write `db.age`. Their
//!   audit entries go to small encrypted files in `pending/`, which the next
//!   writer merges into the audit log and then deletes.

use super::DocSpace;
use crate::error::DocsError;
use crate::keys;
use crate::layout::{write_atomic, SpaceInfo, DB_FILE};
use crate::schema;
use rusqlite::{params, Connection};
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};
use std::time::SystemTime;

/// Folder for agent audit entries waiting to be merged.
pub const PENDING_DIR: &str = "pending";

/// What this handle knows about `db.age`: size and time for a cheap check
/// before each operation, the content hash for the check before each save.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct DiskMark {
    len: u64,
    modified: Option<SystemTime>,
    hash: [u8; 32],
}

impl DiskMark {
    pub(crate) fn new(data: &[u8], modified: Option<SystemTime>) -> DiskMark {
        DiskMark {
            len: data.len() as u64,
            modified,
            hash: *blake3::hash(data).as_bytes(),
        }
    }
}

pub(crate) fn modified(root: &Path) -> Option<SystemTime> {
    std::fs::metadata(root.join(DB_FILE)).ok()?.modified().ok()
}

fn quick(root: &Path) -> Option<(u64, Option<SystemTime>)> {
    let m = std::fs::metadata(root.join(DB_FILE)).ok()?;
    Some((m.len(), m.modified().ok()))
}

fn current_hash(root: &Path) -> Option<[u8; 32]> {
    std::fs::read(root.join(DB_FILE))
        .ok()
        .map(|d| *blake3::hash(&d).as_bytes())
}

/// One agent audit entry, stored encrypted to every member.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub(crate) struct PendingAudit {
    pub at: String,
    pub actor: String,
    pub action: String,
    pub doc_id: Option<String>,
    pub granted: bool,
    pub detail: String,
}

impl DocSpace {
    /// True for a handle opened for an agent: it never writes `db.age`.
    pub fn is_read_only(&self) -> bool {
        self.read_only
    }

    /// Reload the database when another program saved the space since this
    /// handle last read or wrote it. Returns true when it reloaded.
    pub fn refresh(&mut self) -> Result<bool, DocsError> {
        if let Some(m) = self.disk_mark {
            if quick(&self.root) == Some((m.len, m.modified)) {
                return Ok(false);
            }
        }
        let modified = modified(&self.root);
        let data = std::fs::read(self.root.join(DB_FILE))?;
        let info = SpaceInfo::load(&self.root)?;
        let plain = keys::decrypt_with(&self.identity, &data)?;
        let mut conn = Connection::open_in_memory()?;
        conn.deserialize_read_exact("main", &plain[..], plain.len(), false)?;
        super::harden(&conn)?;
        schema::migrate(&conn)?;
        self.recipients = super::recipients_of(&info)?;
        self.info = info;
        self.conn = conn;
        self.disk_mark = Some(DiskMark::new(&data, modified));
        Ok(true)
    }

    /// Start of every operation: note the activity and pick up other
    /// programs' changes.
    pub(crate) fn begin(&mut self) -> Result<(), DocsError> {
        self.touch();
        self.refresh()?;
        Ok(())
    }

    /// Refuse to save over a `db.age` this handle has not seen.
    pub(crate) fn check_unchanged(&mut self) -> Result<(), DocsError> {
        if current_hash(&self.root) != self.disk_mark.map(|m| m.hash) {
            // Forget the mark so the next operation reloads.
            self.disk_mark = None;
            return Err(DocsError::Changed);
        }
        Ok(())
    }

    /// Save, or for an agent handle keep only the audit entries it already
    /// wrote to `pending/`.
    pub(crate) fn commit(&mut self) -> Result<(), DocsError> {
        if self.read_only {
            Ok(())
        } else {
            self.save()
        }
    }

    fn pending_dir(&self) -> PathBuf {
        self.root.join(PENDING_DIR)
    }

    pub(crate) fn write_pending(&self, entry: &PendingAudit) -> Result<(), DocsError> {
        let dir = self.pending_dir();
        std::fs::create_dir_all(&dir)?;
        let json = serde_json::to_vec(entry).map_err(|e| DocsError::Encrypt(e.to_string()))?;
        let name = format!(
            "{}-{}.age",
            entry.at.replace(':', "-"),
            uuid::Uuid::new_v4().simple()
        );
        write_atomic(&dir.join(name), &keys::encrypt_to(&self.recipients, &json)?)
    }

    /// Pending entries this member can read, oldest first, with their files.
    /// Files written for other members (before this one joined) are skipped.
    pub(crate) fn read_pending(&self) -> Vec<(PathBuf, PendingAudit)> {
        let Ok(rd) = std::fs::read_dir(self.pending_dir()) else {
            return Vec::new();
        };
        let mut out: Vec<(PathBuf, PendingAudit)> = rd
            .flatten()
            .map(|e| e.path())
            .filter(|p| p.extension().is_some_and(|x| x == "age"))
            .filter_map(|p| {
                let data = std::fs::read(&p).ok()?;
                let plain = keys::decrypt_with(&self.identity, &data).ok()?;
                let entry: PendingAudit = serde_json::from_slice(&plain).ok()?;
                Some((p, entry))
            })
            .collect();
        out.sort_by(|a, b| a.1.at.cmp(&b.1.at).then_with(|| a.0.cmp(&b.0)));
        out
    }

    /// Copy pending entries into the audit table. Returns the files to delete
    /// once the save has succeeded.
    pub(crate) fn merge_pending(&self) -> Result<Vec<PathBuf>, DocsError> {
        let mut done = Vec::new();
        for (path, e) in self.read_pending() {
            self.conn.execute(
                "INSERT INTO audit(at, actor, action, doc_id, granted, detail) VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
                params![e.at, e.actor, e.action, e.doc_id, e.granted, e.detail],
            )?;
            done.push(path);
        }
        Ok(done)
    }
}

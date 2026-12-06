//! Backup check (Tier 7 D7, design section 8): open a copy of a space
//! read-only and prove that every document decrypts and is unchanged.
//! Nothing is written to the copy: no audit entry, no schema upgrade, no
//! merge of pending agent entries.

use super::guard::PENDING_DIR;
use crate::error::DocsError;
use crate::keys;
use crate::layout::{SpaceInfo, BLOB_DIR, DB_FILE, IDENTITY_DIR};
use crate::schema;
use age::secrecy::SecretString;
use rusqlite::Connection;
use serde::Serialize;
use std::collections::HashSet;
use std::path::Path;

/// How to open the backup: a member's passphrase, or the key from a
/// recovery sheet (the usual case after a lost computer).
pub enum BackupKey<'a> {
    Passphrase {
        member: &'a str,
        passphrase: &'a SecretString,
    },
    Recovery(&'a str),
}

/// Result of [`verify_backup`]. Lists hold document ids (`missing`,
/// `damaged`) or blob names (`orphans`); never titles or text.
#[derive(Debug, Clone, Default, Serialize)]
pub struct BackupReport {
    pub space: String,
    pub member: String,
    pub schema: u32,
    pub documents: usize,
    pub readable: usize,
    /// Documents whose encrypted file is not in the backup.
    pub missing: Vec<String>,
    /// Documents whose file does not decrypt or does not match its hash.
    pub damaged: Vec<String>,
    /// Encrypted files no document refers to (left by an interrupted
    /// import or a refused save). Harmless; they are not deleted.
    pub orphans: Vec<String>,
    /// Agent audit entries not merged yet.
    pub pending_audit: usize,
}

impl BackupReport {
    /// Every document is present, decrypts and matches.
    pub fn is_ok(&self) -> bool {
        self.missing.is_empty() && self.damaged.is_empty() && self.readable == self.documents
    }
}

fn count_age_files(dir: &Path) -> usize {
    std::fs::read_dir(dir)
        .map(|rd| {
            rd.flatten()
                .filter(|e| e.path().extension().is_some_and(|x| x == "age"))
                .count()
        })
        .unwrap_or(0)
}

/// Check a space or a backup copy of it without changing a byte.
pub fn verify_backup(root: &Path, key: BackupKey<'_>) -> Result<BackupReport, DocsError> {
    let info = SpaceInfo::load(root)?;
    let (member, identity) = match key {
        BackupKey::Passphrase { member, passphrase } => {
            let m = info
                .member(member)
                .ok_or_else(|| DocsError::NotFound(format!("member {member}")))?;
            let wrapped = std::fs::read(root.join(IDENTITY_DIR).join(format!("{}.age", m.id)))?;
            let identity = keys::unwrap_identity(&wrapped, passphrase)?;
            if identity.to_public().to_string() != m.recipient {
                return Err(DocsError::Decrypt);
            }
            (m.id.clone(), identity)
        }
        BackupKey::Recovery(text) => {
            let identity = keys::parse_identity(text.trim())?;
            let public = identity.to_public().to_string();
            let m = info
                .members
                .iter()
                .find(|m| m.recipient == public)
                .ok_or(DocsError::WrongRecoveryKey)?;
            (m.id.clone(), identity)
        }
    };

    let plain = keys::decrypt_with(&identity, &std::fs::read(root.join(DB_FILE))?)?;
    let mut conn = Connection::open_in_memory()?;
    conn.deserialize_read_exact("main", &plain[..], plain.len(), true)?;
    let found = schema::version(&conn)?;
    if found > schema::SCHEMA_VERSION {
        return Err(DocsError::SchemaTooNew {
            found,
            supported: schema::SCHEMA_VERSION,
        });
    }
    let hash_key: Vec<u8> =
        conn.query_row("SELECT value FROM meta WHERE key = 'hash_key'", [], |r| {
            r.get(0)
        })?;
    let hash_key: [u8; 32] = hash_key
        .try_into()
        .map_err(|_| DocsError::Config("hash key has the wrong length".into()))?;
    let docs: Vec<(String, String, String)> = {
        let mut stmt = conn.prepare("SELECT id, blob, keyed_hash FROM document ORDER BY rowid")?;
        let rows = stmt.query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))?;
        rows.collect::<Result<_, _>>()?
    };

    let mut report = BackupReport {
        space: info.name.clone(),
        member,
        schema: found,
        documents: docs.len(),
        ..BackupReport::default()
    };
    let mut referenced = HashSet::new();
    for (id, blob, hash) in docs {
        let path = root.join(BLOB_DIR).join(format!("{blob}.age"));
        referenced.insert(blob);
        let Ok(data) = std::fs::read(&path) else {
            report.missing.push(id);
            continue;
        };
        match keys::decrypt_with(&identity, &data) {
            Ok(bytes) if blake3::keyed_hash(&hash_key, &bytes).to_hex().as_str() == hash => {
                report.readable += 1;
            }
            _ => report.damaged.push(id),
        }
    }
    if let Ok(rd) = std::fs::read_dir(root.join(BLOB_DIR)) {
        for e in rd.flatten() {
            let p = e.path();
            if !p.extension().is_some_and(|x| x == "age") {
                continue;
            }
            if let Some(stem) = p.file_stem().and_then(|s| s.to_str()) {
                if !referenced.contains(stem) {
                    report.orphans.push(stem.to_string());
                }
            }
        }
    }
    report.orphans.sort();
    report.pending_audit = count_age_files(&root.join(PENDING_DIR));
    Ok(report)
}

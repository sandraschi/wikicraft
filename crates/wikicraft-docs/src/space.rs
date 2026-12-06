//! An unlocked document space: the decrypted database in memory, the member's
//! key, and the operations on documents. Nothing in plaintext is written to
//! disk except by an explicit [`DocSpace::export`].

mod agent;
mod backup;
mod business;
mod dates_ops;
mod guard;
pub use agent::{agent_tools, AgentLevel, KEYRING_SERVICE};
pub use backup::{verify_backup, BackupKey, BackupReport};
pub use business::{ExportReport, Flavour};
pub use dates_ops::{DocDates, DueItem, DueKind, MetaUpdate};
pub use guard::PENDING_DIR;

use crate::error::DocsError;
use crate::keys::{self, KdfCost};
use crate::layout::{
    member_id, write_atomic, Member, SpaceInfo, BLOB_DIR, DB_FILE, IDENTITY_DIR, KIND,
};
use crate::recovery::RecoverySheet;
use crate::schema;
use crate::text::{Extracted, TextSource};
use age::secrecy::SecretString;
use rusqlite::{params, Connection, OptionalExtension};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

/// Metadata given when a document is added. Everything else is filled later.
#[derive(Debug, Clone, Default)]
pub struct NewDocument {
    pub title: String,
    pub doc_type: Option<String>,
    pub owner: Option<String>,
    pub issuer: Option<String>,
    pub doc_date: Option<String>,
    pub notes: String,
    pub tags: Vec<String>,
}

impl NewDocument {
    pub fn titled(title: &str) -> Self {
        Self {
            title: title.to_string(),
            ..Self::default()
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ImportOutcome {
    pub id: String,
    /// Set when the same bytes are already in the space (keyed hash match).
    pub duplicate_of: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DocumentSummary {
    pub id: String,
    pub title: String,
    pub doc_type: Option<String>,
    pub owner: Option<String>,
    pub issuer: Option<String>,
    pub added_at: String,
    pub file_name: String,
    pub mime: String,
    pub size: u64,
    pub inbox: bool,
    /// ISO date printed on the paper, when known.
    pub doc_date: Option<String>,
    pub tags: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AuditEntry {
    pub at: String,
    pub actor: String,
    pub action: String,
    pub doc_id: Option<String>,
    pub granted: bool,
    pub detail: String,
}

pub struct DocSpace {
    root: PathBuf,
    info: SpaceInfo,
    member: String,
    identity: age::pq::Identity,
    recipients: Vec<age::pq::Recipient>,
    conn: Connection,
    last_activity: Instant,
    /// Opened for an agent: never writes `db.age` (audit goes to `pending/`).
    read_only: bool,
    /// What this handle last read from or wrote to `db.age`.
    disk_mark: Option<guard::DiskMark>,
}

impl std::fmt::Debug for DocSpace {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("DocSpace")
            .field("root", &self.root)
            .field("name", &self.info.name)
            .field("member", &self.member)
            .finish_non_exhaustive()
    }
}

fn summary_row(r: &rusqlite::Row<'_>) -> rusqlite::Result<DocumentSummary> {
    Ok(DocumentSummary {
        id: r.get(0)?,
        title: r.get(1)?,
        doc_type: r.get(2)?,
        owner: r.get(3)?,
        issuer: r.get(4)?,
        added_at: r.get(5)?,
        file_name: r.get(6)?,
        mime: r.get(7)?,
        size: r.get::<_, i64>(8)? as u64,
        inbox: r.get::<_, i64>(9)? != 0,
        doc_date: r.get(10)?,
        tags: Vec::new(),
    })
}

fn now() -> String {
    chrono::Utc::now().to_rfc3339_opts(chrono::SecondsFormat::Secs, true)
}

fn random_bytes<const N: usize>() -> Result<[u8; N], DocsError> {
    let mut b = [0u8; N];
    getrandom::fill(&mut b).map_err(|e| DocsError::Encrypt(format!("random: {e}")))?;
    Ok(b)
}

fn mime_for(name: &str) -> &'static str {
    let lower = name.to_lowercase();
    let ext = lower.rsplit('.').next().unwrap_or("");
    match ext {
        "pdf" => "application/pdf",
        "png" => "image/png",
        "jpg" | "jpeg" => "image/jpeg",
        "tif" | "tiff" => "image/tiff",
        "webp" => "image/webp",
        "txt" => "text/plain",
        _ => "application/octet-stream",
    }
}

fn recipients_of(info: &SpaceInfo) -> Result<Vec<age::pq::Recipient>, DocsError> {
    info.members
        .iter()
        .map(|m| keys::parse_recipient(&m.recipient))
        .collect()
}

/// Settings every in-memory connection gets: no temp files on disk.
fn harden(conn: &Connection) -> rusqlite::Result<()> {
    conn.execute_batch("PRAGMA temp_store = MEMORY; PRAGMA foreign_keys = ON;")
}

impl DocSpace {
    /// Create a new space in `root` (created if missing, must not already be a
    /// space) with one member. Returns the unlocked space and the member's
    /// recovery sheet. The space accepts documents only after
    /// [`DocSpace::confirm_recovery`].
    pub fn create(
        root: &Path,
        name: &str,
        member_name: &str,
        passphrase: &SecretString,
        cost: KdfCost,
    ) -> Result<(DocSpace, RecoverySheet), DocsError> {
        if root.join(crate::layout::SPACE_FILE).exists() {
            return Err(DocsError::Exists(root.to_path_buf()));
        }
        std::fs::create_dir_all(root.join(BLOB_DIR))?;
        std::fs::create_dir_all(root.join(IDENTITY_DIR))?;

        let identity = age::pq::Identity::generate();
        let id = member_id(member_name);
        write_atomic(
            &root.join(IDENTITY_DIR).join(format!("{id}.age")),
            &keys::wrap_identity(&identity, passphrase, cost)?,
        )?;
        let info = SpaceInfo {
            kind: KIND.to_string(),
            name: name.to_string(),
            schema: schema::SCHEMA_VERSION,
            created: now(),
            recovery_confirmed: false,
            members: vec![Member {
                id: id.clone(),
                display_name: member_name.to_string(),
                recipient: identity.to_public().to_string(),
            }],
            flavour: "personal".to_string(),
        };
        let conn = Connection::open_in_memory()?;
        harden(&conn)?;
        schema::create(&conn)?;
        conn.execute(
            "INSERT INTO meta(key, value) VALUES ('hash_key', ?1)",
            [random_bytes::<32>()?.to_vec()],
        )?;
        let recipients = recipients_of(&info)?;
        let sheet = RecoverySheet::new(name, member_name, identity.to_string());
        let mut space = DocSpace {
            root: root.to_path_buf(),
            info,
            member: id,
            identity,
            recipients,
            conn,
            last_activity: Instant::now(),
            read_only: false,
            disk_mark: None,
        };
        space.audit("create space", None, true, "")?;
        space.save()?;
        space.info.save(root)?;
        Ok((space, sheet))
    }

    /// Unlock with a member's passphrase.
    pub fn unlock(
        root: &Path,
        member: &str,
        passphrase: &SecretString,
    ) -> Result<DocSpace, DocsError> {
        let info = SpaceInfo::load(root)?;
        let m = info
            .member(member)
            .ok_or_else(|| DocsError::NotFound(format!("member {member}")))?
            .clone();
        let wrapped = std::fs::read(root.join(IDENTITY_DIR).join(format!("{}.age", m.id)))?;
        let identity = keys::unwrap_identity(&wrapped, passphrase)?;
        if identity.to_public().to_string() != m.recipient {
            return Err(DocsError::Decrypt);
        }
        Self::open_with(root, info, m.id, identity, false)
    }

    /// Unlock with the key from a recovery sheet (when a passphrase is lost).
    /// Follow with [`DocSpace::set_passphrase`].
    pub fn unlock_with_recovery(root: &Path, identity_text: &str) -> Result<DocSpace, DocsError> {
        let info = SpaceInfo::load(root)?;
        let identity = keys::parse_identity(identity_text)?;
        let public = identity.to_public().to_string();
        let m = info
            .members
            .iter()
            .find(|m| m.recipient == public)
            .ok_or(DocsError::WrongRecoveryKey)?
            .id
            .clone();
        let mut space = Self::open_with(root, info, m, identity, false)?;
        space.audit("unlock with recovery key", None, true, "")?;
        space.save()?;
        Ok(space)
    }

    fn open_with(
        root: &Path,
        info: SpaceInfo,
        member: String,
        identity: age::pq::Identity,
        read_only: bool,
    ) -> Result<DocSpace, DocsError> {
        let modified = guard::modified(root);
        let data = std::fs::read(root.join(DB_FILE))?;
        let plain = keys::decrypt_with(&identity, &data)?;
        let mut conn = Connection::open_in_memory()?;
        conn.deserialize_read_exact("main", &plain[..], plain.len(), false)?;
        harden(&conn)?;
        let migrated = schema::migrate(&conn)?;
        let mut info = info;
        if migrated {
            info.schema = schema::SCHEMA_VERSION;
        }
        let recipients = recipients_of(&info)?;
        let mut space = DocSpace {
            root: root.to_path_buf(),
            info,
            member,
            identity,
            recipients,
            conn,
            last_activity: Instant::now(),
            read_only,
            disk_mark: Some(guard::DiskMark::new(&data, modified)),
        };
        // A read-only handle upgrades in memory only.
        if migrated && !read_only {
            space.audit(
                "schema upgraded",
                None,
                true,
                &schema::SCHEMA_VERSION.to_string(),
            )?;
            space.save()?;
            space.info.save(root)?;
        }
        Ok(space)
    }

    pub fn info(&self) -> &SpaceInfo {
        &self.info
    }

    pub fn root(&self) -> &Path {
        &self.root
    }

    pub fn member(&self) -> &str {
        &self.member
    }

    /// Time since the last operation; the app locks after its idle limit.
    pub fn idle_for(&self) -> Duration {
        self.last_activity.elapsed()
    }

    fn touch(&mut self) {
        self.last_activity = Instant::now();
    }

    /// Encrypt the database to every member and replace `db.age` atomically.
    /// Refused when another program saved the space since this handle read
    /// it ([`DocsError::Changed`]); pending agent audit entries are merged.
    pub fn save(&mut self) -> Result<(), DocsError> {
        if self.read_only {
            return Err(DocsError::ReadOnly);
        }
        self.check_unchanged()?;
        let merged = self.merge_pending()?;
        let image = self.conn.serialize("main")?.to_vec();
        let ct = keys::encrypt_to(&self.recipients, &image)?;
        write_atomic(&self.root.join(DB_FILE), &ct)?;
        self.disk_mark = Some(guard::DiskMark::new(&ct, guard::modified(&self.root)));
        for path in merged {
            let _ = std::fs::remove_file(path);
        }
        Ok(())
    }

    /// Save and drop the decrypted state. Every operation saves as it goes,
    /// so when another program saved meanwhile there is nothing to keep and
    /// the handle just closes.
    pub fn lock(mut self) -> Result<(), DocsError> {
        if self.read_only {
            return Ok(());
        }
        match self.save() {
            Err(DocsError::Changed) => Ok(()),
            other => other,
        }
    }

    /// Record that the recovery sheet was printed or stored safely.
    pub fn confirm_recovery(&mut self) -> Result<(), DocsError> {
        self.info.recovery_confirmed = true;
        self.info.save(&self.root)?;
        self.audit("recovery sheet confirmed", None, true, "")?;
        self.save()
    }

    /// Re-wrap this member's key under a new passphrase.
    pub fn set_passphrase(
        &mut self,
        passphrase: &SecretString,
        cost: KdfCost,
    ) -> Result<(), DocsError> {
        write_atomic(
            &self
                .root
                .join(IDENTITY_DIR)
                .join(format!("{}.age", self.member)),
            &keys::wrap_identity(&self.identity, passphrase, cost)?,
        )?;
        self.audit("passphrase changed", None, true, "")?;
        self.save()
    }

    /// Add a member (a household member or a staff member). Every document and
    /// the database are re-encrypted to the larger member list. Returns the new
    /// member's recovery sheet.
    pub fn add_member(
        &mut self,
        member_name: &str,
        passphrase: &SecretString,
        cost: KdfCost,
    ) -> Result<RecoverySheet, DocsError> {
        let base = member_id(member_name);
        let mut id = base.clone();
        let mut n = 2;
        while self.info.member(&id).is_some() {
            id = format!("{base}-{n}");
            n += 1;
        }
        let identity = age::pq::Identity::generate();
        write_atomic(
            &self.root.join(IDENTITY_DIR).join(format!("{id}.age")),
            &keys::wrap_identity(&identity, passphrase, cost)?,
        )?;
        self.info.members.push(Member {
            id: id.clone(),
            display_name: member_name.to_string(),
            recipient: identity.to_public().to_string(),
        });
        self.recipients = recipients_of(&self.info)?;
        for blob in self.blob_names()? {
            let path = self.blob_path(&blob);
            let plain = keys::decrypt_with(&self.identity, &std::fs::read(&path)?)?;
            write_atomic(&path, &keys::encrypt_to(&self.recipients, &plain)?)?;
        }
        self.info.save(&self.root)?;
        self.audit("member added", None, true, &id)?;
        self.save()?;
        Ok(RecoverySheet::new(
            &self.info.name,
            member_name,
            identity.to_string(),
        ))
    }

    fn blob_names(&self) -> Result<Vec<String>, DocsError> {
        let mut stmt = self.conn.prepare("SELECT blob FROM document")?;
        let rows = stmt.query_map([], |r| r.get::<_, String>(0))?;
        Ok(rows.collect::<Result<_, _>>()?)
    }

    fn blob_path(&self, blob: &str) -> PathBuf {
        self.root.join(BLOB_DIR).join(format!("{blob}.age"))
    }

    fn hash_key(&self) -> Result<[u8; 32], DocsError> {
        let v: Vec<u8> =
            self.conn
                .query_row("SELECT value FROM meta WHERE key = 'hash_key'", [], |r| {
                    r.get(0)
                })?;
        v.try_into()
            .map_err(|_| DocsError::Config("hash key has the wrong length".into()))
    }

    fn audit(
        &self,
        action: &str,
        doc_id: Option<&str>,
        granted: bool,
        detail: &str,
    ) -> Result<(), DocsError> {
        self.audit_as(&self.member, action, doc_id, granted, detail)
    }

    /// Audit entry with an explicit actor (`agent` for MCP calls).
    fn audit_as(
        &self,
        actor: &str,
        action: &str,
        doc_id: Option<&str>,
        granted: bool,
        detail: &str,
    ) -> Result<(), DocsError> {
        self.conn.execute(
            "INSERT INTO audit(at, actor, action, doc_id, granted, detail) VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
            params![now(), actor, action, doc_id, granted, detail],
        )?;
        if self.read_only {
            self.write_pending(&guard::PendingAudit {
                at: now(),
                actor: actor.to_string(),
                action: action.to_string(),
                doc_id: doc_id.map(str::to_string),
                granted,
                detail: detail.to_string(),
            })?;
        }
        Ok(())
    }

    /// Add a document from memory. The bytes are encrypted into a new blob;
    /// the caller's copy is untouched.
    pub fn import_bytes(
        &mut self,
        file_name: &str,
        bytes: &[u8],
        meta: &NewDocument,
    ) -> Result<ImportOutcome, DocsError> {
        if !self.info.recovery_confirmed {
            return Err(DocsError::RecoveryNotConfirmed);
        }
        self.begin()?;
        let keyed = blake3::keyed_hash(&self.hash_key()?, bytes)
            .to_hex()
            .to_string();
        let duplicate_of: Option<String> = self
            .conn
            .query_row(
                "SELECT id FROM document WHERE keyed_hash = ?1 ORDER BY rowid LIMIT 1",
                [&keyed],
                |r| r.get(0),
            )
            .optional()?;
        let blob = uuid::Uuid::new_v4().simple().to_string();
        write_atomic(
            &self.blob_path(&blob),
            &keys::encrypt_to(&self.recipients, bytes)?,
        )?;
        let id = uuid::Uuid::new_v4().to_string();
        let title = if meta.title.trim().is_empty() {
            file_name.to_string()
        } else {
            meta.title.clone()
        };
        let tx = self.conn.transaction()?;
        tx.execute(
            "INSERT INTO document(id, added_at, added_by, file_name, mime, size, keyed_hash, blob,
                 doc_type, title, owner, issuer, notes, doc_date)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14)",
            params![
                id,
                now(),
                self.member,
                file_name,
                mime_for(file_name),
                bytes.len() as i64,
                keyed,
                blob,
                meta.doc_type,
                title,
                meta.owner,
                meta.issuer,
                meta.notes,
                meta.doc_date
            ],
        )?;
        let rowid = tx.last_insert_rowid();
        for tag in &meta.tags {
            tx.execute(
                "INSERT OR IGNORE INTO tag(doc_id, tag) VALUES (?1, ?2)",
                params![id, tag],
            )?;
        }
        tx.execute(
            "INSERT INTO document_fts(rowid, title, issuer, notes, text, tags) VALUES (?1, ?2, ?3, ?4, '', ?5)",
            params![rowid, title, meta.issuer.clone().unwrap_or_default(), meta.notes, meta.tags.join(" ")],
        )?;
        tx.commit()?;
        self.audit("import", Some(&id), true, "")?;
        self.save()?;
        Ok(ImportOutcome { id, duplicate_of })
    }

    /// Add a document from a file. The source file is only read.
    pub fn import_file(
        &mut self,
        path: &Path,
        meta: &NewDocument,
    ) -> Result<ImportOutcome, DocsError> {
        let bytes = std::fs::read(path)?;
        let name = path
            .file_name()
            .map(|n| n.to_string_lossy().to_string())
            .unwrap_or_else(|| "document".to_string());
        self.import_bytes(&name, &bytes, meta)
    }

    fn blob_of(&self, id: &str) -> Result<String, DocsError> {
        self.conn
            .query_row("SELECT blob FROM document WHERE id = ?1", [id], |r| {
                r.get(0)
            })
            .optional()?
            .ok_or_else(|| DocsError::NotFound(format!("document {id}")))
    }

    /// The original bytes, decrypted in memory.
    pub fn original(&mut self, id: &str) -> Result<Vec<u8>, DocsError> {
        self.begin()?;
        let blob = self.blob_of(id)?;
        keys::decrypt_with(&self.identity, &std::fs::read(self.blob_path(&blob))?)
    }

    pub fn list(&mut self) -> Result<Vec<DocumentSummary>, DocsError> {
        self.begin()?;
        let mut stmt = self.conn.prepare(
            "SELECT id, title, doc_type, owner, issuer, added_at, file_name, mime, size, inbox, doc_date
             FROM document ORDER BY added_at DESC, rowid DESC",
        )?;
        let mut rows: Vec<DocumentSummary> =
            stmt.query_map([], summary_row)?.collect::<Result<_, _>>()?;
        drop(stmt);
        for row in &mut rows {
            row.tags = self.tags_of(&row.id)?;
        }
        Ok(rows)
    }

    /// Documents linked either way as `related`.
    pub fn related(&mut self, id: &str) -> Result<Vec<DocumentSummary>, DocsError> {
        self.begin()?;
        let mut stmt = self.conn.prepare(
            "SELECT CASE WHEN a = ?1 THEN b ELSE a END FROM link
             WHERE kind = 'related' AND (a = ?1 OR b = ?1) ORDER BY a, b",
        )?;
        let ids: Vec<String> = stmt
            .query_map([id], |r| r.get(0))?
            .collect::<Result<_, _>>()?;
        drop(stmt);
        let mut out = Vec::new();
        for other in ids {
            if let Some(summary) = self.summary_of(&other)? {
                out.push(summary);
            }
        }
        Ok(out)
    }

    /// Record that two documents belong together (policy and its invoice).
    /// Order does not matter. A document cannot link to itself.
    pub fn link_related(&mut self, a: &str, b: &str) -> Result<(), DocsError> {
        self.begin()?;
        if a == b {
            return Err(DocsError::Config(
                "a document cannot be related to itself".into(),
            ));
        }
        self.ensure_doc(a)?;
        self.ensure_doc(b)?;
        let (a, b) = if a < b { (a, b) } else { (b, a) };
        self.conn.execute(
            "INSERT OR IGNORE INTO link(a, b, kind) VALUES (?1, ?2, 'related')",
            [a, b],
        )?;
        self.audit("link related", Some(a), true, b)?;
        self.save()
    }

    fn summary_of(&self, id: &str) -> Result<Option<DocumentSummary>, DocsError> {
        let row = self
            .conn
            .query_row(
                "SELECT id, title, doc_type, owner, issuer, added_at, file_name, mime, size, inbox, doc_date
                 FROM document WHERE id = ?1",
                [id],
                summary_row,
            )
            .optional()?;
        let Some(mut summary) = row else {
            return Ok(None);
        };
        summary.tags = self.tags_of(&summary.id)?;
        Ok(Some(summary))
    }

    fn tags_of(&self, id: &str) -> Result<Vec<String>, DocsError> {
        let mut stmt = self
            .conn
            .prepare("SELECT tag FROM tag WHERE doc_id = ?1 ORDER BY tag")?;
        let rows = stmt.query_map([id], |r| r.get(0))?;
        Ok(rows.collect::<Result<_, _>>()?)
    }

    /// Full-text search over title, issuer, notes, tags and (from D2) OCR text.
    pub fn search(&mut self, query: &str) -> Result<Vec<String>, DocsError> {
        self.begin()?;
        let mut stmt = self.conn.prepare(
            "SELECT d.id FROM document_fts f JOIN document d ON d.rowid = f.rowid
             WHERE document_fts MATCH ?1 ORDER BY rank",
        )?;
        let rows = stmt.query_map([query], |r| r.get::<_, String>(0))?;
        Ok(rows.collect::<Result<_, _>>()?)
    }

    /// Write a decrypted copy into `dest_dir` (never overwriting) and record it
    /// in the audit log. This is the only way plaintext leaves the space.
    pub fn export(&mut self, id: &str, dest_dir: &Path) -> Result<PathBuf, DocsError> {
        let bytes = self.original(id)?;
        let name: String =
            self.conn
                .query_row("SELECT file_name FROM document WHERE id = ?1", [id], |r| {
                    r.get(0)
                })?;
        std::fs::create_dir_all(dest_dir)?;
        let mut target = dest_dir.join(&name);
        let mut n = 2;
        while target.exists() {
            let stem = Path::new(&name)
                .file_stem()
                .map(|s| s.to_string_lossy().to_string())
                .unwrap_or_default();
            let ext = Path::new(&name)
                .extension()
                .map(|e| format!(".{}", e.to_string_lossy()))
                .unwrap_or_default();
            target = dest_dir.join(format!("{stem} ({n}){ext}"));
            n += 1;
        }
        std::fs::write(&target, bytes)?;
        self.audit("export (plaintext copy)", Some(id), true, "")?;
        self.save()?;
        Ok(target)
    }

    pub fn mime_of(&self, id: &str) -> Result<String, DocsError> {
        self.conn
            .query_row("SELECT mime FROM document WHERE id = ?1", [id], |r| {
                r.get(0)
            })
            .optional()?
            .ok_or_else(|| DocsError::NotFound(format!("document {id}")))
    }

    /// Documents whose text has not been extracted yet (D2 queue).
    pub fn needs_text(&mut self) -> Result<Vec<String>, DocsError> {
        self.begin()?;
        let mut stmt = self
            .conn
            .prepare("SELECT id FROM document WHERE text_source IS NULL ORDER BY rowid")?;
        let rows = stmt.query_map([], |r| r.get::<_, String>(0))?;
        Ok(rows.collect::<Result<_, _>>()?)
    }

    /// Store extracted text and page count, and update the search index.
    pub fn apply_text(&mut self, id: &str, ex: &Extracted) -> Result<(), DocsError> {
        self.begin()?;
        let rowid: i64 = self
            .conn
            .query_row("SELECT rowid FROM document WHERE id = ?1", [id], |r| {
                r.get(0)
            })
            .optional()?
            .ok_or_else(|| DocsError::NotFound(format!("document {id}")))?;
        self.conn.execute(
            "UPDATE document SET text = ?1, text_source = ?2, pages = ?3 WHERE id = ?4",
            params![ex.text, ex.source.as_str(), ex.pages, id],
        )?;
        self.conn.execute(
            "UPDATE document_fts SET text = ?1 WHERE rowid = ?2",
            params![ex.text, rowid],
        )?;
        self.audit("text", Some(id), true, ex.source.as_str())?;
        self.save()
    }

    /// The user's own text or correction; kept over later extraction.
    pub fn set_text_manual(&mut self, id: &str, text: &str) -> Result<(), DocsError> {
        let pages: Option<u32> = self
            .conn
            .query_row("SELECT pages FROM document WHERE id = ?1", [id], |r| {
                r.get(0)
            })
            .optional()?
            .flatten();
        self.apply_text(
            id,
            &Extracted {
                text: text.to_string(),
                source: TextSource::Manual,
                pages: pages.unwrap_or(1),
            },
        )
    }

    /// Extract the text now, on this thread (the CLI; the app uses
    /// [`crate::worker::TextWorker`]). Manual text is never replaced.
    pub fn extract_text_now(&mut self, id: &str) -> Result<Extracted, DocsError> {
        let (text, source) = self.text(id)?;
        if source.as_deref() == Some(TextSource::Manual.as_str()) {
            return Ok(Extracted {
                text,
                source: TextSource::Manual,
                pages: 1,
            });
        }
        let bytes = self.original(id)?;
        let ex = crate::text::extract(&bytes, &self.mime_of(id)?)?;
        self.apply_text(id, &ex)?;
        Ok(ex)
    }

    /// Notes the user typed. Empty when the document has none.
    pub fn notes_of(&self, id: &str) -> Result<String, DocsError> {
        self.conn
            .query_row("SELECT notes FROM document WHERE id = ?1", [id], |r| {
                r.get(0)
            })
            .optional()?
            .ok_or_else(|| DocsError::NotFound(format!("document {id}")))
    }

    /// The document's text and where it came from (`None` = not extracted yet).
    pub fn text(&mut self, id: &str) -> Result<(String, Option<String>), DocsError> {
        self.begin()?;
        self.conn
            .query_row(
                "SELECT text, text_source FROM document WHERE id = ?1",
                [id],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .optional()?
            .ok_or_else(|| DocsError::NotFound(format!("document {id}")))
    }

    /// Move a document out of the Inbox (filed).
    pub fn file(&mut self, id: &str) -> Result<(), DocsError> {
        self.begin()?;
        let n = self
            .conn
            .execute("UPDATE document SET inbox = 0 WHERE id = ?1", [id])?;
        if n == 0 {
            return Err(DocsError::NotFound(format!("document {id}")));
        }
        self.audit("filed", Some(id), true, "")?;
        self.save()
    }

    /// Decrypt every blob and the database with this member's key. Use on a
    /// space or on a copy of its folder (a backup) to prove it can be read.
    pub fn verify(&mut self) -> Result<usize, DocsError> {
        let mut n = 0;
        for blob in self.blob_names()? {
            keys::decrypt_with(&self.identity, &std::fs::read(self.blob_path(&blob))?)?;
            n += 1;
        }
        keys::decrypt_with(&self.identity, &std::fs::read(self.root.join(DB_FILE))?)?;
        Ok(n)
    }

    pub fn audit_log(&self) -> Result<Vec<AuditEntry>, DocsError> {
        let mut stmt = self
            .conn
            .prepare("SELECT at, actor, action, doc_id, granted, detail FROM audit ORDER BY seq")?;
        let rows = stmt.query_map([], |r| {
            Ok(AuditEntry {
                at: r.get(0)?,
                actor: r.get(1)?,
                action: r.get(2)?,
                doc_id: r.get(3)?,
                granted: r.get::<_, i64>(4)? != 0,
                detail: r.get(5)?,
            })
        })?;
        let mut log: Vec<AuditEntry> = rows.collect::<Result<_, _>>()?;
        if !self.read_only {
            // Agent entries not merged yet; the next save merges them.
            for (_, e) in self.read_pending() {
                log.push(AuditEntry {
                    at: e.at,
                    actor: e.actor,
                    action: e.action,
                    doc_id: e.doc_id,
                    granted: e.granted,
                    detail: e.detail,
                });
            }
        }
        Ok(log)
    }
}

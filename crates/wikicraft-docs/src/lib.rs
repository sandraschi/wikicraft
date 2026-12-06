//! `wikicraft-docs`: document spaces (Tier 7, design
//! `docs/specs/2026-12-02-document-spaces-design.md`).
//!
//! A document space keeps scanned and digital papers (Meldezettel, policies,
//! contracts, invoices) encrypted at rest with `age` post-quantum keys: the
//! originals, every derived file and the metadata database. The database is
//! decrypted into memory on unlock and written back encrypted. Originals are
//! never changed. A space is never publishable ([`is_document_space`]).
//!
//! D1: space layout, members and keys, unlock and lock, recovery sheet, import,
//! export and the audit log. D2: text layer and OCR ([`text`], background
//! [`worker`]), Inbox, verify, and the scanner workflow ([`scanner`], feature
//! `scanner`). D3: types and retention rules ([`rules`]), date fields and
//! the Due list ([`dates`], [`DocSpace::due`]), filing suggestions
//! ([`suggest`]), `.ics` export. D7: several programs on one space
//! ([`DocSpace::refresh`], agent audit entries in `pending/`) and read-only
//! backup checks ([`verify_backup`]).
#![forbid(unsafe_code)]
#![deny(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

pub mod dates;
pub mod error;
pub mod keys;
pub mod layout;
pub mod recovery;
pub mod rules;
#[cfg(feature = "scanner")]
pub mod scanner;
pub mod schema;
pub mod space;
pub mod suggest;
pub mod text;
pub mod worker;

pub use age::secrecy::SecretString;
pub use dates::{Anchor, Notice, RetentionFrom};
pub use error::DocsError;
pub use keys::KdfCost;
pub use layout::{is_document_space, Member, SpaceInfo};
pub use recovery::RecoverySheet;
pub use rules::{DocType, Rules};
pub use space::{
    agent_tools, verify_backup, AgentLevel, AuditEntry, BackupKey, BackupReport, DocDates,
    DocSpace, DocumentSummary, DueItem, DueKind, ExportReport, Flavour, ImportOutcome, MetaUpdate,
    NewDocument, PENDING_DIR,
};
pub use suggest::Suggestion;
pub use text::{extract, ocr_available, Extracted, TextSource};
pub use worker::{TextResult, TextWorker};

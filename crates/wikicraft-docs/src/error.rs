//! Error type for document spaces. Messages never contain document text,
//! metadata values or key material.

use std::path::PathBuf;
use thiserror::Error;

#[derive(Debug, Error)]
pub enum DocsError {
    #[error("I/O error: {0}")]
    Io(#[from] std::io::Error),
    #[error("Database error: {0}")]
    Db(#[from] rusqlite::Error),
    #[error("Encryption error: {0}")]
    Encrypt(String),
    #[error("Decryption failed (damaged file or wrong key)")]
    Decrypt,
    #[error("Wrong passphrase")]
    WrongPassphrase,
    #[error("The recovery key does not belong to this space")]
    WrongRecoveryKey,
    #[error("Not a document space: {}", .0.display())]
    NotASpace(PathBuf),
    #[error("A document space already exists at {}", .0.display())]
    Exists(PathBuf),
    #[error("Not found: {0}")]
    NotFound(String),
    #[error("Space settings are invalid: {0}")]
    Config(String),
    #[error("Confirm that the recovery sheet was kept before adding documents")]
    RecoveryNotConfirmed,
    #[error("This space was opened read-only (agent access)")]
    ReadOnly,
    #[error("Another WikiCraft program changed this space at the same moment; nothing was overwritten. Please try again.")]
    Changed,
    #[error("Space schema {found} is newer than this WikiCraft supports ({supported})")]
    SchemaTooNew { found: u32, supported: u32 },
}

impl From<age::EncryptError> for DocsError {
    fn from(e: age::EncryptError) -> Self {
        DocsError::Encrypt(e.to_string())
    }
}

impl From<age::DecryptError> for DocsError {
    fn from(_: age::DecryptError) -> Self {
        DocsError::Decrypt
    }
}

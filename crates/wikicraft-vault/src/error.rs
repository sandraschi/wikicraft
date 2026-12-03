//! Error type for vault operations.

use std::path::PathBuf;
use thiserror::Error;

#[derive(Debug, Error)]
pub enum VaultError {
    #[error("I/O error: {0}")]
    Io(#[from] std::io::Error),
    #[error("Index database error: {0}")]
    Db(#[from] rusqlite::Error),
    #[error("Vault configuration error: {0}")]
    Config(String),
    #[error("Not found: {0}")]
    NotFound(String),
    #[error("Already exists: {0}")]
    Exists(String),
    #[error("Ambiguous identifier {identifier:?}; candidates: {}", candidates.join(", "))]
    Ambiguous {
        identifier: String,
        candidates: Vec<String>,
    },
    #[error("Vault root is missing or not a folder: {}", .0.display())]
    RootMissing(PathBuf),
}

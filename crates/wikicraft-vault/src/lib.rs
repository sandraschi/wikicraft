//! `wikicraft-vault`: vault spaces. A vault is a folder of markdown notes that stays the source
//! of truth; this crate keeps a disposable SQLite index beside it (never inside it) and answers
//! queries from that index. Indexing and reading never modify a vault file.
#![deny(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

pub mod error;
pub mod registry;

pub use error::VaultError;
pub use registry::{Registry, VaultEntry};

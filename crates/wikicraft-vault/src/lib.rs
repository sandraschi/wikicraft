//! `wikicraft-vault`: vault spaces. A vault is a folder of markdown notes that stays the source
//! of truth; this crate keeps a disposable SQLite index beside it (never inside it) and answers
//! queries from that index. Indexing and reading never modify a vault file.
#![deny(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

pub mod error;
pub mod index;
pub mod links;
pub mod naming;
pub mod note;
pub mod query;
pub mod registry;
pub mod semantic;
pub mod sync;
pub mod watch;
pub mod write;

pub use error::VaultError;
pub use index::VaultIndex;
pub use links::extract_wiki_links;
pub use naming::{generate_permalink, note_rel_path, sanitize_filename};
pub use note::{decode, parse_note, ParsedNote};
pub use query::{DirListing, NoteHit, NoteRecord, NoteSummary, SearchType, VaultStatus};
pub use registry::{Registry, VaultEntry};
pub use semantic::{
    chunk_text, models_dir, with_default_embedder, EmbedReport, EmbedStatus, Embedder, SemanticHit,
    SEMANTIC_BUILT,
};
pub use sync::SyncReport;
pub use watch::{start_watcher, WatchHandle};
pub use write::{EditMode, WriteOutcome};

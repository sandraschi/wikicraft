//! On-disk layout of a document space and its settings file.
//!
//! ```text
//! <root>/
//!   docspace.toml         name, schema, members' public keys; no secrets
//!   identities/<id>.age   each member's private key, wrapped under their passphrase
//!   db.age                the metadata and search database, encrypted
//!   blobs/<uuid>.age      originals and derived files, encrypted; random names
//! ```

use crate::error::DocsError;
use serde::{Deserialize, Serialize};
use std::io::Write;
use std::path::{Path, PathBuf};

/// Name of the settings file that marks a folder as a document space.
pub const SPACE_FILE: &str = "docspace.toml";
pub const DB_FILE: &str = "db.age";
pub const BLOB_DIR: &str = "blobs";
pub const IDENTITY_DIR: &str = "identities";
/// Value of `kind` in `docspace.toml`.
pub const KIND: &str = "wikicraft-document-space";

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Member {
    /// File-name-safe id, e.g. `sandra`.
    pub id: String,
    /// Shown in the app.
    pub display_name: String,
    /// `age` post-quantum recipient (public key).
    pub recipient: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SpaceInfo {
    pub kind: String,
    pub name: String,
    pub schema: u32,
    pub created: String,
    /// False until the creator confirms the recovery sheet was printed or stored.
    pub recovery_confirmed: bool,
    pub members: Vec<Member>,
    /// `personal` (household) or `business` (with SMBCraft). Spaces created
    /// before D6 have no entry and are personal.
    #[serde(default = "personal")]
    pub flavour: String,
}

fn personal() -> String {
    "personal".to_string()
}

impl SpaceInfo {
    pub fn load(root: &Path) -> Result<Self, DocsError> {
        let path = root.join(SPACE_FILE);
        let text = std::fs::read_to_string(&path).map_err(|e| match e.kind() {
            std::io::ErrorKind::NotFound => DocsError::NotASpace(root.to_path_buf()),
            _ => DocsError::Io(e),
        })?;
        let info: SpaceInfo =
            toml::from_str(&text).map_err(|e| DocsError::Config(e.to_string()))?;
        if info.kind != KIND {
            return Err(DocsError::NotASpace(root.to_path_buf()));
        }
        if info.schema > crate::schema::SCHEMA_VERSION {
            return Err(DocsError::SchemaTooNew {
                found: info.schema,
                supported: crate::schema::SCHEMA_VERSION,
            });
        }
        Ok(info)
    }

    pub fn save(&self, root: &Path) -> Result<(), DocsError> {
        let text = toml::to_string_pretty(self).map_err(|e| DocsError::Config(e.to_string()))?;
        write_atomic(&root.join(SPACE_FILE), text.as_bytes())
    }

    pub fn member(&self, id: &str) -> Option<&Member> {
        self.members.iter().find(|m| m.id == id)
    }
}

/// Write `bytes` to `path` through a sibling temp file and a rename, so a crash
/// leaves either the old file or the new one, never half of either.
pub fn write_atomic(path: &Path, bytes: &[u8]) -> Result<(), DocsError> {
    let tmp = tmp_path(path);
    {
        let mut f = std::fs::File::create(&tmp)?;
        f.write_all(bytes)?;
        f.sync_all()?;
    }
    std::fs::rename(&tmp, path)?;
    Ok(())
}

pub fn tmp_path(path: &Path) -> PathBuf {
    let mut name = path
        .file_name()
        .map(|n| n.to_os_string())
        .unwrap_or_default();
    name.push(".tmp");
    path.with_file_name(name)
}

/// Lower-case ASCII letters, digits and dashes; anything else becomes a dash.
pub fn member_id(display_name: &str) -> String {
    let mut id: String = display_name
        .trim()
        .to_lowercase()
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() { c } else { '-' })
        .collect();
    while id.contains("--") {
        id = id.replace("--", "-");
    }
    let id = id.trim_matches('-').to_string();
    if id.is_empty() {
        "member".to_string()
    } else {
        id
    }
}

/// True when `path` is a document space or lies inside one. The publish
/// pipeline must refuse every such path (design section 5).
pub fn is_document_space(path: &Path) -> bool {
    path.ancestors().any(|dir| {
        let file = dir.join(SPACE_FILE);
        std::fs::read_to_string(file)
            .ok()
            .and_then(|t| toml::from_str::<SpaceInfo>(&t).ok())
            .is_some_and(|info| info.kind == KIND)
    })
}

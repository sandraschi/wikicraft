//! Vault registry: which folders are vaults, stored in `vaults.toml`.

use crate::error::VaultError;
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

/// One registered vault.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct VaultEntry {
    pub name: String,
    pub root: PathBuf,
    /// Write operations are refused while this is true. New vaults start read-only.
    #[serde(default = "default_read_only")]
    pub read_only: bool,
    #[serde(default)]
    pub default: bool,
}

fn default_read_only() -> bool {
    true
}

#[derive(Debug, Default, Serialize, Deserialize)]
struct RegistryFile {
    #[serde(default, rename = "vault")]
    vaults: Vec<VaultEntry>,
}

/// The set of registered vaults and the file they are stored in.
#[derive(Debug, Clone)]
pub struct Registry {
    pub path: PathBuf,
    pub vaults: Vec<VaultEntry>,
}

/// A vault name is lower-case ASCII letters, digits, `_` and `-`, starting with a letter or digit.
/// It becomes a file name, so nothing else is allowed.
pub fn valid_name(name: &str) -> bool {
    let mut chars = name.chars();
    match chars.next() {
        Some(c) if c.is_ascii_lowercase() || c.is_ascii_digit() => {}
        _ => return false,
    }
    chars.all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_' || c == '-')
}

impl Registry {
    /// `$WIKICRAFT_VAULTS` if set, else `%LOCALAPPDATA%\wikicraft\vaults.toml`.
    pub fn default_path() -> PathBuf {
        if let Ok(p) = std::env::var("WIKICRAFT_VAULTS") {
            if !p.trim().is_empty() {
                return PathBuf::from(p);
            }
        }
        let base = std::env::var("LOCALAPPDATA")
            .map(PathBuf::from)
            .unwrap_or_else(|_| PathBuf::from("."));
        base.join("wikicraft").join("vaults.toml")
    }

    /// Load the registry. A missing file is an empty registry.
    pub fn load(path: &Path) -> Result<Registry, VaultError> {
        let file = match std::fs::read_to_string(path) {
            Ok(text) => toml::from_str::<RegistryFile>(&text)
                .map_err(|e| VaultError::Config(format!("{}: {e}", path.display())))?,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => RegistryFile::default(),
            Err(e) => return Err(VaultError::Io(e)),
        };
        Ok(Registry {
            path: path.to_path_buf(),
            vaults: file.vaults,
        })
    }

    /// Register a vault. The first vault, or one added with `make_default`, becomes the default.
    pub fn add(&mut self, name: &str, root: &Path, make_default: bool) -> Result<(), VaultError> {
        if !valid_name(name) {
            return Err(VaultError::Config(format!(
                "invalid vault name {name:?}: use lower-case letters, digits, '_' and '-'"
            )));
        }
        if self.vaults.iter().any(|v| v.name == name) {
            return Err(VaultError::Config(format!(
                "a vault named {name:?} already exists"
            )));
        }
        if !root.is_dir() {
            return Err(VaultError::RootMissing(root.to_path_buf()));
        }
        let root = std::path::absolute(root)?;
        let default = make_default || self.vaults.is_empty();
        if default {
            for v in &mut self.vaults {
                v.default = false;
            }
        }
        self.vaults.push(VaultEntry {
            name: name.to_string(),
            root,
            read_only: true,
            default,
        });
        Ok(())
    }

    /// Write the registry (temporary file, then rename).
    pub fn save(&self) -> Result<(), VaultError> {
        if let Some(parent) = self.path.parent() {
            std::fs::create_dir_all(parent)?;
        }
        let file = RegistryFile {
            vaults: self.vaults.clone(),
        };
        let text = toml::to_string_pretty(&file).map_err(|e| VaultError::Config(e.to_string()))?;
        let tmp = self.path.with_extension("toml.tmp");
        std::fs::write(&tmp, text)?;
        std::fs::rename(&tmp, &self.path)?;
        Ok(())
    }

    /// A vault by name, or the default vault for `None`.
    pub fn get(&self, name: Option<&str>) -> Result<&VaultEntry, VaultError> {
        match name {
            Some(n) => self
                .vaults
                .iter()
                .find(|v| v.name == n)
                .ok_or_else(|| VaultError::NotFound(format!("vault {n:?}"))),
            None => self
                .vaults
                .iter()
                .find(|v| v.default)
                .or_else(|| self.vaults.first())
                .ok_or_else(|| VaultError::NotFound("no vault is registered".to_string())),
        }
    }

    /// Where the disposable index of a vault lives: `<registry folder>/vaults/<name>.db`.
    pub fn index_path(&self, name: &str) -> PathBuf {
        self.path
            .parent()
            .map(Path::to_path_buf)
            .unwrap_or_else(|| PathBuf::from("."))
            .join("vaults")
            .join(format!("{name}.db"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::error::VaultError;

    fn reg(dir: &std::path::Path) -> Registry {
        Registry::load(&dir.join("vaults.toml")).unwrap()
    }

    #[test]
    fn load_missing_file_is_empty() {
        let dir = tempfile::tempdir().unwrap();
        assert!(reg(dir.path()).vaults.is_empty());
    }

    #[test]
    fn add_save_load_roundtrip() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().join("notes");
        std::fs::create_dir_all(&root).unwrap();
        let mut r = reg(dir.path());
        r.add("depot", &root, false).unwrap();
        r.save().unwrap();
        let again = reg(dir.path());
        assert_eq!(again.vaults.len(), 1);
        let v = &again.vaults[0];
        assert_eq!(v.name, "depot");
        assert_eq!(v.root, root);
        assert!(v.read_only, "a vault starts read-only");
        assert!(v.default, "the first vault becomes the default");
    }

    #[test]
    fn add_rejects_bad_name() {
        let dir = tempfile::tempdir().unwrap();
        let mut r = reg(dir.path());
        for bad in ["My Vault", "", "../x", "-lead", "UPPER"] {
            let err = r.add(bad, dir.path(), false).unwrap_err();
            assert!(matches!(err, VaultError::Config(_)), "{bad:?} gave {err:?}");
        }
    }

    #[test]
    fn add_rejects_duplicate() {
        let dir = tempfile::tempdir().unwrap();
        let mut r = reg(dir.path());
        r.add("depot", dir.path(), false).unwrap();
        let err = r.add("depot", dir.path(), false).unwrap_err();
        assert!(matches!(err, VaultError::Config(_)));
    }

    #[test]
    fn add_rejects_missing_root() {
        let dir = tempfile::tempdir().unwrap();
        let mut r = reg(dir.path());
        let err = r.add("depot", &dir.path().join("nope"), false).unwrap_err();
        assert!(matches!(err, VaultError::RootMissing(_)));
    }

    #[test]
    fn second_vault_with_default_flag_takes_over() {
        let dir = tempfile::tempdir().unwrap();
        let mut r = reg(dir.path());
        r.add("one", dir.path(), false).unwrap();
        r.add("two", dir.path(), true).unwrap();
        assert_eq!(r.get(None).unwrap().name, "two");
        assert_eq!(r.vaults.iter().filter(|v| v.default).count(), 1);
    }

    #[test]
    fn get_none_returns_default_and_unknown_is_not_found() {
        let dir = tempfile::tempdir().unwrap();
        let mut r = reg(dir.path());
        assert!(matches!(r.get(None).unwrap_err(), VaultError::NotFound(_)));
        r.add("one", dir.path(), false).unwrap();
        r.add("two", dir.path(), false).unwrap();
        assert_eq!(r.get(None).unwrap().name, "one");
        assert_eq!(r.get(Some("two")).unwrap().name, "two");
        assert!(matches!(
            r.get(Some("three")).unwrap_err(),
            VaultError::NotFound(_)
        ));
    }

    #[test]
    fn index_path_is_beside_registry() {
        let dir = tempfile::tempdir().unwrap();
        let r = reg(dir.path());
        assert_eq!(
            r.index_path("depot"),
            dir.path().join("vaults").join("depot.db")
        );
    }
}

//! Business flavour and the SMBCraft side (Tier 7 D6): space flavour, staff
//! members leaving, retention lists, and the yearly export for the
//! Steuerberater.
//!
//! # API for SMBCraft
//!
//! SMBCraft uses `wikicraft-docs` as a library on an unlocked [`DocSpace`].
//! These calls are the stable surface; they only read, except the export,
//! which writes readable copies where the user chose:
//!
//! - [`DocSpace::list`], [`DocSpace::summary`]: documents and lookup by id.
//! - [`DocSpace::dates`]: a document's date fields.
//! - [`DocSpace::due`], [`DocSpace::reminders`]: upcoming dates.
//! - [`DocSpace::retention`]: retention ends, for "may be destroyed" lists.
//! - [`DocSpace::export_year`]: a year's documents for the Steuerberater.
//! - [`DocSpace::original`]: the original bytes, in memory.

use super::{DocSpace, DocumentSummary, DueItem, DueKind};
use crate::dates::{iso, parse_date};
use crate::error::DocsError;
use crate::keys;
use crate::layout::IDENTITY_DIR;
use chrono::{Datelike, NaiveDate};
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Flavour {
    Personal,
    Business,
}

impl Flavour {
    pub fn as_str(self) -> &'static str {
        match self {
            Flavour::Personal => "personal",
            Flavour::Business => "business",
        }
    }

    pub fn parse(s: &str) -> Option<Flavour> {
        match s.trim().to_lowercase().as_str() {
            "personal" | "privat" | "household" => Some(Flavour::Personal),
            "business" | "firma" | "company" => Some(Flavour::Business),
            _ => None,
        }
    }
}

/// What [`DocSpace::export_year`] wrote.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ExportReport {
    pub dir: PathBuf,
    pub files: Vec<PathBuf>,
    pub index: PathBuf,
}

/// Windows-safe file name part: no reserved characters, no control
/// characters, at most 80 characters.
fn safe_name(s: &str) -> String {
    let cleaned: String = s
        .chars()
        .map(|c| match c {
            '<' | '>' | ':' | '"' | '/' | '\\' | '|' | '?' | '*' => '-',
            c if c.is_control() => '-',
            c => c,
        })
        .collect();
    let trimmed = cleaned.trim().trim_matches('.').trim();
    let short: String = trimmed.chars().take(80).collect();
    if short.is_empty() {
        "Dokument".to_string()
    } else {
        short
    }
}

/// `path`, or `name (2).ext`, `name (3).ext` ... if it exists.
fn free_path(dir: &Path, stem: &str, ext: &str) -> PathBuf {
    let mut p = dir.join(format!("{stem}{ext}"));
    let mut n = 2;
    while p.exists() {
        p = dir.join(format!("{stem} ({n}){ext}"));
        n += 1;
    }
    p
}

fn csv_field(s: &str) -> String {
    if s.contains([';', '"', '\n', '\r']) {
        format!("\"{}\"", s.replace('"', "\"\""))
    } else {
        s.to_string()
    }
}

impl DocSpace {
    pub fn flavour(&self) -> Flavour {
        Flavour::parse(&self.info.flavour).unwrap_or(Flavour::Personal)
    }

    pub fn set_flavour(&mut self, flavour: Flavour) -> Result<(), DocsError> {
        self.info.flavour = flavour.as_str().to_string();
        self.info.save(&self.root)?;
        self.audit("flavour", None, true, flavour.as_str())?;
        self.save()
    }

    /// One document's summary, or `None`.
    pub fn summary(&mut self, id: &str) -> Result<Option<DocumentSummary>, DocsError> {
        self.begin()?;
        self.summary_of(id)
    }

    /// Retention ends up to `within_days` ahead, and all that have passed.
    pub fn retention(
        &mut self,
        today: NaiveDate,
        within_days: i64,
    ) -> Result<Vec<DueItem>, DocsError> {
        Ok(self
            .due(today, within_days)?
            .into_iter()
            .filter(|i| i.kind == DueKind::RetentionEnds)
            .collect())
    }

    /// Remove a member (a staff member who left). Every document and the
    /// database are re-encrypted to the members who stay, and the member's
    /// key file is removed. Copies or backups made before this stay readable
    /// with the old key: re-encryption cannot reach them.
    pub fn remove_member(&mut self, member_id: &str) -> Result<(), DocsError> {
        if member_id == self.member {
            return Err(DocsError::Config(
                "you cannot remove yourself; another member can".into(),
            ));
        }
        if self.info.member(member_id).is_none() {
            return Err(DocsError::NotFound(format!("member {member_id}")));
        }
        if self.info.members.len() < 2 {
            return Err(DocsError::Config(
                "a space needs at least one member".into(),
            ));
        }
        self.info.members.retain(|m| m.id != member_id);
        self.recipients = super::recipients_of(&self.info)?;
        for blob in self.blob_names()? {
            let path = self.blob_path(&blob);
            let plain = keys::decrypt_with(&self.identity, &std::fs::read(&path)?)?;
            crate::layout::write_atomic(&path, &keys::encrypt_to(&self.recipients, &plain)?)?;
        }
        self.save()?;
        self.info.save(&self.root)?;
        let key_file = self
            .root
            .join(IDENTITY_DIR)
            .join(format!("{member_id}.age"));
        if key_file.exists() {
            std::fs::remove_file(&key_file)?;
        }
        #[cfg(feature = "remember")]
        {
            // Their remembered key on this PC, if any, is useless now; remove it.
            let _ = keyring::Entry::new(
                super::agent::KEYRING_SERVICE,
                &format!(
                    "{}|{member_id}",
                    self.root
                        .canonicalize()
                        .unwrap_or_else(|_| self.root.clone())
                        .display()
                ),
            )
            .and_then(|e| e.delete_credential());
        }
        self.audit("member removed", None, true, member_id)?;
        self.save()
    }

    /// Readable copies of one year's documents for the Steuerberater, sorted
    /// into `dest/<year>/<type>/`, with `index.csv` (semicolons, UTF-8 with
    /// BOM for Excel). The year is the document date, else the day it was
    /// added. `types` limits the export; `None` exports every type. Nothing is
    /// overwritten; each copy is audited. These files are NOT encrypted.
    pub fn export_year(
        &mut self,
        year: i32,
        types: Option<&[String]>,
        dest: &Path,
    ) -> Result<ExportReport, DocsError> {
        let all = self.list()?;
        let picked: Vec<DocumentSummary> = all
            .into_iter()
            .filter(|d| {
                let date = d
                    .doc_date
                    .as_deref()
                    .and_then(parse_date)
                    .or_else(|| parse_date(d.added_at.get(..10).unwrap_or("")));
                date.is_some_and(|x| x.year() == year)
            })
            .filter(|d| {
                types.is_none_or(|ts| {
                    d.doc_type.as_deref().is_some_and(|t| {
                        ts.iter()
                            .any(|w| crate::rules::fold(w) == crate::rules::fold(t))
                    })
                })
            })
            .collect();
        let dir = dest.join(year.to_string());
        std::fs::create_dir_all(&dir)?;
        let mut files = Vec::new();
        let mut rows = vec!["Datum;Typ;Titel;Aussteller;Datei;Aufbewahren bis;ID".to_string()];
        for d in &picked {
            let type_dir = dir.join(safe_name(d.doc_type.as_deref().unwrap_or("Ohne Typ")));
            std::fs::create_dir_all(&type_dir)?;
            let date = d
                .doc_date
                .clone()
                .unwrap_or_else(|| d.added_at.get(..10).unwrap_or("").to_string());
            let ext = Path::new(&d.file_name)
                .extension()
                .map(|e| format!(".{}", e.to_string_lossy()))
                .unwrap_or_default();
            let target = free_path(&type_dir, &format!("{date}_{}", safe_name(&d.title)), &ext);
            let bytes = self.original(&d.id)?;
            std::fs::write(&target, bytes)?;
            let retain = self.dates(&d.id)?.retain_until.map(iso).unwrap_or_default();
            let rel = target
                .strip_prefix(&dir)
                .unwrap_or(&target)
                .display()
                .to_string();
            rows.push(
                [
                    date.as_str(),
                    d.doc_type.as_deref().unwrap_or(""),
                    d.title.as_str(),
                    d.issuer.as_deref().unwrap_or(""),
                    rel.as_str(),
                    retain.as_str(),
                    d.id.as_str(),
                ]
                .iter()
                .map(|f| csv_field(f))
                .collect::<Vec<_>>()
                .join(";"),
            );
            self.audit(
                "export (Steuerberater)",
                Some(&d.id),
                true,
                &year.to_string(),
            )?;
            files.push(target);
        }
        let index = free_path(&dir, "index", ".csv");
        let mut csv = String::from("\u{feff}");
        csv.push_str(&rows.join("\r\n"));
        csv.push_str("\r\n");
        std::fs::write(&index, csv)?;
        self.audit(
            "export (Steuerberater) finished",
            None,
            true,
            &format!("{year}: {} files", files.len()),
        )?;
        self.save()?;
        Ok(ExportReport { dir, files, index })
    }
}

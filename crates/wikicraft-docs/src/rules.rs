//! Document types, retention rules and issuers (`rules/types.toml`, built
//! in). Data, not legal advice: every retention rule carries its note.

use crate::dates::RetentionFrom;
use crate::error::DocsError;
use serde::Deserialize;

const BUILT_IN: &str = include_str!("../rules/types.toml");

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct Retention {
    pub years: u32,
    pub from: RetentionFrom,
    pub note: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct DocType {
    pub name: String,
    /// `personal` or `business`.
    pub flavour: String,
    #[serde(default)]
    pub keywords: Vec<String>,
    #[serde(default)]
    pub retention: Option<Retention>,
    /// Suggested expiry, in months after the document's date (warranties).
    #[serde(default)]
    pub expires_after_months: Option<u32>,
    /// Reminder offsets in days before a date. Default: 30 and 7.
    #[serde(default)]
    pub reminders: Vec<u32>,
}

impl DocType {
    pub fn reminder_days(&self) -> Vec<u32> {
        if self.reminders.is_empty() {
            vec![30, 7]
        } else {
            self.reminders.clone()
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct Issuer {
    pub name: String,
    pub keywords: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct Rules {
    #[serde(rename = "type")]
    pub types: Vec<DocType>,
    #[serde(rename = "issuer", default)]
    pub issuers: Vec<Issuer>,
}

impl Rules {
    pub fn built_in() -> Result<Rules, DocsError> {
        Self::parse(BUILT_IN)
    }

    pub fn parse(text: &str) -> Result<Rules, DocsError> {
        toml::from_str(text).map_err(|e| DocsError::Config(format!("rules: {e}")))
    }

    /// Case- and umlaut-insensitive lookup by name.
    pub fn doc_type(&self, name: &str) -> Option<&DocType> {
        let key = fold(name);
        self.types.iter().find(|t| fold(&t.name) == key)
    }
}

/// Lower-case and fold umlauts and sharp s, so OCR that lost them still matches.
pub fn fold(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for c in s.chars().flat_map(char::to_lowercase) {
        match c {
            'ä' => out.push('a'),
            'ö' => out.push('o'),
            'ü' => out.push('u'),
            'ß' => out.push_str("ss"),
            other => out.push(other),
        }
    }
    out
}

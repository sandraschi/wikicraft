//! Filing suggestions from a document's text: type, issuer and dates. Only
//! suggestions: the user accepts them, nothing is filed on its own.

use crate::dates::{Anchor, Notice, Unit};
use crate::rules::{fold, Rules};
use chrono::{Datelike, Months, NaiveDate};
use regex::Regex;
use std::sync::OnceLock;

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Suggestion {
    pub doc_type: Option<String>,
    pub issuer: Option<String>,
    pub doc_date: Option<NaiveDate>,
    pub valid_from: Option<NaiveDate>,
    pub expires_on: Option<NaiveDate>,
    pub renew_on: Option<NaiveDate>,
    pub renew_every_months: Option<u32>,
    pub notice: Option<Notice>,
    pub notice_anchor: Option<Anchor>,
    /// One line per suggestion: what was found and the text it came from.
    pub evidence: Vec<String>,
}

impl Suggestion {
    pub fn is_empty(&self) -> bool {
        self.doc_type.is_none()
            && self.issuer.is_none()
            && self.doc_date.is_none()
            && self.valid_from.is_none()
            && self.expires_on.is_none()
            && self.renew_on.is_none()
            && self.notice.is_none()
    }
}

#[derive(Clone, Copy)]
enum Field {
    /// A date that is not the document's (birth date, booking date).
    Ignore,
    DocDate,
    ValidFrom,
    Expires,
    Renew,
}

/// Labels (folded: lower case, umlauts folded) before a date on the same line.
/// Checked in this order; the first label found on a line wins.
const LABELS: &[(&str, Field)] = &[
    ("hauptfalligkeit", Field::Renew),
    ("verlangerung am", Field::Renew),
    ("gultig bis", Field::Expires),
    ("gueltig bis", Field::Expires),
    ("ablaufdatum", Field::Expires),
    ("lauft ab", Field::Expires),
    ("vertragsende", Field::Expires),
    ("befristet bis", Field::Expires),
    ("zahlbar bis", Field::Expires),
    ("fallig am", Field::Expires),
    ("ablauf", Field::Expires),
    ("versicherungsbeginn", Field::ValidFrom),
    ("gultig ab", Field::ValidFrom),
    ("vertragsbeginn", Field::ValidFrom),
    ("geburtsdatum", Field::Ignore),
    ("geboren am", Field::Ignore),
    ("buchungsdatum", Field::Ignore),
    ("valutadatum", Field::Ignore),
    ("rechnungsdatum", Field::DocDate),
    ("ausgestellt am", Field::DocDate),
    ("anmeldung am", Field::DocDate),
    ("datum", Field::DocDate),
];

fn full_date() -> &'static Regex {
    static R: OnceLock<Regex> = OnceLock::new();
    // OCR sometimes reads a dot as a colon or comma: 14:03.1961.
    R.get_or_init(|| {
        Regex::new(r"(\d{1,2})\s?[.:,]\s?(\d{1,2})\s?[.:,]\s?(\d{4})").unwrap_or_else(|_| never())
    })
}

fn day_month() -> &'static Regex {
    static R: OnceLock<Regex> = OnceLock::new();
    R.get_or_init(|| {
        Regex::new(r"(\d{1,2})\.(\d{1,2})\.(?:\s|$|[^\d])").unwrap_or_else(|_| never())
    })
}

fn notice_re() -> &'static Regex {
    static R: OnceLock<Regex> = OnceLock::new();
    R.get_or_init(|| {
        Regex::new(r"kundigungsfrist\D{0,20}?(\d{1,2})\s*(monat|woche|tag|month|week|day)")
            .unwrap_or_else(|_| never())
    })
}

/// The patterns above are constants and compile; this is never reached.
/// It returns a pattern that matches nothing.
fn never() -> Regex {
    match Regex::new("$^") {
        Ok(r) => r,
        Err(_) => unreachable!("constant pattern"),
    }
}

fn date_in(line: &str) -> Option<NaiveDate> {
    let c = full_date().captures(line)?;
    let d: u32 = c.get(1)?.as_str().parse().ok()?;
    let m: u32 = c.get(2)?.as_str().parse().ok()?;
    let y: i32 = c.get(3)?.as_str().parse().ok()?;
    NaiveDate::from_ymd_opt(y, m, d)
}

/// Suggest type, issuer and dates from `text`. `today` places an annual date
/// without a year ("Hauptfälligkeit: 01.04.") on its next occurrence.
pub fn suggest(text: &str, rules: &Rules, today: NaiveDate) -> Suggestion {
    let mut s = Suggestion::default();
    let folded_all = fold(text);

    // Type: the one with the most distinct keywords present.
    let mut best: Option<(usize, &str)> = None;
    for t in &rules.types {
        let hits = t
            .keywords
            .iter()
            .filter(|k| folded_all.contains(&fold(k)))
            .count();
        if hits > 0 && best.is_none_or(|(b, _)| hits > b) {
            best = Some((hits, t.name.as_str()));
        }
    }
    if let Some((hits, name)) = best {
        s.doc_type = Some(name.to_string());
        s.evidence.push(format!("type {name}: {hits} keyword(s)"));
    }
    if let Some(i) = rules
        .issuers
        .iter()
        .find(|i| i.keywords.iter().any(|k| folded_all.contains(&fold(k))))
    {
        s.issuer = Some(i.name.clone());
        s.evidence.push(format!("issuer {}", i.name));
    }

    for line in text.lines() {
        let f = fold(line);
        let Some((label, field)) = LABELS.iter().find(|(l, _)| f.contains(l)) else {
            continue;
        };
        let after = &line[line.len().min(byte_after(line, &f, label))..];
        if matches!(field, Field::Ignore) {
            continue;
        }
        if let Some(d) = date_in(after).or_else(|| date_in(line)) {
            let slot = match field {
                Field::Ignore => continue,
                Field::DocDate => &mut s.doc_date,
                Field::ValidFrom => &mut s.valid_from,
                Field::Expires => &mut s.expires_on,
                Field::Renew => &mut s.renew_on,
            };
            if slot.is_none() {
                *slot = Some(d);
                s.evidence.push(format!("{label} {d}: {}", line.trim()));
            }
        } else if matches!(field, Field::Renew) && s.renew_on.is_none() {
            // Annual date without a year: next occurrence from today.
            if let Some(c) = day_month().captures(after) {
                let d: Option<u32> = c.get(1).and_then(|m| m.as_str().parse().ok());
                let m: Option<u32> = c.get(2).and_then(|m| m.as_str().parse().ok());
                if let (Some(d), Some(m)) = (d, m) {
                    if let Some(next) = next_annual(d, m, today) {
                        s.renew_on = Some(next);
                        s.renew_every_months = Some(12);
                        s.evidence
                            .push(format!("{label} {next} (every year): {}", line.trim()));
                    }
                }
            }
        }
    }
    if s.renew_on.is_some() && s.renew_every_months.is_none() && f_contains(&folded_all, "jahrlich")
    {
        s.renew_every_months = Some(12);
    }

    if let Some(c) = notice_re().captures(&folded_all) {
        let n: Option<u32> = c.get(1).and_then(|m| m.as_str().parse().ok());
        let unit = match c.get(2).map(|m| m.as_str()) {
            Some("monat" | "month") => Some(Unit::Months),
            Some("woche" | "week") => Some(Unit::Weeks),
            Some("tag" | "day") => Some(Unit::Days),
            _ => None,
        };
        if let (Some(amount), Some(unit)) = (n, unit) {
            let notice = Notice { amount, unit };
            s.notice = Some(notice);
            s.notice_anchor = Some(if s.renew_on.is_some() {
                Anchor::Renew
            } else {
                Anchor::Expires
            });
            s.evidence.push(format!("notice period {notice}"));
        }
    }

    // Types with a fixed term (warranty): expiry from the document date.
    if s.expires_on.is_none() {
        if let (Some(t), Some(d)) = (
            s.doc_type.as_deref().and_then(|n| rules.doc_type(n)),
            s.doc_date,
        ) {
            if let Some(months) = t.expires_after_months {
                if let Some(e) = d.checked_add_months(Months::new(months)) {
                    s.expires_on = Some(e);
                    s.evidence.push(format!(
                        "expires {e}: {months} months after the document date"
                    ));
                }
            }
        }
    }
    s
}

fn f_contains(hay: &str, needle: &str) -> bool {
    hay.contains(needle)
}

/// Byte offset in `line` just after `label` (found in the folded line).
/// Folding can change lengths (ß to ss), so fall back to 0.
fn byte_after(line: &str, folded: &str, label: &str) -> usize {
    if line.len() == folded.len() {
        folded.find(label).map(|i| i + label.len()).unwrap_or(0)
    } else {
        0
    }
}

fn next_annual(day: u32, month: u32, today: NaiveDate) -> Option<NaiveDate> {
    let this_year = NaiveDate::from_ymd_opt(today.year(), month, day)?;
    if this_year >= today {
        Some(this_year)
    } else {
        NaiveDate::from_ymd_opt(today.year() + 1, month, day)
    }
}

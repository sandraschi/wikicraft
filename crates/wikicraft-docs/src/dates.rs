//! Date arithmetic for documents: notice periods, annual renewals and
//! retention ends. Dates are calendar days (`NaiveDate`), stored as ISO text.

use chrono::{Datelike, Months, NaiveDate};
use std::fmt;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Unit {
    Days,
    Weeks,
    Months,
}

/// A notice period such as "3 Monate" (stored as `3m`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Notice {
    pub amount: u32,
    pub unit: Unit,
}

impl Notice {
    /// `3m`, `6w`, `14d`, `3 Monate`, `6 Wochen`, `14 Tage` (and English).
    pub fn parse(s: &str) -> Option<Notice> {
        let s = s.trim().to_lowercase();
        let digits: String = s.chars().take_while(|c| c.is_ascii_digit()).collect();
        let amount: u32 = digits.parse().ok()?;
        let rest = s[digits.len()..].trim();
        let unit = if rest.starts_with('m') {
            Unit::Months
        } else if rest.starts_with('w') {
            Unit::Weeks
        } else if rest.starts_with('d') || rest.starts_with('t') {
            Unit::Days
        } else {
            return None;
        };
        (amount > 0).then_some(Notice { amount, unit })
    }

    /// The last day to give notice for something ending on `anchor`.
    /// Month steps keep month ends valid (31 May minus 3 months = 28/29 Feb).
    pub fn before(self, anchor: NaiveDate) -> Option<NaiveDate> {
        match self.unit {
            Unit::Months => anchor.checked_sub_months(Months::new(self.amount)),
            Unit::Weeks => anchor.checked_sub_days(chrono::Days::new(7 * u64::from(self.amount))),
            Unit::Days => anchor.checked_sub_days(chrono::Days::new(u64::from(self.amount))),
        }
    }
}

impl fmt::Display for Notice {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let u = match self.unit {
            Unit::Days => 'd',
            Unit::Weeks => 'w',
            Unit::Months => 'm',
        };
        write!(f, "{}{u}", self.amount)
    }
}

/// Which date a notice period counts back from.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Anchor {
    Expires,
    Renew,
}

impl Anchor {
    pub fn as_str(self) -> &'static str {
        match self {
            Anchor::Expires => "expires",
            Anchor::Renew => "renew",
        }
    }

    pub fn parse(s: &str) -> Option<Anchor> {
        match s.trim().to_lowercase().as_str() {
            "expires" | "expiry" | "ablauf" => Some(Anchor::Expires),
            "renew" | "renewal" | "hauptfaelligkeit" | "hauptfälligkeit" => Some(Anchor::Renew),
            _ => None,
        }
    }
}

/// How a retention period is counted.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Deserialize, serde::Serialize)]
#[serde(rename_all = "snake_case")]
pub enum RetentionFrom {
    /// From the end of the calendar year of the document's date (BAO style).
    EndOfYear,
    /// From the document's date itself.
    DocDate,
}

/// Last day a document must be kept.
pub fn retain_until(doc_date: NaiveDate, years: u32, from: RetentionFrom) -> Option<NaiveDate> {
    match from {
        RetentionFrom::EndOfYear => NaiveDate::from_ymd_opt(
            doc_date.year().checked_add(i32::try_from(years).ok()?)?,
            12,
            31,
        ),
        RetentionFrom::DocDate => doc_date.checked_add_months(Months::new(years.checked_mul(12)?)),
    }
}

/// The next renewal on or after `today` for something renewing every
/// `every_months` from `first`.
pub fn next_renewal(first: NaiveDate, every_months: u32, today: NaiveDate) -> Option<NaiveDate> {
    if every_months == 0 {
        return Some(first);
    }
    let mut d = first;
    let mut n = 0u32;
    while d < today {
        n = n.checked_add(1)?;
        d = first.checked_add_months(Months::new(every_months.checked_mul(n)?))?;
    }
    Some(d)
}

/// `dd.mm.yyyy` (Austrian), `yyyy-mm-dd` (ISO) or `dd.mm.yy`.
pub fn parse_date(s: &str) -> Option<NaiveDate> {
    let s = s.trim();
    NaiveDate::parse_from_str(s, "%Y-%m-%d")
        .or_else(|_| NaiveDate::parse_from_str(s, "%d.%m.%Y"))
        .ok()
        .or_else(|| {
            let d = NaiveDate::parse_from_str(s, "%d.%m.%y").ok()?;
            Some(d)
        })
}

pub fn iso(d: NaiveDate) -> String {
    d.format("%Y-%m-%d").to_string()
}

pub fn today() -> NaiveDate {
    chrono::Local::now().date_naive()
}

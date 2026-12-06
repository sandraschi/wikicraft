//! D3 operations on an unlocked space: metadata, dates, retention, the Due
//! list, reminders, filing suggestions and the `.ics` export. Nothing here
//! ever deletes a document: a retention end is only reported.

use super::DocSpace;
use crate::dates::{iso, next_renewal, parse_date, retain_until, Anchor, Notice};
use crate::error::DocsError;
use crate::rules::Rules;
use crate::suggest::{suggest, Suggestion};
use chrono::NaiveDate;
use rusqlite::{params, OptionalExtension};

/// The date fields of a document (design section 7).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct DocDates {
    pub doc_date: Option<NaiveDate>,
    pub valid_from: Option<NaiveDate>,
    pub expires_on: Option<NaiveDate>,
    pub renew_on: Option<NaiveDate>,
    /// Renews every N months (12 = yearly) from `renew_on`.
    pub renew_every_months: Option<u32>,
    pub notice: Option<Notice>,
    pub notice_anchor: Option<Anchor>,
    pub retain_until: Option<NaiveDate>,
    /// True when the user set `retain_until`; the type's rule then leaves it alone.
    pub retain_manual: bool,
}

/// Changes to a document's descriptive fields. `None` leaves a field alone;
/// `Some(None)` clears an optional one.
#[derive(Debug, Clone, Default)]
pub struct MetaUpdate {
    pub title: Option<String>,
    pub doc_type: Option<Option<String>>,
    pub issuer: Option<Option<String>>,
    pub owner: Option<Option<String>>,
    pub notes: Option<String>,
    pub tags: Option<Vec<String>>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DueKind {
    Expires,
    Renewal,
    NoticeDeadline,
    /// The retention period ends: the document may be destroyed after this
    /// date. WikiCraft never destroys anything itself.
    RetentionEnds,
}

impl DueKind {
    pub fn label(self) -> &'static str {
        match self {
            DueKind::Expires => "expires / due",
            DueKind::Renewal => "renews",
            DueKind::NoticeDeadline => "last day to give notice",
            DueKind::RetentionEnds => "may be destroyed after",
        }
    }

    pub fn key(self) -> &'static str {
        match self {
            DueKind::Expires => "expires",
            DueKind::Renewal => "renewal",
            DueKind::NoticeDeadline => "notice",
            DueKind::RetentionEnds => "retention",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DueItem {
    pub doc_id: String,
    pub title: String,
    pub doc_type: Option<String>,
    pub kind: DueKind,
    pub date: NaiveDate,
    /// Negative when the date has passed.
    pub days_left: i64,
    /// Reminder offsets (days before) from the document's type.
    pub remind_days: Vec<u32>,
}

/// Past dates stay on the Due list this long (except retention ends, which
/// stay until the user acts).
const KEEP_PAST_DAYS: i64 = 30;

fn date_col(v: Option<String>) -> Option<NaiveDate> {
    v.as_deref().and_then(parse_date)
}

impl DocSpace {
    pub(super) fn ensure_doc(&self, id: &str) -> Result<i64, DocsError> {
        self.conn
            .query_row("SELECT rowid FROM document WHERE id = ?1", [id], |r| {
                r.get(0)
            })
            .optional()?
            .ok_or_else(|| DocsError::NotFound(format!("document {id}")))
    }

    pub fn dates(&self, id: &str) -> Result<DocDates, DocsError> {
        self.ensure_doc(id)?;
        Ok(self.conn.query_row(
            "SELECT doc_date, valid_from, expires_on, renew_on, renew_every_months,
                    notice_period, notice_anchor, retain_until, retain_manual
             FROM document WHERE id = ?1",
            [id],
            |r| {
                Ok(DocDates {
                    doc_date: date_col(r.get(0)?),
                    valid_from: date_col(r.get(1)?),
                    expires_on: date_col(r.get(2)?),
                    renew_on: date_col(r.get(3)?),
                    renew_every_months: r.get(4)?,
                    notice: r
                        .get::<_, Option<String>>(5)?
                        .as_deref()
                        .and_then(Notice::parse),
                    notice_anchor: r
                        .get::<_, Option<String>>(6)?
                        .as_deref()
                        .and_then(Anchor::parse),
                    retain_until: date_col(r.get(7)?),
                    retain_manual: r.get::<_, i64>(8)? != 0,
                })
            },
        )?)
    }

    /// Store all date fields, then recompute the retention end from the type
    /// unless the user set it.
    pub fn set_dates(&mut self, id: &str, d: &DocDates) -> Result<(), DocsError> {
        self.begin()?;
        self.ensure_doc(id)?;
        self.conn.execute(
            "UPDATE document SET doc_date = ?1, valid_from = ?2, expires_on = ?3, renew_on = ?4,
                 renew_every_months = ?5, notice_period = ?6, notice_anchor = ?7,
                 retain_until = ?8, retain_manual = ?9
             WHERE id = ?10",
            params![
                d.doc_date.map(iso),
                d.valid_from.map(iso),
                d.expires_on.map(iso),
                d.renew_on.map(iso),
                d.renew_every_months,
                d.notice.map(|n| n.to_string()),
                d.notice_anchor.map(|a| a.as_str()),
                d.retain_until.map(iso),
                d.retain_manual,
                id
            ],
        )?;
        self.recompute_retention(id)?;
        self.audit("dates", Some(id), true, "")?;
        self.save()
    }

    pub fn update_meta(&mut self, id: &str, u: &MetaUpdate) -> Result<(), DocsError> {
        self.begin()?;
        let rowid = self.ensure_doc(id)?;
        if let Some(t) = &u.title {
            self.conn.execute(
                "UPDATE document SET title = ?1 WHERE id = ?2",
                params![t, id],
            )?;
        }
        if let Some(t) = &u.doc_type {
            self.conn.execute(
                "UPDATE document SET doc_type = ?1 WHERE id = ?2",
                params![t, id],
            )?;
        }
        if let Some(t) = &u.issuer {
            self.conn.execute(
                "UPDATE document SET issuer = ?1 WHERE id = ?2",
                params![t, id],
            )?;
        }
        if let Some(t) = &u.owner {
            self.conn.execute(
                "UPDATE document SET owner = ?1 WHERE id = ?2",
                params![t, id],
            )?;
        }
        if let Some(t) = &u.notes {
            self.conn.execute(
                "UPDATE document SET notes = ?1 WHERE id = ?2",
                params![t, id],
            )?;
        }
        if let Some(tags) = &u.tags {
            self.conn
                .execute("DELETE FROM tag WHERE doc_id = ?1", [id])?;
            for t in tags {
                self.conn.execute(
                    "INSERT OR IGNORE INTO tag(doc_id, tag) VALUES (?1, ?2)",
                    params![id, t],
                )?;
            }
        }
        // Keep the search index in step.
        let (title, issuer, notes): (String, Option<String>, String) = self.conn.query_row(
            "SELECT title, issuer, notes FROM document WHERE id = ?1",
            [id],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
        )?;
        let tags: Vec<String> = {
            let mut st = self
                .conn
                .prepare("SELECT tag FROM tag WHERE doc_id = ?1 ORDER BY tag")?;
            let rows = st.query_map([id], |r| r.get::<_, String>(0))?;
            rows.collect::<Result<_, _>>()?
        };
        self.conn.execute(
            "UPDATE document_fts SET title = ?1, issuer = ?2, notes = ?3, tags = ?4 WHERE rowid = ?5",
            params![title, issuer.unwrap_or_default(), notes, tags.join(" "), rowid],
        )?;
        self.recompute_retention(id)?;
        self.audit("metadata", Some(id), true, "")?;
        self.save()
    }

    /// `retain_until` from the type's rule, counted from the document date
    /// (or the day it was added). Left alone when the user set it.
    fn recompute_retention(&self, id: &str) -> Result<(), DocsError> {
        let (doc_type, doc_date, added, manual): (Option<String>, Option<String>, String, i64) =
            self.conn.query_row(
                "SELECT doc_type, doc_date, added_at, retain_manual FROM document WHERE id = ?1",
                [id],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)),
            )?;
        if manual != 0 {
            return Ok(());
        }
        let rules = Rules::built_in()?;
        let base = date_col(doc_date).or_else(|| parse_date(added.get(..10).unwrap_or("")));
        let until = doc_type
            .as_deref()
            .and_then(|t| rules.doc_type(t))
            .and_then(|t| t.retention.as_ref())
            .zip(base)
            .and_then(|(r, b)| retain_until(b, r.years, r.from));
        self.conn.execute(
            "UPDATE document SET retain_until = ?1 WHERE id = ?2",
            params![until.map(iso), id],
        )?;
        Ok(())
    }

    /// Everything dated from 30 days ago up to `horizon_days` ahead, plus
    /// every passed retention end, sorted by date.
    pub fn due(&mut self, today: NaiveDate, horizon_days: i64) -> Result<Vec<DueItem>, DocsError> {
        self.begin()?;
        let rules = Rules::built_in()?;
        let rows: Vec<(String, String, Option<String>)> = {
            let mut st = self
                .conn
                .prepare("SELECT id, title, doc_type FROM document ORDER BY rowid")?;
            let rows = st.query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))?;
            rows.collect::<Result<_, _>>()?
        };
        let mut out = Vec::new();
        for (id, title, doc_type) in rows {
            let d = self.dates(&id)?;
            let remind = doc_type
                .as_deref()
                .and_then(|t| rules.doc_type(t))
                .map(|t| t.reminder_days())
                .unwrap_or_else(|| vec![30, 7]);
            let mut push = |kind: DueKind, date: NaiveDate| {
                out.push(DueItem {
                    doc_id: id.clone(),
                    title: title.clone(),
                    doc_type: doc_type.clone(),
                    kind,
                    date,
                    days_left: (date - today).num_days(),
                    remind_days: remind.clone(),
                })
            };
            let every = d.renew_every_months.unwrap_or(0);
            let renewal = d.renew_on.and_then(|r| next_renewal(r, every, today));
            if let Some(e) = d.expires_on {
                push(DueKind::Expires, e);
            }
            if let Some(r) = renewal {
                push(DueKind::Renewal, r);
            }
            if let Some(n) = d.notice {
                let anchor = match d.notice_anchor.unwrap_or(Anchor::Expires) {
                    Anchor::Renew => renewal,
                    Anchor::Expires => d.expires_on,
                };
                if let Some(a) = anchor {
                    let mut deadline = n.before(a);
                    // A yearly contract whose notice day has passed: show
                    // the next year's notice day instead.
                    if every > 0 && deadline.is_some_and(|dl| dl < today) {
                        if let Some(r0) = d.renew_on {
                            let next_anchor = a
                                .succ_opt()
                                .and_then(|after| next_renewal(r0, every, after));
                            deadline = next_anchor.and_then(|na| n.before(na));
                        }
                    }
                    if let Some(dl) = deadline {
                        push(DueKind::NoticeDeadline, dl);
                    }
                }
            }
            if let Some(r) = d.retain_until {
                push(DueKind::RetentionEnds, r);
            }
        }
        out.retain(|i| {
            i.days_left <= horizon_days
                && (i.kind == DueKind::RetentionEnds || i.days_left >= -KEEP_PAST_DAYS)
        });
        out.sort_by(|a, b| a.date.cmp(&b.date).then(a.title.cmp(&b.title)));
        Ok(out)
    }

    /// Items whose reminder is due today: within the type's largest reminder
    /// offset, or passed within the last 7 days (not retention ends).
    pub fn reminders(&mut self, today: NaiveDate) -> Result<Vec<DueItem>, DocsError> {
        Ok(self
            .due(today, 366)?
            .into_iter()
            .filter(|i| {
                i.kind != DueKind::RetentionEnds
                    && i.days_left >= -7
                    && i.days_left <= i64::from(i.remind_days.iter().copied().max().unwrap_or(30))
            })
            .collect())
    }

    /// Suggestions from the document's text (run OCR first).
    pub fn suggest(&mut self, id: &str, today: NaiveDate) -> Result<Suggestion, DocsError> {
        let (text, _) = self.text(id)?;
        Ok(suggest(&text, &Rules::built_in()?, today))
    }

    /// Apply a suggestion to the fields that are still empty. Returns the
    /// names of the fields that were set.
    pub fn apply_suggestion(&mut self, id: &str, s: &Suggestion) -> Result<Vec<String>, DocsError> {
        let mut set = Vec::new();
        let (doc_type, issuer): (Option<String>, Option<String>) = self.conn.query_row(
            "SELECT doc_type, issuer FROM document WHERE id = ?1",
            [id],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )?;
        let mut meta = MetaUpdate::default();
        if doc_type.is_none() && s.doc_type.is_some() {
            meta.doc_type = Some(s.doc_type.clone());
            set.push("type".to_string());
        }
        if issuer.is_none() && s.issuer.is_some() {
            meta.issuer = Some(s.issuer.clone());
            set.push("issuer".to_string());
        }
        if !set.is_empty() {
            self.update_meta(id, &meta)?;
        }
        let mut d = self.dates(id)?;
        let before = d.clone();
        macro_rules! fill {
            ($field:ident, $name:expr) => {
                if d.$field.is_none() && s.$field.is_some() {
                    d.$field = s.$field;
                    set.push($name.to_string());
                }
            };
        }
        fill!(doc_date, "doc_date");
        fill!(valid_from, "valid_from");
        fill!(expires_on, "expires_on");
        fill!(renew_on, "renew_on");
        fill!(renew_every_months, "renew_every_months");
        fill!(notice, "notice");
        fill!(notice_anchor, "notice_anchor");
        if d != before {
            self.set_dates(id, &d)?;
        }
        Ok(set)
    }

    /// Calendar file with every Due item in the next `horizon_days` days,
    /// each with an alarm at the type's first reminder offset. Titles are
    /// left out unless `with_titles` (the file is plain text).
    pub fn ics(
        &mut self,
        today: NaiveDate,
        horizon_days: i64,
        with_titles: bool,
    ) -> Result<String, DocsError> {
        let items = self.due(today, horizon_days)?;
        let stamp = chrono::Utc::now().format("%Y%m%dT%H%M%SZ").to_string();
        let mut out = String::from(
            "BEGIN:VCALENDAR\r\nVERSION:2.0\r\nPRODID:-//WikiCraft//Document spaces//EN\r\nCALSCALE:GREGORIAN\r\n",
        );
        for i in items.iter().filter(|i| i.days_left >= 0) {
            let what = if with_titles {
                i.title.clone()
            } else {
                i.doc_type.clone().unwrap_or_else(|| "Dokument".to_string())
            };
            let day = i.date.format("%Y%m%d").to_string();
            let next = i
                .date
                .succ_opt()
                .unwrap_or(i.date)
                .format("%Y%m%d")
                .to_string();
            out.push_str("BEGIN:VEVENT\r\n");
            out.push_str(&format!(
                "UID:{}-{}-{day}@wikicraft\r\n",
                i.doc_id,
                i.kind.key()
            ));
            out.push_str(&format!("DTSTAMP:{stamp}\r\n"));
            out.push_str(&format!(
                "DTSTART;VALUE=DATE:{day}\r\nDTEND;VALUE=DATE:{next}\r\n"
            ));
            out.push_str(&format!(
                "SUMMARY:{}\r\n",
                ics_escape(&format!("{}: {what}", i.kind.label()))
            ));
            if let Some(days) = i.remind_days.iter().copied().max() {
                out.push_str(&format!(
                    "BEGIN:VALARM\r\nACTION:DISPLAY\r\nDESCRIPTION:{}\r\nTRIGGER:-P{days}D\r\nEND:VALARM\r\n",
                    ics_escape(i.kind.label())
                ));
            }
            out.push_str("END:VEVENT\r\n");
        }
        out.push_str("END:VCALENDAR\r\n");
        self.audit(
            "calendar export",
            None,
            true,
            if with_titles {
                "with titles"
            } else {
                "types only"
            },
        )?;
        self.save()?;
        Ok(out)
    }
}

fn ics_escape(s: &str) -> String {
    s.replace('\\', "\\\\")
        .replace(';', "\\;")
        .replace(',', "\\,")
        .replace('\n', "\\n")
}

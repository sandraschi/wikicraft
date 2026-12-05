//! D3 tests: date maths, types and retention, filing suggestions, the Due
//! list, reminders and the calendar export. All data is MOCK.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use chrono::NaiveDate;
use std::path::Path;
use wikicraft_docs::dates::{next_renewal, retain_until, Unit};
use wikicraft_docs::suggest::suggest;
use wikicraft_docs::{
    Anchor, DocDates, DocSpace, DueKind, KdfCost, MetaUpdate, NewDocument, Notice, RetentionFrom,
    Rules, SecretString,
};

fn d(y: i32, m: u32, day: u32) -> NaiveDate {
    NaiveDate::from_ymd_opt(y, m, day).unwrap()
}

fn space(root: &Path) -> DocSpace {
    let (mut s, _) = DocSpace::create(
        root,
        "MOCK",
        "Joe Mocky",
        &SecretString::from("p".to_owned()),
        KdfCost(Some(10)),
    )
    .unwrap();
    s.confirm_recovery().unwrap();
    s
}

const POLIZZE: &str = include_str!("fixtures/polizze.txt");

const MELDEZETTEL: &str = "MELDEZETTEL - MOCK
Familienname: Mockinger
Vorname: Hannes
Geburtsdatum: 14.03.1961
Unterkunft: Währinger Straße 112/7
Anmeldung am: 02.10.2023
Hauptwohnsitz: ja";

const RECHNUNG: &str = "RECHNUNG Nr. 2026-0815 - MOCK
Mockinger Büromöbel GmbH, Grüngasse 3, 8010 Graz
Rechnungsdatum: 17.11.2026
Gesamtbetrag: EUR 741,60
Zahlbar bis 01.12.2026 ohne Abzug";

#[test]
fn notice_periods_count_back_over_month_ends_and_leap_years() {
    let three = Notice::parse("3m").unwrap();
    assert_eq!(three.before(d(2027, 5, 31)), Some(d(2027, 2, 28)));
    assert_eq!(three.before(d(2028, 5, 31)), Some(d(2028, 2, 29)));
    assert_eq!(Notice::parse("3 Monate"), Some(three));
    assert_eq!(
        Notice::parse("6 Wochen").unwrap().before(d(2027, 1, 31)),
        Some(d(2026, 12, 20))
    );
    assert_eq!(Notice::parse("14 Tage").unwrap().unit, Unit::Days);
    assert_eq!(Notice::parse("0m"), None);
    assert_eq!(Notice::parse("bald"), None);
    assert_eq!(three.to_string(), "3m");
}

#[test]
fn retention_and_renewals() {
    assert_eq!(
        retain_until(d(2026, 3, 1), 7, RetentionFrom::EndOfYear),
        Some(d(2033, 12, 31))
    );
    assert_eq!(
        retain_until(d(2026, 12, 31), 7, RetentionFrom::EndOfYear),
        Some(d(2033, 12, 31))
    );
    assert_eq!(
        retain_until(d(2024, 2, 29), 1, RetentionFrom::DocDate),
        Some(d(2025, 2, 28))
    );
    assert_eq!(
        next_renewal(d(2024, 4, 1), 12, d(2026, 12, 5)),
        Some(d(2027, 4, 1))
    );
    assert_eq!(
        next_renewal(d(2024, 4, 1), 12, d(2027, 4, 1)),
        Some(d(2027, 4, 1))
    );
    assert_eq!(
        next_renewal(d(2027, 4, 1), 12, d(2026, 1, 1)),
        Some(d(2027, 4, 1))
    );
    assert_eq!(
        next_renewal(d(2024, 1, 31), 1, d(2024, 3, 1)),
        Some(d(2024, 3, 31))
    );
}

#[test]
fn built_in_rules_load_and_carry_their_notes() {
    let r = Rules::built_in().unwrap();
    assert!(r.types.len() >= 15);
    let er = r.doc_type("eingangsrechnung").unwrap();
    let ret = er.retention.as_ref().unwrap();
    assert_eq!((ret.years, ret.from), (7, RetentionFrom::EndOfYear));
    assert!(ret.note.contains("Steuerberater"));
    assert_eq!(
        r.doc_type("Kaufbeleg / Garantie")
            .unwrap()
            .expires_after_months,
        Some(24)
    );
    assert!(r
        .types
        .iter()
        .all(|t| t.flavour == "personal" || t.flavour == "business"));
}

#[test]
fn suggestions_from_a_policy() {
    let s = suggest(POLIZZE, &Rules::built_in().unwrap(), d(2026, 12, 5));
    assert_eq!(s.doc_type.as_deref(), Some("Versicherungspolizze"));
    assert_eq!(s.valid_from, Some(d(2024, 4, 1)));
    assert_eq!(s.expires_on, Some(d(2027, 3, 31)));
    assert_eq!(s.renew_on, Some(d(2027, 4, 1)));
    assert_eq!(s.renew_every_months, Some(12));
    assert_eq!(s.notice, Notice::parse("3m"));
    assert_eq!(s.notice_anchor, Some(Anchor::Renew));
    assert!(
        s.evidence.iter().any(|e| e.contains("Gültig bis")),
        "{:?}",
        s.evidence
    );
}

#[test]
fn suggestions_skip_birth_dates_and_read_invoices() {
    let rules = Rules::built_in().unwrap();
    let m = suggest(MELDEZETTEL, &rules, d(2026, 12, 5));
    assert_eq!(m.doc_type.as_deref(), Some("Meldezettel"));
    assert_eq!(
        m.doc_date,
        Some(d(2023, 10, 2)),
        "must not take the birth date"
    );
    let r = suggest(RECHNUNG, &rules, d(2026, 12, 5));
    assert_eq!(r.doc_type.as_deref(), Some("Rechnung"));
    assert_eq!(r.doc_date, Some(d(2026, 11, 17)));
    assert_eq!(r.expires_on, Some(d(2026, 12, 1)));
    // Nothing useful in random text.
    assert!(suggest("Liebe Grüße aus Wien", &rules, d(2026, 12, 5)).is_empty());
}

#[test]
fn suggestions_survive_ocr_that_lost_umlauts() {
    let ocr = "HAUSHALTSVERSICHERUNG MOCK\nPolizzennummer: HV-1\nHauptfalligkeit: 01.04. jahrlich\nKundigungsfrist: 3 Monate vor Ablauf\nGultig bis: 31:03.2027";
    let s = suggest(ocr, &Rules::built_in().unwrap(), d(2026, 12, 5));
    assert_eq!(s.doc_type.as_deref(), Some("Versicherungspolizze"));
    assert_eq!(s.renew_on, Some(d(2027, 4, 1)));
    assert_eq!(s.notice, Notice::parse("3m"));
    assert_eq!(s.expires_on, Some(d(2027, 3, 31)), "colon read for a dot");
}

fn policy_space(root: &Path) -> (DocSpace, String) {
    let mut s = space(root);
    let id = s
        .import_bytes(
            "polizze.png",
            b"MOCK policy scan",
            &NewDocument::titled("Haushalt MOCK"),
        )
        .unwrap()
        .id;
    s.set_text_manual(&id, POLIZZE).unwrap();
    let sug = s.suggest(&id, d(2026, 12, 5)).unwrap();
    let set = s.apply_suggestion(&id, &sug).unwrap();
    assert!(
        set.contains(&"type".to_string()) && set.contains(&"notice".to_string()),
        "{set:?}"
    );
    (s, id)
}

#[test]
fn due_list_reminders_and_the_yearly_notice_day() {
    let dir = tempfile::tempdir().unwrap();
    let (mut s, id) = policy_space(&dir.path().join("s"));

    let due = s.due(d(2026, 12, 5), 365).unwrap();
    let find = |k: DueKind| due.iter().find(|i| i.kind == k).map(|i| i.date);
    assert_eq!(find(DueKind::NoticeDeadline), Some(d(2027, 1, 1)));
    assert_eq!(find(DueKind::Expires), Some(d(2027, 3, 31)));
    assert_eq!(find(DueKind::Renewal), Some(d(2027, 4, 1)));
    assert!(
        due.windows(2).all(|w| w[0].date <= w[1].date),
        "sorted by date"
    );
    assert!(due.iter().all(|i| i.doc_id == id));

    // Policy reminders are 60 and 14 days: on 5 Dec only the notice day (27 days away) is due.
    let rem = s.reminders(d(2026, 12, 5)).unwrap();
    assert_eq!(rem.len(), 1);
    assert_eq!(rem[0].kind, DueKind::NoticeDeadline);
    assert_eq!(rem[0].days_left, 27);
    assert_eq!(rem[0].remind_days, vec![60, 14]);

    // After this year's notice day has passed, the next year's is shown.
    let later = s.due(d(2027, 2, 1), 400).unwrap();
    let notice = later
        .iter()
        .find(|i| i.kind == DueKind::NoticeDeadline)
        .unwrap();
    assert_eq!(notice.date, d(2028, 1, 1));
}

#[test]
fn retention_is_computed_reported_and_never_deletes() {
    let dir = tempfile::tempdir().unwrap();
    let mut s = space(&dir.path().join("s"));
    let id = s
        .import_bytes(
            "er.pdf",
            b"MOCK invoice",
            &NewDocument::titled("Eingangsrechnung MOCK"),
        )
        .unwrap()
        .id;
    let dates = DocDates {
        doc_date: Some(d(2026, 11, 17)),
        ..DocDates::default()
    };
    s.set_dates(&id, &dates).unwrap();
    assert_eq!(s.dates(&id).unwrap().retain_until, None, "no type, no rule");
    s.update_meta(
        &id,
        &MetaUpdate {
            doc_type: Some(Some("Eingangsrechnung".into())),
            ..MetaUpdate::default()
        },
    )
    .unwrap();
    assert_eq!(s.dates(&id).unwrap().retain_until, Some(d(2033, 12, 31)));

    // In 2034 the document is reported as destroyable, and nothing is deleted.
    let due = s.due(d(2034, 1, 15), 30).unwrap();
    let r = due
        .iter()
        .find(|i| i.kind == DueKind::RetentionEnds)
        .unwrap();
    assert!(r.days_left < 0);
    assert_eq!(s.list().unwrap().len(), 1);
    assert_eq!(s.original(&id).unwrap(), b"MOCK invoice");

    // A retention date set by hand survives a type change.
    let mut manual = s.dates(&id).unwrap();
    manual.retain_until = Some(d(2040, 12, 31));
    manual.retain_manual = true;
    s.set_dates(&id, &manual).unwrap();
    s.update_meta(
        &id,
        &MetaUpdate {
            doc_type: Some(Some("Sonstiges".into())),
            ..MetaUpdate::default()
        },
    )
    .unwrap();
    assert_eq!(s.dates(&id).unwrap().retain_until, Some(d(2040, 12, 31)));
    // Without the manual flag, a type without a rule clears it.
    manual.retain_manual = false;
    s.set_dates(&id, &manual).unwrap();
    assert_eq!(s.dates(&id).unwrap().retain_until, None);
}

#[test]
fn metadata_changes_reach_the_search_index() {
    let dir = tempfile::tempdir().unwrap();
    let mut s = space(&dir.path().join("s"));
    let id = s
        .import_bytes("x.pdf", b"MOCK", &NewDocument::titled("Erstes"))
        .unwrap()
        .id;
    s.update_meta(
        &id,
        &MetaUpdate {
            title: Some("Mietvertrag Grüngasse".into()),
            issuer: Some(Some("Mock Hausverwaltung".into())),
            tags: Some(vec!["wohnung".into()]),
            ..MetaUpdate::default()
        },
    )
    .unwrap();
    assert_eq!(s.search("Grungasse").unwrap(), vec![id.clone()]);
    assert_eq!(s.search("Hausverwaltung").unwrap(), vec![id.clone()]);
    assert_eq!(s.search("wohnung").unwrap(), vec![id]);
    assert!(s.search("Erstes").unwrap().is_empty());
}

#[test]
fn calendar_export_hides_titles_unless_asked() {
    let dir = tempfile::tempdir().unwrap();
    let (mut s, _id) = policy_space(&dir.path().join("s"));
    let ics = s.ics(d(2026, 12, 5), 365, false).unwrap();
    assert!(ics.starts_with("BEGIN:VCALENDAR\r\n") && ics.ends_with("END:VCALENDAR\r\n"));
    assert_eq!(ics.matches("BEGIN:VEVENT").count(), 3);
    assert!(ics.contains("DTSTART;VALUE=DATE:20270101"));
    assert!(ics.contains("TRIGGER:-P60D"));
    assert!(!ics.contains("Haushalt MOCK"), "title leaked");
    assert!(ics.contains("Versicherungspolizze"));
    let with = s.ics(d(2026, 12, 5), 365, true).unwrap();
    assert!(with.contains("Haushalt MOCK"));
    let log = s.audit_log().unwrap();
    assert_eq!(
        log.iter().filter(|e| e.action == "calendar export").count(),
        2
    );
}

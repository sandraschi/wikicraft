//! D6 tests: flavour, staff members leaving, retention list, Steuerberater
//! export. All data is MOCK (Joe Mocky, Hannes Mockinger).
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use chrono::NaiveDate;
use std::path::Path;
use wikicraft_docs::{
    DocDates, DocSpace, DocsError, DueKind, Flavour, KdfCost, MetaUpdate, NewDocument,
    SecretString, SpaceInfo,
};

const FAST: KdfCost = KdfCost(Some(10));

fn d(y: i32, m: u32, day: u32) -> NaiveDate {
    NaiveDate::from_ymd_opt(y, m, day).unwrap()
}

fn pass(s: &str) -> SecretString {
    SecretString::from(s.to_owned())
}

fn space(root: &Path) -> DocSpace {
    let (mut s, _) = DocSpace::create(root, "MOCK Firma", "Joe Mocky", &pass("joe"), FAST).unwrap();
    s.confirm_recovery().unwrap();
    s
}

fn add(s: &mut DocSpace, name: &str, title: &str, doc_type: &str, date: NaiveDate) -> String {
    let id = s
        .import_bytes(
            name,
            format!("MOCK bytes of {title}").as_bytes(),
            &NewDocument::titled(title),
        )
        .unwrap()
        .id;
    s.update_meta(
        &id,
        &MetaUpdate {
            doc_type: Some(Some(doc_type.into())),
            ..MetaUpdate::default()
        },
    )
    .unwrap();
    s.set_dates(
        &id,
        &DocDates {
            doc_date: Some(date),
            ..DocDates::default()
        },
    )
    .unwrap();
    id
}

#[test]
fn flavour_round_trips_and_old_spaces_are_personal() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("s");
    let mut s = space(&root);
    assert_eq!(s.flavour(), Flavour::Personal);
    s.set_flavour(Flavour::Business).unwrap();
    s.lock().unwrap();
    assert_eq!(SpaceInfo::load(&root).unwrap().flavour, "business");
    // A docspace.toml from before D6 has no flavour line.
    let toml = std::fs::read_to_string(root.join("docspace.toml")).unwrap();
    let old: String = toml
        .lines()
        .filter(|l| !l.starts_with("flavour"))
        .collect::<Vec<_>>()
        .join("\n");
    std::fs::write(root.join("docspace.toml"), old).unwrap();
    assert_eq!(SpaceInfo::load(&root).unwrap().flavour, "personal");
    let s = DocSpace::unlock(&root, "joe-mocky", &pass("joe")).unwrap();
    assert_eq!(s.flavour(), Flavour::Personal);
}

#[test]
fn a_member_who_leaves_can_no_longer_read_anything() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("s");
    let mut s = space(&root);
    let id = add(
        &mut s,
        "r.pdf",
        "Rechnung MOCK",
        "Eingangsrechnung",
        d(2026, 3, 1),
    );
    let hannes_sheet = s
        .add_member("Hannes Mockinger", &pass("hannes"), FAST)
        .unwrap();
    s.lock().unwrap();
    // Before: Hannes can read.
    let h = DocSpace::unlock(&root, "hannes-mockinger", &pass("hannes")).unwrap();
    h.lock().unwrap();

    let mut s = DocSpace::unlock(&root, "joe-mocky", &pass("joe")).unwrap();
    assert!(
        matches!(s.remove_member("joe-mocky"), Err(DocsError::Config(_))),
        "not yourself"
    );
    assert!(matches!(
        s.remove_member("nobody"),
        Err(DocsError::NotFound(_))
    ));
    s.remove_member("hannes-mockinger").unwrap();
    assert_eq!(s.original(&id).unwrap(), b"MOCK bytes of Rechnung MOCK");
    s.lock().unwrap();

    assert!(!root
        .join("identities")
        .join("hannes-mockinger.age")
        .exists());
    assert!(DocSpace::unlock(&root, "hannes-mockinger", &pass("hannes")).is_err());
    // Even his recovery key opens nothing: not a member, and no file decrypts with it.
    assert!(DocSpace::unlock_with_recovery(&root, hannes_sheet.identity_text()).is_err());
    let old_key = wikicraft_docs::keys::parse_identity(hannes_sheet.identity_text()).unwrap();
    for entry in std::fs::read_dir(root.join("blobs")).unwrap() {
        let bytes = std::fs::read(entry.unwrap().path()).unwrap();
        assert!(wikicraft_docs::keys::decrypt_with(&old_key, &bytes).is_err());
    }
    let db = std::fs::read(root.join("db.age")).unwrap();
    assert!(wikicraft_docs::keys::decrypt_with(&old_key, &db).is_err());

    // The last member is always the one who unlocked: removing them is refused.
    let mut s = DocSpace::unlock(&root, "joe-mocky", &pass("joe")).unwrap();
    assert_eq!(s.info().members.len(), 1);
    assert!(s.remove_member("joe-mocky").is_err());
    let log = s.audit_log().unwrap();
    assert!(log
        .iter()
        .any(|e| e.action == "member removed" && e.detail == "hannes-mockinger"));
}

#[test]
fn retention_list_shows_ends_ahead_and_passed() {
    let dir = tempfile::tempdir().unwrap();
    let mut s = space(&dir.path().join("s"));
    let old = add(
        &mut s,
        "a.pdf",
        "Alt MOCK",
        "Eingangsrechnung",
        d(2018, 5, 1),
    );
    let new = add(
        &mut s,
        "b.pdf",
        "Neu MOCK",
        "Eingangsrechnung",
        d(2026, 5, 1),
    );
    add(&mut s, "c.pdf", "Privat MOCK", "Meldezettel", d(2018, 5, 1));
    // 2018 + 7 = end of 2025: passed on 2026-12-06. 2026 + 7 = end of 2033.
    let today = d(2026, 12, 6);
    let r = s.retention(today, 30).unwrap();
    assert_eq!(r.len(), 1);
    assert_eq!(r[0].doc_id, old);
    assert_eq!(r[0].kind, DueKind::RetentionEnds);
    assert!(r[0].days_left < 0);
    let far = s.retention(today, 3000).unwrap();
    assert!(far.iter().any(|i| i.doc_id == new));
    assert_eq!(far.len(), 2, "the Meldezettel has no retention rule");
    assert!(s.summary(&old).unwrap().is_some() && s.summary("nope").unwrap().is_none());
}

#[test]
fn steuerberater_export_takes_one_year_and_never_overwrites() {
    let dir = tempfile::tempdir().unwrap();
    let mut s = space(&dir.path().join("s"));
    let a = add(
        &mut s,
        "a.pdf",
        "Büromöbel: Stuhl/Tisch",
        "Eingangsrechnung",
        d(2025, 3, 1),
    );
    add(
        &mut s,
        "b.png",
        "Strom MOCK",
        "Eingangsrechnung",
        d(2025, 11, 20),
    );
    add(
        &mut s,
        "c.pdf",
        "Ausgang MOCK",
        "Ausgangsrechnung",
        d(2025, 7, 7),
    );
    add(
        &mut s,
        "d.pdf",
        "Nächstes Jahr",
        "Eingangsrechnung",
        d(2026, 1, 2),
    );

    let out = dir.path().join("fuer-steuerberater");
    let only_in = vec!["Eingangsrechnung".to_string()];
    let rep = s.export_year(2025, Some(&only_in), &out).unwrap();
    assert_eq!(rep.files.len(), 2);
    assert!(rep.dir.ends_with("2025"));
    let first = rep
        .files
        .iter()
        .find(|p| p.to_string_lossy().contains("2025-03-01"))
        .unwrap();
    assert_eq!(
        first.file_name().unwrap().to_string_lossy(),
        "2025-03-01_Büromöbel- Stuhl-Tisch.pdf"
    );
    assert_eq!(std::fs::read(first).unwrap(), s.original(&a).unwrap());
    assert!(first.parent().unwrap().ends_with("Eingangsrechnung"));

    let csv = std::fs::read_to_string(&rep.index).unwrap();
    assert!(csv.starts_with('\u{feff}'));
    assert!(csv.contains("Datum;Typ;Titel;Aussteller;Datei;Aufbewahren bis;ID\r\n"));
    assert!(csv.contains("2025-03-01;Eingangsrechnung;Büromöbel: Stuhl/Tisch;"));
    assert!(csv.contains("2032-12-31"), "retention column");
    assert_eq!(csv.lines().count(), 3);

    // Every type, a second time: nothing is overwritten.
    let again = s.export_year(2025, None, &out).unwrap();
    assert_eq!(again.files.len(), 3);
    assert!(again.files.iter().all(|p| !rep.files.contains(p)));
    assert_ne!(again.index, rep.index);
    let audited = s
        .audit_log()
        .unwrap()
        .iter()
        .filter(|e| e.action == "export (Steuerberater)")
        .count();
    assert_eq!(audited, 5);
}

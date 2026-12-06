//! D1 tests for document spaces. All data is MOCK (Joe Mocky, Hannes Mockinger).
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::path::Path;
use wikicraft_docs::{is_document_space, DocSpace, DocsError, KdfCost, NewDocument, SecretString};

/// Low scrypt cost so the tests run in milliseconds, not seconds.
const FAST: KdfCost = KdfCost(Some(10));
/// Text that must never appear in any file of a space.
const MARKER: &str = "MOCK-Kuendigungsfrist-Waehringer-Strasse-7f3a";

fn pass(s: &str) -> SecretString {
    SecretString::from(s.to_owned())
}

fn new_space(root: &Path) -> DocSpace {
    let (mut space, _sheet) = DocSpace::create(
        root,
        "MOCK Haushalt",
        "Joe Mocky",
        &pass("mock pass 1"),
        FAST,
    )
    .unwrap();
    space.confirm_recovery().unwrap();
    space
}

fn mock_doc() -> Vec<u8> {
    format!("%PDF-1.4 MOCK Meldezettel Hannes Mockinger {MARKER} Österreich").into_bytes()
}

fn all_files(root: &Path) -> Vec<std::path::PathBuf> {
    let mut out = Vec::new();
    let mut stack = vec![root.to_path_buf()];
    while let Some(dir) = stack.pop() {
        for e in std::fs::read_dir(&dir).unwrap() {
            let p = e.unwrap().path();
            if p.is_dir() {
                stack.push(p);
            } else {
                out.push(p);
            }
        }
    }
    out
}

fn contains(hay: &[u8], needle: &[u8]) -> bool {
    hay.windows(needle.len()).any(|w| w == needle)
}

#[test]
fn import_lock_unlock_returns_identical_original() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("space");
    let mut space = new_space(&root);
    let doc = mock_doc();
    let out = space
        .import_bytes(
            "meldezettel.pdf",
            &doc,
            &NewDocument::titled("Meldezettel MOCK"),
        )
        .unwrap();
    assert!(out.duplicate_of.is_none());
    space.lock().unwrap();

    let mut space = DocSpace::unlock(&root, "joe-mocky", &pass("mock pass 1")).unwrap();
    assert_eq!(space.original(&out.id).unwrap(), doc);
    let list = space.list().unwrap();
    assert_eq!(list.len(), 1);
    assert_eq!(list[0].title, "Meldezettel MOCK");
    assert_eq!(list[0].mime, "application/pdf");
    assert!(list[0].inbox);
}

#[test]
fn no_plaintext_on_disk() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("space");
    let mut space = new_space(&root);
    let meta = NewDocument {
        title: format!("Polizze {MARKER}"),
        issuer: Some(format!("Mock Versicherung {MARKER}")),
        notes: format!("Notiz {MARKER}"),
        tags: vec![MARKER.to_string()],
        ..NewDocument::default()
    };
    space
        .import_bytes(&format!("{MARKER}.pdf"), &mock_doc(), &meta)
        .unwrap();
    space.lock().unwrap();
    // The scanner itself works: it finds the marker in plaintext.
    assert!(contains(&mock_doc(), MARKER.as_bytes()));
    let files = all_files(&root);
    assert!(
        files.len() >= 4,
        "expected settings, identity, db and a blob: {files:?}"
    );
    for f in files {
        let bytes = std::fs::read(&f).unwrap();
        assert!(
            !contains(&bytes, MARKER.as_bytes()),
            "plaintext in {}",
            f.display()
        );
        assert!(
            !contains(&bytes, b"Mockinger"),
            "plaintext in {}",
            f.display()
        );
        assert!(
            !contains(&bytes, b"AGE-SECRET-KEY"),
            "private key in {}",
            f.display()
        );
    }
}

#[test]
fn wrong_passphrase_and_unknown_member_fail_cleanly() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("space");
    new_space(&root).lock().unwrap();
    assert!(matches!(
        DocSpace::unlock(&root, "joe-mocky", &pass("wrong")),
        Err(DocsError::WrongPassphrase)
    ));
    assert!(matches!(
        DocSpace::unlock(&root, "nobody", &pass("mock pass 1")),
        Err(DocsError::NotFound(_))
    ));
    assert!(matches!(
        DocSpace::unlock(&dir.path().join("elsewhere"), "joe-mocky", &pass("x")),
        Err(DocsError::NotASpace(_))
    ));
}

#[test]
fn interrupted_save_leaves_the_previous_database_usable() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("space");
    let mut space = new_space(&root);
    let id = space
        .import_bytes("a.pdf", &mock_doc(), &NewDocument::titled("A"))
        .unwrap()
        .id;
    space.lock().unwrap();
    // A crash during the next save leaves a half-written temp file behind.
    std::fs::write(root.join("db.age.tmp"), b"half written garbage").unwrap();
    let mut space = DocSpace::unlock(&root, "joe-mocky", &pass("mock pass 1")).unwrap();
    assert_eq!(space.original(&id).unwrap(), mock_doc());
    // The next save replaces the stale temp file.
    space.save().unwrap();
    assert!(!root.join("db.age.tmp").exists());
}

#[test]
fn recovery_sheet_unlocks_and_resets_the_passphrase() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("space");
    let (mut space, sheet) = DocSpace::create(
        &root,
        "MOCK Haushalt",
        "Joe Mocky",
        &pass("forgotten"),
        FAST,
    )
    .unwrap();
    space.confirm_recovery().unwrap();
    let id = space
        .import_bytes("p.pdf", &mock_doc(), &NewDocument::titled("Polizze"))
        .unwrap()
        .id;
    space.lock().unwrap();

    assert!(sheet.identity_text().starts_with("AGE-SECRET-KEY-PQ-"));
    assert!(sheet.qr_svg().unwrap().contains("<svg"));
    let html = sheet.to_html().unwrap();
    assert!(html.contains(sheet.identity_text()) && html.contains("MOCK Haushalt"));
    assert!(
        !format!("{sheet:?}").contains(sheet.identity_text()),
        "Debug leaks the key"
    );

    let mut space = DocSpace::unlock_with_recovery(&root, sheet.identity_text()).unwrap();
    assert_eq!(space.original(&id).unwrap(), mock_doc());
    space.set_passphrase(&pass("new pass"), FAST).unwrap();
    space.lock().unwrap();
    assert!(DocSpace::unlock(&root, "joe-mocky", &pass("forgotten")).is_err());
    assert!(DocSpace::unlock(&root, "joe-mocky", &pass("new pass")).is_ok());

    let other = age::pq::Identity::generate();
    use age::secrecy::ExposeSecret;
    assert!(matches!(
        DocSpace::unlock_with_recovery(&root, other.to_string().expose_secret()),
        Err(DocsError::WrongRecoveryKey)
    ));
}

#[test]
fn no_documents_before_the_recovery_sheet_is_confirmed() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("space");
    let (mut space, _sheet) =
        DocSpace::create(&root, "MOCK", "Joe Mocky", &pass("p"), FAST).unwrap();
    assert!(matches!(
        space.import_bytes("a.pdf", &mock_doc(), &NewDocument::titled("A")),
        Err(DocsError::RecoveryNotConfirmed)
    ));
    space.confirm_recovery().unwrap();
    assert!(space.info().recovery_confirmed);
    assert!(space
        .import_bytes("a.pdf", &mock_doc(), &NewDocument::titled("A"))
        .is_ok());
}

#[test]
fn creating_over_an_existing_space_is_refused() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("space");
    new_space(&root).lock().unwrap();
    assert!(matches!(
        DocSpace::create(&root, "again", "Hannes Mockinger", &pass("p"), FAST),
        Err(DocsError::Exists(_))
    ));
}

#[test]
fn duplicates_are_detected_but_still_kept() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("space");
    let mut space = new_space(&root);
    let a = space
        .import_bytes("a.pdf", &mock_doc(), &NewDocument::titled("A"))
        .unwrap();
    let b = space
        .import_bytes("b.pdf", &mock_doc(), &NewDocument::titled("B"))
        .unwrap();
    assert_eq!(b.duplicate_of.as_deref(), Some(a.id.as_str()));
    assert_eq!(space.list().unwrap().len(), 2);
}

#[test]
fn a_second_member_reads_everything_and_an_outsider_reads_nothing() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("space");
    let mut space = new_space(&root);
    let id = space
        .import_bytes("r.pdf", &mock_doc(), &NewDocument::titled("Rechnung"))
        .unwrap()
        .id;
    let sheet = space
        .add_member("Hannes Mockinger", &pass("hannes"), FAST)
        .unwrap();
    assert_eq!(sheet.member, "Hannes Mockinger");
    space.lock().unwrap();

    let mut h = DocSpace::unlock(&root, "hannes-mockinger", &pass("hannes")).unwrap();
    assert_eq!(h.original(&id).unwrap(), mock_doc());
    assert_eq!(h.info().members.len(), 2);
    h.lock().unwrap();
    let mut j = DocSpace::unlock(&root, "joe-mocky", &pass("mock pass 1")).unwrap();
    assert_eq!(j.original(&id).unwrap(), mock_doc());
    j.lock().unwrap();

    // Someone else's space key cannot open this space's files.
    let other = dir.path().join("other");
    let (o, other_sheet) =
        DocSpace::create(&other, "Other", "Joe Mocky", &pass("o"), FAST).unwrap();
    o.lock().unwrap();
    assert!(DocSpace::unlock_with_recovery(&root, other_sheet.identity_text()).is_err());
}

#[test]
fn import_file_leaves_the_source_untouched() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("space");
    let src = dir.path().join("scan.png");
    std::fs::write(&src, b"\x89PNG MOCK scan bytes").unwrap();
    let before = std::fs::read(&src).unwrap();
    let mtime = std::fs::metadata(&src).unwrap().modified().unwrap();
    let mut space = new_space(&root);
    let out = space.import_file(&src, &NewDocument::default()).unwrap();
    assert_eq!(std::fs::read(&src).unwrap(), before);
    assert_eq!(std::fs::metadata(&src).unwrap().modified().unwrap(), mtime);
    let list = space.list().unwrap();
    assert_eq!(list[0].title, "scan.png");
    assert_eq!(list[0].mime, "image/png");
    assert_eq!(space.original(&out.id).unwrap(), before);
}

#[test]
fn export_writes_a_plaintext_copy_and_is_audited() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("space");
    let mut space = new_space(&root);
    let id = space
        .import_bytes("polizze.pdf", &mock_doc(), &NewDocument::titled("Polizze"))
        .unwrap()
        .id;
    let out_dir = dir.path().join("export");
    let first = space.export(&id, &out_dir).unwrap();
    let second = space.export(&id, &out_dir).unwrap();
    assert_ne!(first, second, "export must not overwrite");
    assert_eq!(std::fs::read(&first).unwrap(), mock_doc());
    let log = space.audit_log().unwrap();
    let exports = log
        .iter()
        .filter(|e| e.action.starts_with("export"))
        .count();
    assert_eq!(exports, 2);
    assert!(log
        .iter()
        .any(|e| e.action == "import" && e.doc_id.as_deref() == Some(id.as_str())));
    assert!(log.iter().all(|e| e.actor == "joe-mocky"));
}

#[test]
fn search_ignores_umlauts_lost_by_ocr() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("space");
    let mut space = new_space(&root);
    let meta = NewDocument {
        title: "Meldezettel Währinger Straße".into(),
        issuer: Some("Magistrat Wien".into()),
        tags: vec!["wohnsitz".into()],
        ..NewDocument::default()
    };
    let id = space.import_bytes("m.pdf", &mock_doc(), &meta).unwrap().id;
    assert_eq!(space.search("Wahringer").unwrap(), vec![id.clone()]);
    assert_eq!(space.search("Währinger").unwrap(), vec![id.clone()]);
    assert_eq!(space.search("wohnsitz").unwrap(), vec![id]);
    assert!(space.search("Polizze").unwrap().is_empty());
}

#[test]
fn document_spaces_are_never_publishable() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("space");
    new_space(&root).lock().unwrap();
    assert!(is_document_space(&root));
    assert!(is_document_space(&root.join("blobs")));
    assert!(is_document_space(&root.join("blobs").join("anything.age")));
    assert!(!is_document_space(dir.path()));
    // A folder with an unrelated docspace.toml is not a space.
    let fake = dir.path().join("fake");
    std::fs::create_dir_all(&fake).unwrap();
    std::fs::write(fake.join("docspace.toml"), "kind = \"something-else\"\n").unwrap();
    assert!(!is_document_space(&fake));
}

/// The real passphrase cost (age's default scrypt work factor), end to end.
#[test]
fn default_passphrase_cost_unlocks() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("space");
    let (space, _sheet) = DocSpace::create(
        &root,
        "MOCK",
        "Joe Mocky",
        &pass("real cost"),
        KdfCost::default(),
    )
    .unwrap();
    space.lock().unwrap();
    let t = std::time::Instant::now();
    let space = DocSpace::unlock(&root, "joe-mocky", &pass("real cost")).unwrap();
    eprintln!("unlock at default cost: {} ms", t.elapsed().as_millis());
    space.lock().unwrap();
}

#[test]
fn settings_file_holds_no_secrets() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("space");
    let (space, sheet) = DocSpace::create(&root, "MOCK", "Joe Mocky", &pass("p"), FAST).unwrap();
    let toml = std::fs::read_to_string(root.join("docspace.toml")).unwrap();
    assert!(!toml.contains(sheet.identity_text()));
    assert!(toml.contains("recipient"));
    assert!(toml.contains("wikicraft-document-space"));
    assert!(space.idle_for() < std::time::Duration::from_secs(60));
}

#[test]
fn related_documents_are_found_from_either_side() {
    let dir = tempfile::tempdir().unwrap();
    let mut space = new_space(&dir.path().join("space"));
    let policy = space
        .import_bytes(
            "policy.pdf",
            b"%PDF policy",
            &NewDocument::titled("Policy MOCK"),
        )
        .unwrap();
    let invoice = space
        .import_bytes(
            "invoice.pdf",
            b"%PDF invoice",
            &NewDocument::titled("Invoice MOCK"),
        )
        .unwrap();
    space.link_related(&policy.id, &invoice.id).unwrap();
    let from_invoice = space.related(&invoice.id).unwrap();
    assert_eq!(from_invoice.len(), 1);
    assert_eq!(from_invoice[0].id, policy.id);
    assert!(space.link_related(&policy.id, &policy.id).is_err());
}

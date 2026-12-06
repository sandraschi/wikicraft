//! D7 tests: backups are checked without being touched, several handles on
//! one space never overwrite each other, agents never write the database.
//! MOCK data only (Joe Mocky, Hannes Mockinger).
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::path::Path;
use wikicraft_docs::{
    verify_backup, BackupKey, DocSpace, DocsError, KdfCost, NewDocument, SecretString,
};

fn pass() -> SecretString {
    SecretString::from("p".to_owned())
}

/// A space with two documents; returns it, the recovery key and the ids.
fn setup(root: &Path) -> (DocSpace, String, Vec<String>) {
    let (mut s, sheet) =
        DocSpace::create(root, "MOCK", "Joe Mocky", &pass(), KdfCost(Some(10))).unwrap();
    s.confirm_recovery().unwrap();
    let a = s
        .import_bytes(
            "a.pdf",
            b"MOCK A Joe Mocky",
            &NewDocument::titled("Rechnung MOCK A"),
        )
        .unwrap()
        .id;
    let b = s
        .import_bytes(
            "b.pdf",
            b"MOCK B Hannes Mockinger",
            &NewDocument::titled("Vertrag MOCK B"),
        )
        .unwrap()
        .id;
    (s, sheet.identity_text().to_string(), vec![a, b])
}

fn copy_dir(from: &Path, to: &Path) {
    std::fs::create_dir_all(to).unwrap();
    for e in std::fs::read_dir(from).unwrap() {
        let e = e.unwrap();
        let p = e.path();
        if p.is_dir() {
            copy_dir(&p, &to.join(e.file_name()));
        } else {
            std::fs::copy(&p, to.join(e.file_name())).unwrap();
        }
    }
}

/// Every file below `root` with its bytes, sorted.
fn snapshot(root: &Path) -> Vec<(String, Vec<u8>)> {
    fn walk(base: &Path, dir: &Path, out: &mut Vec<(String, Vec<u8>)>) {
        for e in std::fs::read_dir(dir).unwrap() {
            let p = e.unwrap().path();
            if p.is_dir() {
                walk(base, &p, out);
            } else {
                let rel = p.strip_prefix(base).unwrap().display().to_string();
                out.push((rel, std::fs::read(&p).unwrap()));
            }
        }
    }
    let mut out = Vec::new();
    walk(root, root, &mut out);
    out.sort();
    out
}

fn blob_files(root: &Path) -> Vec<std::path::PathBuf> {
    let mut v: Vec<_> = std::fs::read_dir(root.join("blobs"))
        .unwrap()
        .map(|e| e.unwrap().path())
        .collect();
    v.sort();
    v
}

#[test]
fn a_good_backup_verifies_without_being_touched() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("s");
    let (s, key, _) = setup(&root);
    s.lock().unwrap();
    let backup = dir.path().join("backup");
    copy_dir(&root, &backup);
    let before = snapshot(&backup);

    let r = verify_backup(
        &backup,
        BackupKey::Passphrase {
            member: "joe-mocky",
            passphrase: &pass(),
        },
    )
    .unwrap();
    assert!(r.is_ok(), "{r:?}");
    assert_eq!((r.documents, r.readable), (2, 2));
    assert!(r.orphans.is_empty() && r.missing.is_empty() && r.damaged.is_empty());
    assert_eq!(r.space, "MOCK");

    let r = verify_backup(&backup, BackupKey::Recovery(&key)).unwrap();
    assert!(r.is_ok(), "{r:?}");
    assert_eq!(r.member, "joe-mocky");

    assert!(
        snapshot(&backup) == before,
        "verify_backup changed the backup"
    );
}

#[test]
fn damaged_missing_and_stray_files_are_reported() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("s");
    let (s, key, mut ids) = setup(&root);
    s.lock().unwrap();
    let backup = dir.path().join("backup");
    copy_dir(&root, &backup);

    let blobs = blob_files(&backup);
    assert_eq!(blobs.len(), 2);
    let mut bytes = std::fs::read(&blobs[0]).unwrap();
    let mid = bytes.len() / 2;
    bytes[mid] ^= 0xff;
    std::fs::write(&blobs[0], bytes).unwrap();
    std::fs::remove_file(&blobs[1]).unwrap();
    std::fs::write(backup.join("blobs").join("stray.age"), b"MOCK stray").unwrap();

    let r = verify_backup(&backup, BackupKey::Recovery(&key)).unwrap();
    assert!(!r.is_ok());
    assert_eq!(r.readable, 0);
    assert_eq!((r.damaged.len(), r.missing.len()), (1, 1), "{r:?}");
    assert_eq!(r.orphans, vec!["stray".to_string()]);
    let mut found = [r.damaged.clone(), r.missing.clone()].concat();
    found.sort();
    ids.sort();
    assert_eq!(found, ids);
}

#[test]
fn wrong_keys_are_refused() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("s");
    let (s, _, _) = setup(&root);
    s.lock().unwrap();
    let (other, other_key, _) = setup(&dir.path().join("other"));
    other.lock().unwrap();

    assert!(matches!(
        verify_backup(&root, BackupKey::Recovery(&other_key)),
        Err(DocsError::WrongRecoveryKey)
    ));
    let wrong = SecretString::from("wrong".to_owned());
    assert!(verify_backup(
        &root,
        BackupKey::Passphrase {
            member: "joe-mocky",
            passphrase: &wrong,
        },
    )
    .is_err());
}

#[test]
fn a_second_handle_sees_changes_and_never_overwrites_them() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("s");
    let (mut window, _, _) = setup(&root);
    let mut cli = DocSpace::unlock(&root, "joe-mocky", &pass()).unwrap();

    // The CLI imports; the window sees it at its next operation.
    let c = cli
        .import_bytes("c.pdf", b"MOCK C", &NewDocument::titled("Brief MOCK C"))
        .unwrap()
        .id;
    assert_eq!(window.list().unwrap().len(), 3);

    // The window imports; a stale CLI save is refused, not written.
    window
        .import_bytes("d.pdf", b"MOCK D", &NewDocument::titled("Brief MOCK D"))
        .unwrap();
    assert!(matches!(cli.save(), Err(DocsError::Changed)));

    // The CLI's next operation reloads and works.
    cli.file(&c).unwrap();
    window.lock().unwrap();
    cli.lock().unwrap();

    let mut s = DocSpace::unlock(&root, "joe-mocky", &pass()).unwrap();
    let docs = s.list().unwrap();
    assert_eq!(docs.len(), 4, "no import was lost");
    assert!(!docs.iter().find(|d| d.id == c).unwrap().inbox);
}

#[cfg(all(windows, feature = "remember"))]
#[test]
fn agents_never_write_the_database_and_their_audit_is_merged() {
    use serde_json::json;
    use wikicraft_docs::{AgentLevel, PENDING_DIR};

    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("s");
    let (mut s, _, _) = setup(&root);
    s.set_agent_level(AgentLevel::Dates).unwrap();
    s.remember_key().unwrap();
    s.lock().unwrap();
    let db_before = std::fs::read(root.join("db.age")).unwrap();

    let mut agent = DocSpace::unlock_remembered(&root, None).unwrap();
    assert!(agent.is_read_only());
    agent.agent_call("wiki_docs_list", &json!({})).unwrap();
    assert!(agent
        .agent_call("wiki_docs_read", &json!({ "id": "x" }))
        .is_err());
    assert!(matches!(agent.save(), Err(DocsError::ReadOnly)));
    agent.lock().unwrap();
    assert!(
        std::fs::read(root.join("db.age")).unwrap() == db_before,
        "the agent wrote db.age"
    );
    let pending = || std::fs::read_dir(root.join(PENDING_DIR)).unwrap().count();
    assert_eq!(pending(), 2);

    let mut s = DocSpace::unlock(&root, "joe-mocky", &pass()).unwrap();
    let agent_entries = |s: &DocSpace| {
        s.audit_log()
            .unwrap()
            .into_iter()
            .filter(|e| e.actor == "agent")
            .count()
    };
    assert_eq!(agent_entries(&s), 2, "shown before the merge");
    s.forget_key().unwrap();
    assert_eq!(pending(), 0, "merged and removed by the save");
    assert_eq!(agent_entries(&s), 2, "merged once");
    s.lock().unwrap();
}

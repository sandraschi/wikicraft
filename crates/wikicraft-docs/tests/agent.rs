//! D5 tests: agent levels, what each level shows, audit, read only, and the
//! remembered key (Windows Credential Manager, Windows only). MOCK data.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use serde_json::json;
use std::path::Path;
use wikicraft_docs::{AgentLevel, DocSpace, KdfCost, MetaUpdate, NewDocument, SecretString};

/// A word that only appears in the document text, never in title or tags.
const SECRET_WORD: &str = "Geheimklausel";

fn setup(root: &Path) -> (DocSpace, String) {
    let (mut s, _) = DocSpace::create(
        root,
        "MOCK",
        "Joe Mocky",
        &SecretString::from("p".to_owned()),
        KdfCost(Some(10)),
    )
    .unwrap();
    s.confirm_recovery().unwrap();
    let id = s
        .import_bytes(
            "polizze.pdf",
            b"MOCK",
            &NewDocument::titled("Haushalt Polizze MOCK"),
        )
        .unwrap()
        .id;
    s.set_text_manual(
        &id,
        &format!("Versicherung MOCK. {SECRET_WORD} 7. Prämie EUR 312,48"),
    )
    .unwrap();
    s.update_meta(
        &id,
        &MetaUpdate {
            doc_type: Some(Some("Versicherungspolizze".into())),
            notes: Some("Notiz MOCK".into()),
            tags: Some(vec!["wohnung".into()]),
            ..MetaUpdate::default()
        },
    )
    .unwrap();
    (s, id)
}

#[test]
fn level_is_off_by_default_and_refusals_are_audited() {
    let dir = tempfile::tempdir().unwrap();
    let (mut s, _) = setup(&dir.path().join("s"));
    assert_eq!(s.agent_level().unwrap(), AgentLevel::Off);
    let err = s.agent_call("wiki_docs_list", &json!({})).unwrap_err();
    assert!(err.contains("Not allowed"), "{err}");
    let log = s.audit_log().unwrap();
    let last = log.last().unwrap();
    assert_eq!(last.actor, "agent");
    assert_eq!(last.action, "agent:wiki_docs_list");
    assert!(!last.granted);
}

#[test]
fn the_level_survives_lock_and_unlock() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("s");
    let (mut s, _) = setup(&root);
    s.set_agent_level(AgentLevel::Metadata).unwrap();
    s.lock().unwrap();
    let s = DocSpace::unlock(&root, "joe-mocky", &SecretString::from("p".to_owned())).unwrap();
    assert_eq!(s.agent_level().unwrap(), AgentLevel::Metadata);
}

#[test]
fn dates_level_shows_no_text_and_search_cannot_probe_it() {
    let dir = tempfile::tempdir().unwrap();
    let (mut s, id) = setup(&dir.path().join("s"));
    s.set_agent_level(AgentLevel::Dates).unwrap();

    let list = s.agent_call("wiki_docs_list", &json!({})).unwrap();
    assert_eq!(list["count"], 1);
    let doc = &list["documents"][0];
    assert_eq!(doc["type"], "Versicherungspolizze");
    assert!(doc.get("tags").is_none());

    // The word is only in the text: invisible below content level.
    let probe = s
        .agent_call("wiki_docs_list", &json!({"query": SECRET_WORD}))
        .unwrap();
    assert_eq!(probe["count"], 0);
    let by_title = s
        .agent_call("wiki_docs_list", &json!({"query": "polizze"}))
        .unwrap();
    assert_eq!(by_title["count"], 1);

    let show = s.agent_call("wiki_docs_show", &json!({"id": id})).unwrap();
    assert!(show.get("notes").is_none() && show.get("text_chars").is_none());
    assert!(!show.to_string().contains(SECRET_WORD));
    assert!(s.agent_call("wiki_docs_read", &json!({"id": id})).is_err());
    assert!(s.agent_call("wiki_docs_due", &json!({"days": 30})).is_ok());
}

#[test]
fn metadata_level_adds_tags_and_notes_but_no_text() {
    let dir = tempfile::tempdir().unwrap();
    let (mut s, id) = setup(&dir.path().join("s"));
    s.set_agent_level(AgentLevel::Metadata).unwrap();
    let show = s.agent_call("wiki_docs_show", &json!({"id": id})).unwrap();
    assert_eq!(show["tags"], json!(["wohnung"]));
    assert_eq!(show["notes"], "Notiz MOCK");
    assert!(!show.to_string().contains(SECRET_WORD));
    let by_tag = s
        .agent_call("wiki_docs_list", &json!({"query": "wohnung"}))
        .unwrap();
    assert_eq!(by_tag["count"], 1);
    assert_eq!(
        s.agent_call("wiki_docs_list", &json!({"query": SECRET_WORD}))
            .unwrap()["count"],
        0
    );
    assert!(s.agent_call("wiki_docs_read", &json!({"id": id})).is_err());
}

#[test]
fn content_level_reads_and_searches_text() {
    let dir = tempfile::tempdir().unwrap();
    let (mut s, id) = setup(&dir.path().join("s"));
    s.set_agent_level(AgentLevel::Content).unwrap();
    let r = s.agent_call("wiki_docs_read", &json!({"id": id})).unwrap();
    assert!(r["text"].as_str().unwrap().contains(SECRET_WORD));
    assert_eq!(r["truncated"], false);
    let short = s
        .agent_call("wiki_docs_read", &json!({"id": id, "max_chars": 100}))
        .unwrap();
    assert!(short["chars"].as_u64().unwrap() <= 100 || short["truncated"] == true);
    let probe = s
        .agent_call("wiki_docs_list", &json!({"query": SECRET_WORD}))
        .unwrap();
    assert_eq!(probe["count"], 1);
}

#[test]
fn agents_only_read() {
    let dir = tempfile::tempdir().unwrap();
    let (mut s, id) = setup(&dir.path().join("s"));
    s.set_agent_level(AgentLevel::Content).unwrap();
    let before = (
        s.list().unwrap(),
        s.dates(&id).unwrap(),
        s.text(&id).unwrap(),
    );
    for (tool, args) in [
        ("wiki_docs_list", json!({})),
        ("wiki_docs_due", json!({})),
        ("wiki_docs_show", json!({"id": id})),
        ("wiki_docs_read", json!({"id": id})),
    ] {
        s.agent_call(tool, &args).unwrap();
    }
    assert!(s
        .agent_call("wiki_docs_delete", &json!({"id": id}))
        .is_err());
    let after = (
        s.list().unwrap(),
        s.dates(&id).unwrap(),
        s.text(&id).unwrap(),
    );
    assert_eq!(before, after);
    let agent_calls = s
        .audit_log()
        .unwrap()
        .into_iter()
        .filter(|e| e.actor == "agent")
        .count();
    assert_eq!(
        agent_calls, 5,
        "four granted calls and the refused unknown tool"
    );
}

#[cfg(all(windows, feature = "remember"))]
#[test]
fn remembered_key_opens_the_space_without_the_passphrase() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("s");
    let (mut s, id) = setup(&root);
    s.remember_key().unwrap();
    s.lock().unwrap();
    assert!(DocSpace::has_remembered_key(&root, "joe-mocky"));

    let mut opened = DocSpace::unlock_remembered(&root, None).unwrap();
    assert_eq!(opened.original(&id).unwrap(), b"MOCK");
    opened.forget_key().unwrap();
    opened.lock().unwrap();

    assert!(!DocSpace::has_remembered_key(&root, "joe-mocky"));
    assert!(DocSpace::unlock_remembered(&root, None).is_err());
}

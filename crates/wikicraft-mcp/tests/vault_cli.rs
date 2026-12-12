//! Vault spaces V1 through the real binary: register a folder, index it, query it,
//! and prove the folder itself is never written to.

use serde_json::Value;
use std::path::Path;
use std::process::Command;

struct Out {
    ok: bool,
    json: Value,
    stderr: String,
}

fn run(dir: &Path, args: &[&str]) -> Out {
    let out = Command::new(env!("CARGO_BIN_EXE_wikicraft-mcp"))
        .env("WIKICRAFT_VAULTS", dir.join("vaults.toml"))
        .arg("--db")
        .arg(dir.join("wiki.db"))
        .args(args)
        .output()
        .unwrap();
    Out {
        ok: out.status.success(),
        json: serde_json::from_slice(&out.stdout).unwrap_or(Value::Null),
        stderr: String::from_utf8_lossy(&out.stderr).into_owned(),
    }
}

fn files(root: &Path) -> Vec<(String, Vec<u8>)> {
    let mut v: Vec<_> = std::fs::read_dir(root)
        .unwrap()
        .map(|e| e.unwrap())
        .map(|e| {
            (
                e.file_name().to_string_lossy().into_owned(),
                std::fs::read(e.path()).unwrap_or_default(),
            )
        })
        .collect();
    v.sort();
    v
}

#[test]
fn vault_cli_roundtrip() {
    let dir = tempfile::tempdir().unwrap();
    let vault = dir.path().join("vault");
    std::fs::create_dir_all(&vault).unwrap();
    std::fs::write(
        vault.join("a.md"),
        "---\ntitle: Alpha\ntags: [x]\n---\nhello world, see [[Beta]]\n",
    )
    .unwrap();
    std::fs::write(vault.join("b.md"), "# Beta\n").unwrap();
    let before = files(&vault);
    let d = dir.path();
    let v = vault.to_string_lossy().into_owned();

    let add = run(d, &["vault", "add", "demo", &v]);
    assert!(add.ok, "{}", add.stderr);
    assert_eq!(add.json["vault"]["name"], "demo");
    assert_eq!(add.json["vault"]["read_only"], true);

    let list = run(d, &["vault", "list"]);
    assert_eq!(list.json["vaults"][0]["name"], "demo");

    let sync = run(d, &["vault", "sync"]);
    assert!(sync.ok, "{}", sync.stderr);
    assert_eq!(sync.json["report"]["indexed"], 2);

    let status = run(d, &["vault", "status", "--vault", "demo"]);
    assert_eq!(status.json["status"]["notes"], 2);
    assert_eq!(status.json["read_only"], true);

    let search = run(d, &["vault", "search", "hello"]);
    assert_eq!(search.json["hits"][0]["path"], "a.md");
    assert_eq!(search.json["count"], 1);

    let by_tag = run(d, &["vault", "search", "X", "--type", "tag"]);
    assert_eq!(by_tag.json["hits"][0]["path"], "a.md");

    let bad_type = run(d, &["vault", "search", "x", "--type", "nope"]);
    assert!(!bad_type.ok);

    let read = run(d, &["vault", "read", "Beta"]);
    assert!(read.ok, "{}", read.stderr);
    assert_eq!(read.json["note"]["path"], "b.md");
    assert_eq!(read.json["note"]["title"], "Beta");
    assert_eq!(read.json["backlinks"][0], "a.md");

    assert_eq!(files(&vault), before, "the vault folder must be untouched");

    // An edit made by another program is visible on the next read, without a sync.
    std::fs::write(vault.join("b.md"), "# Beta Two\n\nlonger now\n").unwrap();
    let reread = run(d, &["vault", "read", "b.md"]);
    assert_eq!(reread.json["note"]["title"], "Beta Two");

    let missing = run(d, &["vault", "read", "no such note"]);
    assert!(!missing.ok);
    assert!(missing.stderr.contains("Not found"), "{}", missing.stderr);

    let no_vault = run(d, &["vault", "status", "--vault", "other"]);
    assert!(!no_vault.ok);
}

#[test]
fn vault_commands_without_a_vault_fail_cleanly() {
    let dir = tempfile::tempdir().unwrap();
    let out = run(dir.path(), &["vault", "status"]);
    assert!(!out.ok);
    assert!(
        out.stderr.contains("no vault is registered"),
        "{}",
        out.stderr
    );
    let list = run(dir.path(), &["vault", "list"]);
    assert!(list.ok);
    assert_eq!(list.json["vaults"].as_array().map(Vec::len), Some(0));
}

/// Default builds have no model: `rag` answers from full text and says why, `embed` fails
/// with a clear message, and neither touches the vault folder.
#[cfg(not(feature = "semantic"))]
#[test]
fn vault_rag_and_embed_without_the_semantic_feature() {
    let dir = tempfile::tempdir().unwrap();
    let vault = dir.path().join("vault");
    std::fs::create_dir_all(&vault).unwrap();
    std::fs::write(vault.join("pasta.md"), "# Pasta\n\nboil water, add pasta\n").unwrap();
    std::fs::write(vault.join("bumi.md"), "# Bumi\n\nhumanoid robot gateway\n").unwrap();
    let before = files(&vault);
    let d = dir.path();
    let v = vault.to_string_lossy().into_owned();
    assert!(run(d, &["vault", "add", "demo", &v]).ok);

    let rag = run(d, &["vault", "rag", "which robot is humanoid?"]);
    assert!(rag.ok, "{}", rag.stderr);
    assert_eq!(rag.json["result"]["engine"], "fts");
    assert_eq!(rag.json["result"]["results"][0]["path"], "bumi.md");

    let hybrid = run(d, &["vault", "rag", "humanoid robot", "--hybrid"]);
    assert!(hybrid.ok, "{}", hybrid.stderr);
    assert_eq!(hybrid.json["result"]["engine"], "fts");

    let embed = run(d, &["vault", "embed"]);
    assert!(!embed.ok);
    assert!(embed.stderr.contains("semantic"), "{}", embed.stderr);

    assert_eq!(files(&vault), before, "the vault folder must be untouched");
}

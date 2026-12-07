//! Vault spaces V2 through the real binary over MCP stdio: the three vault tools, the
//! `adn_*` aliases, the read-only gate, and several server processes writing at once.

use serde_json::{json, Value};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

struct Env {
    _dir: tempfile::TempDir,
    dir: PathBuf,
    vault: PathBuf,
}

fn env() -> Env {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().to_path_buf();
    let vault = path.join("vault");
    std::fs::create_dir_all(vault.join("robotics")).unwrap();
    std::fs::write(
        vault.join("robotics/bumi.md"),
        "---\ntitle: Bumi MCP\ntags: [Bumi]\n---\n\n# Bumi MCP\n\nHumanoid gateway.\n\n## Status\n\nold\n",
    )
    .unwrap();
    std::fs::write(
        vault.join("robotics/mesh.md"),
        "---\ntitle: The Mesh\n---\nLinks [[Bumi MCP]].\n",
    )
    .unwrap();
    let out = Command::new(env!("CARGO_BIN_EXE_wikicraft-mcp"))
        .env("WIKICRAFT_VAULTS", path.join("vaults.toml"))
        .args(["--db"])
        .arg(path.join("wiki.db"))
        .args(["vault", "add", "main"])
        .arg(&vault)
        .output()
        .unwrap();
    assert!(out.status.success());
    Env {
        _dir: dir,
        dir: path,
        vault,
    }
}

fn set_read_only(e: &Env, read_only: bool) {
    let p = e.dir.join("vaults.toml");
    let t = std::fs::read_to_string(&p).unwrap();
    let t = t.replace(
        &format!("read_only = {}", !read_only),
        &format!("read_only = {read_only}"),
    );
    std::fs::write(&p, t).unwrap();
}

/// Run one `mcp` server, send the requests, close stdin, return the responses by id.
fn session(e: &Env, aliases: bool, requests: &[Value]) -> Vec<Value> {
    let mut cmd = Command::new(env!("CARGO_BIN_EXE_wikicraft-mcp"));
    cmd.env("WIKICRAFT_VAULTS", e.dir.join("vaults.toml"))
        .env("WIKICRAFT_NO_WATCH", "1");
    if aliases {
        cmd.arg("--adn-aliases");
    }
    let mut child = cmd
        .arg("--db")
        .arg(e.dir.join("wiki.db"))
        .arg("mcp")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    {
        let mut stdin = child.stdin.take().unwrap();
        for r in requests {
            writeln!(stdin, "{r}").unwrap();
        }
    }
    let out = child.wait_with_output().unwrap();
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    let mut by_id: Vec<(i64, Value)> = String::from_utf8_lossy(&out.stdout)
        .lines()
        .filter_map(|l| serde_json::from_str::<Value>(l).ok())
        .filter_map(|v| v["id"].as_i64().map(|id| (id, v)))
        .collect();
    by_id.sort_by_key(|(id, _)| *id);
    assert_eq!(by_id.len(), requests.len(), "one response per request");
    by_id.into_iter().map(|(_, v)| v).collect()
}

fn call(id: i64, name: &str, args: Value) -> Value {
    json!({"jsonrpc":"2.0","id":id,"method":"tools/call","params":{"name":name,"arguments":args}})
}

/// `(is_error, parsed text)` of a tools/call response.
fn result(resp: &Value) -> (bool, Value) {
    let text = resp["result"]["content"][0]["text"].as_str().unwrap_or("");
    (
        resp["result"]["isError"].as_bool().unwrap_or(true),
        serde_json::from_str(text).unwrap_or(Value::Null),
    )
}

fn ok(resp: &Value) -> Value {
    let (err, v) = result(resp);
    assert!(!err, "unexpected error: {resp}");
    assert_eq!(v["success"], true, "{v}");
    v
}

fn err_text(resp: &Value) -> String {
    let (err, v) = result(resp);
    assert!(err, "expected an error: {resp}");
    v["error"].as_str().unwrap_or_default().to_string()
}

fn tool_names(resp: &Value) -> Vec<String> {
    resp["result"]["tools"]
        .as_array()
        .unwrap()
        .iter()
        .map(|t| t["name"].as_str().unwrap().to_string())
        .collect()
}

#[test]
fn tool_list_has_vault_tools_and_aliases_only_with_the_flag() {
    let e = env();
    let list = json!({"jsonrpc":"2.0","id":1,"method":"tools/list"});
    let plain = tool_names(&session(&e, false, std::slice::from_ref(&list))[0]);
    // 20 wiki and vault tools plus 5 read-only document-space tools (Tier 7 D5).
    assert_eq!(plain.len(), 25);
    for t in [
        "wiki_vault_notes",
        "wiki_vault_search",
        "wiki_vault_nav",
        "wiki_status",
        "wiki_docs_status",
        "wiki_docs_read",
    ] {
        assert!(plain.contains(&t.to_string()), "{t}");
    }
    assert!(!plain.iter().any(|t| t.starts_with("adn_")));
    let with = tool_names(&session(&e, true, &[list])[0]);
    assert_eq!(with.len(), 28);
    for t in ["adn_notes", "adn_search", "adn_nav"] {
        assert!(with.contains(&t.to_string()), "{t}");
    }
    let refused = session(
        &e,
        false,
        &[call(
            2,
            "adn_notes",
            json!({"op":{"operation":"read","identifier":"Bumi MCP"}}),
        )],
    );
    assert!(refused[0]["error"].is_object() || result(&refused[0]).0);
}

#[test]
fn reads_work_on_a_read_only_vault_and_writes_are_refused() {
    let e = env();
    let r = session(
        &e,
        true,
        &[
            call(
                1,
                "adn_notes",
                json!({"op":{"operation":"read","identifier":"Bumi MCP"}}),
            ),
            call(
                2,
                "adn_search",
                json!({"op":{"operation":"query","text":"humanoid"}}),
            ),
            call(
                3,
                "adn_nav",
                json!({"op":{"operation":"backlinks","identifier":"Bumi MCP"}}),
            ),
            call(
                4,
                "adn_notes",
                json!({"op":{"operation":"write","title":"New","content":"x"}}),
            ),
            call(5, "adn_nav", json!({"op":{"operation":"status"}})),
            call(6, "wiki_vault_nav", json!({"operation":"ls","path":"/"})),
            call(
                7,
                "adn_search",
                json!({"op":{"operation":"query","text":"bumi","search_type":"tag"}}),
            ),
            call(
                8,
                "adn_nav",
                json!({"op":{"operation":"build_context","url":"memory://main/robotics/mesh","depth":2}}),
            ),
        ],
    );
    let read = ok(&r[0]);
    assert_eq!(read["operation"], "read");
    assert!(read["result"]["content"]
        .as_str()
        .unwrap()
        .starts_with("---\ntitle: Bumi MCP"));
    assert_eq!(read["result"]["path"], "robotics/bumi.md");
    assert_eq!(read["result"]["backlinks"][0], "robotics/mesh.md");
    assert_eq!(
        ok(&r[1])["result"]["results"][0]["path"],
        "robotics/bumi.md"
    );
    assert_eq!(
        ok(&r[2])["result"]["backlinks"][0]["path"],
        "robotics/mesh.md"
    );
    let refusal = err_text(&r[3]);
    assert!(refusal.contains("read-only"), "{refusal}");
    assert!(!e.vault.join("inbox").exists());
    let status = ok(&r[4]);
    assert_eq!(status["result"]["read_only"], true);
    assert_eq!(status["result"]["status"]["notes"], 2);
    assert_eq!(ok(&r[5])["result"]["folders"][0], "robotics");
    assert_eq!(ok(&r[6])["result"]["results"].as_array().unwrap().len(), 1);
    let ctx = ok(&r[7]);
    assert_eq!(ctx["result"]["root"]["path"], "robotics/mesh.md");
    assert_eq!(ctx["result"]["related"][0]["path"], "robotics/bumi.md");
    assert_eq!(ctx["result"]["related"][0]["depth"], 1);
}

#[test]
fn write_path_through_the_tools() {
    let e = env();
    set_read_only(&e, false);
    let r = session(
        &e,
        true,
        &[
            call(
                1,
                "adn_notes",
                json!({"op":{"operation":"write","title":"Plan: Q1","content":"zebracorn plan","folder":"projects","tags":"a, b"}}),
            ),
            call(
                2,
                "adn_notes",
                json!({"op":{"operation":"read","identifier":"projects/plan-q1"}}),
            ),
            call(
                3,
                "adn_notes",
                json!({"op":{"operation":"edit","identifier":"Plan: Q1","mode":"append","content":"more"}}),
            ),
            call(
                4,
                "adn_search",
                json!({"op":{"operation":"query","text":"zebracorn"}}),
            ),
            call(
                5,
                "adn_notes",
                json!({"op":{"operation":"edit","identifier":"Bumi MCP","mode":"replace_section","section":"Status","content":"new"}}),
            ),
            call(
                6,
                "adn_notes",
                json!({"op":{"operation":"move","identifier":"Plan: Q1","destination":"archive"}}),
            ),
            call(
                7,
                "adn_notes",
                json!({"op":{"operation":"quick","content":"a passing thought"}}),
            ),
            call(
                8,
                "adn_notes",
                json!({"op":{"operation":"daily","content":"log line"}}),
            ),
            call(
                9,
                "adn_notes",
                json!({"op":{"operation":"delete","identifier":"The Mesh"}}),
            ),
            call(
                10,
                "adn_notes",
                json!({"op":{"operation":"edit","identifier":"Bumi MCP","mode":"find_replace","find_text":"absent","content":"x"}}),
            ),
            call(
                11,
                "adn_search",
                json!({"op":{"operation":"external","source":"obsidian","path":"x","query":"y"}}),
            ),
            call(12, "adn_notes", json!({"op":{"operation":"frobnicate"}})),
            call(
                13,
                "adn_search",
                json!({"op":{"operation":"rag","prompt":"what is the humanoid gateway?"}}),
            ),
            call(
                14,
                "wiki_vault_notes",
                json!({"operation":"read","identifier":"Twin","project":"nope"}),
            ),
        ],
    );
    let w = ok(&r[0]);
    assert_eq!(w["result"]["path"], "projects/Plan-_Q1.md");
    assert_eq!(w["result"]["created"], true);
    // Request 6 moved it to archive/ before these checks run.
    let t = std::fs::read_to_string(e.vault.join("archive/Plan-_Q1.md")).unwrap();
    assert!(t.contains("\npermalink: projects/plan-q1\n"), "{t}");
    assert!(t.contains("tags:\n- a\n- b\n"), "{t}");
    assert!(ok(&r[1])["result"]["content"]
        .as_str()
        .unwrap()
        .contains("zebracorn plan"));
    ok(&r[2]);
    assert_eq!(
        ok(&r[3])["result"]["results"][0]["path"],
        "projects/Plan-_Q1.md"
    );
    ok(&r[4]);
    let bumi = std::fs::read_to_string(e.vault.join("robotics/bumi.md")).unwrap();
    assert!(bumi.ends_with("## Status\n\nnew\n"), "{bumi}");
    assert_eq!(ok(&r[5])["result"]["path"], "archive/Plan-_Q1.md");
    assert!(std::fs::read_to_string(e.vault.join("archive/Plan-_Q1.md"))
        .unwrap()
        .ends_with("zebracorn plan\nmore\n"));
    assert!(ok(&r[6])["result"]["path"]
        .as_str()
        .unwrap()
        .starts_with("inbox/"));
    assert!(ok(&r[7])["result"]["path"]
        .as_str()
        .unwrap()
        .starts_with("journal/"));
    let del = ok(&r[8]);
    assert!(del["result"]["trash_path"]
        .as_str()
        .unwrap()
        .starts_with(".trash/robotics/mesh."));
    assert!(!e.vault.join("robotics/mesh.md").exists());
    assert!(err_text(&r[9]).contains("absent"));
    assert!(err_text(&r[10]).contains("not ported"));
    assert!(err_text(&r[11]).contains("frobnicate"));
    let rag = ok(&r[12]);
    // Without the `semantic` feature rag says so and answers from full text; with it the
    // real model ranks the same note first.
    if !cfg!(feature = "semantic") {
        assert_eq!(rag["result"]["engine"], "fts");
        assert_eq!(rag["result"]["fallback"], "fts");
        assert!(rag["result"]["note"].as_str().unwrap().contains("semantic"));
    }
    assert_eq!(rag["result"]["results"][0]["path"], "robotics/bumi.md");
    assert!(err_text(&r[13]).contains("nope"));
    let tmp = walk(&e.vault)
        .into_iter()
        .filter(|p| p.ends_with(".tmp"))
        .count();
    assert_eq!(tmp, 0);
}

fn walk(root: &Path) -> Vec<String> {
    let mut out = Vec::new();
    let mut stack = vec![root.to_path_buf()];
    while let Some(d) = stack.pop() {
        for entry in std::fs::read_dir(&d).unwrap() {
            let p = entry.unwrap().path();
            if p.is_dir() {
                stack.push(p);
            } else {
                out.push(p.to_string_lossy().into_owned());
            }
        }
    }
    out
}

#[test]
fn a_running_mcp_server_watches_the_vault() {
    let e = env();
    let mut server = Command::new(env!("CARGO_BIN_EXE_wikicraft-mcp"))
        .env("WIKICRAFT_VAULTS", e.dir.join("vaults.toml"))
        .arg("--db")
        .arg(e.dir.join("wiki.db"))
        .arg("mcp")
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .unwrap();
    std::thread::sleep(std::time::Duration::from_millis(1500));
    std::fs::write(
        e.vault.join("dropped-in.md"),
        "# Dropped In\n\nquokkafish\n",
    )
    .unwrap();
    let found = (0..50).any(|_| {
        std::thread::sleep(std::time::Duration::from_millis(200));
        let out = Command::new(env!("CARGO_BIN_EXE_wikicraft-mcp"))
            .env("WIKICRAFT_VAULTS", e.dir.join("vaults.toml"))
            .args(["vault", "search", "quokkafish"])
            .output()
            .unwrap();
        serde_json::from_slice::<Value>(&out.stdout)
            .map(|v| v["count"] == 1)
            .unwrap_or(false)
    });
    drop(server.stdin.take());
    let _ = server.wait();
    assert!(
        found,
        "the server's watcher did not index a file written by another program"
    );
}

#[test]
fn four_servers_writing_at_once_lose_nothing() {
    let e = env();
    set_read_only(&e, false);
    let handles: Vec<_> = (0..4)
        .map(|k| {
            let reqs: Vec<Value> = (0..25)
                .map(|i| {
                    call(
                        i + 1,
                        "wiki_vault_notes",
                        json!({"op":{"operation":"write","title":format!("p{k} n{i}"),"content":format!("body {k} {i}"),"folder":"load"}}),
                    )
                })
                .collect();
            let (dir, vault) = (e.dir.clone(), e.vault.clone());
            std::thread::spawn(move || {
                let e2 = Env {
                    _dir: tempfile::tempdir().unwrap(),
                    dir,
                    vault,
                };
                let r = session(&e2, false, &reqs);
                r.iter()
                    .filter(|x| result(x).0)
                    .map(|x| result(x).1["error"].to_string())
                    .collect::<Vec<_>>()
            })
        })
        .collect();
    let errors: Vec<String> = handles
        .into_iter()
        .flat_map(|h| h.join().unwrap())
        .collect();
    assert!(errors.is_empty(), "{} failed: {errors:?}", errors.len());
    let files: Vec<_> = walk(&e.vault.join("load"));
    assert_eq!(files.len(), 100);
    assert!(files.iter().all(|f| f.ends_with(".md")));
    let status = session(
        &e,
        false,
        &[call(1, "wiki_vault_nav", json!({"operation":"status"}))],
    );
    assert_eq!(ok(&status[0])["result"]["status"]["notes"], 102);
}

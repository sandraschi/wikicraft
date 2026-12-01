//! Regression: on a fresh install the database folder does not exist yet.
//! `wikicraft-mcp mcp` must create it, like every other subcommand does,
//! instead of exiting with "unable to open database file".

use std::io::Write;
use std::process::{Command, Stdio};
use std::time::{SystemTime, UNIX_EPOCH};

#[test]
fn mcp_mode_creates_missing_db_folder() {
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    let root = std::env::temp_dir().join(format!(
        "wikicraft_mcp_fresh_{}_{nanos}",
        std::process::id()
    ));
    let db = root.join("not-yet-created").join("wikicraft.db");
    assert!(!root.exists());

    let mut child = Command::new(env!("CARGO_BIN_EXE_wikicraft-mcp"))
        .arg("--db")
        .arg(&db)
        .arg("mcp")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    // One request, then EOF so the server exits.
    child
        .stdin
        .take()
        .unwrap()
        .write_all(b"{\"jsonrpc\":\"2.0\",\"id\":1,\"method\":\"ping\"}\n")
        .ok();
    let out = child.wait_with_output().unwrap();
    let db_created = db.exists();
    let _ = std::fs::remove_dir_all(&root);

    assert!(
        out.status.success(),
        "mcp exited with {:?}, stderr: {}",
        out.status.code(),
        String::from_utf8_lossy(&out.stderr)
    );
    assert!(db_created, "database file was not created");
    assert!(String::from_utf8_lossy(&out.stdout).contains("\"id\":1"));
}

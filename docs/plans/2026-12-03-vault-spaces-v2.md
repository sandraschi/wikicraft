# Vault Spaces V2 (write path, MCP tools, watcher) Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Agents can read, search, navigate and (once a vault's `read_only` is off) write notes in a vault through three MCP tools with the memops argument shape, and the index follows edits made by other programs.

**Architecture:** `wikicraft-vault` gains `naming.rs` (memops file name and permalink rules), `write.rs` (atomic note writes and edits) and `watch.rs` (file watcher with one elected process per vault). `wikicraft-core` gains three portmanteau commands and tool specs; `wikicraft-mcp` gains `--adn-aliases`. The read-only gate lives in core, where the registry entry is known.

**Tech Stack:** as V1, plus `unicode-normalization`, `notify`, `notify-debouncer-full`, `fs4` only if `std::fs::File::try_lock` is not available on the toolchain (Rust 1.89+ has it).

**Spec:** `docs/specs/2026-12-01-vault-spaces-design.md` (5.5 to 5.9, tier V2 of 6, 7). V1 plan: `docs/plans/2026-12-01-vault-spaces-v1.md`.

## Global Constraints

- Everything in the V1 plan's Global Constraints still holds.
- A write returns only after the file is on disk (temporary file in the same folder, flush, rename) and the index row is updated. No deferred indexing.
- A vault with `read_only = true` refuses every write operation with an error naming the vault and the flag. Reads are never refused.
- The only things written inside a vault folder are note files, transient `*.wikicraft.tmp` files beside them, and the `.trash` folder.
- New notes are UTF-8 without BOM with LF. Edits to an existing note keep its line-ending style and never rewrite its frontmatter bytes.
- New notes carry memops frontmatter in this order: `title`, `type: note`, `permalink`, `tags` (YAML list, omitted when empty).
- File name and permalink follow memops (`permalink_utils.py` at advanced-memory-mcp v1.11.0): see Task 1.
- Tool argument shape is memops': one argument `op`, an object with `operation` and the same field names and defaults. Flat arguments (no `op` wrapper) are accepted too.
- Tool results are JSON: `{"success": true, "operation": ..., "summary": ..., "result": {...}}`; `read` puts the full file text in `result.content` as memops does.
- The 17 existing `wiki_*` tools keep their names, arguments and results.

## Review Focus

1. A write to a title whose sanitized file name collides with a different existing note (`A: B` and `A- B`): the existing note is replaced only when it is the same path; the response says `created: false`, never silently two notes or a lost one.
2. `folder` or `destination` that tries to leave the vault (`../x`, `C:\x`, `/abs`) or enters a skipped folder (`.git`, `.trash`): refused.
3. `find_replace` whose `find_text` is absent, and `replace_section` whose section is absent: an error that says so; the file is not touched.
4. An edit to a CRLF note: the result has no mixed line endings.
5. A note changed by another program between read and rename: the edit is re-applied to the new content, not written over it.

---

### Task 1: memops naming rules

**Files:** Create `crates/wikicraft-vault/src/naming.rs`.

**Produces:**
- `pub fn sanitize_filename(title: &str) -> String`: empty or whitespace gives `untitled`; `:` to `-`; `.` to `_`; each of `< > " / \ | ? * &` to `_`; remove each of ``@ # $ % ^ ( ) ! ~ ` , ; ' [ ] { } = +``; space to `_`; runs of `_` collapse to one. Non-ASCII is kept.
- `pub fn generate_permalink(rel_path: &str) -> String`: `\` to `/`; drop the extension; fold diacritics (the eleven explicit mappings of memops, then NFD without combining marks); insert `-` between a lower-case ASCII letter and an upper-case one; lower-case; space and `_` to `-`; drop every char that is not alphanumeric, `-` or `/`; collapse `-` runs; trim `-` from each segment.
- `pub fn note_rel_path(folder: &str, title: &str) -> Result<String, VaultError>`: `<folder>/<sanitized>.md` with the folder normalised to forward slashes without leading or trailing `/`; `Config` error when the folder has a `..`, a drive, an absolute root, or a segment that the indexer skips.

- [ ] Tests: the three memops docstring examples for `sanitize_filename` (`Meeting: 2024-01-15 14:30` gives `Meeting-_2024-01-15_14-30`, `Version 2.1 Release Notes` gives `Version_2_1_Release_Notes`, `Project Alpha/Beta` gives `Project_Alpha_Beta`); `Robofang & Yahboom: The Physical Agency Mesh` gives `Robofang_Yahboom-_The_Physical_Agency_Mesh`; the four docstring examples for `generate_permalink` plus `robotics/Robofang_Yahboom-_The_Physical_Agency_Mesh.md` gives `robotics/robofang-yahboom-the-physical-agency-mesh` and `Müller/Café Niño.md` gives `muller/cafe-nino`; `note_rel_path` accepts `inbox`, `a\b/`, empty folder; rejects `../x`, `C:\x`, `/abs`, `.git/x`, `a/.trash`.
- [ ] Commit `feat(vault): memops file name and permalink rules`.

### Task 2: write path

**Files:** Create `crates/wikicraft-vault/src/write.rs`.

**Produces (methods on `VaultIndex`, each returns after file and index agree):**
- `pub struct WriteOutcome { pub path: String, pub title: String, pub permalink: Option<String>, pub created: bool }`
- `write_note(&mut self, title: &str, content: &str, folder: &str, tags: &[String]) -> Result<WriteOutcome, VaultError>`: target is `note_rel_path(folder, title)`; full file = frontmatter + blank line + content, ending with one newline; replaces an existing file at that path (`created: false`).
- `pub enum EditMode { Append, Prepend, ReplaceSection, FindReplace }` with `EditMode::parse(&str)`.
- `edit_note(&mut self, path: &str, mode: EditMode, content: &str, section: Option<&str>, find_text: Option<&str>) -> Result<WriteOutcome, VaultError>`: works on the body only. Append adds the content after the body with one separating newline; Prepend puts it before the body; ReplaceSection replaces from the heading line whose text equals `section` (leading `#`s and case ignored) up to the next heading of the same or a higher level, with `content`; FindReplace replaces every occurrence of `find_text`. Missing section or text is a `NotFound` error and nothing is written. Hash check before rename; on mismatch re-read and re-apply, up to three times, then `Config("note changed while editing")`.
- `delete_note_file(&mut self, path: &str) -> Result<String, VaultError>`: moves the file to `.trash/<path>.<YYYYMMDD-HHMMSS>.md`, removes the row, returns the trash path.
- `move_note_file(&mut self, path: &str, destination_folder: &str) -> Result<WriteOutcome, VaultError>`: same file name in the new folder; error when the target exists; the row keeps its id.
- `quick_note(&mut self, content: &str, tags: &[String]) -> Result<WriteOutcome, VaultError>` and `daily_note(&mut self, content: &str, tags: &[String]) -> Result<WriteOutcome, VaultError>`: memops `capture.py` rules (quick: title from a leading heading or the first six words plus `...`, folder `inbox`, tags plus `quick-capture` and the date, body `# title`, `**Captured:** YYYY-MM-DD HH:MM`, content; daily: title `YYYY-MM-DD`, folder `journal`, tags plus `daily`, `journal`, `YYYY`, `YYYY-MM`, new body `# Daily Note: <date>` then `## HH:MM` blocks separated by `---`, later calls append a block). Local time. memops' automatic tag extraction from content is not ported.

- [ ] Tests: `write_creates_file_with_memops_frontmatter` (exact bytes for a fixed title, folder, tags); `write_is_indexed_before_it_returns`; `write_same_title_replaces_and_reports_not_created`; `write_refuses_folder_outside_vault`; `write_leaves_no_temp_files`; the four edit modes; `edit_keeps_frontmatter_bytes`; `edit_crlf_note_stays_crlf`; `edit_missing_section_or_text_errors_and_leaves_file`; `edit_reapplies_when_file_changed_underneath` (test hook between read and rename); `delete_moves_to_trash_and_unindexes`; `move_keeps_id_and_refuses_existing_target`; `quick_note_title_rules`; `daily_note_creates_then_appends`; `concurrent_writers_lose_nothing` (four threads, each its own `VaultIndex`, 50 writes and 50 appends to shared and private notes; afterwards every note exists, every appended line is present exactly once, no temp file remains, and a fresh index built from the files equals the live one in paths and hashes).
- [ ] Commit `feat(vault): atomic note writes, edits, trash, move, quick and daily notes`.

### Task 3: MCP tools and aliases

**Files:** Modify `crates/wikicraft-core/src/lib.rs`, `crates/wikicraft-mcp/src/main.rs`; create `crates/wikicraft-mcp/tests/vault_mcp.rs`.

**Produces:**
- `Command::VaultNotes { op: Value }`, `Command::VaultSearchOp { op: Value }`, `Command::VaultNav { op: Value }`; tools `wiki_vault_notes`, `wiki_vault_search`, `wiki_vault_nav` in `tools()` (20 tools), with `oneOf` input schemas mirroring memops.
- `pub fn adn_alias(name: &str) -> Option<&'static str>` (`adn_notes`, `adn_search`, `adn_nav`) and `pub fn alias_tools() -> Vec<Value>` (the three specs under the `adn_*` names).
- `wikicraft-mcp --adn-aliases mcp|serve`: lists the alias tools too and accepts calls to them, on stdio and on HTTP `/mcp`.
- Operations: notes `write, read, edit, delete, move, quick, daily`; search `query` (text, title, permalink, tag; `page`, `page_size`), `reindex` (runs reconcile), `rag` (FTS result with `"fallback": "fts"`), `external` (error: not ported); nav `ls`, `recent` (`today`, `yesterday`, `Nd`), `sync` and `status` (index status), `backlinks`, `build_context` (breadth-first over links, `depth` 1 to 3, `max_related`). `project` selects the vault.
- Every write operation fails on a read-only vault with `vault "<name>" is read-only: set read_only = false for it in vaults.toml to allow writes`.

- [ ] Tests (`vault_mcp.rs`, real binary over stdio with a temp registry): `tools/list` has 20 tools without the flag and 23 with it; `adn_notes` is refused without the flag; read, query and backlinks work on a read-only vault; write is refused on it and the file does not exist; after flipping `read_only` in the toml: write, read back (`result.content` starts with `---`), edit append, search finds the new text, delete moves to `.trash`; flat arguments work; `external` and an unknown operation return errors; four `mcp` processes writing 25 notes each at once leave 100 notes and no temp files.
- [ ] Existing tests that count tools are updated only where they assert the total.
- [ ] Commit `feat(vault): MCP tools wiki_vault_notes/search/nav and --adn-aliases`.

### Task 4: watcher

**Files:** Create `crates/wikicraft-vault/src/watch.rs`; modify `crates/wikicraft-mcp/src/main.rs`.

**Produces:**
- `pub struct WatchHandle` (dropping it stops the thread and releases the lock) and `pub fn start_watcher(index_path: &Path, root: &Path) -> Result<Option<WatchHandle>, VaultError>`: takes an exclusive lock on `<index>.watch.lock`; returns `None` when another process holds it. The thread reconciles at start and every 10 minutes, and on debounced file events calls `refresh_note` for changed note paths (a rename or an event it cannot map triggers a reconcile). Events under skipped folders are ignored.
- `mcp` and `serve` start a watcher for every registered vault whose root exists; failures are logged to stderr and do not stop the server.
- `meta.last_event` is written on each handled event; `status` reports it.

- [ ] Tests: `watcher_indexes_a_file_written_by_another_program` (poll up to 10 s); `watcher_removes_a_deleted_file`; `second_watcher_on_the_same_vault_gets_none`; `lock_is_released_when_the_handle_drops`.
- [ ] Commit `feat(vault): file watcher with one elected process per vault`.

### Task 5: docs and check on real data

- [ ] README, HELP, PRD, TIERED_PLAN (tick V2 only for what is built), CHANGELOG_LATEST, AGENTS.md, `docs/TOOLS.md`, mcpb manifest tool list: added to, never trimmed.
- [ ] On a copy of the live vault with `read_only = false`: write, edit, delete, move through the MCP tools; `git status` style comparison shows only the intended files changed; memops (if pointed at the copy) is not required.
- [ ] The live vault stays `read_only = true`. Flipping it is Sandra's step.

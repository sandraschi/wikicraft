# Vault Spaces V1 (read-only index) Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** WikiCraft can register a folder of markdown notes as a vault, index it without touching it, keep the index in step by reconcile, and answer status, search, read and backlink queries from the CLI.

**Architecture:** A new crate `crates/wikicraft-vault` owns the registry (`vaults.toml`), note parsing, the per-vault SQLite index and reconcile. `wikicraft-core` gains `Command` variants that call it; `wikicraft-mcp` gains CLI subcommands. `wikicraft-store` and the `pages`/`adrs` model are not changed. No MCP tools, no writes, no watcher in V1 (those are V2).

**Tech Stack:** Rust 2021, rusqlite 0.43 (bundled, FTS5), serde, serde_json, thiserror, chrono from the workspace; new: `serde_yaml_ng`, `toml`, `walkdir`, `blake3`, dev `tempfile` (versions resolved with `cargo add` at build time).

**Spec:** `docs/specs/2026-12-01-vault-spaces-design.md` (sections 5.1 to 5.5, 5.8, tier V1 of section 6, section 7).

## Global Constraints

- Every crate keeps `#![deny(clippy::unwrap_used, clippy::expect_used, clippy::panic)]`.
- Indexing, syncing and reading never modify, move or delete a vault file. Nothing is written inside the vault folder in V1.
- The index is disposable: `%LOCALAPPDATA%\wikicraft\vaults\<name>.db`, registry `%LOCALAPPDATA%\wikicraft\vaults.toml` (override: env `WIKICRAFT_VAULTS` = path of the toml).
- Index opened with `journal_mode = WAL` and `busy_timeout = 5000`.
- A vault's `read_only` defaults to `true`.
- Indexed files: extension `md` or `markdown` (case-insensitive). Skipped folders: name starts with `.`, or is `target` or `node_modules`.
- Paths in the index are relative to the vault root with forward slashes.
- Existing behaviour of the 17 `wiki_*` tools, pages, ADRs, GitHub wiki sync and site export does not change. Existing tests stay green.
- LF line endings, ASCII punctuation (no em dash) in code, docs and commit messages. Single trunk: commit on `main`.
- Docs are added to, never trimmed (commit hook enforces it).

## Review Focus

1. Vault root missing or unreadable at sync time: reconcile must fail with an error and leave the index as it was, not delete every row.
2. Files that are not clean UTF-8, or start with a BOM, or use CRLF: still indexed (lossy decode, BOM stripped, `---\r\n` frontmatter recognised), with a warning for the lossy case; one bad file never aborts the scan.
3. Search text with FTS5-special characters (`c++`, an unbalanced quote, `AND` alone): returns hits or an empty list, never an SQL error.
4. Frontmatter with odd shapes (`tags: 5`, `tags: [a, {b: c}]`, `title: [x]`, unterminated block): no panic; the note is indexed with what can be read and a warning.
5. Two notes with the same title or permalink: `resolve` returns `Ambiguous` listing both paths, not an arbitrary one.

---

### Task 1: Crate scaffold and vault registry

**Files:**
- Create: `crates/wikicraft-vault/Cargo.toml`, `crates/wikicraft-vault/src/lib.rs`, `crates/wikicraft-vault/src/error.rs`, `crates/wikicraft-vault/src/registry.rs`
- Modify: `Cargo.toml` (workspace member)

**Interfaces (produces):**
- `pub enum VaultError { Io(std::io::Error), Db(rusqlite::Error), Config(String), NotFound(String), Ambiguous { identifier: String, candidates: Vec<String> }, RootMissing(PathBuf) }`
- `pub struct VaultEntry { pub name: String, pub root: PathBuf, pub read_only: bool, pub default: bool }`
- `pub struct Registry { pub path: PathBuf, pub vaults: Vec<VaultEntry> }`
- `Registry::default_path() -> PathBuf`
- `Registry::load(path: &Path) -> Result<Registry, VaultError>` (missing file is an empty registry)
- `Registry::add(&mut self, name: &str, root: &Path, make_default: bool) -> Result<(), VaultError>` (name must match `[a-z0-9][a-z0-9_-]*`; root must exist; duplicate name is `Config`; the first vault becomes default)
- `Registry::save(&self) -> Result<(), VaultError>`
- `Registry::get(&self, name: Option<&str>) -> Result<&VaultEntry, VaultError>` (`None` = the default vault)
- `Registry::index_path(&self, name: &str) -> PathBuf` (`<dir of toml>/vaults/<name>.db`)

- [ ] Tests (`registry.rs`): `load_missing_file_is_empty`; `add_save_load_roundtrip` (read_only is true, first vault is default); `add_rejects_bad_name` (`"My Vault"`, `""`, `"../x"`); `add_rejects_duplicate`; `add_rejects_missing_root`; `get_none_returns_default`; `index_path_is_beside_registry`.
- [ ] Run `cargo test -p wikicraft-vault`, expect the tests to fail to compile, then implement, then pass.
- [ ] Commit `feat(vault): crate scaffold and vault registry`.

### Task 2: Note parsing

**Files:**
- Create: `crates/wikicraft-vault/src/note.rs`, `crates/wikicraft-vault/src/links.rs`
- Modify: `crates/wikicraft-core/src/lib.rs` (`extract_wiki_links` delegates to the vault crate; its code moves unchanged), `crates/wikicraft-core/Cargo.toml`

**Interfaces (produces):**
- `pub fn extract_wiki_links(text: &str) -> Vec<String>` in `links.rs`, byte-for-byte the function now in core.
- `pub struct ParsedNote { pub title: String, pub permalink: Option<String>, pub note_type: Option<String>, pub tags: Vec<String>, pub frontmatter_json: String, pub body: String, pub links: Vec<String>, pub warning: Option<String> }`
- `pub fn parse_note(rel_path: &str, text: &str) -> ParsedNote`
- `pub fn decode(bytes: &[u8]) -> (String, bool)` (strips a UTF-8 BOM; second value true when the decode was lossy)

Rules: frontmatter is a first line `---` up to the next line that is exactly `---` (CRLF tolerated); YAML parsed to JSON; unparsable or unterminated frontmatter means body = whole text and a warning. Title: frontmatter `title` if it is a string, else first line starting `# `, else file stem of `rel_path`. Tags: YAML list (non-string scalars stringified, non-scalars dropped) or one string split on commas; trimmed, empty dropped, a leading `#` removed. `frontmatter_json` is `{}` when there is none.

- [ ] Tests: `frontmatter_full` (the memops shape: title, type, permalink, tags list); `tags_as_comma_string`; `tags_odd_shapes_do_not_panic` (`tags: 5`, `tags: [a, {b: c}]`); `title_non_string_falls_back_to_heading`; `title_falls_back_to_stem`; `broken_yaml_keeps_whole_text_and_warns`; `unterminated_frontmatter_warns`; `crlf_frontmatter_parses`; `decode_strips_bom`; `decode_lossy_flags`; `links_extracted_from_body` (`[[a]]`, `[[b|label]]`, duplicate once); in core, the existing wiki-link tests still pass.
- [ ] Commit `feat(vault): note parsing (frontmatter, title, tags, links)`.

### Task 3: Index schema and reconcile

**Files:**
- Create: `crates/wikicraft-vault/src/index.rs`, `crates/wikicraft-vault/src/sync.rs`

**Interfaces (produces):**
- `pub struct VaultIndex` with `VaultIndex::open(index_path: &Path, root: &Path) -> Result<VaultIndex, VaultError>` (creates parent folder and schema of spec 5.3: `notes`, `notes_fts`, `tags`, `links`, `meta`)
- `pub struct SyncReport { pub scanned: usize, pub indexed: usize, pub moved: usize, pub removed: usize, pub unchanged: usize, pub warnings: usize }`
- `VaultIndex::reconcile(&mut self) -> Result<SyncReport, VaultError>`
- `VaultIndex::refresh_note(&mut self, rel_path: &str) -> Result<bool, VaultError>` (true when the row changed; removes the row when the file is gone)

Algorithm for `reconcile`: fail with `RootMissing` if the root is not a directory, before touching the index. Walk; for each file compare (`mtime_ns`, `size`) with the row; equal means unchanged. Otherwise read and hash (blake3 hex of the raw bytes); if the hash equals the row's, update only mtime and size. Collect paths present in the index and absent on disk. A new path whose hash equals the hash of exactly one disappeared path is a move: update that row's `path` (and `tags.path`, `links.source_path`, FTS row) without re-parsing. Remaining disappeared paths are deleted. Everything in one transaction. After the pass, resolve `links.target_path` for all links (spec 5.8 order) and write `meta.last_full_scan`. A file that cannot be read is counted as a warning and its existing row is kept.

- [ ] Tests (temp-dir fixture vaults): `reconcile_indexes_new_files`; `reconcile_skips_dot_and_target_dirs`; `reconcile_second_pass_is_all_unchanged`; `reconcile_reindexes_changed_content`; `reconcile_removes_deleted`; `reconcile_detects_move_without_reindex` (assert `indexed_at` of the row is unchanged and `moved == 1`); `reconcile_missing_root_errors_and_keeps_rows`; `reconcile_non_utf8_file_indexed_with_warning`; `no_touch` (hash every fixture file before and after open + reconcile + reconcile; identical, and no new file exists in the vault folder); `refresh_note_picks_up_edit`; `refresh_note_removes_missing`.
- [ ] Commit `feat(vault): index schema and reconcile`.

### Task 4: Queries

**Files:**
- Create: `crates/wikicraft-vault/src/query.rs`

**Interfaces (produces):**
- `pub enum SearchType { Text, Title, Permalink, Tag }` with `SearchType::parse(&str) -> Option<SearchType>`
- `pub struct NoteHit { pub path: String, pub title: String, pub permalink: Option<String>, pub snippet: String }`
- `pub struct NoteRecord { pub path: String, pub title: String, pub permalink: Option<String>, pub note_type: Option<String>, pub tags: Vec<String>, pub body: String, pub mtime_ns: i64, pub warning: Option<String> }`
- `pub struct VaultStatus { pub notes: usize, pub tags: usize, pub links: usize, pub unresolved_links: usize, pub warnings: usize, pub last_full_scan: Option<String> }`
- `VaultIndex::resolve(&self, identifier: &str) -> Result<String, VaultError>`
- `VaultIndex::get(&self, path: &str) -> Result<NoteRecord, VaultError>`
- `VaultIndex::search(&self, text: &str, kind: SearchType, limit: usize, offset: usize) -> Result<Vec<NoteHit>, VaultError>`
- `VaultIndex::backlinks(&self, path: &str) -> Result<Vec<String>, VaultError>`
- `VaultIndex::status(&self) -> Result<VaultStatus, VaultError>`

`resolve` order: `memory://` URL (drop scheme and the first segment when it names no path), exact path, permalink, title (case-insensitive), file stem (case-insensitive). The first level with any match decides; more than one match there is `Ambiguous`. `search` with `Text` runs FTS5 `MATCH`; if SQLite reports a syntax error, retry with the text as one quoted phrase (inner quotes doubled); `Title` and `Permalink` are case-insensitive substring matches; `Tag` is an exact case-insensitive tag match.

- [ ] Tests: `resolve_by_path_permalink_title_stem`; `resolve_memory_url`; `resolve_ambiguous_title_lists_candidates`; `resolve_not_found`; `search_text_finds_body_word`; `search_special_characters_do_not_error` (`c++`, `"unbalanced`, `AND`); `search_by_tag`; `search_by_title_substring`; `search_pagination`; `backlinks_resolved_by_title_link`; `status_counts`.
- [ ] Commit `feat(vault): identifier resolution, search, backlinks, status`.

### Task 5: Commands, CLI and docs

**Files:**
- Modify: `crates/wikicraft-core/src/lib.rs` (new `Command` variants and `dispatch` arms; `tools()` and `from_tool` unchanged), `crates/wikicraft-mcp/src/main.rs` (subcommands), `README.md`, `HELP.md`, `docs/PRD.md`, `docs/TIERED_PLAN.md`, `CHANGELOG_LATEST.md`, `AGENTS.md`

**Interfaces (produces):**
- `Command::VaultAdd { name: String, root: PathBuf, default: bool }`, `Command::VaultList`, `Command::VaultSync { vault: Option<String> }`, `Command::VaultStatus { vault: Option<String> }`, `Command::VaultSearch { vault: Option<String>, text: String, search_type: String, limit: usize }`, `Command::VaultRead { vault: Option<String>, identifier: String }`
- CLI: `wikicraft-mcp vault add <name> <root> [--default]`, `vault list`, `vault sync [--vault N]`, `vault status [--vault N]`, `vault search <text> [--vault N] [--type text|title|permalink|tag] [--limit 10]`, `vault read <identifier> [--vault N]`. JSON output like the other commands.
- `VaultRead` calls `refresh_note` on the resolved path before returning (spec 5.5), and returns the record plus backlinks.

- [ ] Test (`crates/wikicraft-mcp/tests/vault_cli.rs`): run the built binary with `WIKICRAFT_VAULTS` and `--db` pointing into a temp dir: `vault add`, `vault sync`, `vault status`, `vault search`, `vault read`; assert exit codes and JSON fields (`notes`, hit `path`, record `title`).
- [ ] `cargo fmt --all -- --check`, `cargo clippy --workspace --all-targets -- -D warnings`, `cargo test --workspace`: all clean.
- [ ] Docs: add a "Vault spaces (V1, read-only)" section to README, HELP, PRD; tick nothing in TIERED_PLAN that is not built; add a Tier 5 block with V1 to V4; CHANGELOG_LATEST entry; AGENTS.md gets the crate in the layout list.
- [ ] Commit `feat(vault): vault commands and CLI (V1, read-only)`.

### Task 6: Check against real data

No code. Copy `C:\Users\sandr\Documents\claude-depot` to a temp folder with `robocopy /E` (source is only read). Hash every file in the copy. With a temp `WIKICRAFT_VAULTS`: `vault add depot-copy <copy>`, `vault sync`, `vault status`, three searches, one `vault read`. Hash the copy again.

- [ ] Pass when: the note count equals the number of `.md`/`.markdown` files outside skipped folders; hashes before and after are identical and no file was added to the copy; a second `vault sync` reports everything unchanged; sync time and warning count are recorded in the handover.
- [ ] Remove the temp copy and temp registry.

# WikiCraft v0.5.0

**Pre-release**, because the README has no Implemented / Partial / Planned feature matrix yet.

## What is new

- Fixed: Copy and paste work with other programs, and web links open in the browser. Before, neither did. Languages such as Japanese and Chinese show up properly.
- The installer, the portable zip and the Claude extension bring the Visual C++ runtime along, so the programs start on a fresh Windows. The plain `.exe` files still need it installed.
- No black console window beside the app, and none flashes up when it uses git.
- The window is on the shared craft shell: eight views in three groups, standard menus, Help Center, command palette (Ctrl+K), skins, and a chat over the wiki and vault tools. Reading runs without asking; anything that changes a page, pushes to GitHub or writes a vault note waits for your confirmation.
- The Pages view uses the whole window height. It showed one row of the page tree before.
- `wikicraft --classic` opens the earlier window.
- Changed shortcut: Insert wiki-link is on the Insert menu, Ctrl+K is the command palette.
- A saved zoom is applied once the window has its size.

## Downloads (Windows x64)

- `wikicraft-0.5.0-setup.exe`: installer for your user account, no admin rights needed.
- `wikicraft.exe`: the desktop window.
- `wikicraft-mcp.exe`: command line and MCP server.
- `wikicraft-v0.5.0.mcpb`: extension for Claude Desktop.
- `deu.traineddata`, `eng.traineddata`: text recognition models, needed only beside the plain exes.
- `wikicraft-0.5.0-windows-x64-portable.zip`: the same programs in one folder.
- `SHA256SUMS.txt`: checksums.

The files are not code-signed. If Windows SmartScreen warns, choose More info > Run anyway.

---

Earlier releases:

## WikiCraft v0.4.2 (2026-12-22)

- Light mode shows a light background; dark text on black before. MCP protocol version negotiated with the client.
  The manual for 0.4.2 still applies and stays attached to that release.

## WikiCraft v0.4.1 (2026-12-12)

Semantic search for vault spaces. The owner's manual for v0.4.0 still applies; its EPUB and
PDF stay attached to the v0.4.0 release.

- Vault spaces V4: semantic search. `rag` finds notes by meaning with a local model
  (BAAI/bge-small-en-v1.5 through fastembed, no cloud call) in builds with the `semantic`
  feature; other builds answer from full text and say so (`"engine": "fts"`). Release builds
  (`scripts/release.ps1`) have the feature on.
- `rag` with `mode: "hybrid"` (CLI `--hybrid`) fuses meaning and full-text matches by
  reciprocal rank fusion; each hit says what matched. Meaning alone stays the default: on
  real prompts it did better for broad questions, hybrid for exact names and part numbers.
- CLI: `wikicraft-mcp vault embed [--max N]` makes the vectors (the model, about 130 MB, is
  downloaded once to `%LOCALAPPDATA%\wikicraft\models`); `wikicraft-mcp vault rag "..."`.
- Vectors live in the vault index (index version 3), never in the vault folder. Watched vaults
  that have vectors keep them current in the background; `WIKICRAFT_NO_EMBED=1` turns it off.
- Fix: an older WikiCraft still running (for example an MCP server an editor started before an
  update) now refuses a newer vault index instead of wiping and rebuilding it.

## WikiCraft v0.4.0 (2026-12-07)

Document spaces (Tier 7) and skins (Tier 6), plus everything listed under the earlier
unreleased notes below.

- Vault spaces V3: View > Vault (DE: Notizen) in the desktop window. Read-only reader: vault picker, folder tree, search by text, title, tag or permalink, note with clickable wiki-links, backlinks and outgoing links, sync status in local time, Sync now. Opens on first use, not at start.
- `wikicraft --note <identifier> --screenshot <png>`: save a picture of the window for reviews, then close.
- Document spaces: new crate `wikicraft-docs`. Scanned and digital papers kept encrypted at
  rest (age post-quantum keys, each member's key wrapped under their passphrase), a printable
  recovery sheet, members, import, Inbox, PDF text layer and Tesseract OCR (German and English),
  full-text search, document types with retention rules (Austrian BAO as data; check with your
  Steuerberater), dates, the Due board, reminders, `.ics` export and filing suggestions.
- Window: Documents, Due and Audit tabs, lock screen and idle lock, scan dialog for WIA scanners
  (prescan, scan area, pages), `[[doc:<id>]]` links from wiki pages. CLI: `wikicraft-mcp docs ...`.
- Agent access, off by default: the key can be remembered in Windows Credential Manager; the
  user picks Off, Dates, Metadata or Content; five read-only MCP tools `wiki_docs_*`; every agent
  call is in the audit log.
- Business spaces: `docs create --business`, `remove-member` (re-encrypts everything without
  them), `retention`, and the Steuerberater export `export-year` (readable copies plus an
  `index.csv` for Excel).
- Hardening: the window, the CLI and the MCP server can have one space open at the same time.
  Each operation picks up the others' changes first, a save never overwrites a change it has not
  seen, and agents never write the database (their audit entries wait in `pending/`).
- `docs verify-backup FOLDER` checks a backup copy without changing it (every document decrypts
  and matches); works with the passphrase or the recovery sheet (`--recovery-file`).
- `docs ocr` shows whether OCR works. The setup.exe installs the OCR models in `tessdata\` beside
  the program; for the bare exes, `deu.traineddata` and `eng.traineddata` are separate downloads
  (put them in a `tessdata` folder next to the exe).
- Skins: opt-in craft skins and the Archive Paper skins in View > Skin; Day and Night follow the
  light partner.
- WikiCraft no longer has a built-in path to `mcp-central-docs`; set `WIKICRAFT_MCD_ROOT` or keep
  it as a sibling folder.

## Earlier unreleased notes (now in v0.4.0)

- Vault spaces V2: MCP tools `wiki_vault_notes`, `wiki_vault_search`, `wiki_vault_nav` (memops `adn_*` argument shape; 20 tools in all). `--adn-aliases` also offers them as `adn_notes`, `adn_search`, `adn_nav`. Writing: write, edit (append, prepend, replace_section, find_replace), delete to `.trash`, move, quick, daily; refused while the vault is read-only. `mcp` and `serve` watch registered vaults (`WIKICRAFT_NO_WATCH=1` to skip).
- Vault index schema v2 (path-derived permalinks); older indexes are rebuilt on open. Fixes: several processes opening a new index at once no longer wreck it; a sync no longer drops a note written by another process while it waited; busy timeout 30 s.
- README: removed twelve spliced copies of the Screenshots block from Quick Start; tool table lists all 17 wiki tools.

- Vault spaces V1 (read-only, CLI): new crate `wikicraft-vault`. `wikicraft-mcp vault add | list | sync | status | search | read` indexes a folder of markdown notes (frontmatter, tags, wiki-links, full text) into a disposable index outside the folder and never writes to the folder. Moves are detected by content; a missing vault folder fails the sync and keeps the index. No vault MCP tools, writing, watcher or app view yet.
- `extract_wiki_links` moved to `wikicraft-vault`; `wikicraft-core` re-exports it unchanged.

- Tier 4 menu bar: File, Edit, View, Insert, Modify, Commands, Window, Help, in English and German. New Page (Ctrl+N), Save Page (Ctrl+S), Import Folder (Ctrl+O), Export Static Site (Ctrl+E), Refresh (F5), Edit Page (F2), wiki-link insert (Ctrl+K), search (Ctrl+Shift+F).
- Insert places snippets at the editor cursor. Create ADR Record adds the next numbered proposed ADR.
- `wikicraft --smoke` checks the real menus: Help suite, no shortcut used twice, no tofu.
- `scripts/release.ps1` builds the NSIS per-user installer (`-SkipInstaller` to skip).

## WikiCraft v0.3.1

- Accepting an ADR emits one bus event. The demo seed is marked as demo.

### Highlights
- **High-Contrast Design (`craft-biz-ui::shell`)**: High-contrast WCAG 7:1 theme tokens, Light/Dark mode switcher, persistent settings in `%LOCALAPPDATA%\wikicraft\settings.json`.
- **Interactive Markdown Reader & Editor**: Dual-mode structured markdown viewer with section headers, code blocks, bullet formatting, and in-place `✏️ Edit Page` / `💾 Save` mode.
- **Clickable Wiki Navigation**: Interactive navigation for `[[wiki-links]]`, bidirectional backlinks, SQLite FTS5 search results, and node graph.
- **Documentation Ingestion Drawer (`📂 Ingest Docs`)**: 1-click batch ingestion of `mcp-central-docs` (`standards`, `patterns`, `operations`, `troubleshooting`, `architecture`) and custom local directory scanning.
- **GitHub Wiki Synchronization (`🌐 GH Wiki`)**: Full bidirectional support for GitHub wiki repositories (`.wiki.git`) with automatic navigation sidebar (`_Sidebar.md`) and footer (`_Footer.md`) generation (`wiki_gh_pull`, `wiki_gh_push`, `wiki_gh_status`).
- **Static Site / HTML Export (`🚀 Export Site`)**: Standalone, static HTML website generator (`wiki_site_export`) with zero external CDN dependencies, dark/light theme toggle, real-time client search filter, and ADR matrix ready for GitHub Pages (`gh-pages`).
- **Dual Transport Gateway (HTTP + MCP on port 11261)**: Concurrent HTTP server and JSON-RPC MCP gateway (`wikicraft-mcp serve --port 11261`) with `/health`, `/api/status`, `/api/pages`, `/api/adrs`, `/api/search?q=...`, and `/mcp` endpoints.
- **Live Filesystem Watcher**: Background directory watcher (`wikicraft-mcp watch <dir>`) auto-ingesting modified and newly created markdown files in real-time.
- **Distribution Package**: Anthropic-standard `.mcpb` bundle (`wikicraft-v0.2.0.mcpb`) via `@anthropic-ai/mcpb` with full tool definitions and automated `scripts/release.ps1` release pipeline.

# Changelog

All released versions of WikiCraft, newest first. Dates are release dates. Each GitHub release
carries the same notes (from `CHANGELOG_LATEST.md` at the time); downloads are on the
[releases page](https://github.com/sandraschi/wikicraft/releases).

## 0.5.0 - 2026-12-31

- Fixed: Copy and paste work with other programs, and web links open in the browser. Before, neither did. Languages such as Japanese and Chinese show up properly.
- Fixed: The installer, the portable zip and the Claude extension bring the Visual C++ runtime along, so the programs start on a fresh Windows. The plain `.exe` files still need it installed.
- Fixed: No black console window beside the app, and none flashes up when it uses git.
- Shared window library updated to craft-biz v0.3.13: A saved zoom is applied once the window has its size.
- The window is on the shared craft suite shell, like the other back-office crafts: a rail with the eight views in three groups (Wiki, Document spaces, Notes), the standard menu bar, the tabbed Help Center from HELP.md, Project Files & Docs, the command palette (Ctrl+K), the signals dock, skins under View > Interface Theme (Archive Paper included) and the shared chat dock (Window > Chat, Ctrl+J) over the wiki and vault tools. Reading tools run without asking; anything that changes a page, pushes to GitHub or writes a vault note waits for a confirm card. Document-space tools stay out of the chat (stdio only, as designed).
- `wikicraft --classic` opens the earlier window with its own skin drawer (backdrop and frame settings). SMBCraft's embedded WikiCraft is unchanged.
- Fixed: the Pages view showed one row of the page tree and a few lines of the page, however large the window was. Tree and reader now use the window height.
- Window options as in every craft: `--lang`, `--dark` / `--light`, `--skin`, `--view`, `--zoom`, `--size`, `--screenshot`, `--smoke`, `--db`, `--chat`, `--open-help`, `--select <vault note>` (`--note` still works).
- Changed shortcut: Insert wiki-link no longer has Ctrl+K in the suite window (Ctrl+K is the command palette everywhere); it is on the Insert menu.

## 0.4.2 - 2026-12-22

- Fixed: the standalone window never painted its background, so light mode showed dark text on black.
- MCP server: the protocol version is negotiated with the client instead of being hardcoded, so clients on an older protocol can connect.
- Shared window library updated to craft-biz v0.3.7.
- MIT and Apache-2.0 licence files; the source builds from a fresh clone, without a craft-biz checkout beside it.
- Installer: asks you to close a running app before installing or uninstalling.

## v0.4.1 (2026-12-12)

Semantic search for vault spaces.

### Added
- `rag` finds vault notes by meaning with a local embedding model (BAAI/bge-small-en-v1.5
  through fastembed, no cloud call). Release builds have it on (cargo feature `semantic`).
  Builds without it answer `rag` from full text and say so (`"engine": "fts"`).
- `rag` with `mode: "hybrid"` (CLI `--hybrid`) fuses meaning and full-text matches by
  reciprocal rank fusion; each hit says what matched. Meaning alone stays the default: it did
  better on broad questions, hybrid on exact names and part numbers.
- CLI `wikicraft-mcp vault embed [--max N]` makes the vectors; the model (about 130 MB) is
  downloaded once to `%LOCALAPPDATA%\wikicraft\models`. CLI `wikicraft-mcp vault rag "..."`.
- Watched vaults that already have vectors keep them current in the background, 64 notes at a
  time. Watching alone never downloads the model. `WIKICRAFT_NO_EMBED=1` turns it off.

### Changed
- Vectors live in the vault index (index version 3), never in the vault folder.
  `wikicraft-mcp.exe` is about 30 MB larger (ONNX Runtime linked in, no extra DLL).

### Fixed
- An older WikiCraft still running (for example an MCP server an editor started before an
  update) refuses a newer vault index instead of wiping and rebuilding it.

## v0.4.0 (2026-12-07)

Document spaces, skins, and vault spaces V1 to V3.

### Added
- Document spaces (crate `wikicraft-docs`): scanned and digital papers kept encrypted at rest
  (age post-quantum keys, each member's key wrapped under their passphrase), printable recovery
  sheet, members, import, Inbox, PDF text layer and Tesseract OCR (German and English),
  full-text search, document types with retention rules (Austrian BAO as data; check with your
  Steuerberater), dates, Due board, reminders, `.ics` export and filing suggestions.
- Window: Documents, Due and Audit tabs, lock screen and idle lock, scan dialog for WIA scanners
  (prescan, scan area, pages), `[[doc:<id>]]` links from wiki pages. CLI `wikicraft-mcp docs ...`.
- Agent access to documents, off by default: key remembered in Windows Credential Manager on
  request, levels Off, Dates, Metadata or Content, five read-only MCP tools `wiki_docs_*`, every
  agent call in the audit log.
- Business spaces: `docs create --business`, `remove-member` (re-encrypts everything without
  them), `retention`, and the Steuerberater export `export-year` (readable copies plus
  `index.csv`).
- `docs verify-backup FOLDER` checks a backup copy without changing it; `docs ocr` shows whether
  OCR works. The setup.exe installs the OCR models in `tessdata\` beside the program.
- Vault spaces V1 (crate `wikicraft-vault`): `wikicraft-mcp vault add | list | sync | status |
  search | read` indexes a folder of markdown notes into a disposable index outside the folder
  and never writes to the folder. Moves are detected by content.
- Vault spaces V2: MCP tools `wiki_vault_notes`, `wiki_vault_search`, `wiki_vault_nav` in the
  memops `adn_*` argument shape, `--adn-aliases` for the memops names, the write path (write,
  edit, delete to `.trash`, move, quick, daily; refused while a vault is read-only), and a file
  watcher in `mcp` and `serve` (`WIKICRAFT_NO_WATCH=1` to skip).
- Vault spaces V3: View > Vault (DE: Notizen), a read-only reader with vault picker, folder
  tree, search, clickable wiki-links, backlinks and outgoing links, sync status, Sync now.
- `wikicraft --note <identifier> --screenshot <png>` saves a picture of the window for reviews.
- Skins: opt-in craft skins and the Archive Paper skins in View > Skin.
- Tier 4 menu bar (File, Edit, View, Insert, Modify, Commands, Window, Help) in English and
  German, with shortcuts (Ctrl+N, Ctrl+S, Ctrl+O, Ctrl+E, F5, F2, Ctrl+K, Ctrl+Shift+F).
  `wikicraft --smoke` checks the real menus.
- `scripts/release.ps1` builds the NSIS per-user installer.

### Changed
- No built-in path to `mcp-central-docs` any more; set `WIKICRAFT_MCD_ROOT` or keep it as a
  sibling folder.
- `extract_wiki_links` moved to `wikicraft-vault`; `wikicraft-core` re-exports it.

### Fixed
- The window, the CLI and the MCP server can have one document space open at the same time
  without overwriting each other's changes.
- Vault index: several processes opening a new index at once no longer wreck it; a sync no
  longer drops a note written by another process meanwhile.

## v0.3.1 (2026-11-13)

### Changed
- Accepting an ADR emits one bus event. The demo seed is marked as demo.

## v0.3.0 (2026-11-11)

### Added
- High-contrast theme (WCAG 7:1) with light and dark mode; settings in
  `%LOCALAPPDATA%\wikicraft\settings.json`.
- Markdown reader and editor with in-place edit and save; clickable `[[wiki-links]]`, backlinks,
  FTS5 search and a link graph.
- Documentation ingest drawer for `mcp-central-docs` sections and any local folder.
- GitHub wiki sync both ways (`wiki_gh_pull`, `wiki_gh_push`, `wiki_gh_status`), with generated
  `_Sidebar.md` and `_Footer.md`.
- Static site export (`wiki_site_export`): no CDN, theme toggle, client-side search, ADR matrix,
  ready for GitHub Pages.
- HTTP and MCP on one port (`wikicraft-mcp serve --port 11261`): `/health`, `/api/status`,
  `/api/pages`, `/api/adrs`, `/api/search`, `/mcp`.
- Folder watcher (`wikicraft-mcp watch <dir>`) that ingests changed markdown files.
- `.mcpb` bundle and the `scripts/release.ps1` pipeline.

## v0.2.0 (2026-11-11, alpha)

### Added
- Two-way GitHub wiki synchronization; 16 MCP tools.
- `GITHUB_WIKI.md` guide.

### Changed
- LF line endings enforced (`.gitattributes`), clippy configuration, rustfmt.

## v0.1.0 (2026-11-11, alpha)

### Added
- First release: SQLite store, wiki core, stdio MCP server and egui desktop app.
- High-contrast theme, demo seed, `mcp-central-docs` section ingest, wiki reader.
- Binaries named to the fleet standard: `wikicraft.exe` (app) and `wikicraft-mcp.exe` (CLI and
  MCP server), shipped as plain executables.

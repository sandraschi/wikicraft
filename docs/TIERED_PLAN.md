# WikiCraft - Tiered Execution Plan

**Parent Standard:** [`RUST_ARTCRAFT_STANDARD.md`](../../mcp-central-docs/standards/RUST_ARTCRAFT_STANDARD.md)  
**Menu Bar Standard:** [`CRAFT_MENU_BAR_STANDARD.md`](../../mcp-central-docs/standards/rust-artcraft/CRAFT_MENU_BAR_STANDARD.md)  
**Architecture Model:** 4-Tier ArtCraft Incremental Delivery  
**Status:** Active  

---

## Architecture Flow

```
Tier 1: Core Engine ──> Tier 2: MCP / CLI ──> Tier 3: Desktop UI ──> Tier 4: Menu Bar, Help & Packaging
(wikicraft-core)       (wikicraft-mcp)       (wikicraft-app)       (Hardened Workstation)
```

---

## Tier Specifications

### Tier 1 - Core Markdown & Link Graph Engine (`wikicraft-core`, `wikicraft-store`)
- [x] L1 `Command::dispatch` universal wiki execution bus.
- [x] SQLite WAL database with FTS5 sub-millisecond full-text search.
- [x] Local markdown tree crawler and wiki-link (`[[target]]`) parser.
- [x] Bidirectional link graph topology and backlink indexer.
- [x] Architecture Decision Record (ADR) lifecycle manager (`proposed`, `accepted`, `rejected`, `superseded`).
- [x] Cross-craft event emission (`adr.accepted` -> fleet bus).
- [x] `#![forbid(unsafe_code)]` and zero-panic clippy lints.

### Tier 2 - Headless Driver & FastMCP (`wikicraft-mcp`)
- [x] Unified CLI `wikicraft-cli` with `--json` output.
- [x] FastMCP stdio server communicating over JSON-RPC 2.0.
- [x] GitHub Wiki bi-directional sync driver.
- [x] Headless `--smoke` verification without window initialization.

### Tier 3 - Desktop Workstation UI (`wikicraft-app`)
- [x] Immediate-mode `egui` 0.37 / `wgpu` workstation (`craft-biz-ui`).
- [x] Space and page tree navigation with live markdown document viewer.
- [x] Split-pane editor, incoming backlinks drawer, and ADR registry view.

### Tier 4 - Craft Menu Bar Standard, Help Suite & Hardened Verification
- [x] Universal 8-menu bar (`File`, `Edit`, `View`, `Insert`, `Modify`, `Commands`, `Window`, `Help`) with `switch_on_hover` (via `craft_biz_ui::bookend`; WikiCraft items in `crates/wikicraft-app/src/menus.rs`, English and German).
- [x] Mandatory 5-dialog Help suite (`Command Palette...`, `Keyboard Shortcuts...`, `Project Files & Docs...`, `Licenses & Notices...`, `About WikiCraft`). The shared bookend binds the palette to `Ctrl+Shift+P` and shortcuts to `Ctrl+/`; `Ctrl+K` inserts a wiki-link here.
- [x] Fleet UI/UX Pattern 2 adherence: the top button row and the menus go through one action dispatcher (`apply_action`); the Ingest, GitHub Wiki and Export drawers are View toggles. Docking panels (`Window > Reset Panel Layout`) is not built and stays disabled.
- [x] Tofu Guard verification (every menu label, hint and top-row label, both languages, against the bundled fonts; unit test and `--smoke`).
- [x] Headless `--smoke` parity validation (`wikicraft --smoke` checks the real WikiCraft menus, not the bare bookend).
- [ ] Standalone release binary packaging and NSIS installer: `scripts/release.ps1` now builds `dist/wikicraft-<version>-setup.exe` with `installer/craft-installer.nsi` (skip with `-SkipInstaller`). Not yet run on Windows; tick this after the first successful release run.

- [x] Suite shell (2026-12-24): the standalone window runs on `craft_biz_ui::app::Shell` (`crates/wikicraft-app/src/suite.rs`): rail, standard menus, Help Center, palette, signals dock, shell skins and the shared chat dock. The bookend window above stays behind `--classic`; SMBCraft still embeds `WikiCraftApp::render_embedded`. Open: page bodies and view text are English only (i18n is a separate block), and the page reader still shows `**bold**` unrendered (move it to the shared Markdown renderer).

### Tier 5 - Vault Spaces (memops functionality, `wikicraft-vault`)

Design: [`specs/2026-12-01-vault-spaces-design.md`](specs/2026-12-01-vault-spaces-design.md).

- [x] V1 read-only index: vault registry (`vaults.toml`), per-vault index outside the vault folder, frontmatter / tags / wiki-links / FTS5, reconcile with move detection, identifier resolution, search (text, title, permalink, tag), backlinks, CLI `wikicraft-mcp vault ...`. Checked against a copy of the live memops vault on 2026-12-01: 3,444 notes indexed, files byte-identical before and after.
- [x] V2 MCP tools `wiki_vault_notes` / `wiki_vault_search` / `wiki_vault_nav`, `--adn-aliases`, write path (atomic rename, hash check), file watcher with lock election, multi-process concurrency test. Done 2026-12-03; `rag` answers from full text until V4.
- [x] V3 vault view in the desktop app (View > Vault: vault picker, folder tree, search by text / title / tag / permalink, note reader with clickable wiki-links, backlinks and outgoing links, sync status, Sync now). Done 2026-12-07 as a read-only reader; editing notes from the window is not built (agents write through the MCP tools).
- [x] V4 semantic search behind the `semantic` cargo feature. Done 2026-12-08: fastembed with BAAI/bge-small-en-v1.5 (the memops model), chunks and vectors in the vault index (schema v3), cosine search, `rag` by meaning with full-text fallback, `vault embed` / `vault rag`, background embedding for vaults that already have vectors. An older wikicraft now refuses a newer index instead of wiping it.

### Tier 6 - Skins (`craft-biz-ui` skin module, wired into `wikicraft-app`)

Design: [`specs/2026-12-02-document-spaces-design.md`](specs/2026-12-02-document-spaces-design.md) section 9. Plan: [`plans/2026-12-02-document-spaces-and-skins-plan.md`](plans/2026-12-02-document-spaces-and-skins-plan.md).

- [x] S0 extract the DevCraft engine into `craft-biz-ui` (default skin = current theme, contrast test for every skin). Done in `craft-biz` before this plan (68dac49, `craft_biz_ui::skins`, already used by DevCraft and about ten other apps, with contrast and backdrop-clipping tests). Added 2026-12-03: `SkinPalette::tokens()` so suite-token apps take the skin's colours, with a contrast test. WikiCraft keeps the suite theme as its default (skins are opt-in), so the shared default skin did not have to change.
- [x] S1 `View > Skin` (Suite Theme, the 9 skins, Next Skin, Day / Night, Animate Backdrop, Skin Settings Drawer; English and German), top-row skin button and Sun/Moon (through `apply_action`), the bookend Light/Dark switch mapped to Daylight Studio, `skin.json` plus `appearance.json` (on/off, next to `ui.json`), `--smoke` checks every skin. Done 2026-12-03.
- [ ] S2 backdrops kept off reading surfaces, markdown colours from skin tokens, Archive Paper skins, golden screenshots. Partly done 2026-12-03: the body sits on one solid skin card with the backdrop only in a 14 pt gutter; markdown and all body colours come from the skin tokens; animated backdrops start frozen in WikiCraft. Open: Archive Paper skins (a change to the shared `SkinId` list, coordinate with the other apps), golden screenshots (needs a GPU or the Linux CI renderer). Archive Paper and Archive Paper Night added to the shared list on 2026-12-03 (appended, so existing indices stay; devcraft, lenscraft and splatcraft checked), with a light-aware Sun/Moon toggle. Still open: golden screenshots.
- [ ] S3 opt-in for the other back-office crafts (optional).
- [ ] S4 skin as CSS variables for a published site (with PUB, later).

### Tier 7 - Document spaces (`wikicraft-docs`)

Same design (sections 1 to 8) and plan.

- [x] D0 spikes: OCR engine (`ocrs` vs `tesseract-rs`), PDF (`hayro`, `lopdf`), toasts, `age` multi-recipient. Done 2026-12-03 on MOCK scans, results in `specs/2026-12-03-document-spaces-d0-results.md`: Tesseract (`deu+eng`) chosen, `ocrs` dropped (no umlauts); `age` post-quantum keys; in-memory SQLite approach confirmed; `hayro` and `lopdf` enough. Still to do: the OCR run on about ten of Sandra's real scans.
- [x] D1 encrypted store core, keys, lock, recovery sheet, no-plaintext-on-disk test. Done 2026-12-05: crate `wikicraft-docs` (layout and `docspace.toml`, `age::pq` member keys wrapped under scrypt, in-memory SQLite image in `db.age` with `temp_store = MEMORY`, random-named `blobs/*.age`, atomic writes, keyed blake3 duplicate check, recovery sheet as text, QR SVG and printable HTML, unlock with recovery key and passphrase reset, add member with re-encryption, import from bytes or file, export with audit, FTS with `remove_diacritics 2`, `is_document_space` for the publish refusal). 15 tests, including no plaintext or private key in any file, interrupted save, wrong passphrase, recovery, two members and an outsider, source file untouched, and a real-cost unlock (1.9 s on Goliath). Not in D1: the optional "Remember on this PC" key cache and enforcing the idle lock (the space reports `idle_for()`; the app locks it in D4).
- [x] D2 intake, Inbox, text layer and OCR, FTS, `wikicraft-mcp docs ...` CLI. Done 2026-12-05: `text` module (PDF text layer via `lopdf`; scans via Tesseract `deu+eng`, image PDFs rendered by `hayro` at the scan's own resolution), background `TextWorker`, `needs_text` / `apply_text` / `set_text_manual` (manual text wins) / `file` (Inbox) / `verify` (also on a backup copy), CLI `docs create | confirm-recovery | add-member | import | list | search | show | text | file | export | verify | audit`, Tesseract models pinned to `deu,eng` in `.cargo/config.toml`. Left for later: watched folder and drag and drop (D4 with the app), shipping the models with the release (D7).
- [ ] D2s scanner workflow (design section 12): scanner list, 75 dpi prescan, scan area (drag or preset), final scan cropped in software, add page, straight into the encrypted Inbox via `pagescan` (feature `scanner`). CLI first, scan dialog in D4. CLI done 2026-12-05 (`docs scanners | prescan | scan --area a4|a5|letter|id|receipt|auto|x,y,w,h --dpi --color --feeder --duplex --pages`), checked on the CanoScan LiDE 400 (USB): prescan 10 s (31 s the first time), 150 dpi A5 scan plus OCR 13 s, nothing readable written to disk. Open: the scan dialog with the visual prescan and a dragged area (D4).
- [x] D3 types, retention rules, dates, reminders, filing suggestions. Done 2026-12-05: `rules/types.toml` (19 types, personal and business, BAO 7-year retention from year end with a "check with your Steuerberater" note on every rule, 24-month Gewährleistung for receipts, reminder offsets per type; issuers), `dates` (notice periods over month ends and leap years, yearly renewals, retention ends), `suggest` (type, issuer, document date, valid from, expiry or payment due, yearly Hauptfälligkeit, notice period, each with the line it came from; ignores birth and booking dates; works on OCR text without umlauts), store methods `dates` / `set_dates` / `update_meta` / `due` / `reminders` / `suggest` / `apply_suggestion` (fills empty fields only) / `ics` (titles only on request), schema v2 with an upgrade from v1, CLI `docs types | edit | suggest [--apply] | due | reminders | ics`. Nothing is ever deleted when retention ends. Desktop toasts wait for the app (D4).
- [x] D4 desktop UI: Documents view, viewer, Due board, audit log, `[[doc:...]]` links. Done 2026-12-06: `Documents`, `Due` and `Audit` in the window (English and German menus, through `apply_action`). Space switcher, create, unlock, 10-minute idle lock, recovery sheet shown once and refused inside the space. Inbox, filters (type, owner, issuer, tag, year), FTS search, import by path. Viewer on a neutral grey frame with zoom (buttons and Ctrl+wheel), page thumbnails, OCR text with correction, details, dates, suggestions, related documents. Due board (90 days, overdue, retention ended; nothing is deleted) and the audit log. `[[doc:id]]` on a wiki page opens the document, with a drawn lock while the space is locked. Scanner section: device list, 75 dpi prescan, preset or a dragged area, scan straight into the Inbox. Not done: golden screenshots (needs a GPU pass; mock documents only when they are taken).
- [x] D5 agent access levels with confirm fence and audit. Done 2026-12-06 with Sandra's choice of a remembered key instead of a live confirm fence (design section 13): "Remember on this PC" via `keyring` (Windows Credential Manager), agent level stored in the encrypted database, read-only stdio tools `wiki_docs_status | list | due | show | read`, no text search below `content`, every call audited as `agent` (refused and unknown tools too), window section "Agent access (MCP)", CLI `docs agent --level` and `docs remember on|off`. 7 tests in `tests/agent.rs` (one against the real Credential Manager on Windows) and an end-to-end MCP stdio check.
- [x] D6 business flavour, staff recipients, SMBCraft library API, Steuerberater export. Done 2026-12-06 (library and CLI): `Flavour` personal or business in `docspace.toml` (old spaces read as personal), `remove_member` re-encrypts every document and the database for the remaining members (refuses self and unknown ids; copies made earlier stay readable with the old key), `retention(today, within_days)`, `export_year(year, types, dest)` writes readable copies to `dest/<year>/<type>/` plus `index.csv` (semicolon, BOM, CRLF for Excel; never overwrites; each file audited). SMBCraft API surface documented in `space/business.rs`. CLI `docs create --business | flavour | remove-member | retention --days | export-year YEAR --dest --type`. 4 tests in `tests/business.rs` and a CLI end-to-end run on a MOCK space. Also removed the hardcoded `mcp-central-docs` path from `locate_mcd_root` (now `WIKICRAFT_MCD_ROOT`, then sibling folders). Open: window UI for members, flavour and export (CLI only so far).
- [x] D7 hardening, backup verify, docs, release. Done 2026-12-07: several programs on one space (`space/guard.rs`): every operation reloads when `db.age` changed (size and time), saves compare the content hash and refuse with `Changed` instead of overwriting, `lock` after another program's save just closes; agents open read-only and write audit entries as encrypted files in `pending/`, merged and deleted by the next save of a person. Read-only `verify_backup` (`space/backup.rs`, CLI `docs verify-backup PATH [--recovery-file]`): documents present, decrypt and match the keyed hash, stray files listed, nothing written. `docs ocr`. Release v0.4.0 ships deu/eng tessdata in the setup.exe (`tessdata\`, optional `EXTRA_DIR` in the NSIS script) and as plain assets; release smoke checks the models are found beside the exe. 5 tests in `tests/hardening.rs`. Open: golden screenshots (need a GPU), the real-scan OCR accuracy check, window UI for D6.

Published spaces (draft design `specs/2026-12-02-published-spaces-design.md`, tiers PUB0 to PUB5) are not scheduled yet; they must refuse document spaces.

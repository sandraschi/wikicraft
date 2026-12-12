# WikiCraft: Product Requirements Document

## Part 1: What WikiCraft Is (For Founders & Friends)

Every small business carries critical knowledge in the founders' heads: how to onboard a new teammate, why a key technical decision was made, how a recurring process works, or what the company handbook says. When someone asks a question six months later, nobody can find the answer.

**WikiCraft** is a clean, local-first company handbook and knowledge base. You write plain Markdown pages linked together like a personal encyclopedia, record important architecture and business decisions in a structured log, search everything instantly offline, and export a clean static website or sync with a repository wiki whenever you want.

WikiCraft also keeps two other kinds of things in the same place. Document spaces hold the papers people lose (contracts, insurance policies, invoices, ID copies), encrypted on your own disk, read by OCR and watched for deadlines. Vault spaces open an existing folder of markdown notes without changing it, so you and your AI assistants can search it by words or by meaning, with no cloud service involved.

**What WikiCraft deliberately does not do:** It does not trap your notes in a proprietary cloud format. Every page stays readable, portable Markdown on your own machine.

---

## Part 2: Engineering & Acceptance Specification

Status 1 December 2026. The window has all eight menus: File, Edit, View, Insert, Modify, Commands, Window, and Help, in English and German. File has New Page, Save Page, Import Folder, Export Static Site, Open Site Folder, and Refresh. Insert adds a wiki-link, code block, table, or heading at the editor cursor and creates a new proposed ADR. Modify has Edit Page, Discard Changes, and Tidy Markdown. Commands runs search, the demo seed, MCD section ingest, GitHub wiki pull, push, and status, and site export. Open Recent, Save As, Find / Replace, Rename Slug, Update ADR Status, and Refactor Links below are still the target. Undo and the canvas items are still disabled.

Earlier status, 13 November 2026: FTS5, wiki-links, ADR state, and a GitHub wiki export exist. The test suite is five functions under version 0.3.0. The window has File, Edit, View, Window, and Help. View switches Pages, ADRs, Search, and Graph. The New, Open, and Save rows below are still the target. Undo, cut, and the canvas items are on the menu and disabled.

## 1. Executive Summary

`wikicraft` is the central documentation, knowledge repository, and Architecture Decision Record (ADR) management system of the Back-Office Craft Suite (`craft-biz`). It provides a local-first, zero-cloud alternative to enterprise wiki platforms with sub-millisecond full-text search and bidirectional link topology tracking.

## 2. Key Capabilities

- **Local Markdown Tree Ingestion:** Automatically crawls local repositories, directories, or curated fleet documentation trees (`mcp-central-docs`), extracting wiki links (`[[target]]`) and indexing markdown into SQLite WAL and FTS5.
- **Fast Full-Text Search (FTS5):** Sub-millisecond snippet queries without cloud dependencies, latency, or telemetry leaks.
- **ADR Governance & Event Bus:** Formally tracks architectural decisions across lifecycle states (`proposed`, `accepted`, `rejected`, `superseded`) and automatically publishes `adr.accepted` bus events across fleet applications via `craft-biz`.
- **Bidirectional Wiki-Link Graph:** Automatically parses `[[page-slug]]` / `[[target|label]]` syntax and computes outgoing edges and incoming backlinks.
- **GitHub Wiki Synchronization:** Bi-directional synchronization with GitHub Wiki repositories (`<repo>.wiki.git`), with automated `_Sidebar.md` table of contents generation and `Home.md` integration.
- **High-Contrast Desktop Workstation:** Native `egui 0.37` desktop application with high-contrast WCAG 7:1 theming (`craft-biz-ui`), light/dark mode switching, live document viewer with formatted headers/code blocks, and inline page editor.
- **Instant Bootstrapping:** One-click `🌱 Seed Demo` and `📂 Ingest Docs` (MCD Standards, Patterns, Operations, Troubleshooting, Architecture) for zero-friction setup.
- **Zero-Cloud Air-Gapped Operation:** Eliminates external vendor subscription fees and preserves confidential system design data.

## 3. Replaces & Cost Savings

- **Replaces:** Confluence (\$60/seat/mo), Notion Team (\$100/seat/mo), Slite (\$10/seat/mo).
- **Cost Reduction:** 100% elimination of recurring cloud subscription fees, zero latency, and guaranteed availability during network partitioning or offline field work.

## 4. UI/UX Architecture & Menu Bar Standard

In accordance with [`CRAFT_MENU_BAR_STANDARD.md`](../../mcp-central-docs/standards/rust-artcraft/CRAFT_MENU_BAR_STANDARD.md):
- **Pattern 2 (Viewport-Centric Craft Workstation):** Persistent markdown reading viewport and split-pane live editor with document tree navigation. Top quick button row acts as accelerators into the `View` menu. To add a new wiki view or graph visualizer:
  1. Register a visibility toggle in the `View` or `Window` menu.
  2. Add an entry in the sidebar Space / Page tree toolbox.
  3. Wire the action directly into the universal `Command::dispatch` bus.
- **Top Menu Bar Hierarchy:**
  - `File`: New Page (`Ctrl+N`), Open Workspace / Doc Tree (`Ctrl+O`), Open Recent ▸, Save Page (`Ctrl+S`), Save As... (`Ctrl+Shift+S`), Export Markdown / HTML (`Ctrl+E`), Close (`Ctrl+W`), Quit (`Ctrl+Q`).
  - `Edit`: Undo (`Ctrl+Z`), Redo (`Ctrl+Y`), Cut, Copy, Paste, Select All, Find / Replace (`Ctrl+F`), Preferences (`Ctrl+,`).
  - `View`: Page Viewport, Split Live Editor, Backlinks / Graph Panel, ADR Registry, FTS Search Console, Theme (`Dark`/`Light`).
  - `Insert`: Insert Wiki-Link (`[[link]]`), Add Code Block, Insert Table, Create ADR Record.
  - `Modify`: Format Markdown, Rename Slug, Update ADR Status, Refactor Links.
  - `Commands`: Run FTS Search, Ingest Local Markdown Tree, Sync GitHub Wiki, Reindex Backlinks, Emit ADR Event.
  - `Window`: Reset Layout, Reading Viewport, Page Tree Drawer, Backlinks Dock.
  - `Help` (Mandatory 5-Dialog Suite): `Command Palette...` (`Ctrl+K`), `Keyboard Shortcuts...` (`F1`), `Project Files & Docs...`, `Licenses & Notices...`, `About WikiCraft`.
- **Behavioral Mechanics:** Smooth `switch_on_hover` between top-level menus, zero-unsafe immediate-mode rendering, and headless `--smoke` parity.

## Vault spaces (memops functionality)

Status 12 December 2026: tiers V1 to V4 are built and released (v0.4.0, v0.4.1); the switch from
memops is not done. Earlier status, 1 December 2026: tier V1 built, CLI only and read-only. Design:
`docs/specs/2026-12-01-vault-spaces-design.md`. Plan for V1: `docs/plans/2026-12-01-vault-spaces-v1.md`.

A vault space serves an existing folder of markdown notes (Sandra's memops vault first) with the
files as the source of truth and a disposable index outside the folder. The goal is that WikiCraft
can take over from advanced-memory-mcp: same notes, same `adn_notes` / `adn_search` / `adn_nav`
call shapes for agents, a write path that cannot half-write a note, and visible sync state.

- Built (V1): crate `wikicraft-vault`; vault registry; index of frontmatter, tags, full text and
  wiki-links; reconcile with move detection; identifier resolution; search by text, title,
  permalink and tag; backlinks; `wikicraft-mcp vault add | list | sync | status | search | read`.
- Built (V2, 2026-12-03): MCP tools `wiki_vault_notes` / `wiki_vault_search` / `wiki_vault_nav`
  in the memops shape, `--adn-aliases`, the read-only gate, the write path (whole-file writes
  renamed into place, edits that keep frontmatter and line endings and do not overwrite a
  concurrent change, delete to `.trash`, move, quick, daily, memops file names and frontmatter),
  file watcher with one elected process per vault. Plan: `docs/plans/2026-12-03-vault-spaces-v2.md`.
- The live memops vault (`C:\Users\sandr\.advanced-memory\vault`) is registered as vault `main`,
  read-only, since 2026-12-03.
- Built (V3, 2026-12-07): View > Vault in the desktop window, a read-only reader (vault picker,
  folders, search, note with wiki-links, backlinks, outgoing links, sync status, Sync now).
- Cutover preparation (2026-12-07): devcraft's memory connector takes `DEVCRAFT_ADN_URL`, so
  it can search WikiCraft (`wikicraft-mcp --adn-aliases serve`) instead of the memops daemon.
- Built (V4, 2026-12-08): semantic search behind the `semantic` cargo feature. Local model
  BAAI/bge-small-en-v1.5 through fastembed (no cloud call), notes chunked (1000 chars, 200
  overlap), vectors kept in the vault index, brute-force cosine search. `rag` uses it,
  `vault embed` and `vault rag` on the CLI, the watcher keeps opted-in vaults current. Builds
  without the feature answer `rag` from full text and say so. Plan:
  `docs/plans/2026-12-08-vault-spaces-v4.md`. Live vault: 3,445 notes, about 21,000 chunks,
  embedded in 28 minutes on the CPU; the index grew from 47.5 to 127 MB.
- Released (v0.4.1, 2026-12-12): release builds have semantic search on. `rag` has
  `mode: "hybrid"` (CLI `--hybrid`), reciprocal rank fusion of meaning and full-text matches.
  Meaning alone stays the default: on five real prompts it did better for broad questions,
  hybrid for exact names and part numbers. An older WikiCraft now refuses a newer vault index
  instead of wiping it.
- Not built: editing vault notes in the window; the cutover from memops.
- Out of scope: memops distillers, skill tooling, import/export formats, LLM enrichment,
  multi-machine sync.

## Document spaces (scanned and digital papers)

Status 12 December 2026: built and released in v0.4.0 (Tier 7, D0 to D7). Open: the visual
scan dialog with a dragged scan area (D2s; the scanner CLI and preset areas work). Earlier
status, 2 December 2026: designed, not built. Design:
`docs/specs/2026-12-02-document-spaces-design.md`. Plan (Tier 7, phases D0 to D7):
`docs/plans/2026-12-02-document-spaces-and-skins-plan.md`.

A third kind of space, next to wiki and vault spaces, for papers people lose: Meldezettel, ID
copies, insurance policies, contracts, invoices, warranties; for a small business also the books
and receipts it must keep (with SMBCraft).

- Encrypted at rest with `age` (originals, OCR text, thumbnails and the database); originals are
  never changed; a printed recovery sheet is required at creation.
- Never publishable; separate registry, storage and index from wiki and vault spaces.
- Local OCR (German and English) and PDF text layers; full-text search.
- Dates are the core: expiry, renewal, notice periods (Kündigungsfristen), retention (BAO, as a
  rules file to verify with the Steuerberater); Due board, optional toasts and `.ics` export.
  Nothing is ever deleted automatically.
- Agent access off by default; per-space levels (dates, metadata, content); content held for
  confirmation in the app; every access audited.
- paperless-ngx (GPL-3.0) is a feature reference only; no code is taken from it.

## Skins

Status 12 December 2026: S0 and S1 built and released in v0.4.0 (View > Skin, the shared skin
engine in `craft-biz-ui`); S2 done except golden screenshots (backdrop kept to the gutter,
markdown colours from skin tokens, Archive Paper and Archive Paper Night); S3 and S4 not started. Earlier status, 2 December 2026: designed, not built
(Tier 6, phases S0 to S4, same plan).
The DevCraft skin engine (9 palettes, card frames, backdrops, Sun/Moon) moves into the shared
`craft-biz-ui` crate as a `skin` module, so WikiCraft and the other back-office crafts can opt in.
The default skin equals the current theme; every skin passes 7:1 body-text contrast in both modes;
backdrops never sit behind reading or document surfaces; scans are always shown on a neutral
frame; Reduce motion stops animated backdrops; Ctrl+wheel zoom works everywhere. WikiCraft adds an
Archive Paper skin pair for reading.

# wikicraft

![License: MIT OR Apache-2.0](https://img.shields.io/badge/license-MIT%20OR%20Apache--2.0-blue.svg)
![Rust 1.90+](https://img.shields.io/badge/rust-1.90%2B-orange?logo=rust)
![MCP stdio](https://img.shields.io/badge/MCP-stdio-purple)
![ArtCraft harness](https://img.shields.io/badge/ArtCraft-harness-green)

> Local-first Markdown documentation, SQLite FTS5 full-text search, GitHub Wiki synchronizer, and Architecture Decision Record (ADR) lifecycle studio.
>
> **Owner's Manual (Read on iPhone / Tablet / Desktop)**: Download the [**EPUB 3 e-book**](https://github.com/sandraschi/wikicraft/releases/download/v0.4.0/wikicraft-manual-v0.4.0.epub) (Apple Books, Kindle, Kobo, Calibre) or the [**Print-Ready A5 PDF**](https://github.com/sandraschi/wikicraft/releases/download/v0.4.0/wikicraft-manual-v0.4.0.pdf) ([source files](docs/booklet/)).

![WikiCraft Studio](docs/screenshots/01_wikicraft_studio.png)

Part of the **Back-Office Craft Suite** (`craft-biz`). Replaces Confluence (\$60/seat/mo), Notion Team (\$100/seat/mo), and Slite with zero-cloud latency, complete privacy, bidirectional GitHub Wiki synchronization, and air-gapped reliability.

## Install

Tell Claude, Cursor, Antigravity, or OpenCode: **Install wikicraft from github sandraschi.**

```powershell
powershell -NoProfile -ExecutionPolicy Bypass -File scripts\install-craft.ps1
```

Installs the Windows app and the CLI (Start Menu shortcut, CLI on the user PATH). `-RegisterClients` also registers the MCP exe with the IDEs that are installed. `-Clients cursor,claude-desktop` limits that list. `-Mcpb` installs the Claude Desktop extension bundle.

## Features

- **Local-First SQLite WAL:** Zero-cloud latency, ACID reliability, embedded single-file storage in `%LOCALAPPDATA%\wikicraft\wikicraft.db`.
- **SQLite FTS5 Full-Text Search:** Instant sub-millisecond search across thousands of markdown documents with highlighted snippets.
- **GitHub Wiki Bidirectional Sync:** Direct clone, pull, and push integration with any `https://github.com/<owner>/<repo>.wiki.git` repository, with automated `_Sidebar.md` navigation generation and `Home.md` mapping.
- **ADR Lifecycle State Machine:** Formal governance of architectural decisions across `proposed`, `accepted`, `rejected`, and `superseded` states.
- **Wiki-Link Topology Graph:** Parses `[[page-slug]]` and `[[target|label]]` syntax; tracks bidirectional outgoing edges and incoming backlinks.
- **High-Contrast Desktop Workstation (`egui 0.37`):** Built with `craft-biz-ui` high-contrast tokens (WCAG 7:1 compliant), Dark/Light theme switching, structured markdown reader, live page editor, and sidebar search filter.
- **1-Click Fleet Documentation Ingestion:** Ingest curated `mcp-central-docs` sections (`Standards`, `Patterns`, `Operations`, `Troubleshooting`, `Architecture`) or any local folder into SQLite WAL + FTS5 in seconds.
- **Bootstrap Seed:** One-click `🌱 Seed Demo` button to populate sample architecture docs and ADRs instantly.
- **Dual Surface:** Native desktop app (`wikicraft`) for human operators + stdio & HTTP JSON-RPC MCP server (`wikicraft-mcp`) with 25 tools (17 wiki, 3 vault, 5 read-only document-space tools; 28 with `--adn-aliases`) for autonomous AI coding agents.
- **Static Site Export (`site-export`):** Generates standalone static HTML websites ready for GitHub Pages (`gh-pages`) with responsive WCAG 7:1 dark/light stylesheet, client search filter, and ADR matrix.
- **Dual Transport Gateway (HTTP + MCP on port 11261):** Concurrent HTTP server with `/health`, `/api/status`, `/api/pages`, `/api/adrs`, `/api/search?q=...`, and `/mcp` endpoints.
- **Live Filesystem Watcher:** Background directory watcher (`wikicraft-mcp watch <dir>`) auto-ingesting modified and newly created markdown files in real-time.
- **Anthropic `.mcpb` Bundle:** Fully validated `@anthropic-ai/mcpb` distribution package with automated release pipeline (`scripts/release.ps1`).
- **Fleet Bus Integration:** Automatically publishes `adr.accepted` and `wiki.page.updated` bus signals across fleet applications via `craft-biz` bus.

## Quick Start

### 1. Launch Desktop Workstation

```powershell
.\start.ps1        # or .\start.bat
# or directly:
target\release\wikicraft.exe
```

### 2. Command Line Interface (CLI) & MCP Server

```bash
# Seed initial demo documentation and ADRs
wikicraft-mcp seed-demo

# Check status and document counts
wikicraft-mcp status

# Synchronize with a GitHub repository wiki
wikicraft-mcp gh-pull sandraschi/wikicraft
wikicraft-mcp gh-status sandraschi/wikicraft
wikicraft-mcp gh-push sandraschi/wikicraft --message "docs: sync from WikiCraft"

# Export standalone static HTML website
wikicraft-mcp site-export ./dist/site

# Run concurrent HTTP/MCP server on port 11261
wikicraft-mcp serve --port 11261

# Watch a directory for real-time markdown updates
wikicraft-mcp watch d:/Dev/repos/mcp-central-docs/standards

# Save or update a markdown page
wikicraft-mcp page-save architecture/db "Database Architecture" "We use SQLite WAL with [[architecture/overview]]."

# Search documentation with highlighted snippets
wikicraft-mcp search "SQLite"

# Propose an Architecture Decision Record (ADR)
wikicraft-mcp adr-save ADR-001 "Adopt Rust 2021" proposed "Need memory safety" "Adopt Rust across fleet" "Zero runtime overhead"

# Import an entire folder of markdown documents
wikicraft-mcp tree-import d:/Dev/repos/mcp-central-docs/standards

# Launch MCP server on stdio for AI coding agents
wikicraft-mcp mcp
```

## MCP Server Tools (17)

When launched with `wikicraft-mcp mcp`, the server exposes these 17 wiki tools over JSON-RPC stdio, plus the 3 vault tools and 5 document-space tools described below and in `docs/TOOLS.md` (25 in all):

| Tool | Parameters | Description |
|---|---|---|
| `wiki_status` | none | Reports database health, page counts, ADR counts, and link counts. |
| `wiki_page_save` | `id`, `title`, `content` | Saves or updates a markdown documentation page and extracts `[[wiki-links]]`. |
| `wiki_page_get` | `id` | Retrieves a page by ID with backlinks and outgoing links. |
| `wiki_page_list` | none | Lists all documentation pages with version numbers and modification dates. |
| `wiki_page_delete` | `id` | Deletes a documentation page by ID. |
| `wiki_page_search` | `query` | Runs SQLite FTS5 full-text search and returns highlighted snippet matches. |
| `wiki_page_backlinks` | `id` | Discovers all pages that link to the specified page ID. |
| `wiki_adr_save` | `id`, `title`, `status`, `context`, `decision`, `consequences`, `superseded_by` | Creates or updates an ADR with status transitions and emits bus events. |
| `wiki_adr_get` | `id` | Fetches details and history of an Architecture Decision Record. |
| `wiki_adr_list` | none | Lists all Architecture Decision Records. |
| `wiki_tree_import` | `path` | Recursively indexes a folder of markdown files into SQLite WAL + FTS5. |
| `wiki_seed_demo` | none | Seeds the database with initial architecture docs, cross-links, and sample ADRs. |
| `wiki_gh_pull` | `repo` | Clones or pulls a GitHub repository wiki (`owner/repo`) and ingests pages into SQLite. |
| `wiki_gh_push` | `repo`, `message` (opt) | Exports pages and ADRs, auto-generates `_Sidebar.md`, and pushes via git to GitHub Wiki. |
| `wiki_gh_status` | `repo` | Inspects local clone state, remote wiki URL, and last commit for a GitHub Wiki. |
| `wiki_site_export` | `out_dir` | Exports pages and ADRs to a standalone static HTML website. |
| `wiki_inbox_drain` | none | Acknowledges and clears pending signals in the wiki event bus inbox. |

## Document spaces (v0.4.0)

Encrypted papers beside the wiki: Meldezettel, policies, contracts, invoices. Originals, text and
the metadata database are encrypted at rest (age post-quantum keys); a printed recovery sheet
opens the space if a passphrase is lost. Import or scan (WIA scanners), OCR in German and English,
search, document types with retention rules, a Due board for deadlines and notice periods,
reminders, `.ics` export, business spaces with members and a Steuerberater export. Agents see
nothing unless the user allows a level (Off, Dates, Metadata, Content); every access is audited.

```powershell
wikicraft-mcp docs create Haushalt --member Joe --recovery-out sheet.html
wikicraft-mcp docs confirm-recovery
wikicraft-mcp docs import scan.pdf --title "Haushalt Polizze"
wikicraft-mcp docs due
wikicraft-mcp docs verify-backup E:\Backup\docspaces\default
```

Design: `docs/specs/2026-12-02-document-spaces-design.md`. Window: View > Documents.

## Vault spaces (V2: MCP tools, writing, watcher)

A vault is a folder of markdown notes that stays the source of truth. WikiCraft keeps a
disposable index beside it and answers queries from that index. Indexing and reading never
write to the vault folder. This is the first tier of moving the memops (advanced-memory-mcp)
note store into WikiCraft; design in `docs/specs/2026-12-01-vault-spaces-design.md`.

What works today (v0.3.1 + unreleased):

```powershell
wikicraft-mcp vault add depot C:\path\to\notes      # register; new vaults are read-only
wikicraft-mcp vault list
wikicraft-mcp vault sync                            # index new, changed, moved, deleted notes
wikicraft-mcp vault status
wikicraft-mcp vault search "FastMCP AND portmanteau"
wikicraft-mcp vault search Bumi --type tag          # also: title, permalink
wikicraft-mcp vault read "Some Note Title"          # by path, permalink, title or file name
```

- Frontmatter (`title`, `type`, `permalink`, `tags`), `[[wiki-links]]` and backlinks are indexed.
- A renamed or moved note is recognised by its content and not re-indexed.
- The registry is `%LOCALAPPDATA%\wikicraft\vaults.toml`; each index is
  `%LOCALAPPDATA%\wikicraft\vaults\<name>.db`. Delete an index and the next sync rebuilds it.
- If the vault folder is missing (unplugged drive, renamed folder) sync fails and keeps the index.

Since V2 (2026-12-03) agents reach vaults over MCP:

- Three tools, `wiki_vault_notes`, `wiki_vault_search`, `wiki_vault_nav`, with the argument
  shape of the memops tools. `wikicraft-mcp --adn-aliases mcp` also offers them as `adn_notes`,
  `adn_search`, `adn_nav`, so agents set up for memops need no changes. Details in `docs/TOOLS.md`.
- Writing: write, edit (append, prepend, replace section, find and replace), delete (moved to the
  vault's `.trash`, never erased), move, quick capture, daily note. Each write is on disk and
  indexed before the call returns; files are written whole and renamed into place, edits keep the
  frontmatter bytes and line endings, and a note changed by another program meanwhile is not
  overwritten. New notes get memops-style file names and frontmatter.
- A vault refuses writes while `read_only = true` in `vaults.toml`, which is how new vaults start.
- `mcp` and `serve` watch every registered vault, so edits from Cursor, Typora or old memops show
  up in the index within a second. One process per vault watches.

Since V3 (2026-12-07) the desktop window has **View > Vault**: pick a vault, walk its folders,
search by text, title, tag or permalink, read a note with clickable `[[wiki-links]]`, see what
links to it and what it links to, and press Sync now. The view reads only; the window keeps the
index current while it is open. `wikicraft --note <identifier> --screenshot <png>` saves a
picture of the view for reviews.

Since V4 (2026-12-08) `rag` finds notes by meaning, with a local embedding model
(BAAI/bge-small-en-v1.5, the model memops used) and no cloud call. It is a build option:

```powershell
cargo build --release -p wikicraft-mcp --features semantic   # about 30 MB larger
wikicraft-mcp vault embed            # vectors for every note; downloads the model (~130 MB) once
wikicraft-mcp vault rag "how does the robot gateway talk to the mesh?"
```

- The model is cached in `%LOCALAPPDATA%\wikicraft\models`; vectors live in the vault's index,
  so the vault folder is still never written. `vault embed --max 200` does part of the work.
- Over MCP, `rag` embeds up to 25 waiting notes per call, then searches; the result says
  `"engine": "semantic"` and how many notes still wait. A build without the feature, or with no
  model, answers from full text and says so (`"engine": "fts"` plus the reason).
- `mode: "hybrid"` (CLI `vault rag --hybrid`) also weighs full-text matches. It helps when the
  exact words matter (a model name, a card like "4090") and can hurt broad questions, where
  notes sharing many common words push out the best meaning matches, so it is not the default.
- A watched vault that already has vectors keeps them current in the background, 64 notes at a
  time. Watching alone never downloads the model. `WIKICRAFT_NO_EMBED=1` turns this off.

Not built yet: editing vault notes in the window, the cutover from memops. The wiki tools and the wiki itself are unchanged; the server
now lists 25 tools (with the five read-only document-space tools added in Tier 7 D5), or 28 with
`--adn-aliases`.

## Product Requirements

- [Product Requirements Document (PRD)](docs/PRD.md) — plain-language overview (Part 1) and engineering specification (Part 2).

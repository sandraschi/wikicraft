# WikiCraft Help

WikiCraft is a local handbook: markdown pages linked with `[[wiki-links]]`, a log of decisions
(ADRs), full-text search, a static website export and a GitHub wiki sync. It can also open a
folder of notes (vault spaces) and keep encrypted papers (document spaces). Everything stays on
your machine unless you push or export it yourself.

## Get Started

1. **Start the app.** Open WikiCraft from the Start menu (after the setup.exe) or run
   `wikicraft.exe`. The window opens on View > Pages; a new wiki has no pages yet.
2. **Load sample pages.** Choose Commands > Seed Demo. Sample architecture pages, wiki-links and
   ADRs appear in the page list on the left; they are marked as demo content, so you can tell them
   from your own.
3. **Read and follow a link.** Click a page in the list (type in the filter box to narrow it
   down). Click any `[[link]]` in the text to jump to that page; the pages that link back are
   listed under the text.
4. **Make your first edit.** Press F2 (Modify > Edit Page), change the text, insert a link with
   Ctrl+K (Insert > Wiki-Link), then press Ctrl+S (File > Save Page). The page shows your change
   at once.
5. **Export a website.** Press Ctrl+E (File > Export Static Site) and pick a folder. Open its
   `index.html` in a browser: a standalone site with search and the ADR matrix, no internet
   needed. File > Open Site Folder takes you there.

## Functions

- **Pages.** Write, read and delete markdown pages. Window: File > New Page, Modify > Edit Page,
  File > Save Page. CLI: `page-save`, `page-get`, `page-list`, `page-delete`. MCP:
  `wiki_page_save`, `wiki_page_get`, `wiki_page_list`, `wiki_page_delete`.
- **Links and backlinks.** `[[page-id]]` links pages; every page lists what links to it.
  Window: Insert > Wiki-Link, View > Wiki Graph. CLI: `backlinks <id>`. MCP:
  `wiki_page_backlinks`.
- **Decision log (ADRs).** Decisions as proposed, accepted, rejected or superseded. Window:
  View > ADR Matrix, Insert > Create ADR Record. CLI: `adr-save`, `adr-get`, `adr-list`. MCP:
  `wiki_adr_save`, `wiki_adr_get`, `wiki_adr_list`.
- **Full-text search.** Window: View > Search, Commands > Run FTS Search (Ctrl+Shift+F). CLI:
  `search <query>`. MCP: `wiki_page_search`.
- **Import markdown folders.** Window: File > Import Folder, View > Ingest Drawer, Commands >
  Ingest MCD Section. CLI: `tree-import <dir>`, `watch <dir>`. MCP: `wiki_tree_import`.
- **GitHub wiki sync.** Window: View > GitHub Wiki Drawer, Commands > Pull GitHub Wiki / Push
  GitHub Wiki / GitHub Wiki Status. CLI: `gh-pull`, `gh-push`, `gh-status`. MCP: `wiki_gh_pull`,
  `wiki_gh_push`, `wiki_gh_status`.
- **Static website.** Window: File > Export Static Site, Commands > Export Site Now. CLI:
  `site-export <dir>`. MCP: `wiki_site_export`.
- **HTTP and MCP on one port.** CLI: `serve [--port 11261]`.
- **Vault spaces.** A folder of notes, indexed and searched (also by meaning), never written
  unless you allow it. Window: View > Vault. CLI: `vault add`, `sync`, `search`, `read`, `embed`,
  `rag`. MCP: `wiki_vault_notes`, `wiki_vault_search`, `wiki_vault_nav`.
- **Document spaces.** Encrypted papers with OCR, dates and reminders. Window: View > Documents /
  Due Board / Audit Log, File > Import Documents. CLI: `docs ...`. MCP: `wiki_docs_status`,
  `wiki_docs_list`, `wiki_docs_due`, `wiki_docs_show`, `wiki_docs_read`.
- **Skins.** Window: View > Skin.
- **Status and counts.** CLI: `status`. MCP: `wiki_status`.

The Reference part further down describes each of these in detail.

## Usage (GUI, CLI & MCP)

### In the window

Write a decision down: Insert > Create ADR Record adds the next numbered ADR as `proposed`. Fill
in context, decision and consequences, save with Ctrl+S, then find it in View > ADR Matrix and
filter by status. Accepting an ADR sends one `adr.accepted` event to the other back-office crafts.

### On the command line

`wikicraft-mcp.exe` sits next to `wikicraft.exe`. Every command prints JSON:

```powershell
wikicraft-mcp status
```

```json
{
  "actor": "sandr",
  "adrs_count": 3,
  "app": "wikicraft",
  "links_count": 50,
  "pages_count": 587,
  "status": "ok",
  "version": "0.4.1"
}
```

(The numbers are from one real wiki; yours will differ.) More: `wikicraft-mcp search "backup AND
restore"`, `wikicraft-mcp site-export C:\temp\site`, `wikicraft-mcp tools --markdown` for the full
tool list.

### For agents (MCP)

Add WikiCraft to the agent's MCP config (Claude Desktop, Cursor and others use this shape):

```json
{
  "mcpServers": {
    "wikicraft": {
      "command": "C:\\Users\\<you>\\AppData\\Local\\Programs\\WikiCraft\\wikicraft-mcp.exe",
      "args": ["mcp"]
    }
  }
}
```

The agent then sees the `wiki_*` tools listed under Functions; for example `wiki_page_search`
with `{"query": "release"}` returns matching pages with snippets. `docs/TOOLS.md` lists every
argument.

## Tips & Tricks

- Ctrl+K inserts `[[...]]` at the cursor; type the page id between the brackets.
- Vault search understands FTS5 syntax: `wikicraft-mcp vault search "mesh NOT daily"`.
- F5 (File > Refresh) re-reads the database after another program (an agent, the CLI) changed it.
- `wikicraft-mcp watch <dir>` keeps a folder of markdown files imported as you edit them.
- For notes searched by meaning, `vault rag --hybrid` helps when the exact words matter (a model
  name, a part number); plain `vault rag` is better for broad questions.
- Ctrl+mouse wheel zooms the whole window, help included.
- Export the site into a folder you serve with GitHub Pages; it needs no server code.

## Common Pitfalls & Safety

- **A GitHub wiki push publishes everything.** `gh-push` exports all pages and ADRs, commits and
  pushes them. The wiki of a public repository is public. Check what is in the wiki first.
- **Document spaces: keep the recovery sheet.** Without the passphrase and without the recovery
  sheet a document space cannot be opened by anyone, including WikiCraft. The sheet is shown once
  at creation; print or save it outside the space folder.
- **"Remember on this PC"** lets anyone signed in to this Windows account open the document space
  without the passphrase. Turn it on only on a machine only you use.
- **The Steuerberater export is readable.** `docs export-year` writes unencrypted copies; delete
  the folder once it has been handed over.
- **Vault writes are real.** With `read_only = false` agents can change and move notes in that
  folder (deleted notes go to the vault's `.trash`). New vaults start read-only.
- **Keep all copies of WikiCraft on the same version.** An older WikiCraft refuses a vault index
  written by a newer one; update it (and restart editors that keep an old MCP server running).
- **`serve` listens on 127.0.0.1** (this machine only). Passing another `--host` makes the wiki
  reachable from the network; do that only on a network you trust.

## Planned Extensions

From `docs/TIERED_PLAN.md` and `docs/PRD.md` (as of 2026-12-13):

- Scan dialog with a visual prescan and a scan area dragged with the mouse (D2s; the scanner
  command line and preset areas work today).
- Skins: reference screenshots of every skin (S2), skins for the other back-office crafts (S3),
  skins for a published site (S4).
- Editing vault notes in the window (agents can already write through the MCP tools).
- Moving from the old memory server (memops) to vault spaces for good.
- Menu items still to come: Open Recent, Save As, Find / Replace, Rename Slug, Update ADR Status,
  Refactor Links, Undo.

## Other Crafts

- **Back-office crafts (SMBCraft and the suite)** get accepted decisions: accepting an ADR sends
  an `adr.accepted` event on the craft-biz bus.
- **DevCraft** can search your notes: point its memory connector (`DEVCRAFT_ADN_URL`) at
  `wikicraft-mcp --adn-aliases serve`.
- **advanced-memory-mcp (memops)** shares its note folder: a vault space reads the memops vault,
  and `--adn-aliases` offers the memops tool names.
- **mcp-central-docs** supplies standards, patterns and runbooks: Commands > Ingest MCD Section
  (set `WIKICRAFT_MCD_ROOT`, or keep it as a sibling folder).
- **GitHub** holds a copy of the wiki: `gh-pull` and `gh-push`.

## Reference

The sections below are the full reference.

# WikiCraft Quick Reference

## Desktop Workstation (`wikicraft.exe`)

Launch via:
```powershell
.\start.ps1        # or .\start.bat
# or directly:
target\release\wikicraft.exe
```

### Key UI Features
- **High-Contrast Theming:** Dark and Light mode toggle in the top-right header with WCAG 7:1 compliant color tokens.
- **Documentation Tree & Filter:** Browse pages by ID/title with a real-time `🔍 Filter pages...` search bar.
- **Interactive Markdown Reader:** Structured rendering for `#`/`##`/`###` headings, monospace code blocks, and indented lists.
- **Clickable Wiki-Links & Backlinks:** Clicking any `[[target]]` link or backlink pill instantly navigates to that page.
- **Page Editor:** Toggle `✏️ Edit Page` to modify titles and markdown content with `💾 Save`.
- **🌱 Seed Demo:** Bootstrap sample architecture docs, wiki links, and ADRs with a single click.
- **📂 Ingest Docs:** 1-click batch ingestion of `mcp-central-docs` sections (`Standards`, `Patterns`, `Operations`, `Troubleshooting`, `Architecture`) or any custom markdown directory.
- **🌐 GH Wiki Sync:** 1-click bidirectional synchronization drawer for any `sandraschi/<repo>` GitHub Wiki (Pull, Push with auto-generated `_Sidebar.md`, Status).
- **🚀 Export Site:** 1-click generation of standalone static HTML documentation sites with responsive WCAG 7:1 dark/light stylesheet, client search filter, and ADR matrix.
- **🏛️ ADR Matrix:** Filterable table tracking architectural decisions across `proposed`, `accepted`, `rejected`, and `superseded` states.
- **🕸️ Wiki Graph:** Interactive topology view mapping outgoing links and incoming backlinks.

---

## CLI & MCP Server (`wikicraft-mcp.exe`)

```bash
# General status and counts
wikicraft-mcp status

# Markdown Pages
wikicraft-mcp page-save <id> <title> <content>
wikicraft-mcp page-get <id>
wikicraft-mcp page-list
wikicraft-mcp page-delete <id>
wikicraft-mcp search <query>
wikicraft-mcp backlinks <id>

# Architecture Decision Records (ADRs)
wikicraft-mcp adr-save <id> <title> [status] [context] [decision] [consequences] [--superseded-by <id>]
wikicraft-mcp adr-get <id>
wikicraft-mcp adr-list

# Directory Import & Live Watcher
wikicraft-mcp tree-import <directory-path>
wikicraft-mcp watch <directory-path> [--poll-interval-secs 2]

# Static Site Export
wikicraft-mcp site-export <out-dir>

# HTTP & MCP Dual Transport Gateway (port 11261)
wikicraft-mcp serve [--port 11261] [--host 127.0.0.1]

# GitHub Wiki Synchronization
wikicraft-mcp gh-pull <repo>
wikicraft-mcp gh-push <repo> [--message <msg>]
wikicraft-mcp gh-status <repo>

# Bootstrap Demo Data
wikicraft-mcp seed-demo

# Event Bus Inbox
wikicraft-mcp inbox-drain

# Run as Stdio MCP Server for AI Coding Agents
wikicraft-mcp mcp

# Inspect Tool Specifications
wikicraft-mcp tools [--markdown]
```

## Vault spaces (read-only, CLI)

A vault is a folder of markdown notes that WikiCraft indexes without ever writing to it.

```powershell
# Register a folder (new vaults are read-only); the first one becomes the default
wikicraft-mcp vault add depot C:\path\to\notes
wikicraft-mcp vault list

# Index new, changed, moved and deleted notes
wikicraft-mcp vault sync [--vault depot]
wikicraft-mcp vault status [--vault depot]

# Search: full text (FTS5 boolean syntax), or by title, permalink, tag
wikicraft-mcp vault search "mesh NOT daily"
wikicraft-mcp vault search Bumi --type tag --limit 20

# Read one note by path, permalink, title or file name (shows backlinks)
wikicraft-mcp vault read "robotics/robofang-mesh"

# Search by meaning (builds with --features semantic): make vectors once, then ask
wikicraft-mcp vault embed [--vault depot] [--max 200]
wikicraft-mcp vault rag "what did I decide about the gateway?" [--limit 5]
# Also weigh exact words (model names, part numbers)
wikicraft-mcp vault rag "local model on the 4090" --hybrid
```

Registry: `%LOCALAPPDATA%\wikicraft\vaults.toml` (override with `WIKICRAFT_VAULTS`).
Index per vault: `%LOCALAPPDATA%\wikicraft\vaults\<name>.db`, safe to delete.
Over MCP: `wiki_vault_notes`, `wiki_vault_search`, `wiki_vault_nav` (memops argument shape).
Run `wikicraft-mcp --adn-aliases mcp` to also offer them as `adn_notes`, `adn_search`, `adn_nav`.
Writes need `read_only = false` for that vault in `vaults.toml`; deleted notes go to the
vault's `.trash` folder. `mcp` and `serve` watch the vaults (`WIKICRAFT_NO_WATCH=1` to skip).
Semantic search: `vault embed` downloads the model (about 130 MB) to
`%LOCALAPPDATA%\wikicraft\models` once and stores vectors in the index, not the vault. After
that, watched vaults keep their vectors current (`WIKICRAFT_NO_EMBED=1` to skip). Without the
`semantic` build, `rag` answers from full text and says so (`"engine": "fts"`).
In the window: View > Vault (German: Ansicht > Notizen) browses, searches and reads the
default vault; Sync now re-reads the folder. It does not edit notes. For a review picture: `wikicraft --note "Some Note" --screenshot C:\temp\vault.png`.

# Document spaces (Tier 7)

Encrypted papers, separate from the wiki and from vault notes. The window tabs are Documents, Due and Audit. Menus: File > Import Documents, View > Documents / Due Board / Audit Log, Commands > Lock All Document Spaces. A wiki page links a paper with `[[doc:<id>]]`; a locked space shows a lock beside that link and opens the lock screen.

Spaces live under `%LOCALAPPDATA%\wikicraft\docspaces` (or `WIKICRAFT_DOCSPACE`). Unlock takes about two seconds. The space locks itself after 10 minutes idle. The recovery sheet is shown once at creation; save it outside the space folder. Import leaves the source file where it is. The Due board lists overdue dates, the next 90 days, and retention ended. Retention ended means the paper may be destroyed; WikiCraft does not delete it.

The same store is on the CLI as `wikicraft-mcp docs ...` (create, import, search, due, scan). Agent tools that can read document text are not built yet (D5).
Update 2026-12-13: they were built in v0.4.0 (D5); see "Agent access to document spaces" below.

## Agent access to document spaces

Off by default. In Documents, open "Agent access (MCP)": choose what agents may see (Off, Dates,
Metadata, Content) and switch on "Remember on this PC" so the MCP server can open the space.
Remembering the key means anyone signed in to this Windows account can open the space without
the passphrase. Agents only read; each access is in the Audit log as `agent`. The same on the
CLI: `wikicraft-mcp docs agent --level dates` and `wikicraft-mcp docs remember on`.

## Business spaces and the Steuerberater export

A space created with `wikicraft-mcp docs create NAME --business` (or switched with `docs flavour business`)
is meant for a small firm with several members. `docs remove-member ID` takes a member out and
re-encrypts everything without them; copies they made before stay readable with their old key.
`docs retention --days 365` lists retention ends. `docs export-year 2025 --dest FOLDER [--type Eingangsrechnung]`
writes READABLE copies to `FOLDER\2025\<type>\` with an `index.csv` for Excel. Hand the folder to
the Steuerberater, then delete it. These are CLI only for now.

## Several programs on one space, backups

The window, `wikicraft-mcp docs ...` and the MCP server may all have the same space open. Each
of them reloads before it acts, so an import from the command line shows up in the open window.
If two of them save at the very same moment, the second is told to try again; nothing is
overwritten. Agents never write the database: their audit entries wait in the `pending` folder
of the space until the next save by a person merges them.

Back up the whole space folder with any backup tool; it is encrypted already. To check a backup:

    wikicraft-mcp docs verify-backup E:\Backup\docspaces\default
    wikicraft-mcp docs verify-backup E:\Backup\docspaces\default --recovery-file sheet.html

The check reads only: every document must decrypt and match its fingerprint. It lists missing
and damaged documents and stray files, and writes nothing to the backup. Keep the recovery sheet
apart from the backup: together they open it.

`wikicraft-mcp docs ocr` shows whether OCR is ready and where the models are.

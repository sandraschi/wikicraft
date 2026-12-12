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

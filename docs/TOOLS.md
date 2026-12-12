# WikiCraft MCP & Transport Reference

WikiCraft exposes 17 Model Context Protocol (MCP) tools over stdio JSON-RPC, HTTP JSON-RPC gateway on port 11261, and CLI.

## MCP Tools (17 Tools)

These are the wiki tools. The server lists 25 tools in all: these 17, the 3 vault tools and the
5 read-only document-space tools further down; 28 when started with `--adn-aliases`.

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
| `wiki_site_export` | `out_dir` | Exports documentation and ADRs to a standalone static HTML website ready for GitHub Pages (`gh-pages`). |
| `wiki_inbox_drain` | none | Acknowledges and clears pending signals in the wiki event bus inbox. |

## Dual Transport (HTTP + MCP on port 11261)

Run the server with:
```powershell
wikicraft-mcp serve --port 11261
```

Available HTTP endpoints:
- `GET /health`: Health probe reporting status, app name, version, and active port.
- `GET /api/status`: Store statistics (page count, ADR count, link count).
- `GET /api/pages`: List all documentation pages.
- `GET /api/adrs`: List all Architecture Decision Records.
- `GET /api/search?q=<query>`: SQLite FTS5 full-text search.
- `POST /mcp`: JSON-RPC 2.0 MCP endpoint (`initialize`, `tools/list`, `tools/call`, `ping`).
- CORS headers (`Access-Control-Allow-Origin: *`) are active for all endpoints.

## Live Filesystem Watcher

Monitor a directory for real-time changes and auto-ingest modified or new markdown files:
```powershell
wikicraft-mcp watch "D:\Dev\repos\mcp-central-docs\standards" --poll-interval-secs 2
```

## Static Site Export

Export the entire knowledge store to a standalone static HTML website with responsive high-contrast styling and instant client-side search:
```powershell
wikicraft-mcp site-export "./dist/site"
```

## Vault tools (3, plus 3 optional aliases)

Since 2026-12-03 the server also has three vault tools (20 tools then; 25 since the document-space
tools of 2026-12-06). They take
the memops argument shape: one argument `op` holding `operation` and its fields (flat arguments
are accepted too). `project` names the vault; without it the default vault is used. Every
result is `{"success": true, "operation": ..., "summary": ..., "result": {...}}`.

| Tool | Operations |
|---|---|
| `wiki_vault_notes` | `write` (title, content, folder = inbox, tags), `read` (identifier), `edit` (identifier, mode = append / prepend / replace_section / find_replace, content, section, find_text), `delete` (to the vault `.trash`), `move` (identifier, destination), `quick` (content, tags), `daily` (content, tags) |
| `wiki_vault_search` | `query` (text, search_type = text / title / permalink / tag, page, page_size), `rag` (prompt, limit, min_score, mode = semantic / hybrid; ranked by meaning in a `semantic` build: embeds up to 25 waiting notes first, result has `"engine": "semantic"` and `"pending"`; `mode: "hybrid"` fuses full-text matches in by reciprocal rank fusion, `"engine": "hybrid"`, each hit says what `matched` (meaning, words); otherwise full text with `"engine": "fts"`, `"fallback": "fts"` and the reason in `"note"`), `reindex` |
| `wiki_vault_nav` | `ls` (path), `recent` (timeframe: today, yesterday, 12h, 7d, 2w), `status`, `sync`, `backlinks` (identifier), `build_context` (url, depth 1-3, max_related) |

`wikicraft-mcp --adn-aliases mcp` (or `serve`) also lists them as `adn_notes`, `adn_search`,
`adn_nav`, so agents configured for memops work unchanged. Without the flag those names are
refused. Not ported: `adn_search` operation `external` and every other `adn_*` tool.

Write operations fail on a vault whose `read_only` is true (the default for a new vault).
Identifiers resolve by path, `memory://<vault>/<permalink>`, permalink (written, or derived
from the path as memops does), title, then file name.

`mcp` and `serve` also watch every registered vault for changes made by other programs
(`WIKICRAFT_NO_WATCH=1` turns that off). One process per vault watches.

## Document spaces (Tier 7 D5, stdio only)

Read-only tools for the encrypted document space. They are offered by `wikicraft-mcp mcp`
(stdio) and never by `serve` (HTTP). The MCP server opens the default space
(`WIKICRAFT_DOCSPACE` or `%LOCALAPPDATA%\wikicraft\docspaces\default`) only with a key the user
chose to remember on this PC, and shows only what the space's agent level allows. Every call
except `wiki_docs_status` is written to the space's audit log as `agent`, refused ones included.

| Tool | Needs level | Arguments |
|------|-------------|-----------|
| `wiki_docs_status` | none | none; returns the space name and the agent level |
| `wiki_docs_list` | `dates` | `query` (title, type, issuer; tags at `metadata`; document text only at `content`), `inbox_only`, `limit` |
| `wiki_docs_due` | `dates` | `days` (default 90) |
| `wiki_docs_show` | `dates` | `id`; tags and notes at `metadata`, text length at `content` |
| `wiki_docs_read` | `content` | `id`, `max_chars` (default 20000) |

Levels: `off` (default), `dates`, `metadata`, `content`. Set by the user in the window
(Documents > Agent access) or with `wikicraft-mcp docs agent --level`; the key with
`docs remember on|off` or the "Remember on this PC" switch. No tool changes, exports or deletes
anything.

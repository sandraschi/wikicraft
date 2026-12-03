# Vault spaces: memops functionality in WikiCraft

Status: approved by Sandra 2026-12-01. Tier V1 is built (see `docs/plans/2026-12-01-vault-spaces-v1.md`); V2 to V4 are not.

Correction, 2026-12-01: the first draft took `C:\Users\sandr\Documents\claude-depot` for the
live vault. It is a stale copy, last written 2026-04-20. The live memops vault is project `main`
in `C:\Users\sandr\.advanced-memory\config.json`: `C:\Users\sandr\.advanced-memory\vault`
(a git clone of `sandraschi/claude-depot`). Section 3 below is corrected. memops also has the
projects `chrono-glenn` and `highlypersonal`; each would be its own vault.
Date: 2026-12-01. Author: Claude (design), from a conversation with Sandra.

## 1. Intent

advanced-memory-mcp (memops) is Sandra's primary knowledge store and the note
tool every agent in the fleet calls. It has grown to 515 Python files and about
143,000 lines with 206 tool decorators (GitHub HEAD of 2026-11-23, v1.11.0), a
half-finished v2.0 extraction, and an open reliability bug in the write path
(BUG-048, three processes writing one SQLite + LanceDB + vault). She calls it
old and weak.

WikiCraft already does about half of the part she depends on: SQLite FTS5
search, wiki-link parsing with backlinks, folder ingest, a folder watcher, an
MCP server over stdio and HTTP, and an egui app.

This work adds a second kind of space to WikiCraft, a **vault space**, so that
WikiCraft can serve her existing markdown vault to agents and to herself, and
memops can later be retired. Sandra chose this over a separate `memopscraft`
repo on 2026-12-01.

## 2. Goals, non-goals, anti-goals

Goals

- G1. Serve an existing folder of markdown notes (the vault) with files as the
  source of truth and a disposable, rebuildable index.
- G2. Index frontmatter, tags, wiki-links and full text; keep the index in step
  with edits made by any program (Cursor, Windsurf, Typora, old memops).
- G3. Note tools that agents can switch to without changing their calls: the
  `adn_notes`, `adn_search` and `adn_nav` shapes memops exposes today.
- G4. A write path that cannot lose or half-write a note and never reports
  success before the file is on disk and indexed. A test guards this.
- G5. A vault view in the egui app with visible sync state and a Sync now
  button.
- G6. Old memops and WikiCraft can run against the same vault at the same time
  until Sandra decides to cut over.

Non-goals (not ported; each can come back later as its own decision)

- Distillers (arxiv, wikipedia, textbook, expert), skill import/creation/studio,
  audio, Typora and Notepad++ integration, zettelkasten tools, canvas,
  import/export to Notion, Joplin, Evernote, OneNote, PDF and Docsify, LLM
  enrichment (`adn_knowledge`, `adn_llm`), automation, inbox processing.
- The basic-memory entity/observation/relation graph. In a 400-file sample of
  the vault only 21 files had observation lines. They are indexed as plain text.
- `adn_search` operation `external`.
- Multi-machine sync.
- The cutover itself (repointing clients, stopping the memops NSSM daemon). That
  is a separate step Sandra triggers.

Anti-goals (the work has failed if any of these happens)

- Indexing, syncing or reading ever modifies, moves or deletes a vault file.
- The index becomes the only copy of anything.
- A write returns success and the note is missing, truncated or unindexed.
- The tools only work while some daemon happens to be up.
- Existing WikiCraft behaviour (pages, ADRs, GitHub wiki sync, site export, the
  17 `wiki_*` tools) changes or breaks.

## 3. Facts this design rests on (checked 2026-12-01)

WikiCraft, `main` at 5a979d8, v0.3.1

- Four crates: `wikicraft-store` (428 lines), `wikicraft-core` (1,590),
  `wikicraft-mcp` (708), `wikicraft-app` (1,399 + 407 menus).
- One database, `%LOCALAPPDATA%\wikicraft\wikicraft.db`, tables `pages`,
  `pages_fts`, `adrs`, `links`. The database is the truth for pages; folder
  import and the watcher copy file content into `pages`, one way.
- `Store::open` sets `journal_mode = WAL` and `foreign_keys = ON`. It sets no
  explicit `busy_timeout`.
- The watcher (`wikicraft-mcp watch <dir>`) polls: it rescans the tree every
  N seconds and compares mtimes. It does not notice deletions.
- Each `wikicraft-mcp` process (stdio, serve, watch) opens the database itself.
  The HTTP gateway (port 11261) is hand-written on `std::net::TcpListener` with
  the context behind a `Mutex`.
- Frontmatter is not parsed. There is no tag model.
- A branch `feat/tier4-menu-bar` is one commit ahead of `main` and is the
  checked-out branch in `D:\Dev\repos\wikicraft`.

The vault, `C:\Users\sandr\.advanced-memory\vault` (memops project `main`)

- 3,444 `.md` files, 16.1 MB, plus 186 other files, not counting `.git`. Dot-folders at the
  top: `.advanced-memory`, `.git`, `.obsidian-mcp-backups`, `.trash`. No notes inside them.
- The folder is a git repository. WikiCraft does not touch `.git`.
- Measured on the stale `Documents\claude-depot` copy (2,785 notes), random sample of 400:
  338 start with YAML frontmatter, 39 contain `[[` links, 21 contain observation lines.
- V1 run on a copy of the live vault: 3,444 notes, 4,050 distinct tags, 1,219 wiki-links of
  which 733 name a note that does not exist; first index 2.5 s, re-sync 0.12 s (debug build).
- Typical frontmatter keys: `title`, `type`, `permalink`, `tags` (YAML list).

memops tool contracts (live schema from the running server)

- Each tool takes one argument `op`, an object discriminated by `operation`.
- `adn_notes`: `write` (title, content, folder default `inbox`, tags, project),
  `read` (identifier, page, page_size), `edit` (identifier, mode in
  append/prepend/replace_section/find_replace, content, section, find_text),
  `delete` (identifier), `move` (identifier, destination), `quick` (content,
  tags), `daily` (content, tags default `daily-log`).
- `adn_search`: `query` (text, search_type in text/title/permalink/tag, page,
  page_size), `rag` (prompt, limit, min_score), `external`, `reindex` (mode in
  full/incremental).
- `adn_nav`: `ls` (path), `recent` (timeframe default `7d`, page, page_size),
  `sync`, `status`, `backlinks` (identifier), `build_context` (url, depth 1-3,
  max_related).

Lessons carried over from memops

- A path-only move must not trigger re-indexing of content (the v1.7.1 fix).
- Sync must be visible and triggerable by the user.
- BUG-048: fire-and-forget indexing plus several writer processes produced
  writes that timed out for the client and landed later, or not at all. The
  test suite forced synchronous indexing and so could not see it.

## 4. Approaches considered

1. **Vault spaces in WikiCraft (chosen by Sandra).** A second kind of space that
   points at a folder. Files are truth; an index follows them. A thin `adn_*`
   compatibility layer. Old memops keeps running beside it. Cost: WikiCraft
   carries two storage models.
2. Import once. Copy the vault into WikiCraft's `pages` table and retire the
   folder. Least code, but editors that write files directly stop working, which
   already caused a four-month indexing gap in memops.
3. Shared crate. Extract a vault-index crate used by WikiCraft and by a small
   separate memops server. Cleanest separation, most work, keeps a second repo.

Rejected earlier: a new `memopscraft` repo (rebuilds what WikiCraft has and
leaves three overlapping notes crafts), and a line-by-line port of memops.

## 5. Design

Items marked (call) are Claude's decisions, not Sandra's. Change any of them.

### 5.1 Shape

A new crate, `crates/wikicraft-vault`, holds everything vault-specific: the
index schema, scanning, sync, frontmatter, file writes, identifier resolution.
`wikicraft-store` and the `pages`/`adrs` model are not touched. (call)

`wikicraft-core` gains `Command` variants that dispatch into the vault crate, so
CLI, MCP and app keep going through the one dispatcher. `wikicraft-mcp`
registers the tools. `wikicraft-app` gains a vault view.

### 5.2 Vault registry and index location

- A vault is a name plus a root folder. The registry is a small file,
  `%LOCALAPPDATA%\wikicraft\vaults.toml`. (call)
- Each vault has its own index database,
  `%LOCALAPPDATA%\wikicraft\vaults\<name>.db`. Deleting that file loses nothing;
  the next start rebuilds it. The only things WikiCraft ever writes into the
  vault folder are notes and the `.trash` folder of 5.6. No index, lock or
  config file goes there. (call)
- A vault has a `read_only` flag, default **true**. While it is true every
  write operation returns a clear error. Sandra flips it per vault.
- memops `project` maps to the vault name. One vault is marked default.

### 5.3 Index schema (per vault database)

- `notes`: `path` (primary key, relative, forward slashes), `title`,
  `permalink`, `note_type`, `mtime_ns`, `size`, `content_hash`,
  `frontmatter_json`, `body`, `indexed_at`.
- `notes_fts`: FTS5 over `title`, `body`, `tags`.
- `tags`: (`path`, `tag`).
- `links`: (`source_path`, `target_raw`, `target_path` nullable). Unresolved
  links are kept with a null target and resolved when the target appears.
- `meta`: schema version, last full scan time, last watcher event time.

Opened with WAL and an explicit `busy_timeout` of 5 seconds. (Raised to 30 seconds in V2,
2026-12-03: four writers flushing files under the lock starved a waiter past 5 seconds when
the whole test suite ran in parallel.)

### 5.4 What gets indexed

- Files ending `.md` or `.markdown`. Folders whose name starts with a dot are
  skipped, as are `target` and `node_modules`. Other files are ignored and left
  alone.
- Frontmatter: an opening `---` line to the next `---` line, parsed as YAML.
  A file whose frontmatter does not parse is still indexed, with the whole file
  as body and a warning recorded in sync status. No file is skipped silently.
- Title: frontmatter `title`, else the first `# ` heading, else the file stem.
- Tags: frontmatter `tags` as a list or a comma-separated string.
- Links: the existing `extract_wiki_links` parser.

### 5.5 Sync

- Full reconcile: walk the tree; for each file compare (`mtime_ns`, `size`) to
  the index; if they differ, hash the content; if the hash also differs,
  re-index the note. A path present in the index and absent on disk is removed
  from the index. A new path whose content hash equals that of a path that just
  disappeared is a move: the row's path is updated and the body is not
  re-indexed.
- Watcher: file-system events (the `notify` crate with its debouncer) replace
  polling for vaults. A full reconcile also runs at start and every 10 minutes
  as a safety net, since event watchers can drop events. (call)
- Exactly one process per vault runs the watcher. It is elected by an exclusive
  lock file next to the index database. The lock is released when the process
  exits, and another process takes it over. (call)
- Every read or edit of a single note first checks that file's mtime and size
  and re-indexes it if needed, so a single-note answer is never stale even when
  no watcher is running.
- Sync state is always available: last full scan, last event, counts of
  indexed, changed, removed, and files with warnings.

### 5.6 Writes

- A write produces the full file content, writes it to a temporary file in the
  same folder, flushes it, and renames it over the target. Then the index is
  updated in the same call. The tool returns only after both. There is no
  background or deferred indexing on the write path.
- Text is UTF-8 without BOM, LF line endings.
- New notes get memops-compatible frontmatter (`title`, `type: note`,
  `permalink`, `tags`) so old memops reads them during the side-by-side period.
  File names and permalinks follow the patterns memops produces today; the
  builder reads them from the vault and from memops, not from this document.
- Edits to the body never rewrite the frontmatter bytes. Only a tag change
  rewrites the frontmatter block, and it keeps keys it does not know.
- An edit reads the file, applies the change, and before renaming checks that
  the file's hash is still what it read. If another program changed the file in
  between, the edit is re-applied to the new content, up to three times, then
  fails with a clear error. A gap of a few microseconds remains between the
  check and the rename; closing it fully would need a lock every other editor
  ignores anyway, so it is accepted and stated here.
- `delete` moves the file to a `.trash` folder in the vault root (skipped by
  the indexer as a dot-folder) with a timestamp suffix. It does not unlink.
  (call: memops deletes permanently; a recoverable delete is safer for a
  primary knowledge store and agents cannot tell the difference.)
- `move` renames the file and updates the index row; body is not re-indexed.

### 5.7 Concurrency (the BUG-048 answer)

Several processes may read and write the same vault at once: stdio servers
started by different IDEs, the HTTP server, the app. Safety does not depend on
a single daemon. (call)

- Files: atomic rename plus the hash check in 5.6.
- Index: SQLite transactions with WAL and `busy_timeout`. One transaction per
  note update.
- Watcher: one per vault via the lock in 5.5.

Why not memops' proxy-to-daemon rule: that rule exists because memops indexes
asynchronously into two stores from long-lived Python processes. Here indexing
is synchronous and the index is one SQLite file, so a second writer is ordinary
lock contention, and the tools keep working when no daemon runs.

This property is tested, not assumed: see 7.

### 5.8 Identifier resolution

An `identifier` resolves in this order: `memory://` URL (strip scheme and
project), exact relative path, permalink, exact title (case-insensitive), file
stem. If more than one note matches at the first level that matches, the call
fails and lists the candidates. Wiki-link targets resolve the same way.

### 5.9 MCP tools

Three portmanteau tools, with the memops argument shape (`op` object,
`operation` discriminator, same field names and defaults):

- `wiki_vault_notes`: write, read, edit, delete, move, quick, daily.
- `wiki_vault_search`: query (text, title, permalink, tag; FTS5 boolean
  syntax), reindex (full, incremental), rag (see 5.11).
- `wiki_vault_nav`: ls, recent, sync, status, backlinks, build_context
  (breadth-first over wiki-links to `depth`, capped by `max_related`).

Started with `--adn-aliases`, the server also registers the same three handlers
as `adn_notes`, `adn_search`, `adn_nav`. (call: native names keep WikiCraft's
own surface coherent; the aliases are what lets fleet agents switch without
edits.)

Not provided: `adn_search` operation `external`, and all other `adn_*` tools.
Calling an unsupported operation returns an error that names it as not ported.

Result shapes follow what memops returns where an agent is likely to depend on
it (note content, path, permalink, title, tags; result lists with snippet).
The builder records memops' actual responses for each operation against a copy
of the vault and matches the field names. Exact byte equality is not a goal.

### 5.10 App: vault view

A space switcher in the top row chooses between the wiki and each vault. In a
vault the left pane is the folder tree with a tag filter; the centre is the
note; the right drawer shows backlinks. Search covers the current vault.

```
[Wiki v] [claude-depot]            Search: [______________]   Synced 12:41  [Sync now]
+-------------------------+----------------------------------------+-------------+
| Tags: [all v]           |  Robofang & Yahboom: The Physical ...  | Backlinks   |
| > 00-INBOX              |  tags: RoboFang  Yahboom  Bumi         |  - Bumi MCP |
| > 01-PROJECTS           |  ------------------------------------  |  - Fleet... |
| v 02-AREAS              |  The "Physical Agency Mesh" is the     |             |
|     robotics.md         |  2026 integration architecture ...     |             |
| > 13-journal            |                                        |             |
+-------------------------+----------------------------------------+-------------+
| 2,785 notes | 0 changed | 3 with warnings | read-only                          |
+--------------------------------------------------------------------------------+
```

The status row shows sync state at all times and says when the vault is
read-only. Editing is disabled while it is. Existing app standards apply:
high contrast in both themes, Ctrl+mouse-wheel zoom, all actions through
`apply_action`, menu labels in English and German, Tofu Guard coverage.

### 5.11 Semantic search (last tier)

- Behind a cargo feature `semantic`, off by default, so the standard build does
  not pull in an ONNX runtime. (call)
- Embeddings from the `fastembed` crate (local, no network at query time).
- Vectors stored as blobs in the vault index and searched by brute-force cosine
  in memory. At this vault's size that is a few tens of megabytes and
  milliseconds; no vector database and no alpha-stage SQLite extension. Revisit
  if a vault passes roughly 100,000 chunks. (call)
- Until the feature is built or when it is compiled out, `rag` returns FTS
  results with `"fallback": "fts"` in the response, so an agent gets an answer
  and can see which kind. (call)

### 5.12 Existing watcher and import

`wikicraft-mcp watch` and `wiki_tree_import` keep their current behaviour for
the wiki. They are not rewired to the vault crate in this work.

## 6. Delivery tiers

Each tier ends with the repo green (fmt, clippy with the repo's deny lints,
tests) and a commit on `main`. Estimates are AI-assisted working days.

- V1 (1 day): `wikicraft-vault` crate: registry, index schema, scan, reconcile,
  move detection, frontmatter and tags, identifier resolution. CLI commands to
  add a vault, sync it, show status, search. Read-only.
- V2 (1 day): the three MCP tools and `--adn-aliases`; write path; watcher with
  lock election; the concurrency test.
- V3 (1 day): the vault view in the app.
- V4 (1 day): `semantic` feature.
- Docs in every tier: README, HELP, PRD, TOOLS, TIERED_PLAN, CHANGELOG_LATEST,
  AGENTS.md, added to and never trimmed.

Before any tier starts, `feat/tier4-menu-bar` should be merged or closed so the
work lands on a single trunk.

## 7. Verification

- Unit tests on synthetic vaults built in a temp folder: frontmatter variants
  (list tags, string tags, broken YAML, none), title fallbacks, link
  resolution, identifier ambiguity, move detection without body re-index,
  deletion, dot-folder skipping.
- No-touch test: hash every file in a fixture vault, run scan, reconcile,
  search, read and status, hash again; the two sets must be identical.
- Concurrency test: several OS processes each write and edit a few hundred
  notes in the same vault at once, some to the same notes. Afterwards every
  written note exists with complete content, no temporary files remain, and a
  fresh full rebuild of the index equals the live index.
- Crash test: kill a writer mid-run; no truncated note, no orphan index row
  after reconcile.
- Against real data: first on a copy of the live vault (never the original
  until Sandra flips `read_only`): full index time, note count equals the file
  count, a set of known searches returns the expected notes, and results are
  compared with memops for the same queries.

## 8. Rollout (Sandra decides each step)

1. Register the live vault (`.advanced-memory\vault`) read-only. Agents may use the search and read tools
   beside memops.
2. Flip `read_only` off. New notes go through WikiCraft; memops still runs and
   picks them up from disk.
3. Repoint clients to WikiCraft with `--adn-aliases`, stop the memops daemon.
   Out of scope here.

## 9. Left to the builder

- Crate versions, checked on crates.io at build time. Candidates seen on
  2026-12-01: `notify` 9.0, `notify-debouncer-full` 0.8, `serde_yaml_ng` 0.10
  or `gray_matter` 0.3 for frontmatter, `ignore` 0.4 for walking, `fastembed`
  7.8. Prefer an existing crate over hand-written code for each of these.
- Hash function, chunking for embeddings, exact lock-file mechanism on Windows.
- FTS5 tokenizer settings and snippet format.
- `recent` timeframe parsing (`today`, `yesterday`, `Nd`).
- `quick` and `daily` file naming, matched to what memops writes today.
- Module layout inside the new crate.

## 10. Open points for Sandra

None blocking. The calls in section 5 are the things most worth a second look:
separate index file per vault, no required daemon, recoverable delete, native
tool names plus aliases, brute-force vectors, `rag` falling back to FTS.

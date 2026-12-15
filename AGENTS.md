# WikiCraft - Agent Protocol and Architecture

## Overview
`wikicraft` is the documentation, knowledge base, and architecture decision repository for the Back-Office Craft Suite (`craft-biz`). It operates local-first on SQLite WAL with synchronous FTS5 indexing, fleet bus integration, and bidirectional GitHub Wiki synchronization.

## Workspace Layout
- `crates/wikicraft-store`: SQLite WAL schema (`pages`, `adrs`, `links`, and FTS5 index `pages_fts`).
- `crates/wikicraft-vault`: Vault spaces (memops functionality). Registry (`vaults.toml`), note parsing (frontmatter, tags, wiki-links), per-vault disposable index outside the vault folder, reconcile, identifier resolution, search. Hard rule: indexing and reading never write to a vault folder; tests `no_touch` and `vault_cli_roundtrip` guard it. Design in `docs/specs/2026-12-01-vault-spaces-design.md`. V1 is read-only and CLI only (`wikicraft-mcp vault ...`). V2 (2026-12-03) adds `write.rs` (all writes: temp file in the same folder, flush, rename, then index, under the index write lock; never write a vault file any other way), `naming.rs` (memops file name and permalink rules), `watch.rs` (one watcher per vault via a lock file beside the index), and in core `vault_tools.rs` (MCP tools `wiki_vault_*`, `adn_*` aliases behind `--adn-aliases`). Tests that must stay green: `no_touch`, `concurrent_writers_lose_nothing`, `many_processes_opening_a_new_index_at_once_do_not_wreck_it`, `four_servers_writing_at_once_lose_nothing`. The live memops vault is registered as `main` and stays `read_only = true` until Sandra flips it. V3 (2026-12-07): `crates/wikicraft-app/src/vault_ui.rs` is the View > Vault reader; it never writes a vault file. `wikicraft --note <id> --screenshot <png>` renders it for review. V4 (2026-12-08): `semantic.rs` (chunks, vectors in the index, cosine search; the fastembed model only behind the `semantic` feature, forwarded by core and mcp). Tests use a fake embedder; the real-model test is `#[ignore]`d (`cargo test -p wikicraft-vault --features semantic -- --ignored real_model`). Never let the watcher download a model for a vault that has no vectors yet. Never rebuild an index whose `user_version` is higher than `SCHEMA_VERSION`: an older build must refuse it (test `an_index_from_a_newer_wikicraft_is_refused_not_wiped`).
- `crates/wikicraft-core`: Core command dispatch, markdown scanner, wiki-link graph, GitHub Wiki git synchronizer, static HTML site generator, ADR state transitions, and 17 MCP tools.
- `crates/wikicraft-mcp`: Single-binary CLI (`wikicraft-mcp`), stdio JSON-RPC MCP server, concurrent HTTP gateway on port 11261, and live filesystem watcher.
- `crates/wikicraft-app`: Native `egui 0.37` desktop workstation (`wikicraft`) with high-contrast theming (`craft-biz-ui`), documentation tree filter, structured markdown viewer, page editor, ADR matrix, topology graph, GitHub Wiki sync drawer, and static site export drawer.
- `mcpb/`: Anthropic-standard MCP bundle manifest (`manifest.json`) and packaging for `wikicraft-v0.2.0.mcpb`.
- `scripts/`: Production release automation pipeline (`release.ps1`).

## MCP Tools (17)
- `wiki_status`: Health check, page/ADR/link counts.
- `wiki_page_save`: Store page content, parse `[[wiki-links]]`.
- `wiki_page_get`: Retrieve page, backlinks, and outgoing links.
- `wiki_page_list`: Enumerate all pages.
- `wiki_page_delete`: Delete page by ID.
- `wiki_page_search`: Query SQLite FTS5 index with highlighted snippets.
- `wiki_page_backlinks`: Query incoming links for an ID.
- `wiki_adr_save`: Create or advance an ADR (emits `adr.accepted` bus event).
- `wiki_adr_get`: Fetch an ADR by ID.
- `wiki_adr_list`: Enumerate all ADRs.
- `wiki_tree_import`: Crawl a directory and index all `.md` files.
- `wiki_seed_demo`: Seed initial documentation structure and ADRs.
- `wiki_gh_pull`: Pull and ingest a GitHub repository wiki (`owner/repo`).
- `wiki_gh_push`: Export pages/ADRs, generate `_Sidebar.md`, and push to GitHub Wiki.
- `wiki_gh_status`: Inspect clone status and remote commit for a GitHub Wiki.
- `wiki_site_export`: Export documentation and ADRs to a standalone static HTML website.
- `wiki_inbox_drain`: Acknowledge and clear bus inbox signals.

## Standards
- Enforce `#![deny(clippy::unwrap_used, clippy::expect_used, clippy::panic)]`.
- Zero-crash guarantee across CLI, desktop app, stdio MCP, and HTTP channels.
- Use `craft-biz` bus for fleet event notifications (`adr.accepted`, `wiki.page.updated`).
- Dedicated HTTP transport on port 11261.


## Documentation preservation and hooks

On 2026-11-20 a README "standardization" sweep across the fleet deleted project descriptions,
status sections and user warnings in nine repos. Full rules:
`mcp-central-docs/standards/CONTENT_PRESERVATION_STANDARD.md`.

- Applying any standard or template restructures; it never deletes. Move content (within the file
  or to `docs/` with a link), do not drop it. Never remove what the project is, what it is based on,
  its status (what works, what does not, what is not built) or warnings to users.
- Remove content only when Sandra explicitly asks for that removal, in this repo.
- Never add claims you have not verified (release downloads, versions, test counts, features).
- Only standards with `status: active` may be applied across repos. A change across several repos is
  done on one repo first and approved by Sandra; its commits name the tool and carry a `Sweep-Id:` line.
- `.githooks/commit-msg` blocks a commit that deletes a Markdown file, removes 20% of its lines
  (15 or more) or removes 3 or more headings. A removal Sandra asked for passes with
  `Docs-Removal-Approved: <who and why>` in the message. Enable once per clone:
  `git config core.hooksPath .githooks`. Never use `--no-verify`; if a hook blocks you, stop and ask.

## Release notes

- `CHANGELOG.md` is the full history, newest first; the installer ships it. `CHANGELOG_LATEST.md` holds the notes for the GitHub release. Every release updates both: add the new version's section to the top of `CHANGELOG.md` with the same facts as `CHANGELOG_LATEST.md`.


## Fleet rules: line endings and branches

- Line endings are LF only (UTF-8, no BOM); only `.bat` and `.cmd` keep CRLF. The repo's
  `.gitattributes` (`* text=auto eol=lf`) and `.editorconfig` enforce this; do not remove or
  loosen them. If a tool wrote CRLF, convert your own files back to LF before committing, and
  never commit a whole-file line-ending diff.
- One trunk: work on the default branch. Do not leave `agent/*`, feature or WIP branches behind.
  If a risky change needs isolation, use a short-lived branch or worktree, rebase it onto the
  trunk, merge it and delete it before you finish.
- Before pushing, `git fetch` and rebase onto the remote trunk. Never force-push the trunk.
- Full rules: `mcp-central-docs/templates/agent_kit/AGENTS.md` and
  `mcp-central-docs/standards/GIT_AND_GITHUB.md`.

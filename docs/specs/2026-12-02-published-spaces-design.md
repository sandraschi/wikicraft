# Published spaces: the public half of mcp-central-docs from WikiCraft

Status: DRAFT for Sandra's review (2026-12-02). Nothing here is built.
Date: 2026-12-02. Author: Claude (design), from a conversation with Sandra.
Related: `2026-12-01-vault-spaces-design.md` (vault spaces, the memops successor).

## 1. Intent

`documentation-mcp` was meant to be the public part of `mcp-central-docs` (mcd). It became a
whole-repo mirror: 6,675 tracked files, about 6,000 of them a copy of mcd from 2026-11-13, and it
is public. On 2026-11-28 a gitleaks scan found 106 secret matches in its history; the current files
include a devices-mcp `config.yaml` with a token and a password, `MASTER_MCP_CONFIG.json` with API
keys, the home's public IP, LAN addresses, Windows user paths and family names. The mirror copied
everything because nothing decided what was public.

WikiCraft already serves spaces, and vault spaces (V1 built 2026-12-01) let it index a folder of
markdown in place. This design adds **publishing**: a vault (mcd first) is published to a public
target through an allowlist, a redaction pass and a secret gate. The public repo becomes the output
of that step; no agent writes to it by hand. documentation-mcp is retired once the first clean
publish exists.

## 2. Goals, non-goals, anti-goals

Goals

- P1. Publish a chosen subset of a vault to a public git repo (and optionally a static site) from
  WikiCraft: CLI, MCP tool and app menu, same command.
- P2. Decide public content by **allowlist** (folders and files named in a publish profile), never
  by denylist.
- P3. Redact personal and infrastructure details in what is published: private and public IPs,
  MAC addresses, Windows user paths, personal e-mail addresses, names on a configured list,
  hostnames on a configured list.
- P4. Block the publish when gitleaks (or the built-in scanner) finds anything in the output, or when
  redaction would have to change a file listed as "must not be redacted" (code samples, standards).
- P5. Fresh history: the public repo gets one commit per publish, built from the output folder, so a
  secret that was once in mcd can never travel through history.
- P6. A dry run that shows every file to be published, every redaction and every gate finding.

Non-goals

- Editing mcd from the publish step (mcd stays the source; the output folder is disposable).
- Publishing advanced-memory notes (vault `main`); possible later with its own profile, not now.
- A hosted web server; a static site is an export, hosting is a separate choice.

Anti-goals

- No mirroring of whole folders "for completeness".
- No automatic publish on a schedule until Sandra has approved three manual publishes.
- No publish that bypasses the gate (no `--force`).

## 3. Facts this design rests on (checked 2026-11-28 / 2026-12-02)

- documentation-mcp: public, 2 stars, no forks; last push 2026-12-02 03:03 (a nightly mirror job still pushes to it). gitleaks history scan: 106 findings (devices-mcp `config.yaml`, `MASTER_MCP_CONFIG.json`
  and its `.bak`, Immich key, others in copied third-party plugin docs).
- mcd: private; HEAD has live credentials in `scripts/update_mcp_config.py` (Plex token, an `sk-`
  key), `projects/robofang/mcp-servers/immich-mcp.md` (Immich key plus public IP),
  `projects/devices-mcp/config.yaml`; history holds a Google API key in `MASTER_MCP_CONFIG.json`.
- mcd folders that are plausibly public: `standards/`, `patterns/`, `templates/`, `guides/`,
  `skills/` (after review), project pages of repos that are already public.
- mcd folders that are private: `docs-private/`, `operations/`, `safety/`, `backups/`,
  `not-mcp-related/`, `deployment/`, session logs, research threat models, `docs/agentic chats/`.
- gitleaks 8 is installed on Goliath (WinGet).

## 4. Approaches considered

1. Clean documentation-mcp in place with `git filter-repo`. Rejected: rewriting public history does
   not unpublish what was already cloned or cached, and the mirror habit would return.
2. Make mcd itself public after cleanup. Rejected: mcd mixes operations, personal and research
   material by design; it must stay private.
3. **Publish from WikiCraft by profile into a fresh public repo (chosen).** The decision of what is
   public lives in one reviewed file; every publish is gated and repeatable.

## 5. Design

### 5.1 Publish profile

`publish.toml` in the vault (mcd root), versioned with mcd:

```toml
name = "mcd-public"
target_repo = "sandraschi/fleet-docs"     # name to be chosen; documentation-mcp is retired
include = ["standards/**", "patterns/**", "templates/craft-app/**", "guides/**"]
include_projects_of_public_repos = true    # projects/<repo>/ only when github visibility is PUBLIC
exclude = ["**/*.bak", "**/session-log/**"]
redact_names = ["<family and contacts list, kept in the vault, not in the profile>"]
no_redact = ["templates/**/*.ps1"]          # code must not be silently changed: block instead
```

### 5.2 Pipeline

1. Resolve the file list from the profile (allowlist, then excludes).
2. Copy into an output folder `%LOCALAPPDATA%\wikicraft\publish\<name>\`.
3. Redact (P3) with a report per file; for `no_redact` files a needed redaction is a gate failure.
4. Rewrite links that point outside the published set to plain text ("internal page").
5. Gate: built-in scanner plus `gitleaks dir` on the output; any finding stops the publish.
6. Commit the output as one commit on top of the public repo's single branch, with a summary
   (files, redactions, profile hash); push.
7. Record the publish in the WikiCraft index (date, commit, counts) and emit a bus event.

### 5.3 Surfaces

- CLI: `wikicraft-mcp publish plan|run <profile>`; `plan` is the dry run (P6).
- MCP: `wiki_publish_plan`, `wiki_publish_run` (run needs `confirm: true`).
- App: Space menu > Publish..., showing the plan table and the gate result before the button.

## 6. Delivery tiers

- PUB0 (now, no code): make documentation-mcp private; Sandra rotates the leaked credentials; move
  the live credentials in mcd HEAD to the vault or env.
- PUB1: profile parsing, file resolution, output folder, dry run.
- PUB2: redaction with report; link rewriting.
- PUB3: gate (built-in scanner + gitleaks), commit and push to the new public repo.
- PUB4: MCP tools and app dialog; first three publishes reviewed by Sandra.
- PUB5: retire documentation-mcp (archive banner pointing at the new repo; keep it private).

## 7. Verification

- Fixture vault with planted secrets, IPs, paths and names: the plan lists each, run is blocked
  until they are excluded or redacted; a `no_redact` file with a planted key blocks.
- Golden test: profile -> exact file list.
- The published repo passes `gitleaks git` with zero findings on every commit.

## 8. Open points for Sandra

1. Name of the new public repo (documentation-mcp is burnt; suggestion: `fleet-docs`).
2. Which mcd folders go in the first profile beyond standards, patterns, templates and guides.
3. Whether the static-site export is wanted at all, or the GitHub repo view is enough.

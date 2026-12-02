# Document spaces and skins: implementation plan

Date: 2026-12-02. Status: PLAN, nothing built.
Design: [`../specs/2026-12-02-document-spaces-design.md`](../specs/2026-12-02-document-spaces-design.md).
Estimates are AI-assisted working days, one agent at a time, including tests and docs.

Two tiers, numbered to follow the existing Tier 5 (vault spaces) in `docs/TIERED_PLAN.md`:

- **Tier 6, Skins** (S phases). Mostly in `../craft-biz` (`craft-biz-ui`), then wired into
  `wikicraft-app`. Small, visible, and it settles how the document viewer looks before Tier 7
  builds it.
- **Tier 7, Document spaces** (D phases). New crate `wikicraft-docs`, CLI and MCP in
  `wikicraft-mcp`, UI in `wikicraft-app`.

Order: S0 to S2 first (about 3 days), then D0 to D7. S3 and S4 can run beside the D phases.
Published spaces (draft design) keep their own PUB tiers and are not scheduled here; the only link
is that PUB must refuse document spaces, which D1 makes testable.

Rules for every phase: single trunk, LF only, no em dashes, `xtask ci` green before a phase is
ticked, golden screenshots regenerated only on purpose, nothing removed from existing docs.

## Tier 6: Skins

### S0. Extract the engine (1 day)

- Read `devcraft/crates/devcraft-app/src/skins.rs` and list what it depends on in DevCraft
  (app state, settings paths, widgets). Separate the engine (palettes, frames, backdrops, LEDs,
  persistence) from DevCraft's own widgets.
- Add `craft-biz-ui/src/skin.rs` (or `skin/` module) with the engine, mapping each palette onto
  `theme::Tokens` and `Visuals`. Credit DevCraft and DJCraft in the module docs.
- Default skin `Classic` = today's `theme::tokens(dark)`, byte for byte.
- Tests: `default_skin_matches_theme_tokens`; `every_skin_meets_contrast` (7:1 body, 4.5:1
  secondary, both modes, via `theme::contrast`); serde round-trip of the settings file.
- DevCraft is not touched.

### S1. Wire into WikiCraft (1 day)

- `wikicraft-app`: load and save `%LOCALAPPDATA%\wikicraft\skin.json`; `View > Skin` submenu
  (skin, card frame, backdrop, intensity, Reduce motion); skin cycler and Sun/Moon on the top row;
  both through `apply_action`. Menu strings in English and German, Tofu Guard updated.
- Ctrl+wheel zoom checked in every skin (smoke test step).
- `--smoke` cycles all skins headless and fails on a contrast miss.

### S2. Reading-safe backdrops and markdown colours (1 day)

- Backdrops painted only outside content surfaces (page viewport, editor, later the document
  viewer get solid panels). Animated backdrops stop under Reduce motion.
- Markdown renderer takes headings, links, code, tables and wiki-link chips from skin tokens;
  remove any hard-coded colours found on the way (replace, never delete features).
- Add **Archive Paper** and **Archive Paper Night** skins.
- Golden screenshots: Classic, Daylight Studio, Archive Paper, Club Midnight (light and dark where
  applicable). README Screenshots section gains them (added, nothing removed).

### S3. Back-office rollout (optional, 0.5 day per app)

- SMBCraft, TaskCraft and the other `craft-biz-ui` apps opt in with the same `View > Skin`
  pattern. Each is its own small commit in its own repo.

### S4. Published-site CSS (later, with PUB)

- Export the active skin as CSS variables for a published static site, if PUB builds one.

## Tier 7: Document spaces

### D0. Spikes and decisions (1 day)

- OCR: run `ocrs` and `tesseract-rs` (deu+eng) on about ten real scans Sandra supplies (kept on
  Goliath, never committed). Report character accuracy on umlauts, ß, dates and amounts, plus
  speed and binary size. Pick one; record why in the design.
- PDF: `hayro` raster of image-only PDFs and `lopdf` text layer on five born-digital PDFs;
  `pdfium-render` only if hayro fails.
- Confirm `notify-rust` toasts on Windows 11; else plan an in-app-only Due board.
- Confirm `age` multi-recipient and `rusqlite` serialize/deserialize on the workspace's rusqlite
  version. Record crate versions and licences (SPDX allowlist) in `ATTRIBUTION`.

### D1. Encrypted store core (2 days)

- Crate `wikicraft-docs`, `#![forbid(unsafe_code)]`.
- Space registry `docspaces.toml` (no secrets in it), storage root, recipient list, identities
  stored passphrase-encrypted; unlock / lock / idle lock; optional `keyring` cache (off by default).
- Blob store: random IDs, `age` files, atomic writes; keyed-hash dedupe in the database.
- Database: schema v1 (documents, types, dates, links, audit log), in-memory SQLite opened from
  the encrypted image, written back by atomic rename.
- Recovery sheet: identity text + QR (existing QR crate, checked on crates.io first); creation not
  final until confirmed.
- Tests: round-trip import / read / export with byte-identical originals; **no plaintext on disk**
  (scan the storage root and temp dir for a known marker string from a test document); wrong
  passphrase fails cleanly; crash during write leaves the previous database intact; publish
  pipeline refuses a document space (test lives beside PUB's code once it exists, a stub check
  until then).
- Mock data only in tests and screenshots: documents for Joe Mocky and Hannes Mockinger, marked
  MOCK on every page.

### D2. Intake and text (2 days)

- Import: files, folders, drag-and-drop; source files untouched; optional "delete source after
  import" prompt; Inbox state for unfiled documents.
- Text: PDF text layer first, OCR for scans in a background worker with progress; text stored
  encrypted; manual correction keeps `text_source = manual`.
- FTS5 search over title, issuer, tags, notes, text.
- CLI: `wikicraft-mcp docs create | unlock | lock | import | list | search | show | export |
  verify` (`verify` decrypts every blob and checks hashes; also used on backup copies).

### D3. Dates, rules and reminders (1.5 days)

- Type lists (personal and business seeds) and retention rules as data files, BAO entry marked
  "verify with your Steuerberater".
- Date fields, notice-period computation, `retain_until` from the type rule (overridable).
- Due query (next N days, overdue, retention ended); `.ics` export to a chosen local file; toasts
  if D0 confirmed them.
- Filing-rule matchers (issuer and keyword) that **suggest** type, issuer and tags.
- Tests: date maths at month ends, leap years, notice anchors; nothing is ever deleted by the
  retention code path (test asserts the store has no delete call from it).

### D4. Desktop UI (3 days)

- `Documents` view: space switcher with lock state, lock screen, Inbox, list with filters (type,
  owner, issuer, tag, year), FTS search box.
- Document viewer: page images on the neutral frame (design 9.2), zoom and Ctrl+wheel, page
  thumbnails, OCR text side panel with correction, metadata form, dates form, related documents.
- Due board (upcoming, overdue, retention ended) and audit log view.
- Menus: `File > Import Documents...`, `View > Documents / Due Board`, `Commands > Lock All
  Document Spaces`, through `apply_action`; English and German; Tofu Guard.
- `[[doc:...]]` links from wiki pages, with a lock icon while locked.
- Golden screenshots with mock documents only, in two skins.

### D5. Agent access (1.5 days)

- Per-space MCP level (off / dates / metadata / content), set only in the app.
- Tools `wiki_docs_list`, `wiki_docs_due`, `wiki_docs_show`, `wiki_docs_read`; `content` requests
  wait in a confirm queue in the app; "approve for this session" option; every call audited.
- Tests: with MCP off, every tool returns a clear "not enabled" error and nothing leaks; with
  `dates`, no text or tags appear in any response; a locked space answers "locked".
- `docs/TOOLS.md` updated (added rows, nothing removed).

### D6. Business and SMBCraft (1.5 days)

- Business flavour: multiple recipients (staff identities), add and remove a person with
  re-wrapping, owner = company unit.
- Library API in `wikicraft-docs` for SMBCraft: due dates, retention lists, document lookup by ID.
  SMBCraft integration itself is done in the SMBCraft repo.
- Steuerberater export: chosen year and types to a folder (decrypted copies + index CSV), logged,
  with a clear warning that the export is plaintext.

### D7. Hardening and release (1 day)

- Backup verify against a copied storage root; idle-lock and screen-lock tests; large-space test
  (5,000 mock documents) for memory and unlock time.
- PRD, TIERED_PLAN, README, HELP and the mcd project page updated; CHANGELOG and
  CHANGELOG_LATEST; release via `scripts/release.ps1` (exe and setup.exe, no zip-only asset).

## Totals

| Tier | Phases | Days |
|------|--------|------|
| 6 Skins | S0 to S2 (S3, S4 optional) | 3 (+0.5 per extra app) |
| 7 Document spaces | D0 to D7 | 13.5 |

## Later (P2, not scheduled)

- LLM suggestions for type and dates of a new document (accepted by the user, never automatic).
- Phone capture: photo import with perspective correction and deskew.
- Agent filing tool `wiki_docs_file`.
- SQLCipher backend if a space outgrows the in-memory database.

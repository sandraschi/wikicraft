# Handover: WikiCraft skins (Tier 6) and document spaces (Tier 7)

Date: 2026-12-02 12:35 (Vienna). Author: Claude (chat session). Status: plans only, no code
written. Stopped because another Claude chat is building; nothing in `craft-biz` or `wikicraft`
source was changed by this session.

## Where the plans are

- Design: `docs/specs/2026-12-02-document-spaces-design.md` (document spaces sections 1 to 8,
  skins section 9, open points section 10).
- Plan: `docs/plans/2026-12-02-document-spaces-and-skins-plan.md` (Tier 6 S0 to S4, Tier 7 D0
  to D7, estimates).
- PRD sections "Document spaces" and "Skins", TIERED_PLAN Tier 6 and Tier 7 (commit a02c425).
- mcd: `projects/wikicraft/README.md` direction section (commit ca4122c7).

## Correction found after the plan was written: S0 is already done

The design (section 9.1) and plan (S0) say the DevCraft skin engine still has to move into
`craft-biz-ui`. It has already moved, on 2026-12-02, in `D:\Dev\repos\craft-biz`:

- `68dac49` craft-biz-ui: add shared skins module (moved from devcraft), gantt optional feature
- `5d0d539` skins: bold text uses the primary text colour
- `ff7692f` skins: name the backdrop intensity slider for screen readers

`crates/craft-biz-ui/src/skins.rs` (1,363 lines) is the shared module. DevCraft already uses it
(`use craft_biz_ui::skins;`, `SkinState::load("devcraft")`, `skin_card`, `status_led`,
`paint_backdrop`, `skin_toolbar_controls`, `skin_settings_card`, `FROZEN_BACKDROP_TIME`).
Other users found: agtravelcraft, auditcraft, celcraft, djcraft, lenscraft, magpiecraft,
sanctuarycraft, sleepcraft, splatcraft, springboardcraft. `devcraft-app/src/skins.rs` may be a
leftover copy; check before deleting anything (and only delete with Sandra's say-so).

So for whoever continues:

1. **Update the docs** (append or correct, never drop content): design 9.1 and plan S0 should
   say the module exists. What may still be missing from S0, to check in `skins.rs`:
   - a test that the default skin equals `theme::tokens(dark)` (or a decision that WikiCraft
     keeps the craft-biz theme as its default and skins are opt-in on top);
   - a test that every skin meets 7:1 body / 4.5:1 secondary contrast in both modes via
     `theme::contrast`;
   - a serde round-trip test of the skin settings.
2. **S1 (next real work):** wire `craft_biz_ui::skins` into `wikicraft-app` the way DevCraft
   does: `skin: skins::SkinState` in app state, `SkinState::load("wikicraft")`, `View > Skin`
   in `crates/wikicraft-app/src/menus.rs` (English and German, Tofu Guard), toolbar controls via
   `skin_toolbar_controls`, settings card in Preferences, everything through `apply_action`,
   `--smoke` cycling all skins. WikiCraft today uses `craft_biz_ui::theme::{self, Tone}` in
   `lib.rs` and `theme` in `menus.rs`.
3. **S2:** backdrop painted outside content surfaces only (page viewport, editor, later the
   document viewer stay solid); Reduce motion; markdown colours from skin tokens; Archive Paper
   and Archive Paper Night skins (these would be added to the shared `skins.rs`, so they reach
   every app; coordinate with whoever owns craft-biz at the time); golden screenshots.
4. Then Tier 7 from D0 as in the plan. D0 needs ~10 real scans from Sandra for the OCR
   comparison (`ocrs` vs `tesseract-rs`); they stay on Goliath and are never committed.

## Rules to keep

Single trunk, LF only, no em dashes, nothing removed from existing docs without Sandra's
explicit command, mock data only (Joe Mocky, Hannes Mockinger) in tests and screenshots, check
crates.io before writing anything an existing crate does, git and gh done by the agent on Goliath.

## Leftovers from this session

- `D:\Dev\repos\temp\skinwork\` holds read-only copies of `skins.rs`, `theme.rs`, `bookend.rs`
  and WikiCraft app sources made for reading. Safe to delete.

## Update 2026-12-03 14:40: S1 done (Claude)

- `craft-biz` `crates/craft-biz-ui/src/skins.rs`: added `SkinPalette::tokens()` (skin palette to
  suite `theme::Tokens`) and test `skin_tokens_keep_suite_contrast` (text 7:1, weak and accent
  text 4.5:1 on surface, sunken and canvas; on_accent 4.5:1). Additive only.
- `wikicraft-app`: skins wired in. Opt-in: `appearance.json` beside `ui.json` (`skin_on`, default
  off, so the window looks as before). When on: skin visuals each frame, backdrop in a 14 pt
  gutter around one solid `skin_card` holding the whole body, body colours from `tokens()`,
  `View > Skin` submenu, top-row Skin and Sun/Moon buttons, skin settings drawer, bookend
  Light/Dark mapped to Daylight Studio. Animated backdrops start frozen on first run.
- Readability fixes found on the way: the "MCD repository not found" label (fixed light red,
  about 3:1 on the light drawer) is now a Danger pill; graph backlinks used `accent_soft` (a fill
  colour) as text and now use `accent`.
- Checks: fmt, clippy `-D warnings`, `cargo test --workspace` green in both repos; `wikicraft
  --smoke` reports 9 skins. Not done: a visual look at the running window, golden screenshots.
- Still open: S2 rest (Archive Paper skins, goldens), then Tier 7 from D0.

## Update 2026-12-03 15:00: Archive Paper skins and D0 (Claude)

- `craft-biz` 3fac7f8: Archive Paper (light) and Archive Paper Night appended to `SkinId::ALL`;
  `SkinId::is_light` and `light_partner`, so Sun/Moon works from any light skin. devcraft,
  lenscraft and splatcraft compile against it; the apps with their own `skins.rs` copies
  (agtravelcraft, auditcraft, celcraft, magpiecraft, sanctuarycraft, sleepcraft, springboardcraft,
  djcraft) are not affected. WikiCraft 644b5e4 shows them in View > Skin.
- D0 done on MOCK scans: see `docs/specs/2026-12-03-document-spaces-d0-results.md`. Tesseract
  (`tesseract-rs`, `deu+eng`) chosen; `ocrs` dropped; `age::pq` keys; approach A confirmed.
  Spike code lives outside the repos in `D:\Dev\repos\temp\docspike\` (rerun `spike\` binaries
  and `tess\`; `gen_mock.py` makes the MOCK scans).
- Next: the real-scan OCR check (needs Sandra's scans), then D1 (crate `wikicraft-docs`,
  encrypted store, keys, lock, recovery sheet, no-plaintext test). S2 goldens still open.

## Update 2026-12-05 15:50: D1 done (Claude)

- New crate `crates/wikicraft-docs` (workspace member). Public API: `DocSpace::create`,
  `unlock`, `unlock_with_recovery`, `confirm_recovery`, `set_passphrase`, `add_member`,
  `import_bytes`, `import_file`, `original`, `list`, `search`, `export`, `audit_log`, `save`,
  `lock`, `idle_for`; `RecoverySheet` (`identity_text`, `qr_svg`, `to_html`);
  `is_document_space(path)` for the publish pipeline. Tests in `tests/space.rs` (15, MOCK data).
- Layout: `docspace.toml` (public keys only), `identities/<member>.age`, `db.age`,
  `blobs/<uuid>.age`. Schema v1 in `src/schema.rs` already has the D3 date columns, tags, links
  and audit.
- Next: D2 (intake, Inbox, PDF text layer via `lopdf`, OCR via `tesseract-rs` in a background
  worker, CLI `wikicraft-mcp docs ...`). The real-scan OCR check from D0 is still open.

## Update 2026-12-05 17:00: D2 and scanner CLI (Claude)

- `wikicraft-docs`: `text.rs` (layer or OCR), `worker.rs` (`TextWorker`), `scanner.rs` (feature
  `scanner`, `pagescan`: `list`, `prescan`, `scan`, `content_area`, `crop_mm`, `AreaMm` presets,
  `to_document`), store methods for text, Inbox and verify. Features `ocr` and `scanner` are on by
  default. Fixtures in `tests/fixtures` are MOCK. 9 new tests in `tests/text.rs`.
- `wikicraft-mcp docs ...` in `crates/wikicraft-mcp/src/docs_cli.rs`, handled before the wiki
  database opens; passphrase via `rpassword` or `WIKICRAFT_DOCS_PASSPHRASE`. Default space
  `%LOCALAPPDATA%\wikicraft\docspaces\default` (or `--space`, `WIKICRAFT_DOCSPACE`).
- Hardware: CanoScan LiDE 400 (USB) works through `pagescan` (WIA). `pagescan` upstream had not
  tested a USB scanner; worth a short report to them (Sandra's call).
- Tesseract models: found via `WIKICRAFT_TESSDATA`, `TESSDATA_PREFIX`, `tessdata` beside the exe,
  then the `tesseract-rs` cache (`%APPDATA%\tesseract-rs\tessdata`). Release packaging (D7) must
  ship `deu`/`eng` or use `embed-tessdata`.
- Next: D3 (types, retention rules, dates, Due board data, filing suggestions), then D4 (app UI
  including the scan dialog). The real-scan OCR accuracy check from D0 is still open.

## Update 2026-12-05 18:30: D3 done (Claude)

- `wikicraft-docs`: `rules.rs` + `rules/types.toml` (types, retention, issuers; data, not legal
  advice), `dates.rs`, `suggest.rs` (uses `regex`), `space/dates_ops.rs` (DocDates, MetaUpdate,
  DueItem, `due`, `reminders`, `suggest`, `apply_suggestion`, `ics`). Schema 2 (columns
  `renew_every_months`, `retain_manual`) with `schema::migrate` on unlock. 10 tests in
  `tests/dates.rs`, 1 migration unit test.
- CLI: `docs types | edit | suggest [--apply] | due [--days] | reminders | ics FILE [--titles]`.
- Next: D4, the desktop UI (Documents view, lock screen and idle lock, viewer on a neutral frame,
  Due board, audit log, scan dialog with visual prescan and dragged area, drag and drop, watched
  folder, toasts from `reminders()`). The real-scan OCR check from D0 is still open.

## Update 2026-12-06: D4, D5, D6 (Claude)

- D4 (desktop UI) was built by another session and committed by Claude as d53843f after fmt,
  clippy, tests and a smoke run were green.
- D5 (9609670): agent access via a key remembered in Windows Credential Manager (`keyring`),
  `AgentLevel` Off/Dates/Metadata/Content in the encrypted db, stdio-only tools
  `wiki_docs_status|list|due|show|read`, every call audited as `agent`. 7 tests in `tests/agent.rs`.
- D6: `space/business.rs` (`Flavour`, `remove_member`, `retention`, `export_year`), CLI
  `create --business | flavour | remove-member | retention | export-year`. 4 tests in `tests/business.rs`.
  No window UI for these yet.
- Portability: `locate_mcd_root` no longer hardcodes `d:\Dev\repos\mcp-central-docs`; it reads
  `WIKICRAFT_MCD_ROOT` then looks for sibling folders. `bookend::repo_docs(env!("CARGO_MANIFEST_DIR"))`
  still embeds the build machine path (craft-biz wide, not fixed here).
- Next: D7 (hardening, backup verify, docs, release with deu/eng tessdata, NSIS setup.exe).
  Still open: golden screenshots (GPU), the real-scan OCR accuracy check, the D2s tick.

## Update 2026-12-07: D7 done, v0.4.0 (Claude)

- `space/guard.rs`: several programs on one space (reload before each operation, save refused
  with `DocsError::Changed` when `db.age` changed unseen, agents read-only with audit entries in
  `pending/`). `space/backup.rs`: read-only `verify_backup`. CLI `docs verify-backup`, `docs ocr`.
  5 tests in `tests/hardening.rs`.
- Release: version 0.4.0. `scripts/release.ps1` stages `tessdata\` (deu, eng from
  `WIKICRAFT_TESSDATA` or the tesseract-rs cache), smoke-tests that a copied CLI finds them, puts
  them in the portable zip, the setup.exe (new optional `EXTRA_DIR`/`EXTRA_NAME` in
  `installer/craft-installer.nsi`) and uploads the two `.traineddata` files as plain assets.
  The NSIS change is generic; the mcd craft-app template could take it too (not done here).
- `.gitignore` now ignores `/.bak-*/` folders left by other sessions.
- Still open: golden screenshots (GPU), the real-scan OCR accuracy check, window UI for D6
  (members, flavour, export), the D2s tick, the `bookend` build-path issue (craft-biz wide).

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

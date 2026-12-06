# Document spaces and skins: design

Status: DRAFT, agreed in outline with Sandra on 2026-12-02. Nothing here is built.
Date: 2026-12-02. Author: Claude (design), from a conversation with Sandra.
Related: `2026-12-01-vault-spaces-design.md` (vault spaces), `2026-12-02-published-spaces-design.md`
(published spaces). Plan: `../plans/2026-12-02-document-spaces-and-skins-plan.md`.

This document covers two additions to WikiCraft:

1. **Document spaces**: a third kind of space, next to wiki spaces and vault spaces, for scanned
   and born-digital papers (Meldezettel, insurance policies, contracts, invoices, warranties).
2. **Skins**: the DevCraft skin engine (palettes, card frames, backdrops, Sun/Moon toggle) brought
   to WikiCraft through the shared `craft-biz-ui` crate.

They are in one document because the document viewer sets rules for the skins (section 9).

## 1. Intent

WikiCraft is meant to work for two audiences: a personal wiki (especially for a developer) and a
small-business company wiki, the latter together with SMBCraft. Both have the same missing piece:
the papers. A person wants to know where the household insurance policy is and when it can be
cancelled; a small business has to keep its books and receipts for years and find a contract when
a supplier calls. The papers are the part people actually lose.

Paper documents differ from notes in three ways that drive the whole design:

- **They are sensitive.** A Meldezettel has the address and date of birth; a passport copy has the
  passport number; policies and payslips carry policy numbers and money. Leaking these is worse
  than leaking a note.
- **They are evidence.** The scan must stay exactly as it was made. Everything WikiCraft adds
  (OCR text, metadata, notes) lives beside the original, never inside it.
- **Their value is in dates.** Expiry, renewal, notice periods (Kündigungsfristen) and retention
  periods are what a person forgets and what costs money.

## 2. Goals, non-goals, anti-goals

Goals

- D-G1. Keep scans and PDFs, encrypted at rest, with the original bytes unchanged.
- D-G2. Find any document by text (OCR or text layer), type, owner, issuer, tag or date.
- D-G3. Track dates per document and remind before they matter.
- D-G4. Work fully offline on Goliath: no cloud OCR, no cloud storage, no telemetry.
- D-G5. Serve a household (several people's papers) and a small business (several staff).
- D-G6. Give SMBCraft the business side (due dates, retention) without duplicating storage.

Non-goals (for this design)

- Document editing, signing or form filling (PDF Tools and other crafts do that).
- Multi-machine sync. Backups yes (section 8), sync no.
- Being a DMS for a company larger than a small business (no workflows, no approvals chain).

Anti-goals (must never happen)

- A document space is ever published. The publish pipeline refuses it by type, not by setting.
- Document content reaches an agent without the user's consent (section 6).
- Plaintext copies of document content or metadata are left on disk.
- A document is deleted automatically, including after its retention period ends.

## 3. Facts and existing art

- paperless-ngx is the well-known open-source tool for this (consume folder, OCR, tags,
  correspondents, document types, matching rules). It is GPL-3.0. Per the craft clean-room rules
  WikiCraft takes feature ideas from it and no code, and the docs say so.
- Crates checked on crates.io on 2026-12-02 (we use existing crates, we do not write these):

  | Need | Candidate | Version | Note |
  |------|-----------|---------|------|
  | Encryption | `age` | 0.13.0 | Multi-recipient, passphrase or X25519 keys. MIT/Apache. |
  | Key cache | `keyring` | 4.2.0 | Windows Credential Manager. MIT/Apache. |
  | OCR, pure Rust | `ocrs` (+ `rten`) | 0.14.0 | No native deps; accuracy on German umlauts to be tested. |
  | OCR, Tesseract | `tesseract-rs` | 0.6.0 | Has a built-in compile option; `deu` traineddata. Apache-2.0 upstream. |
  | PDF raster, pure Rust | `hayro` | 0.9.0 | For scans stored as PDF. |
  | PDF raster, Pdfium | `pdfium-render` | 0.9.6 | Needs the Pdfium DLL shipped. Fallback only. |
  | PDF text layer | `lopdf` | 0.47.0 | Text extraction for born-digital PDFs. |
  | Images | `image` | 0.25.10 | Decode JPEG/PNG/TIFF, thumbnails. |
  | Desktop toasts | `notify-rust` | 4.19.0 | Reminders; Windows support to confirm in D0. |

- Austrian retention: as I understand it, BAO section 132 requires books and receipts to be kept
  seven years, counted from the end of the calendar year, longer while a proceeding depends on
  them, and longer (up to 22 years) for some real-estate records. **This is a reading, not legal
  advice.** Retention rules are data in a rules file, shipped with a "verify with your
  Steuerberater" note, never hard-coded.

## 4. Approaches considered

Storage of the metadata and search index (the documents themselves are always `age` files):

- **A. Encrypted SQLite image, opened in memory (recommended).** The space's database is one
  `age`-encrypted file. On unlock it is decrypted into memory (`rusqlite` serialize/deserialize),
  used normally with FTS5, and written back encrypted with an atomic rename after each change.
  No OpenSSL, no native crypto, nothing plaintext on disk. A personal or small-business space
  (thousands of documents, OCR text included) is a few tens of MB, which fits in memory easily.
- B. SQLCipher via `rusqlite` `bundled-sqlcipher`. Pages encrypted on disk, scales further, but
  pulls in OpenSSL (or a vendored build) on Windows and a second crypto stack beside `age`.
- C. Plain SQLite with encrypted columns. Rejected: FTS needs plaintext, and titles and dates in
  the clear already leak too much.

A is chosen. If a space ever outgrows memory, B is the migration path; the store API hides which.

## 5. Privacy and key model

- **Encryption.** Every original, every derived file (OCR text, thumbnails, page renders cached on
  disk) and the database are `age` files. Blob file names are random IDs, not content hashes, so
  the folder reveals nothing and cannot be probed with a known file. Duplicate detection uses a
  keyed hash stored inside the encrypted database.
- **Keys.** Each space has an `age` recipient list. Each person (Sandra; in a business, each staff
  member) has an X25519 identity, itself stored encrypted under their passphrase. "Remember on this
  PC" caches the unlocked identity in Windows Credential Manager via `keyring`; off by default.
  Adding a person re-encrypts the database and new documents to the larger recipient list; old
  blobs are re-wrapped in the background.
- **Recovery.** Losing the key loses the documents. At space creation WikiCraft shows a recovery
  sheet (the identity as text and a QR code) to print and keep with the physical papers, and will
  not finish creation until the user confirms they kept it. This is the one deliberate friction.
- **Locking.** A space is locked at start, unlocks with the passphrase (or the cached key), and
  locks again after an idle time (default 10 minutes) and on screen lock.
- **Separation.** Document spaces have their own registry and storage root
  (`%LOCALAPPDATA%\wikicraft\docspaces\` by default, or a chosen folder), are not vault spaces,
  never feed the wiki search or semantic index, and are refused by the publish pipeline. Wiki
  pages may link to a document (`[[doc:...]]`); the link resolves only while the space is unlocked
  and shows a lock icon otherwise.
- **No plaintext leakage.** Viewer renders stay in memory. Export is an explicit user action to a
  chosen folder, logged. Crash dumps and logs never include document text or metadata values.

## 6. Agent (MCP) access

- Off by default, per space. Turning it on is a setting in the app, never an MCP call.
- When on, three levels, chosen per space:
  - `dates`: agents see document type, owner, issuer, title and the date fields (enough for
    "what expires this quarter?").
  - `metadata`: plus tags and notes.
  - `content`: OCR text and file export, each request **held for confirmation** in the app (the
    same confirm fence idea as HomeCraft) unless the user approves "for this session".
- Every agent access is written to the space's audit log (who, what, when, granted or denied),
  visible in the app.
- Tools (names follow RFC-0029): `wiki_docs_list`, `wiki_docs_due`, `wiki_docs_show`,
  `wiki_docs_read` (content level, confirm fence). No delete tool, ever. Filing a new document
  from an agent (`wiki_docs_file`) is a later decision, off the table for the first tiers.
- No AI in the core path: OCR, filing rules and reminders work with MCP off. An LLM may later
  suggest type and dates for a new document (P2), as a suggestion the user accepts.

## 7. Data model

Document

- `id`, `space`, `added_at`, `original` (blob ref, MIME, size, keyed hash), `pages`
- `type` (from the space's type list), `title`, `owner` (person or company unit), `issuer`
  (Versicherung, Magistrat, supplier), `tags`, `notes`, optional `folder`
- `doc_date` (date on the paper), `text` (OCR or text layer, user-correctable),
  `text_source` (`layer` | `ocr:<engine>` | `manual`)
- Dates (all optional): `valid_from`, `expires_on`, `renew_on`, `notice_period` with
  `notice_anchor` (for example "3 months before end of insurance year"), `retain_until`
  (computed from the type's retention rule, overridable), `reminders` (offsets)
- `links` (related documents: policy and its yearly statements; invoice and its payment)

Document types are data, seeded per space flavour:

- Personal: Meldezettel, Reisepass / Personalausweis copy, e-card, insurance policy (Haushalt,
  KFZ, Rechtsschutz, Leben), Mietvertrag, Arbeitsvertrag / Pension, Steuerbescheid, Kaufbeleg /
  Garantie, Rechnung, Arzt / Befund (sensitive), Sonstiges.
- Business: Eingangsrechnung, Ausgangsrechnung, Vertrag, Bescheid, Lohnunterlagen, Kontoauszug,
  Sonstiges, each with its retention rule.

Filing rules (P1): simple matchers on OCR text (issuer names, keywords) that suggest type, issuer
and tags for new documents. Suggestions only; the user files.

## 8. Intake, reminders, backups

- **Intake.** Drag-and-drop, File > Import, and an optional watch folder (the scanner's output
  folder). Imported files are copied in and encrypted; the source file is left alone, and the app
  offers (never forces) to delete the source after a successful import. New documents land in an
  **Inbox** until filed.
- **OCR.** Born-digital PDFs use their text layer. Scans (images, image-only PDFs) are rasterised
  and OCR'd in the background, German and English. The engine is chosen in D0 (section 3).
- **Reminders.** A Due board (next 90 days, overdue, retention ended) in the app; optional desktop
  toasts; optional export of due dates to a local `.ics` file. Retention ended means "may be
  destroyed", shown as a list for the user to act on; WikiCraft never deletes on its own.
- **Backups.** The storage root is already encrypted, so it can be backed up as files (LifeboatCraft
  or any tool). A "verify backup" command opens a backup copy read-only and checks every blob
  decrypts. The recovery sheet is the key to those backups too.

## 9. Skins

### 9.1 Where the engine lives

DevCraft has the skin engine (`crates/devcraft-app/src/skins.rs`, 1,272 lines, DJCraft-inspired):
9 palettes (Battle Console, Cockpit Dark, Club Midnight, Carbon Deck, Shocking Pink Club,
Synthwave Outrun, Star Trek LCARS, Baroque Velvet & Gold, Daylight Studio), 5 card frames
(Clean, Drop Shadow, Neon Glow, Baroque Double Frame, LCARS Bracket), 7 backdrops (Sparkle Club,
Solid, Brushed Metal, Carbon Weave, Starfield Warp, Baroque Damask, Robot Circuit), vector status
LEDs, a Sun/Moon toggle and persistence to `skin.json`.

WikiCraft does not draw its own theme: it uses `craft_biz_ui::theme` (tokens, tones, fonts,
`visuals(dark)`), shared with the other back-office crafts. So the engine moves **into
`craft-biz-ui` as a `skin` module**, not into `wikicraft-app`. Then SMBCraft, TaskCraft and the
rest of the suite get skins by opting in. DevCraft keeps its own copy for now; switching it to the
shared module is its own later decision, not part of this work.

### 9.2 Rules

- The default skin reproduces today's `craft_biz_ui::theme` tokens exactly (a test checks this),
  so apps that do not opt in look the same as before.
- Every skin passes contrast checks with the existing `theme::contrast`: body text at least 7:1,
  secondary text at least 4.5:1, in both Sun and Moon modes. No light grey on white. A skin that
  fails is not shipped.
- Ctrl+mouse-wheel zoom keeps working in every skin.
- Backdrops never sit behind reading or document surfaces: the page viewport, the editor and the
  document viewer get a solid panel; backdrops show only around them (DevCraft already scoped its
  backdrop to the central panel; here it is scoped away from content).
- Animated backdrops respect a Reduce motion setting (RFC-0014) and are off when it is on.
- **Document viewer rule:** scans and PDF pages are shown on a neutral frame (mid grey) whatever
  the skin, so a document never takes colour from a palette.
- WikiCraft adds one skin that suits reading: **Archive Paper** (warm off-white paper, ink-dark
  text, sepia accents), plus its dark counterpart. Names checked against the existing list.
- Markdown rendering (headings, links, code blocks, tables, wiki-link chips) takes its colours
  from the skin tokens, not from hard-coded colours.
- Persistence: `%LOCALAPPDATA%\wikicraft\skin.json` (skin, frame, backdrop, intensity, mode).
  Menu: `View > Skin`, plus a skin cycler and Sun/Moon toggle on the top row.
- Golden screenshots: at least the default, Daylight Studio, Archive Paper and one dark skin.
- Published spaces (if a static site is built) can reuse the skin as CSS variables, as DevCraft's
  Tailnet companion does.

## 10. Open points for Sandra

1. OCR engine: decided by the D0 comparison on about ten real scans. Sandra supplies the scans
   (they stay on Goliath; the test reports only accuracy numbers).
2. Default idle lock time (proposed 10 minutes) and whether "Remember on this PC" should exist.
3. Whether the skin module in `craft-biz-ui` should later replace DevCraft's own copy.
4. Whether WikiCraft's document spaces or SMBCraft own the business filing UI (proposed: WikiCraft
   owns storage and the UI; SMBCraft reads due dates and retention through the core library).

## 11. Updates after D0 (2026-12-03)

Results: `2026-12-03-document-spaces-d0-results.md`. These override the matching lines above.

- Keys: `age` post-quantum keys (`age::pq`), not X25519 (section 5). Identity text is 77
  characters, so the recovery sheet stays short.
- Storage approach A (section 4) is confirmed: unlock of 5,000 documents takes 29 ms, plus about
  2 s of passphrase stretching.
- OCR (section 3): Tesseract via `tesseract-rs`, `deu+eng`. `ocrs` cannot read umlauts or sharp s
  with its published models and is dropped.
- PDF (section 3): `hayro` renders scans and `lopdf` reads text layers; `pdfium-render` is not
  needed. Scans are rendered at their image resolution before OCR.
- Search: the FTS5 index uses `remove_diacritics 2`, so text where OCR lost an umlaut is still
  found.
- Skins (section 9.1): the engine was already in `craft-biz-ui` (`skins.rs`). WikiCraft keeps the
  suite theme as default and opts in; `SkinPalette::tokens()` and the Archive Paper pair were
  added there on 2026-12-03.

## 12. Scanner workflow (added 2026-12-05)

Sandra asked for a real scanner workflow on Windows: scanner detection, prescan, choosing the
scan area. Until now the design only took files that already existed (import, drag and drop, a
watched scanner output folder).

Facts (checked 2026-12-05):

- `pagescan` 0.1.0 (MIT, released 2026-12-02) drives scanners through WIA 2.0 with a WIA 1.0
  fallback on Windows (also ImageCaptureCore on macOS, SANE on Linux): list scanners and their
  sources (flatbed, feeder, duplex), scan at 50 to 1200 dpi in colour or grey, pages returned as
  images in memory, cancel, in-memory JPEG and image-PDF output. It has no preview call and no
  scan-area option. Hardware-tested upstream on one HP network MFP only.
- On Goliath it lists the **CanoScan LiDE 400** (USB, flatbed) and scanned the full bed
  (21.6 x 29.7 cm) at 75 dpi grey in 31 s (first scan; later scans to be measured). Upstream had
  not tested a USB scanner before.
- Alternatives if more WIA control is needed: `printscan-windows` (WIA 2.0 backend, MIT OR
  Apache-2.0), `escl` (network scanners over eSCL directly).

Workflow:

1. **Scanner list**: `pagescan::list_scanners()` on a worker thread (it can block), shown with
   their sources. Remember the last scanner and settings.
2. **Prescan**: a 75 dpi grey scan of the whole bed, shown in the scan dialog.
3. **Area**: drag a rectangle on the prescan, or pick a preset (A4, A5, Letter, ID card,
   receipt width, auto: detect the paper edge on the prescan, P1). The area is kept in
   millimetres.
4. **Final scan**: chosen dpi (default 300), grey or colour, flatbed or feeder (duplex if
   offered). The whole bed is scanned and cropped to the area in software, because `pagescan`
   has no hardware area; at 300 dpi this costs some scan time, not quality.
5. **More pages**: "Add page" repeats 4 on the flatbed; a feeder delivers all pages at once.
6. **Into the space**: one page becomes a PNG, several become one PDF, built in memory and
   imported with `import_bytes` straight into the encrypted Inbox. No plaintext scan file is ever
   written, unlike a scanner app's output folder. OCR follows in the background.

Scanning is behind the cargo feature `scanner` so builds without scanner support stay possible.
Errors from the driver (feeder empty, jam, timeout) keep the pages already scanned.

## 13. Agent access as decided (2026-12-06)

Section 6 assumed the content level would be confirmed live in the window. That needs the MCP
server to reach the running app; the craft-biz bus could not carry it, because it writes every
message to disk as readable JSON and keeps a copy. Sandra chose the remembered key instead:

- "Remember on this PC" (off by default, per space and member) stores the member's key in the OS
  credential store (Windows Credential Manager, `keyring` 4 with its `v1` API). The MCP server
  opens the space with it, with or without the window. Trade-off, stated in the UI and CLI:
  anyone signed in to that Windows account can then open the space.
- The agent level (`off`, `dates`, `metadata`, `content`) is stored inside the encrypted
  database, so only someone who can unlock the space can change it; there is no MCP tool for
  it. `content` is all or nothing: there is no live confirmation.
- Below `content`, search does not touch document text, so an agent cannot learn the text by
  probing words.
- Tools are read only and stdio only (`wiki_docs_status`, `_list`, `_due`, `_show`, `_read`).
  Every call except status is audited as `agent`, refused and unknown tools included.
- A live-confirmation path (a local pipe to the running window) stays possible later and would
  not change the tools.

## 14. Several programs, backups (D7, 2026-12-07)

- One space, several programs (window, CLI, MCP server). No lock file: a held OS lock would
  block backup tools from copying the space. Instead each handle remembers what it last read from
  or wrote to `db.age` (size, time, content hash). Each operation reloads first when size or time
  changed; each save compares the content hash and refuses with `Changed` rather than
  overwrite. Every operation saves as it goes, so `lock` after a refused save loses nothing that
  was reported as done.
- Agents open the space read-only. Their audit entries are small files in `pending/`, encrypted
  to every member, merged into the audit log by the next save of a person and then deleted. The
  audit view shows them before the merge.
- `verify_backup` opens a copy read-only (passphrase or recovery key), checks each document's
  file exists, decrypts and matches its keyed hash, and lists stray files. No audit entry, no
  schema upgrade, no merge: the backup stays byte for byte as it was.

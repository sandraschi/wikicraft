# Document spaces: D0 spike results

Date: 2026-12-03. Author: Claude. Phase D0 of
`../plans/2026-12-02-document-spaces-and-skins-plan.md`, for the design in
`2026-12-02-document-spaces-design.md`.

Status: done on MOCK documents. Still open: the same OCR run on about ten of Sandra's real scans
(they stay on Goliath; only the numbers get written down here).

## Setup

- Throwaway spike, outside every repo: `D:\Dev\repos\temp\docspike\` (`spike\` for age, SQLite,
  PDF, ocrs and toasts; `tess\` for Tesseract; `gen_mock.py` and `mock\` for the test documents).
- Test documents: three generated MOCK scans (Meldezettel for Hannes Mockinger, household
  insurance policy for Joe Mocky, an invoice), A4 at 200 dpi, rotated up to 1.2 degrees, blurred,
  speckled, "MOCK" watermark, German text with umlauts, sharp s, dates and amounts; one of them
  also as an image-only PDF; one born-digital PDF with a WinAnsi text layer.
- Goliath, release builds, Rust 1.100.1.

## Results

### Encryption: `age` 0.13

| Check | Result |
|-------|--------|
| Two recipients (owner and staff), 5 MiB document | encrypt 9 ms, decrypt 8 ms, 4.6 KB overhead; both decrypt, an outsider is refused |
| Identity wrapped under a passphrase (scrypt) | wrap 2.0 s, unwrap 1.7 s; round trip exact; wrong passphrase refused |
| Key sizes (post-quantum `age::pq`) | identity 77 characters, recipient 1,959 characters |

Change to the design: `age` 0.13 recommends its post-quantum keys (`age::pq`) for new
encryption, so document spaces use those, not X25519. The 77-character identity fits on the
recovery sheet as text and as a QR code; the long recipient only lives in the space registry.
Unlocking costs about 2 seconds of scrypt, once per unlock.

### Database: approach A (in-memory SQLite image, encrypted on disk)

5,000 MOCK documents with about 1.6 KB of German text each, FTS5 index:

| Step | Result |
|------|--------|
| Insert 5,000 documents | 84 ms |
| Serialize, encrypt, atomic write | 8 ms + 23 ms; 21.7 MiB file |
| Plaintext marker in the file on disk | not found |
| Unlock (read, decrypt, deserialize) | 29 ms |
| FTS queries (word, word with sharp s, rare word, phrase with umlaut) | 0.03 to 1.2 ms |
| Database after unlock | writable |

Approach A is confirmed. 5,000 documents is far above a household and fine for a small business.

### PDF

- `lopdf` 0.47 extracted the text layer of the born-digital PDF exactly, umlauts and sharp s
  included (WinAnsi Type1 font), in 0.1 ms.
- `hayro` 0.9 (pure Rust) rendered the image-only scan PDF at scan resolution (1655x2340) in
  17 ms and the text PDF at 2x in 2 ms. `pdfium-render` is not needed.
- Note for D2: render scan PDFs at their image resolution (scale = dpi / 72), not at 1.0; at 1.0
  the page was 595x842 and too small to read.

### OCR

Same four inputs, same scoring: character error rate (CER, whitespace normalised) against the
truth text, and 22 key words (umlauts, sharp s, dates, amounts, policy number) that must be read
exactly.

| Engine | CER per page | Key words exact | Time per page |
|--------|--------------|-----------------|---------------|
| `ocrs` 0.14 (pure Rust, its published models) | 12.5 to 69.6% | 7 of 22 | about 0.3 s |
| Tesseract via `tesseract-rs` 0.6 (bundled build, `deu+eng`, tessdata_best) | 0.7 to 4.1% | 20 of 22 | about 0.3 s |

- `ocrs` turns every umlaut and sharp s into "?" (its model has a Latin alphabet without them),
  reads decimal commas as points ("741.60") and dropped the item names of the invoice. Not usable
  for German documents.
- Tesseract read three of four pages almost exactly. On the noisiest page it lost two umlauts
  ("Staatsangehorigkeit", "Wahringer").
- Tesseract build on Goliath: CMake and MSVC, no other installs; first build a few minutes, then
  cached under `%APPDATA%\tesseract-rs\build`. The program is one 6 MB exe without extra DLLs
  (OpenMP off). Models: `deu` 8.2 MB, `eng` 14.7 MB (best variant).

**Decision: Tesseract via `tesseract-rs`, languages `deu+eng`.** Follow-ups:

- Search must forgive lost umlauts: the FTS5 index uses `remove_diacritics 2`, so "Wahringer"
  finds "Währinger" (the spike used 0; D2 switches it and tests it).
- Ship the traineddata files with the release or download them on first use (the crate can embed
  them with `embed-tessdata`; that adds about 8 MB per language to the exe). Decide in D2.
- Keep the user's OCR correction (`text_source = manual`) as in the design.

### Desktop reminders: `notify-rust` 4.19

The toast call returned Ok on Windows 11 (it uses `tauri-winrt-notification`). It ran from a
background session, so whether the toast appeared on screen is not confirmed; check once from the
app in D3. The in-app Due board does not depend on it.

## Licences (to confirm against the SPDX allowlist when the crates go into `Cargo.toml` in D1)

`age` (MIT OR Apache-2.0), `rusqlite` (MIT) with bundled SQLite (public domain), `lopdf` (MIT),
`hayro` (MIT OR Apache-2.0), `tesseract-rs` (MIT) building Tesseract (Apache-2.0) and Leptonica
(BSD-style), tessdata models (Apache-2.0), `notify-rust` (MIT OR Apache-2.0). `ocrs` is dropped.

# Vault Spaces V4 (semantic search) Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** `adn_search` / `wiki_vault_search` operation `rag` answers by meaning (local embeddings) when built with the `semantic` feature, and keeps answering from full text when vectors are missing or the feature is off.

**Architecture:** `wikicraft-vault/src/semantic.rs` holds everything that does not need a model: chunking, the `Embedder` trait, vector storage in the vault index, keeping vectors in step with notes, and brute-force cosine search. Only the fastembed adapter sits behind the `semantic` cargo feature. Core's `rag` uses it when compiled in; the CLI gets `vault embed` and `vault rag`; the watcher embeds changed notes in small batches in the background.

**Tech Stack:** fastembed 7.8 (ONNX, model BAAI/bge-small-en-v1.5, 384 dims, the model memops used), rusqlite blobs, f32 little-endian.

**Spec:** `docs/specs/2026-12-01-vault-spaces-design.md` section 5.11.

## Global Constraints

- Everything in the V1 and V2 plans' Global Constraints still holds; embedding never writes a vault file.
- Feature `semantic` is off by default in every crate; a default build pulls no ONNX runtime.
- Vectors live in the vault index (schema version 3; older indexes rebuild on open). Model files go to `%LOCALAPPDATA%\wikicraft\models` (from `LOCALAPPDATA`, no fixed drive letter).
- Chunks: at most 1000 chars, 200 overlap, split at whitespace; each chunk is embedded as `<title>\n<chunk>`.
- Vectors are stored normalised; score = dot product = cosine.
- A change of embedding model drops all vectors and re-embeds.
- `rag` never fails because of semantics: no vectors yet, feature off, or model load error each fall back to full text with `"fallback": "fts"` and a `"note"` saying why.
- An MCP `rag` call embeds at most 25 pending notes before searching; full embedding is `wikicraft-mcp vault embed` or the watcher.

## Review Focus

1. A note edited after its vectors were made: the next embed pass replaces its chunks, never keeps both.
2. A note deleted or moved: its chunks go with it (delete) or stay valid (move keeps id and content).
3. A body with no whitespace for thousands of chars (base64, minified JSON): chunking still terminates and respects the size.
4. A prompt with no usable words, or an empty index: empty result, not an error.
5. Two processes embedding the same vault: no duplicate chunk rows (write under the index lock, re-check the hash).

---

### Task 1: chunking and the Embedder trait
- [ ] Tests: `short_text_is_one_chunk`, `long_text_is_split_with_overlap_at_whitespace`, `unbroken_text_is_cut_at_the_size`, `every_word_lands_in_some_chunk`, `empty_text_has_no_chunks`.
- [ ] `pub fn chunk_text(text: &str, size: usize, overlap: usize) -> Vec<String>`; `pub trait Embedder { fn model_id(&self) -> String; fn embed(&mut self, texts: &[String]) -> Result<Vec<Vec<f32>>, VaultError>; fn embed_query(&mut self, q: &str) -> Result<Vec<f32>, VaultError> }` (default `embed_query` = embed of one).

### Task 2: vectors in the index
- [ ] Schema v3: `notes.embedded_hash`, table `chunks(note_id, idx, text, vec)`, `delete_note` removes chunks.
- [ ] Tests with a word-hashing fake embedder: `embed_pending_covers_every_note_once`, `an_edited_note_is_re_embedded_alone`, `a_deleted_note_loses_its_chunks`, `a_moved_note_keeps_its_chunks`, `a_new_model_re_embeds_everything`, `max_notes_limits_a_pass_and_reports_remaining`, `two_embedders_at_once_leave_no_duplicates`, `semantic_search_ranks_the_matching_note_first`, `one_hit_per_note_and_min_score_filters`, `empty_index_or_prompt_gives_nothing`.
- [ ] `VaultIndex::embed_pending(&mut self, e: &mut dyn Embedder, max_notes: usize) -> Result<EmbedReport, VaultError>`, `semantic_search(&self, e: &mut dyn Embedder, prompt: &str, limit: usize, min_score: f32) -> Result<Vec<SemanticHit>, VaultError>`, `embed_status(&self) -> Result<EmbedStatus, VaultError>`.

### Task 3: fastembed adapter (feature `semantic`)
- [ ] `pub fn default_embedder() -> Result<Box<dyn Embedder + Send>, VaultError>`: BGESmallENV15, cache dir above, query prefix `Represent this sentence for searching relevant passages: ` for queries only.
- [ ] Test `#[ignore]`d (needs the model download): `real_model_finds_the_related_note`.

### Task 4: rag, CLI, watcher
- [ ] Core features forward `semantic`; `rag` as in Global Constraints, result `"engine": "semantic"` with `score` per hit; status shows embedded and total notes.
- [ ] CLI `vault embed [--vault N]` (until nothing remains), `vault rag <prompt> [--vault N] [--limit 5]`.
- [ ] Watcher (feature on): after each handled batch and every 10 s while notes remain, `embed_pending(…, 64)`; model load failure logged once, then left alone.
- [ ] Tests: `vault_mcp` rag without the feature still answers `fallback: fts` (existing test); with the feature, run on Goliath only.

### Task 5: docs and real data
- [ ] README, HELP, TOOLS, PRD, TIERED_PLAN, CHANGELOG, AGENTS.
- [ ] On the live vault (index only): `vault embed` time, index size, five prompts compared with full-text results.

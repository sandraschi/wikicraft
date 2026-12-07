//! Semantic search for vaults: chunking, the `Embedder` trait, vectors kept in the vault
//! index beside the notes they came from, and brute-force cosine search. Only the model
//! (`default_embedder`) needs the `semantic` feature; everything else always compiles.

use crate::error::VaultError;
use crate::index::VaultIndex;
use rusqlite::{params, OptionalExtension, TransactionBehavior};
use serde::Serialize;
use std::collections::HashMap;

pub const CHUNK_SIZE: usize = 1000;
pub const CHUNK_OVERLAP: usize = 200;
const EXCERPT_CHARS: usize = 300;

/// Turns text into vectors. The real one is fastembed (`default_embedder`); tests use a fake.
pub trait Embedder {
    /// Identifies the model; vectors from different models are never mixed.
    fn model_id(&self) -> String;
    fn embed(&mut self, texts: &[String]) -> Result<Vec<Vec<f32>>, VaultError>;
    /// Some models want queries phrased differently from documents.
    fn embed_query(&mut self, query: &str) -> Result<Vec<f32>, VaultError> {
        self.embed(&[query.to_string()])?
            .into_iter()
            .next()
            .ok_or_else(|| VaultError::Config("the model returned no vector".to_string()))
    }
}

/// What one `embed_pending` pass did.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
pub struct EmbedReport {
    pub notes: usize,
    pub chunks: usize,
    /// Notes still waiting for vectors after this pass.
    pub remaining: usize,
}

#[derive(Debug, Clone, Serialize)]
pub struct EmbedStatus {
    pub model: Option<String>,
    /// Notes whose current version has vectors.
    pub embedded: usize,
    pub notes: usize,
    pub chunks: usize,
}

#[derive(Debug, Clone, Serialize)]
pub struct SemanticHit {
    pub path: String,
    pub title: String,
    pub score: f32,
    /// The start of the best-matching chunk.
    pub excerpt: String,
}

/// Split text into pieces of at most `size` chars that overlap by about `overlap` chars,
/// breaking at whitespace where there is any.
pub fn chunk_text(text: &str, size: usize, overlap: usize) -> Vec<String> {
    let chars: Vec<char> = text.trim().chars().collect();
    let size = size.max(1);
    let overlap = overlap.min(size / 2);
    let piece = |a: usize, b: usize| chars[a..b].iter().collect::<String>().trim().to_string();
    let mut out = Vec::new();
    let mut start = 0;
    while start < chars.len() {
        if chars.len() - start <= size {
            out.push(piece(start, chars.len()));
            break;
        }
        let hard = start + size;
        let end = (start + size / 2..hard)
            .rev()
            .find(|&i| chars[i].is_whitespace())
            .unwrap_or(hard);
        out.push(piece(start, end));
        // Start the next piece `overlap` chars back, at the beginning of a word.
        let back = end.saturating_sub(overlap).max(start + 1);
        let mut next = (back..end)
            .find(|&i| chars[i].is_whitespace())
            .map(|i| i + 1)
            .unwrap_or(end);
        while next < chars.len() && chars[next].is_whitespace() {
            next += 1;
        }
        start = next;
    }
    out.retain(|c| !c.is_empty());
    out
}

pub(crate) fn to_blob(v: &[f32]) -> Vec<u8> {
    v.iter().flat_map(|x| x.to_le_bytes()).collect()
}

pub(crate) fn from_blob(b: &[u8]) -> Vec<f32> {
    if b.len() % 4 != 0 {
        return Vec::new();
    }
    b.chunks_exact(4)
        .map(|c| f32::from_le_bytes([c[0], c[1], c[2], c[3]]))
        .collect()
}

fn normalize(mut v: Vec<f32>) -> Vec<f32> {
    let norm = v.iter().map(|x| x * x).sum::<f32>().sqrt();
    if norm > 0.0 {
        for x in &mut v {
            *x /= norm;
        }
    }
    v
}

fn dot(a: &[f32], b: &[f32]) -> f32 {
    a.iter().zip(b).map(|(x, y)| x * y).sum()
}

fn excerpt(text: &str) -> String {
    match text.char_indices().nth(EXCERPT_CHARS) {
        Some((i, _)) => format!("{}...", &text[..i]),
        None => text.to_string(),
    }
}

const PENDING: &str = "embedded_hash IS NULL OR embedded_hash != content_hash";

/// Where downloaded models are kept: `%LOCALAPPDATA%\wikicraft\models` on Windows,
/// `$XDG_CACHE_HOME` or `~/.cache` plus `wikicraft/models` elsewhere.
pub fn models_dir() -> std::path::PathBuf {
    use std::path::PathBuf;
    let base = std::env::var_os("LOCALAPPDATA")
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("XDG_CACHE_HOME").map(PathBuf::from))
        .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".cache")))
        .unwrap_or_else(std::env::temp_dir);
    base.join("wikicraft").join("models")
}

#[cfg(feature = "semantic")]
mod model {
    use super::{models_dir, Embedder};
    use crate::error::VaultError;
    use fastembed::{EmbeddingModel, InitOptions, TextEmbedding};

    /// The model memops used, so search quality stays familiar.
    pub const MODEL_ID: &str = "BAAI/bge-small-en-v1.5";
    /// BGE models rank better when queries (not documents) carry this instruction.
    const QUERY_PREFIX: &str = "Represent this sentence for searching relevant passages: ";

    pub struct FastEmbedder {
        model: TextEmbedding,
    }

    fn err(e: impl std::fmt::Display) -> VaultError {
        VaultError::Config(format!("embedding model: {e}"))
    }

    impl Embedder for FastEmbedder {
        fn model_id(&self) -> String {
            MODEL_ID.to_string()
        }
        fn embed(&mut self, texts: &[String]) -> Result<Vec<Vec<f32>>, VaultError> {
            self.model.embed(texts, Some(64)).map_err(err)
        }
        fn embed_query(&mut self, query: &str) -> Result<Vec<f32>, VaultError> {
            self.embed(&[format!("{QUERY_PREFIX}{query}")])?
                .into_iter()
                .next()
                .ok_or_else(|| err("no vector for the query"))
        }
    }

    /// Load the model, downloading it (about 130 MB) into `models_dir()` on first use.
    pub fn default_embedder() -> Result<Box<dyn Embedder + Send>, VaultError> {
        let dir = models_dir();
        std::fs::create_dir_all(&dir)?;
        let model = TextEmbedding::try_new(
            InitOptions::new(EmbeddingModel::BGESmallENV15)
                .with_cache_dir(dir)
                .with_show_download_progress(false),
        )
        .map_err(err)?;
        Ok(Box::new(FastEmbedder { model }))
    }
}

#[cfg(feature = "semantic")]
pub use model::{default_embedder, MODEL_ID};

/// True when this build can load an embedding model (the `semantic` feature).
pub const SEMANTIC_BUILT: bool = cfg!(feature = "semantic");

/// Run `f` with the process-wide embedding model, loading it on first use. The model is
/// loaded once per process and shared, so the MCP tools and the watchers do not each hold
/// a copy. Without the `semantic` feature this always fails, so callers need no `cfg`.
pub fn with_default_embedder<T>(
    f: impl FnOnce(&mut dyn Embedder) -> Result<T, VaultError>,
) -> Result<T, VaultError> {
    #[cfg(feature = "semantic")]
    {
        use std::sync::{Mutex, OnceLock};
        type Shared = Mutex<Option<Box<dyn Embedder + Send>>>;
        static SHARED: OnceLock<Shared> = OnceLock::new();
        let mut guard = SHARED
            .get_or_init(|| Mutex::new(None))
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        if guard.is_none() {
            *guard = Some(default_embedder()?);
        }
        match guard.as_mut() {
            Some(model) => f(model.as_mut()),
            None => Err(VaultError::Config("embedding model not loaded".to_string())),
        }
    }
    #[cfg(not(feature = "semantic"))]
    {
        let _ = f;
        Err(VaultError::Config(
            "this build has no semantic search (built without the `semantic` feature)".to_string(),
        ))
    }
}

impl VaultIndex {
    fn stored_model(&self) -> Result<Option<String>, VaultError> {
        Ok(self
            .conn
            .query_row(
                "SELECT value FROM meta WHERE key = 'embed_model'",
                [],
                |r| r.get(0),
            )
            .optional()?)
    }

    fn count(&self, sql: &str) -> Result<usize, VaultError> {
        let n: i64 = self.conn.query_row(sql, [], |r| r.get(0))?;
        Ok(usize::try_from(n).unwrap_or(0))
    }

    /// How far semantic search has got.
    pub fn embed_status(&self) -> Result<EmbedStatus, VaultError> {
        Ok(EmbedStatus {
            model: self.stored_model()?,
            embedded: self
                .count("SELECT COUNT(*) FROM notes WHERE embedded_hash = content_hash")?,
            notes: self.count("SELECT COUNT(*) FROM notes")?,
            chunks: self.count("SELECT COUNT(*) FROM chunks")?,
        })
    }

    /// Make vectors for up to `max_notes` notes that have none for their current version.
    /// The model runs without the index lock held; results are written under the lock, and
    /// a note that changed or was done by another process meanwhile is skipped.
    pub fn embed_pending(
        &mut self,
        e: &mut dyn Embedder,
        max_notes: usize,
    ) -> Result<EmbedReport, VaultError> {
        let model = e.model_id();
        {
            let tx = self
                .conn
                .transaction_with_behavior(TransactionBehavior::Immediate)?;
            let stored: Option<String> = tx
                .query_row(
                    "SELECT value FROM meta WHERE key = 'embed_model'",
                    [],
                    |r| r.get(0),
                )
                .optional()?;
            if stored.as_deref() != Some(model.as_str()) {
                // Vectors of another model cannot be compared with this one's.
                tx.execute("DELETE FROM chunks", [])?;
                tx.execute("UPDATE notes SET embedded_hash = NULL", [])?;
                tx.execute(
                    "INSERT INTO meta (key, value) VALUES ('embed_model', ?1)
                     ON CONFLICT(key) DO UPDATE SET value = excluded.value",
                    [&model],
                )?;
            }
            tx.commit()?;
        }

        let pending: Vec<(i64, String, String, String)> = {
            let mut st = self.conn.prepare(&format!(
                "SELECT id, title, body, content_hash FROM notes WHERE {PENDING} ORDER BY id LIMIT ?1"
            ))?;
            let rows = st
                .query_map([i64::try_from(max_notes).unwrap_or(i64::MAX)], |r| {
                    Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?))
                })?
                .collect::<Result<Vec<_>, _>>()?;
            rows
        };

        let mut texts: Vec<String> = Vec::new();
        let mut spans: Vec<(i64, String, Vec<String>, std::ops::Range<usize>)> = Vec::new();
        for (id, title, body, hash) in pending {
            let mut pieces = chunk_text(&body, CHUNK_SIZE, CHUNK_OVERLAP);
            if pieces.is_empty() {
                pieces.push(title.clone());
            }
            let from = texts.len();
            texts.extend(pieces.iter().map(|p| format!("{title}\n{p}")));
            spans.push((id, hash, pieces, from..texts.len()));
        }
        let vectors = if texts.is_empty() {
            Vec::new()
        } else {
            e.embed(&texts)?
        };
        if vectors.len() != texts.len() {
            return Err(VaultError::Config(format!(
                "the model returned {} vectors for {} texts",
                vectors.len(),
                texts.len()
            )));
        }

        let mut report = EmbedReport::default();
        let tx = self
            .conn
            .transaction_with_behavior(TransactionBehavior::Immediate)?;
        for (id, hash, pieces, range) in spans {
            let current: Option<(String, Option<String>)> = tx
                .query_row(
                    "SELECT content_hash, embedded_hash FROM notes WHERE id = ?1",
                    [id],
                    |r| Ok((r.get(0)?, r.get(1)?)),
                )
                .optional()?;
            match current {
                Some((now, done)) if now == hash && done.as_deref() != Some(hash.as_str()) => {}
                _ => continue,
            }
            tx.execute("DELETE FROM chunks WHERE note_id = ?1", [id])?;
            for (i, (text, v)) in pieces.iter().zip(&vectors[range]).enumerate() {
                let v = normalize(v.clone());
                tx.execute(
                    "INSERT INTO chunks (note_id, idx, text, vec) VALUES (?1, ?2, ?3, ?4)",
                    params![id, i64::try_from(i).unwrap_or(i64::MAX), text, to_blob(&v)],
                )?;
                report.chunks += 1;
            }
            tx.execute(
                "UPDATE notes SET embedded_hash = ?2 WHERE id = ?1",
                params![id, hash],
            )?;
            report.notes += 1;
        }
        tx.commit()?;
        report.remaining = self.count(&format!("SELECT COUNT(*) FROM notes WHERE {PENDING}"))?;
        Ok(report)
    }

    /// Notes ranked by meaning: the best chunk of each note against the prompt, best first.
    pub fn semantic_search(
        &self,
        e: &mut dyn Embedder,
        prompt: &str,
        limit: usize,
        min_score: f32,
    ) -> Result<Vec<SemanticHit>, VaultError> {
        if prompt.trim().is_empty() || self.count("SELECT COUNT(*) FROM chunks")? == 0 {
            return Ok(Vec::new());
        }
        if let Some(stored) = self.stored_model()? {
            if stored != e.model_id() {
                return Err(VaultError::Config(format!(
                    "the vectors were made with {stored}; run `wikicraft-mcp vault embed` to remake them"
                )));
            }
        }
        let q = normalize(e.embed_query(prompt.trim())?);
        let mut best: HashMap<i64, (f32, String)> = HashMap::new();
        let mut st = self.conn.prepare("SELECT note_id, text, vec FROM chunks")?;
        let rows = st.query_map([], |r| {
            Ok((
                r.get::<_, i64>(0)?,
                r.get::<_, String>(1)?,
                r.get::<_, Vec<u8>>(2)?,
            ))
        })?;
        for row in rows {
            let (id, text, blob) = row?;
            let v = from_blob(&blob);
            if v.len() != q.len() {
                continue;
            }
            let s = dot(&q, &v);
            if best.get(&id).is_none_or(|(b, _)| s > *b) {
                best.insert(id, (s, text));
            }
        }
        let mut ranked: Vec<(i64, f32, String)> = best
            .into_iter()
            .filter(|(_, (s, _))| *s >= min_score)
            .map(|(id, (s, t))| (id, s, t))
            .collect();
        ranked.sort_by(|a, b| b.1.total_cmp(&a.1).then(a.0.cmp(&b.0)));
        ranked.truncate(limit);
        let mut hits = Vec::with_capacity(ranked.len());
        for (id, score, text) in ranked {
            let (path, title): (String, String) =
                self.conn
                    .query_row("SELECT path, title FROM notes WHERE id = ?1", [id], |r| {
                        Ok((r.get(0)?, r.get(1)?))
                    })?;
            hits.push(SemanticHit {
                path,
                title,
                score,
                excerpt: excerpt(&text),
            });
        }
        Ok(hits)
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use crate::error::VaultError;
    use crate::index::VaultIndex;
    use crate::sync::tests::{fx, open, put};

    /// Words hashed into 1024 buckets: texts that share words score higher. No model needed.
    /// (64 buckets collided often enough to rank an unrelated note first.)
    pub(crate) struct FakeEmbedder {
        pub model: String,
        pub calls: usize,
    }

    impl FakeEmbedder {
        pub(crate) fn new(model: &str) -> Self {
            Self {
                model: model.to_string(),
                calls: 0,
            }
        }
    }

    impl Embedder for FakeEmbedder {
        fn model_id(&self) -> String {
            self.model.clone()
        }
        fn embed(&mut self, texts: &[String]) -> Result<Vec<Vec<f32>>, VaultError> {
            self.calls += 1;
            Ok(texts
                .iter()
                .map(|t| {
                    let mut v = vec![0f32; 1024];
                    for w in t
                        .split(|c: char| !c.is_alphanumeric())
                        .filter(|w| w.len() > 2)
                    {
                        let h = blake3::hash(w.to_lowercase().as_bytes());
                        let b = h.as_bytes();
                        v[(usize::from(b[0]) << 8 | usize::from(b[1])) % 1024] += 1.0;
                    }
                    v
                })
                .collect())
        }
    }

    fn chunk_count(ix: &VaultIndex) -> i64 {
        ix.conn
            .query_row("SELECT COUNT(*) FROM chunks", [], |r| r.get(0))
            .unwrap()
    }

    fn chunks_of(ix: &VaultIndex, path: &str) -> i64 {
        ix.conn
            .query_row(
                "SELECT COUNT(*) FROM chunks c JOIN notes n ON n.id = c.note_id WHERE n.path = ?1",
                [path],
                |r| r.get(0),
            )
            .unwrap()
    }

    const NOTES: &[(&str, &str)] = &[
        (
            "robots/bumi.md",
            "# Bumi\n\nHumanoid robot gateway with servo actuators and balance control.\n",
        ),
        (
            "food/pasta.md",
            "# Pasta\n\nBoil water, add salt, cook spaghetti eight minutes, add tomato sauce.\n",
        ),
        (
            "music/organ.md",
            "# Organ\n\nPipe organ registers, stops, manuals and the pedal board.\n",
        ),
    ];

    #[test]
    fn short_text_is_one_chunk() {
        assert_eq!(
            chunk_text("one two three", 1000, 200),
            vec!["one two three"]
        );
    }

    #[test]
    fn empty_text_has_no_chunks() {
        assert!(chunk_text("  \n ", 1000, 200).is_empty());
    }

    #[test]
    fn long_text_is_split_with_overlap_at_whitespace() {
        let words: Vec<String> = (0..400).map(|i| format!("word{i:03}")).collect();
        let text = words.join(" ");
        let chunks = chunk_text(&text, 1000, 200);
        assert!(chunks.len() >= 3, "{}", chunks.len());
        for c in &chunks {
            assert!(c.chars().count() <= 1000);
            assert!(!c.starts_with(' ') && !c.ends_with(' '));
            assert!(c.split(' ').all(|w| w.len() == 7), "cut inside a word: {c}");
        }
        // Consecutive chunks share words (the overlap).
        let last_of_first = chunks[0].split(' ').next_back().unwrap();
        assert!(chunks[1].contains(last_of_first));
    }

    #[test]
    fn unbroken_text_is_cut_at_the_size() {
        let blob = "x".repeat(4500);
        let chunks = chunk_text(&blob, 1000, 200);
        assert!(chunks.iter().all(|c| c.chars().count() <= 1000));
        assert!(chunks.len() >= 5 && chunks.len() <= 7, "{}", chunks.len());
    }

    #[test]
    fn every_word_lands_in_some_chunk() {
        let words: Vec<String> = (0..700).map(|i| format!("w{i}")).collect();
        let text = words.join("\n");
        let chunks = chunk_text(&text, 300, 50);
        for w in &words {
            assert!(
                chunks.iter().any(|c| c.split_whitespace().any(|x| x == w)),
                "{w} missing"
            );
        }
    }

    #[test]
    fn embed_pending_covers_every_note_once() {
        let f = fx(NOTES);
        let mut ix = open(&f);
        ix.reconcile().unwrap();
        let mut e = FakeEmbedder::new("fake-1");
        let r = ix.embed_pending(&mut e, 100).unwrap();
        assert_eq!((r.notes, r.remaining), (3, 0));
        assert_eq!(chunk_count(&ix), 3);
        let again = ix.embed_pending(&mut e, 100).unwrap();
        assert_eq!((again.notes, again.chunks), (0, 0));
        let s = ix.embed_status().unwrap();
        assert_eq!((s.embedded, s.notes), (3, 3));
        assert_eq!(s.model.as_deref(), Some("fake-1"));
    }

    #[test]
    fn an_edited_note_is_re_embedded_alone() {
        let f = fx(NOTES);
        let mut ix = open(&f);
        ix.reconcile().unwrap();
        let mut e = FakeEmbedder::new("fake-1");
        ix.embed_pending(&mut e, 100).unwrap();
        let long: String = (0..300).map(|i| format!("pasta{i} ")).collect();
        put(&f.root, "food/pasta.md", long.as_bytes());
        ix.reconcile().unwrap();
        let r = ix.embed_pending(&mut e, 100).unwrap();
        assert_eq!(r.notes, 1);
        assert!(chunks_of(&ix, "food/pasta.md") >= 2);
        assert_eq!(chunks_of(&ix, "robots/bumi.md"), 1);
        put(&f.root, "food/pasta.md", b"short now\n");
        ix.reconcile().unwrap();
        ix.embed_pending(&mut e, 100).unwrap();
        assert_eq!(
            chunks_of(&ix, "food/pasta.md"),
            1,
            "old chunks are replaced, not kept"
        );
    }

    #[test]
    fn a_deleted_note_loses_its_chunks_and_a_moved_one_keeps_them() {
        let f = fx(NOTES);
        let mut ix = open(&f);
        ix.reconcile().unwrap();
        let mut e = FakeEmbedder::new("fake-1");
        ix.embed_pending(&mut e, 100).unwrap();
        std::fs::remove_file(f.root.join("food/pasta.md")).unwrap();
        std::fs::create_dir_all(f.root.join("archive")).unwrap();
        std::fs::rename(
            f.root.join("music/organ.md"),
            f.root.join("archive/organ.md"),
        )
        .unwrap();
        ix.reconcile().unwrap();
        assert_eq!(chunk_count(&ix), 2);
        assert_eq!(chunks_of(&ix, "archive/organ.md"), 1);
        assert_eq!(
            ix.embed_pending(&mut e, 100).unwrap().notes,
            0,
            "a move needs no new vectors"
        );
    }

    #[test]
    fn a_new_model_re_embeds_everything() {
        let f = fx(NOTES);
        let mut ix = open(&f);
        ix.reconcile().unwrap();
        ix.embed_pending(&mut FakeEmbedder::new("fake-1"), 100)
            .unwrap();
        let r = ix
            .embed_pending(&mut FakeEmbedder::new("fake-2"), 100)
            .unwrap();
        assert_eq!(r.notes, 3);
        assert_eq!(chunk_count(&ix), 3);
        assert_eq!(ix.embed_status().unwrap().model.as_deref(), Some("fake-2"));
    }

    #[test]
    fn max_notes_limits_a_pass_and_reports_remaining() {
        let f = fx(NOTES);
        let mut ix = open(&f);
        ix.reconcile().unwrap();
        let mut e = FakeEmbedder::new("fake-1");
        let r = ix.embed_pending(&mut e, 2).unwrap();
        assert_eq!((r.notes, r.remaining), (2, 1));
        let r = ix.embed_pending(&mut e, 2).unwrap();
        assert_eq!((r.notes, r.remaining), (1, 0));
    }

    #[test]
    fn two_embedders_at_once_leave_no_duplicates() {
        let f = fx(NOTES);
        let mut ix = open(&f);
        ix.reconcile().unwrap();
        drop(ix);
        let handles: Vec<_> = (0..3)
            .map(|_| {
                let (db, root) = (f.db.clone(), f.root.clone());
                std::thread::spawn(move || {
                    let mut ix = VaultIndex::open(&db, &root).unwrap();
                    ix.embed_pending(&mut FakeEmbedder::new("fake-1"), 100)
                        .unwrap();
                })
            })
            .collect();
        for h in handles {
            h.join().unwrap();
        }
        assert_eq!(chunk_count(&open(&f)), 3);
    }

    #[test]
    fn semantic_search_ranks_the_matching_note_first() {
        let f = fx(NOTES);
        let mut ix = open(&f);
        ix.reconcile().unwrap();
        let mut e = FakeEmbedder::new("fake-1");
        ix.embed_pending(&mut e, 100).unwrap();
        let hits = ix
            .semantic_search(&mut e, "how do I cook spaghetti with tomato sauce", 3, 0.0)
            .unwrap();
        assert_eq!(hits[0].path, "food/pasta.md");
        assert_eq!(hits[0].title, "Pasta");
        assert!(hits[0].score > hits.last().unwrap().score);
        assert!(hits[0].excerpt.contains("spaghetti"));
    }

    #[test]
    fn one_hit_per_note_and_min_score_filters() {
        let f = fx(&[]);
        let long: String = (0..300).map(|i| format!("organ pipe stop {i} ")).collect();
        put(&f.root, "organ.md", long.as_bytes());
        put(&f.root, "other.md", b"completely unrelated words here\n");
        let mut ix = open(&f);
        ix.reconcile().unwrap();
        let mut e = FakeEmbedder::new("fake-1");
        ix.embed_pending(&mut e, 100).unwrap();
        let hits = ix
            .semantic_search(&mut e, "organ pipe stop", 10, 0.0)
            .unwrap();
        let organ = hits.iter().filter(|h| h.path == "organ.md").count();
        assert_eq!(organ, 1);
        let strict = ix
            .semantic_search(&mut e, "organ pipe stop", 10, 0.9)
            .unwrap();
        assert!(strict.iter().all(|h| h.score >= 0.9));
        assert!(strict.iter().all(|h| h.path != "other.md"));
    }

    #[test]
    fn empty_index_or_prompt_gives_nothing() {
        let f = fx(NOTES);
        let mut ix = open(&f);
        ix.reconcile().unwrap();
        let mut e = FakeEmbedder::new("fake-1");
        assert!(ix
            .semantic_search(&mut e, "pasta", 5, 0.0)
            .unwrap()
            .is_empty());
        ix.embed_pending(&mut e, 100).unwrap();
        assert!(ix
            .semantic_search(&mut e, "   ", 5, 0.0)
            .unwrap()
            .is_empty());
    }

    #[test]
    fn embedding_never_touches_the_vault() {
        let f = fx(NOTES);
        let before: Vec<_> = NOTES
            .iter()
            .map(|(p, _)| std::fs::read(f.root.join(p)).unwrap())
            .collect();
        let mut ix = open(&f);
        ix.reconcile().unwrap();
        ix.embed_pending(&mut FakeEmbedder::new("fake-1"), 100)
            .unwrap();
        let after: Vec<_> = NOTES
            .iter()
            .map(|(p, _)| std::fs::read(f.root.join(p)).unwrap())
            .collect();
        assert_eq!(before, after);
        let files = walkdir::WalkDir::new(&f.root)
            .into_iter()
            .filter(|e| e.as_ref().unwrap().file_type().is_file())
            .count();
        assert_eq!(files, 3);
    }

    /// Downloads the real model on first run, so it is opt-in:
    /// `cargo test -p wikicraft-vault --features semantic -- --ignored real_model`.
    #[cfg(feature = "semantic")]
    #[test]
    #[ignore]
    fn real_model_finds_the_related_note() {
        let f = fx(NOTES);
        let mut ix = open(&f);
        ix.reconcile().unwrap();
        let mut e = default_embedder().unwrap();
        ix.embed_pending(e.as_mut(), 100).unwrap();
        let hits = ix
            .semantic_search(e.as_mut(), "what should I make for dinner tonight", 3, 0.0)
            .unwrap();
        assert_eq!(hits[0].path, "food/pasta.md", "{hits:?}");
        let hits = ix
            .semantic_search(e.as_mut(), "walking machine with motors", 3, 0.0)
            .unwrap();
        assert_eq!(hits[0].path, "robots/bumi.md", "{hits:?}");
    }

    #[cfg(not(feature = "semantic"))]
    #[test]
    fn without_the_feature_the_shared_model_is_an_error_not_a_panic() {
        let r = with_default_embedder(|_| Ok(()));
        assert!(r.is_err());
        assert!(!SEMANTIC_BUILT);
    }

    #[test]
    fn vectors_round_trip_through_blobs() {
        let v = vec![0.5f32, -1.25, 3.0];
        assert_eq!(from_blob(&to_blob(&v)), v);
        assert!(from_blob(&[1, 2, 3]).is_empty(), "a broken blob is ignored");
    }
}

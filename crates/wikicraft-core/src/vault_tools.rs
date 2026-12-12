//! MCP surface for vault spaces: `wiki_vault_notes`, `wiki_vault_search`, `wiki_vault_nav`,
//! with the argument shape of the memops tools `adn_notes`, `adn_search`, `adn_nav` (one
//! argument `op` holding `operation` and its fields). With `--adn-aliases` the same handlers
//! are also offered under the memops names, so agents can switch without changing calls.

use serde_json::{json, Map, Value};
use std::collections::{HashSet, VecDeque};
use std::sync::atomic::{AtomicBool, Ordering};
use wikicraft_vault::{EditMode, Registry, SearchType, VaultEntry, VaultError, VaultIndex};

static ADN_ALIASES: AtomicBool = AtomicBool::new(false);

/// Offer the vault tools under the memops names as well (`--adn-aliases`). Process-wide.
pub fn set_adn_aliases(on: bool) {
    ADN_ALIASES.store(on, Ordering::Relaxed);
}

pub fn adn_aliases_enabled() -> bool {
    ADN_ALIASES.load(Ordering::Relaxed)
}

/// The vault tool a memops tool name stands for.
pub fn adn_alias(name: &str) -> Option<&'static str> {
    match name {
        "adn_notes" => Some("wiki_vault_notes"),
        "adn_search" => Some("wiki_vault_search"),
        "adn_nav" => Some("wiki_vault_nav"),
        _ => None,
    }
}

/// Which vault tool a call is for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum VaultTool {
    Notes,
    Search,
    Nav,
}

impl VaultTool {
    pub fn from_name(name: &str) -> Option<VaultTool> {
        match name {
            "wiki_vault_notes" => Some(VaultTool::Notes),
            "wiki_vault_search" => Some(VaultTool::Search),
            "wiki_vault_nav" => Some(VaultTool::Nav),
            _ => None,
        }
    }
}

/// Arguments arrive either as memops does it (`{"op": {...}}`) or flat (`{"operation": ...}`).
pub fn unwrap_op(args: &Value) -> Value {
    match args.get("op") {
        Some(op) if op.is_object() => op.clone(),
        _ => args.clone(),
    }
}

fn str_arg<'a>(op: &'a Value, key: &str) -> Option<&'a str> {
    op.get(key)
        .and_then(Value::as_str)
        .filter(|s| !s.trim().is_empty())
}

fn need<'a>(op: &'a Value, key: &str) -> Result<&'a str, String> {
    str_arg(op, key).ok_or_else(|| format!("missing string argument {key:?}"))
}

fn num_arg(op: &Value, key: &str, default: usize) -> usize {
    op.get(key)
        .and_then(|v| {
            v.as_u64()
                .or_else(|| v.as_str().and_then(|s| s.trim().parse().ok()))
        })
        .and_then(|n| usize::try_from(n).ok())
        .unwrap_or(default)
}

/// Tags as memops takes them: a list, or one comma-separated string.
fn tags_arg(op: &Value, default: &[&str]) -> Vec<String> {
    match op.get("tags") {
        Some(Value::Array(items)) => items
            .iter()
            .filter_map(Value::as_str)
            .map(str::to_string)
            .collect(),
        Some(Value::String(s)) => s
            .split(',')
            .map(str::trim)
            .filter(|t| !t.is_empty())
            .map(str::to_string)
            .collect(),
        _ => default.iter().map(|s| s.to_string()).collect(),
    }
}

fn e(err: VaultError) -> String {
    err.to_string()
}

fn open(op: &Value) -> Result<(VaultEntry, VaultIndex), String> {
    let reg = Registry::load(&Registry::default_path()).map_err(e)?;
    let entry = reg.get(str_arg(op, "project")).map_err(e)?.clone();
    let mut index = VaultIndex::open(&reg.index_path(&entry.name), &entry.root).map_err(e)?;
    // A vault registered but never synced would answer every query with nothing.
    index.ensure_scanned().map_err(e)?;
    Ok((entry, index))
}

fn writable(entry: &VaultEntry) -> Result<(), String> {
    if entry.read_only {
        return Err(format!(
            "vault {:?} is read-only: set read_only = false for it in vaults.toml to allow writes",
            entry.name
        ));
    }
    Ok(())
}

fn done(operation: &str, summary: String, result: Value) -> Value {
    json!({ "success": true, "operation": operation, "summary": summary, "result": result })
}

fn not_ported(tool: &str, operation: &str) -> String {
    format!("{tool} operation {operation:?} is not ported to wikicraft vault spaces")
}

/// Run one vault tool call.
pub fn call(tool: VaultTool, args: &Value) -> Result<Value, String> {
    let op = unwrap_op(args);
    let operation = need(&op, "operation")?.to_lowercase();
    match tool {
        VaultTool::Notes => notes(&operation, &op),
        VaultTool::Search => search(&operation, &op),
        VaultTool::Nav => nav(&operation, &op),
    }
}

fn notes(operation: &str, op: &Value) -> Result<Value, String> {
    let (entry, mut ix) = open(op)?;
    match operation {
        "read" => {
            let path = ix.resolve(need(op, "identifier")?).map_err(e)?;
            ix.refresh_note(&path).map_err(e)?;
            let note = ix.get(&path).map_err(e)?;
            let content = std::fs::read(entry.root.join(&path))
                .map(|b| wikicraft_vault::decode(&b).0)
                .map_err(|err| err.to_string())?;
            let backlinks = ix.backlinks(&path).map_err(e)?;
            Ok(done(
                "read",
                format!("Read note '{path}'"),
                json!({
                    "content": content,
                    "path": path,
                    "title": note.title,
                    "permalink": note.permalink,
                    "tags": note.tags,
                    "backlinks": backlinks,
                }),
            ))
        }
        "write" => {
            writable(&entry)?;
            let folder = str_arg(op, "folder").unwrap_or("inbox");
            let out = ix
                .write_note(
                    need(op, "title")?,
                    op.get("content").and_then(Value::as_str).unwrap_or_default(),
                    folder,
                    &tags_arg(op, &[]),
                )
                .map_err(e)?;
            let verb = if out.created { "Created" } else { "Replaced" };
            Ok(done("write", format!("{verb} note '{}'", out.path), json!(out)))
        }
        "edit" => {
            writable(&entry)?;
            let path = ix.resolve(need(op, "identifier")?).map_err(e)?;
            let mode_s = need(op, "mode")?;
            let mode = EditMode::parse(mode_s).ok_or_else(|| {
                format!(
                    "unknown edit mode {mode_s:?}: use append, prepend, replace_section or find_replace"
                )
            })?;
            let out = ix
                .edit_note(
                    &path,
                    mode,
                    op.get("content").and_then(Value::as_str).unwrap_or_default(),
                    str_arg(op, "section"),
                    op.get("find_text").and_then(Value::as_str),
                )
                .map_err(e)?;
            Ok(done("edit", format!("Edited note '{}' ({mode_s})", out.path), json!(out)))
        }
        "delete" => {
            writable(&entry)?;
            let path = ix.resolve(need(op, "identifier")?).map_err(e)?;
            let trash = ix.delete_note_file(&path).map_err(e)?;
            Ok(done(
                "delete",
                format!("Moved note '{path}' to the vault trash"),
                json!({ "path": path, "trash_path": trash, "deleted": true }),
            ))
        }
        "move" => {
            writable(&entry)?;
            let path = ix.resolve(need(op, "identifier")?).map_err(e)?;
            let dest = op.get("destination").and_then(Value::as_str).unwrap_or("");
            let out = ix.move_note_file(&path, dest).map_err(e)?;
            Ok(done("move", format!("Moved '{path}' to '{}'", out.path), json!(out)))
        }
        "quick" => {
            writable(&entry)?;
            let out = ix
                .quick_note(need(op, "content")?, &tags_arg(op, &[]))
                .map_err(e)?;
            Ok(done("quick", format!("Captured '{}'", out.path), json!(out)))
        }
        "daily" => {
            writable(&entry)?;
            let out = ix
                .daily_note(need(op, "content")?, &tags_arg(op, &["daily-log"]))
                .map_err(e)?;
            Ok(done("daily", format!("Logged to '{}'", out.path), json!(out)))
        }
        other => Err(format!(
            "unknown adn_notes operation {other:?}: use write, read, edit, delete, move, quick or daily"
        )),
    }
}

/// Notes a `rag` call embeds before it searches. Enough to keep a watched vault current,
/// small enough that the first call on a large vault still answers quickly; the rest
/// waits for `vault embed` or the watcher.
pub const RAG_EMBED_BUDGET: usize = 25;

/// One `rag` result: a note found by meaning, by its words, or both.
#[derive(Debug, Clone, serde::Serialize)]
pub struct RagHit {
    pub path: String,
    pub title: String,
    /// Reciprocal rank fusion score: higher is better, only comparable within one answer.
    pub score: f64,
    /// Cosine similarity of the best chunk, when the meaning search found the note.
    pub semantic_score: Option<f32>,
    pub excerpt: String,
    /// "meaning", "words" or both.
    pub matched: Vec<&'static str>,
}

/// Rank fusion constant: the usual 60, so a note near the top of one list and absent from the
/// other still beats one deep in both.
const RRF_K: f64 = 60.0;

/// Merge the meaning and full-text rankings with reciprocal rank fusion. Each list adds
/// 1 / (60 + rank) for the notes it holds. Ties go to the meaning match, then to the path.
pub fn fuse(
    semantic: Vec<wikicraft_vault::SemanticHit>,
    words: Vec<wikicraft_vault::NoteHit>,
    limit: usize,
) -> Vec<RagHit> {
    let mut by_path: std::collections::HashMap<String, RagHit> = Default::default();
    let mut sem_rank: std::collections::HashMap<String, usize> = Default::default();
    for (rank, h) in semantic.into_iter().enumerate() {
        sem_rank.insert(h.path.clone(), rank);
        by_path.insert(
            h.path.clone(),
            RagHit {
                path: h.path,
                title: h.title,
                score: 1.0 / (RRF_K + rank as f64 + 1.0),
                semantic_score: Some(h.score),
                excerpt: h.excerpt,
                matched: vec!["meaning"],
            },
        );
    }
    for (rank, h) in words.into_iter().enumerate() {
        let add = 1.0 / (RRF_K + rank as f64 + 1.0);
        match by_path.get_mut(&h.path) {
            Some(hit) => {
                hit.score += add;
                hit.matched.push("words");
            }
            None => {
                by_path.insert(
                    h.path.clone(),
                    RagHit {
                        path: h.path,
                        title: h.title,
                        score: add,
                        semantic_score: None,
                        excerpt: h.snippet,
                        matched: vec!["words"],
                    },
                );
            }
        }
    }
    let mut hits: Vec<RagHit> = by_path.into_values().collect();
    hits.sort_by(|a, b| {
        b.score
            .total_cmp(&a.score)
            .then_with(|| {
                let ra = sem_rank.get(&a.path).copied().unwrap_or(usize::MAX);
                let rb = sem_rank.get(&b.path).copied().unwrap_or(usize::MAX);
                ra.cmp(&rb)
            })
            .then_with(|| a.path.cmp(&b.path))
    });
    hits.truncate(limit);
    hits
}

/// How deep each list is read before fusing: enough that a note ranked well by one search
/// but not the other can still surface.
fn fuse_depth(limit: usize) -> usize {
    (limit * 4).clamp(20, 100)
}

/// How `rag` ranks when a model is there.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RagMode {
    /// By meaning alone (the default: it did better on most real prompts).
    Semantic,
    /// Meaning fused with full-text matches; helps when the exact words matter.
    Hybrid,
}

impl RagMode {
    pub fn parse(s: Option<&str>) -> Option<RagMode> {
        match s.map(|s| s.trim().to_lowercase()).as_deref() {
            None | Some("") | Some("semantic") => Some(RagMode::Semantic),
            Some("hybrid") => Some(RagMode::Hybrid),
            _ => None,
        }
    }

    fn engine(self) -> &'static str {
        match self {
            RagMode::Semantic => "semantic",
            RagMode::Hybrid => "hybrid",
        }
    }
}

/// Meaning hits as `rag` results, score = cosine similarity.
pub fn meaning_only(semantic: Vec<wikicraft_vault::SemanticHit>) -> Vec<RagHit> {
    semantic
        .into_iter()
        .map(|h| RagHit {
            path: h.path,
            title: h.title,
            score: f64::from(h.score),
            semantic_score: Some(h.score),
            excerpt: h.excerpt,
            matched: vec!["meaning"],
        })
        .collect()
}

/// Model-backed `rag`: top up the vectors a little, rank by meaning, and in hybrid mode fuse
/// with full-text matches. Returns the hits and how many notes still have no vectors.
fn rag_semantic(
    ix: &mut VaultIndex,
    prompt: &str,
    limit: usize,
    min_score: f32,
    mode: RagMode,
) -> Result<(Vec<RagHit>, usize), VaultError> {
    let depth = match mode {
        RagMode::Semantic => limit,
        RagMode::Hybrid => fuse_depth(limit),
    };
    let (semantic, remaining) = wikicraft_vault::with_default_embedder(|emb| {
        let report = ix.embed_pending(emb, RAG_EMBED_BUDGET)?;
        let hits = ix.semantic_search(emb, prompt, depth, min_score)?;
        Ok((hits, report.remaining))
    })?;
    if mode == RagMode::Semantic {
        return Ok((meaning_only(semantic), remaining));
    }
    let query = prompt_to_fts(prompt);
    let words = if query.is_empty() {
        Vec::new()
    } else {
        ix.search(&query, SearchType::Text, depth, 0)?
    };
    Ok((fuse(semantic, words, limit), remaining))
}

/// A natural-language prompt as an FTS5 query: its words, any of them, best matches first.
fn prompt_to_fts(prompt: &str) -> String {
    let mut seen = HashSet::new();
    prompt
        .split(|c: char| !c.is_alphanumeric())
        .filter(|w| w.chars().count() > 2)
        .map(str::to_lowercase)
        .filter(|w| seen.insert(w.clone()))
        .map(|w| format!("\"{w}\""))
        .collect::<Vec<_>>()
        .join(" OR ")
}

fn search(operation: &str, op: &Value) -> Result<Value, String> {
    let (entry, mut ix) = open(op)?;
    match operation {
        "query" => {
            let text = need(op, "text")?;
            let kind_s = str_arg(op, "search_type").unwrap_or("text");
            let kind = SearchType::parse(kind_s).ok_or_else(|| {
                format!("unknown search_type {kind_s:?}: use text, title, permalink or tag")
            })?;
            let page = num_arg(op, "page", 1).max(1);
            let size = num_arg(op, "page_size", 10).clamp(1, 100);
            let hits = ix.search(text, kind, size, (page - 1) * size).map_err(e)?;
            Ok(done(
                "query",
                format!(
                    "{} result(s) for {text:?} in vault {:?}",
                    hits.len(),
                    entry.name
                ),
                json!({ "results": hits, "page": page, "page_size": size, "vault": entry.name }),
            ))
        }
        "rag" => {
            let prompt = need(op, "prompt")?;
            let limit = num_arg(op, "limit", 5).clamp(1, 50);
            let min_score = op.get("min_score").and_then(Value::as_f64).unwrap_or(0.0) as f32;
            let mode_s = str_arg(op, "mode");
            let mode = RagMode::parse(mode_s).ok_or_else(|| {
                format!(
                    "unknown rag mode {:?}: use semantic or hybrid",
                    mode_s.unwrap_or("")
                )
            })?;
            match rag_semantic(&mut ix, prompt, limit, min_score, mode) {
                Ok((hits, pending)) => {
                    let how = match mode {
                        RagMode::Semantic => "by meaning",
                        RagMode::Hybrid => "by meaning and words",
                    };
                    let mut summary = format!("{} result(s) {how}", hits.len());
                    if pending > 0 {
                        summary.push_str(&format!(
                            "; {pending} note(s) have no vectors yet and were not searched \
                             (run `wikicraft-mcp vault embed` to finish)"
                        ));
                    }
                    Ok(done(
                        "rag",
                        summary,
                        json!({ "results": hits, "engine": mode.engine(), "pending": pending, "vault": entry.name }),
                    ))
                }
                Err(why) => {
                    let query = prompt_to_fts(prompt);
                    let hits = if query.is_empty() {
                        Vec::new()
                    } else {
                        ix.search(&query, SearchType::Text, limit, 0).map_err(e)?
                    };
                    Ok(done(
                        "rag",
                        format!(
                            "{} full-text result(s); semantic search unavailable: {why}",
                            hits.len()
                        ),
                        json!({
                            "results": hits,
                            "engine": "fts",
                            "fallback": "fts",
                            "note": why.to_string(),
                            "vault": entry.name
                        }),
                    ))
                }
            }
        }
        "reindex" => {
            let report = ix.reconcile().map_err(e)?;
            let status = ix.status().map_err(e)?;
            Ok(done(
                "reindex",
                format!(
                    "Synced vault {:?}: {} indexed, {} moved, {} removed",
                    entry.name, report.indexed, report.moved, report.removed
                ),
                json!({ "report": report, "status": status }),
            ))
        }
        "external" => Err(not_ported("adn_search", "external")),
        other => Err(format!(
            "unknown adn_search operation {other:?}: use query, rag or reindex"
        )),
    }
}

/// Start of a `recent` window as Unix nanoseconds: `today`, `yesterday`, `Nh`, `Nd`, `Nw`.
pub fn timeframe_start(timeframe: &str, now: chrono::DateTime<chrono::Local>) -> Option<i64> {
    use chrono::{Duration, TimeZone};
    let t = timeframe.trim().to_lowercase();
    let midnight = |d: chrono::NaiveDate| {
        d.and_hms_opt(0, 0, 0)
            .and_then(|n| chrono::Local.from_local_datetime(&n).earliest())
    };
    let start = match t.as_str() {
        "today" => midnight(now.date_naive())?,
        "yesterday" => midnight(now.date_naive() - Duration::days(1))?,
        _ => {
            let (num, unit) = t.split_at(t.len().checked_sub(1)?);
            let n: i64 = num.trim().parse().ok()?;
            let span = match unit {
                "h" => Duration::hours(n),
                "d" => Duration::days(n),
                "w" => Duration::weeks(n),
                _ => return None,
            };
            now - span
        }
    };
    start.timestamp_nanos_opt()
}

fn nav(operation: &str, op: &Value) -> Result<Value, String> {
    let (entry, mut ix) = open(op)?;
    match operation {
        "ls" => {
            let path = op.get("path").and_then(Value::as_str).unwrap_or("/");
            let listing = ix.list_dir(path).map_err(e)?;
            Ok(done(
                "ls",
                format!(
                    "{} folder(s), {} note(s) in {path:?}",
                    listing.folders.len(),
                    listing.notes.len()
                ),
                json!(listing),
            ))
        }
        "recent" => {
            let timeframe = str_arg(op, "timeframe").unwrap_or("7d");
            let since = timeframe_start(timeframe, chrono::Local::now()).ok_or_else(|| {
                format!("unknown timeframe {timeframe:?}: use today, yesterday, or a number with h, d or w")
            })?;
            let page = num_arg(op, "page", 1).max(1);
            let size = num_arg(op, "page_size", 20).clamp(1, 100);
            let notes = ix.recent(since, size, (page - 1) * size).map_err(e)?;
            Ok(done(
                "recent",
                format!("{} note(s) changed in {timeframe}", notes.len()),
                json!({ "notes": notes, "timeframe": timeframe, "page": page, "page_size": size }),
            ))
        }
        "status" | "sync" => {
            let status = ix.status().map_err(e)?;
            Ok(done(
                operation,
                format!("Vault {:?}: {} notes", entry.name, status.notes),
                json!({
                    "vault": entry.name,
                    "root": entry.root,
                    "read_only": entry.read_only,
                    "status": status,
                }),
            ))
        }
        "backlinks" => {
            let path = ix.resolve(need(op, "identifier")?).map_err(e)?;
            let mut list = Vec::new();
            for p in ix.backlinks(&path).map_err(e)? {
                let title = ix.get(&p).map(|n| n.title).unwrap_or_default();
                list.push(json!({ "path": p, "title": title }));
            }
            Ok(done(
                "backlinks",
                format!("{} note(s) link to '{path}'", list.len()),
                json!({ "path": path, "backlinks": list }),
            ))
        }
        "build_context" => {
            let url = need(op, "url")?;
            let depth = num_arg(op, "depth", 1).clamp(1, 3);
            let max_related = num_arg(op, "max_related", 10).clamp(1, 100);
            let root = ix.resolve(url).map_err(e)?;
            ix.refresh_note(&root).map_err(e)?;
            build_context(&ix, &root, depth, max_related)
        }
        other => Err(format!(
            "unknown adn_nav operation {other:?}: use ls, recent, sync, status, backlinks or build_context"
        )),
    }
}

fn excerpt(body: &str) -> String {
    let t = body.trim();
    match t.char_indices().nth(300) {
        Some((i, _)) => format!("{}...", &t[..i]),
        None => t.to_string(),
    }
}

/// Walk wiki-links in both directions from `root`, level by level, taking at most
/// `max_related` new notes per level.
fn build_context(
    ix: &VaultIndex,
    root: &str,
    depth: usize,
    max_related: usize,
) -> Result<Value, String> {
    let root_note = ix.get(root).map_err(e)?;
    let mut seen: HashSet<String> = HashSet::from([root.to_string()]);
    let mut frontier: VecDeque<String> = VecDeque::from([root.to_string()]);
    let mut related = Vec::new();
    for level in 1..=depth {
        let mut next = VecDeque::new();
        let mut taken = 0;
        'level: while let Some(from) = frontier.pop_front() {
            let out = ix.outgoing(&from).map_err(e)?;
            let back = ix.backlinks(&from).map_err(e)?;
            let edges = out
                .into_iter()
                .map(|p| (p, "links_to"))
                .chain(back.into_iter().map(|p| (p, "linked_from")));
            for (p, relation) in edges {
                if taken >= max_related {
                    break 'level;
                }
                if !seen.insert(p.clone()) {
                    continue;
                }
                let n = ix.get(&p).map_err(e)?;
                let mut item = Map::new();
                item.insert("path".into(), json!(p));
                item.insert("title".into(), json!(n.title));
                item.insert("depth".into(), json!(level));
                item.insert("relation".into(), json!(relation));
                item.insert("via".into(), json!(from));
                item.insert("excerpt".into(), json!(excerpt(&n.body)));
                related.push(Value::Object(item));
                next.push_back(p);
                taken += 1;
            }
        }
        frontier = next;
        if frontier.is_empty() {
            break;
        }
    }
    Ok(done(
        "build_context",
        format!("{} related note(s) around '{root}'", related.len()),
        json!({
            "root": {
                "path": root_note.path,
                "title": root_note.title,
                "tags": root_note.tags,
                "content": root_note.body,
            },
            "related": related,
        }),
    ))
}

fn op_schema(operation: &str, props: Value, required: &[&str]) -> Value {
    let mut properties = match props {
        Value::Object(m) => m,
        _ => Map::new(),
    };
    properties.insert(
        "operation".into(),
        json!({ "const": operation, "type": "string" }),
    );
    properties.insert(
        "project".into(),
        json!({ "type": ["string", "null"], "description": "Vault name (default vault if omitted)" }),
    );
    let mut req = vec!["operation"];
    req.extend_from_slice(required);
    json!({ "type": "object", "properties": properties, "required": req })
}

fn portmanteau(name: &str, description: &str, variants: Vec<Value>) -> Value {
    json!({
        "name": name,
        "description": description,
        "inputSchema": {
            "type": "object",
            "properties": { "op": { "oneOf": variants } },
            "required": ["op"],
        }
    })
}

fn notes_spec(name: &str) -> Value {
    let s = json!({ "type": "string" });
    let tags = json!({ "type": ["string", "array", "null"], "items": { "type": "string" } });
    portmanteau(
        name,
        "Vault notes (memops adn_notes): write, read, edit (append, prepend, replace_section, find_replace), delete (to the vault .trash), move, quick, daily. Writes need a vault with read_only = false.",
        vec![
            op_schema("write", json!({ "title": s, "content": s, "folder": { "type": "string", "default": "inbox" }, "tags": tags }), &["title", "content"]),
            op_schema("read", json!({ "identifier": s, "page": { "type": "integer" }, "page_size": { "type": "integer" } }), &["identifier"]),
            op_schema("edit", json!({ "identifier": s, "mode": { "enum": ["append", "prepend", "replace_section", "find_replace"] }, "content": s, "section": s, "find_text": s }), &["identifier", "mode", "content"]),
            op_schema("delete", json!({ "identifier": s }), &["identifier"]),
            op_schema("move", json!({ "identifier": s, "destination": s }), &["identifier", "destination"]),
            op_schema("quick", json!({ "content": s, "tags": tags }), &["content"]),
            op_schema("daily", json!({ "content": s, "tags": tags }), &["content"]),
        ],
    )
}

fn search_spec(name: &str) -> Value {
    let s = json!({ "type": "string" });
    portmanteau(
        name,
        "Vault search (memops adn_search): query (full text with AND/OR/NOT, or by title, permalink, tag), rag (by meaning with a local embedding model, or mode=hybrid to fuse in full-text matches; full text only when the build or model has none, see `engine` in the result), reindex (sync the index with the files).",
        vec![
            op_schema("query", json!({ "text": s, "search_type": { "enum": ["text", "title", "permalink", "tag"], "default": "text" }, "page": { "type": "integer" }, "page_size": { "type": "integer" } }), &["text"]),
            op_schema("rag", json!({ "prompt": s, "limit": { "type": "integer" }, "min_score": { "type": "number" }, "mode": { "enum": ["semantic", "hybrid"], "default": "semantic", "description": "semantic ranks by meaning; hybrid also weighs full-text matches (better when exact words matter)" } }), &["prompt"]),
            op_schema("reindex", json!({ "mode": { "enum": ["full", "incremental"] } }), &[]),
        ],
    )
}

fn nav_spec(name: &str) -> Value {
    let s = json!({ "type": "string" });
    portmanteau(
        name,
        "Vault navigation (memops adn_nav): ls (folder listing), recent (today, yesterday, 7d, 12h, 2w), status and sync (index counts, read-only flag), backlinks, build_context (wiki-link neighbourhood, depth 1-3).",
        vec![
            op_schema("ls", json!({ "path": s }), &[]),
            op_schema("recent", json!({ "timeframe": s, "page": { "type": "integer" }, "page_size": { "type": "integer" } }), &[]),
            op_schema("sync", json!({}), &[]),
            op_schema("status", json!({}), &[]),
            op_schema("backlinks", json!({ "identifier": s }), &["identifier"]),
            op_schema("build_context", json!({ "url": s, "depth": { "type": "integer", "minimum": 1, "maximum": 3 }, "max_related": { "type": "integer" } }), &["url"]),
        ],
    )
}

/// The three vault tools under their WikiCraft names.
pub fn vault_tools() -> Vec<Value> {
    vec![
        notes_spec("wiki_vault_notes"),
        search_spec("wiki_vault_search"),
        nav_spec("wiki_vault_nav"),
    ]
}

/// The same three tools under the memops names (`--adn-aliases`).
pub fn alias_tools() -> Vec<Value> {
    vec![
        notes_spec("adn_notes"),
        search_spec("adn_search"),
        nav_spec("adn_nav"),
    ]
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::TimeZone;

    #[test]
    fn unwrap_op_accepts_wrapped_and_flat() {
        let w = unwrap_op(&json!({"op": {"operation": "read"}}));
        assert_eq!(w["operation"], "read");
        let f = unwrap_op(&json!({"operation": "read"}));
        assert_eq!(f["operation"], "read");
    }

    #[test]
    fn prompt_to_fts_takes_distinct_words() {
        assert_eq!(
            prompt_to_fts("What is the humanoid gateway? The gateway!"),
            "\"what\" OR \"the\" OR \"humanoid\" OR \"gateway\""
        );
        assert_eq!(prompt_to_fts("a b ?"), "");
    }

    fn sem(path: &str, score: f32) -> wikicraft_vault::SemanticHit {
        wikicraft_vault::SemanticHit {
            path: path.into(),
            title: path.into(),
            score,
            excerpt: format!("{path} chunk"),
        }
    }

    fn word(path: &str) -> wikicraft_vault::NoteHit {
        wikicraft_vault::NoteHit {
            path: path.into(),
            title: path.into(),
            permalink: None,
            snippet: format!("{path} snippet"),
        }
    }

    #[test]
    fn a_note_both_searches_find_ranks_first() {
        let fused = fuse(
            vec![sem("a", 0.8), sem("b", 0.7), sem("c", 0.6)],
            vec![word("c"), word("d")],
            10,
        );
        let paths: Vec<&str> = fused.iter().map(|h| h.path.as_str()).collect();
        assert_eq!(paths[0], "c", "{paths:?}");
        assert_eq!(fused[0].matched, vec!["meaning", "words"]);
        assert_eq!(fused[0].semantic_score, Some(0.6));
        assert_eq!(paths.len(), 4);
        assert!(paths.contains(&"d"), "a note only full text finds is kept");
        let d = fused.iter().find(|h| h.path == "d").unwrap();
        assert_eq!(d.semantic_score, None);
        assert_eq!(d.excerpt, "d snippet");
    }

    #[test]
    fn meaning_only_keeps_the_cosine_order_and_score() {
        let hits = meaning_only(vec![sem("a", 0.8), sem("b", 0.7)]);
        assert_eq!(hits[0].path, "a");
        assert!((hits[0].score - 0.8).abs() < 1e-6);
        assert_eq!(hits[1].matched, vec!["meaning"]);
        assert_eq!(hits[1].semantic_score, Some(0.7));
    }

    #[test]
    fn rag_modes_parse() {
        assert_eq!(RagMode::parse(None), Some(RagMode::Semantic));
        assert_eq!(RagMode::parse(Some("Hybrid")), Some(RagMode::Hybrid));
        assert_eq!(RagMode::parse(Some("semantic")), Some(RagMode::Semantic));
        assert_eq!(RagMode::parse(Some("fuzzy")), None);
    }

    #[test]
    fn fused_results_respect_the_limit_and_keep_order_stable() {
        let fused = fuse(
            vec![sem("a", 0.9), sem("b", 0.8)],
            vec![word("x"), word("y")],
            3,
        );
        let paths: Vec<&str> = fused.iter().map(|h| h.path.as_str()).collect();
        // Same rank in either list scores the same; ties go to the meaning match, then path.
        assert_eq!(paths, vec!["a", "x", "b"]);
    }

    #[test]
    fn timeframes() {
        let now = chrono::Local
            .with_ymd_and_hms(2026, 12, 3, 15, 30, 0)
            .single()
            .unwrap();
        let ns = |s| timeframe_start(s, now).unwrap();
        let midnight = chrono::Local
            .with_ymd_and_hms(2026, 12, 3, 0, 0, 0)
            .single()
            .unwrap()
            .timestamp_nanos_opt()
            .unwrap();
        assert_eq!(ns("today"), midnight);
        assert_eq!(ns("Yesterday"), midnight - 86_400 * 1_000_000_000);
        assert_eq!(
            ns("7d"),
            (now - chrono::Duration::days(7))
                .timestamp_nanos_opt()
                .unwrap()
        );
        assert_eq!(
            ns("12h"),
            (now - chrono::Duration::hours(12))
                .timestamp_nanos_opt()
                .unwrap()
        );
        assert!(timeframe_start("soon", now).is_none());
        assert!(timeframe_start("", now).is_none());
        assert!(timeframe_start("xd", now).is_none());
    }

    #[test]
    fn alias_specs_mirror_the_vault_specs() {
        let a = alias_tools();
        let v = vault_tools();
        for (x, y) in a.iter().zip(v.iter()) {
            assert_eq!(x["inputSchema"], y["inputSchema"]);
            assert_eq!(adn_alias(x["name"].as_str().unwrap()), y["name"].as_str());
        }
    }
}

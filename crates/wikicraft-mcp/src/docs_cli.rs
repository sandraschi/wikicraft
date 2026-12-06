//! `wikicraft-mcp docs ...`: document spaces from the command line (Tier 7 D2).
//! Talks to `wikicraft-docs` directly; agent (MCP) access is a separate,
//! opt-in step (D5). Passphrases are typed without echo, or taken from
//! `WIKICRAFT_DOCS_PASSPHRASE` for scripts.

use clap::Subcommand;
use serde_json::{json, Value};
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use wikicraft_docs::{DocSpace, DocsError, KdfCost, NewDocument, SecretString};

#[derive(Subcommand)]
pub enum DocsCmd {
    /// Create a document space. Writes the recovery sheet (HTML) to --recovery-out.
    Create {
        /// Name shown in the app, e.g. "Haushalt".
        name: String,
        /// Your name as a member of the space.
        #[arg(long)]
        member: String,
        /// Where to write the printable recovery sheet. Print it, then delete the file.
        #[arg(long)]
        recovery_out: PathBuf,
        /// A business space (with SMBCraft) instead of a household one.
        #[arg(long)]
        business: bool,
    },
    /// Confirm that the recovery sheet was printed or stored. Required before adding documents.
    ConfirmRecovery,
    /// Add a member (household or staff). Writes their recovery sheet to --recovery-out.
    AddMember {
        name: String,
        #[arg(long)]
        recovery_out: PathBuf,
    },
    /// Import files (copied in and encrypted; the files themselves are not changed).
    Import {
        files: Vec<PathBuf>,
        #[arg(long)]
        title: Option<String>,
        /// Document type, e.g. Meldezettel, Polizze, Rechnung.
        #[arg(long = "type")]
        doc_type: Option<String>,
        #[arg(long)]
        issuer: Option<String>,
        #[arg(long)]
        owner: Option<String>,
        #[arg(long = "tag")]
        tags: Vec<String>,
        /// Skip text extraction and OCR for now (run `docs text` later).
        #[arg(long)]
        no_text: bool,
    },
    /// List documents (newest first).
    List {
        /// Only documents still in the Inbox.
        #[arg(long)]
        inbox: bool,
    },
    /// Full-text search (title, issuer, notes, tags, OCR text; umlauts optional).
    Search { query: String },
    /// Show one document's details and text.
    Show { id: String },
    /// Extract text (PDF text layer or OCR) for one document, or for all that lack it.
    Text { id: Option<String> },
    /// Move a document out of the Inbox.
    File { id: String },
    /// Write a readable copy into a folder (audited).
    Export { id: String, dest: PathBuf },
    /// Decrypt every file of the space (or of a backup copy) to prove it is readable.
    Verify,
    /// Check a backup copy of a space without changing it: every document
    /// decrypts and is unchanged. Uses --member and the passphrase, or the
    /// recovery key from --recovery-file (the saved sheet or a text file).
    VerifyBackup {
        /// Folder of the backup copy.
        path: PathBuf,
        #[arg(long)]
        recovery_file: Option<PathBuf>,
    },
    /// Show whether OCR works and where the models (tessdata) are.
    Ocr,
    /// Show the audit log.
    Audit,
    /// List the document types and their retention rules.
    Types,
    /// Remove a member (a staff member who left); everything is re-encrypted without them.
    RemoveMember { member_id: String },
    /// Set the space's flavour: personal or business.
    Flavour { flavour: String },
    /// Retention ends in the next N days, and those that have passed (may be destroyed).
    Retention {
        #[arg(long, default_value_t = 365)]
        days: i64,
    },
    /// Readable copies of one year's documents for the Steuerberater, with index.csv.
    ExportYear {
        year: i32,
        #[arg(long)]
        dest: PathBuf,
        /// Only these document types (repeat --type); default: all.
        #[arg(long = "type")]
        types: Vec<String>,
    },
    /// What AI agents (MCP) may see: off, dates, metadata or content. Your passphrase is needed.
    Agent {
        #[arg(long)]
        level: Option<String>,
    },
    /// Remember this space's key on this PC (Windows Credential Manager) so the MCP server
    /// can open it for agents: on or off.
    Remember { state: String },
    /// Set a document's type, issuer, title and dates (dates as dd.mm.yyyy or yyyy-mm-dd).
    Edit {
        id: String,
        #[arg(long)]
        title: Option<String>,
        #[arg(long = "type")]
        doc_type: Option<String>,
        #[arg(long)]
        issuer: Option<String>,
        #[arg(long)]
        doc_date: Option<String>,
        #[arg(long)]
        valid_from: Option<String>,
        /// Expiry or payment due date.
        #[arg(long)]
        expires: Option<String>,
        /// Next renewal (Hauptfälligkeit).
        #[arg(long)]
        renew: Option<String>,
        /// Renews every N months (12 = yearly).
        #[arg(long)]
        renew_every: Option<u32>,
        /// Notice period: 3m, 6w, 14d.
        #[arg(long)]
        notice: Option<String>,
        /// Count the notice period back from: renew or expires.
        #[arg(long)]
        notice_from: Option<String>,
        /// Keep until this date (overrides the type's rule).
        #[arg(long)]
        retain_until: Option<String>,
    },
    /// Suggest type, issuer and dates from the document's text.
    Suggest {
        id: String,
        /// Fill the fields that are still empty with the suggestions.
        #[arg(long)]
        apply: bool,
    },
    /// Upcoming dates: expiry, renewal, last day to give notice, retention end.
    Due {
        #[arg(long, default_value_t = 90)]
        days: i64,
    },
    /// Reminders due today.
    Reminders,
    /// Write upcoming dates to a calendar file (.ics). Titles only with --titles.
    Ics {
        file: PathBuf,
        #[arg(long, default_value_t = 365)]
        days: i64,
        #[arg(long)]
        titles: bool,
    },
    /// List scanners.
    Scanners,
    /// Prescan the flatbed at 75 dpi and report where the paper is (nothing is saved).
    Prescan {
        /// Scanner number from `docs scanners` (default 1).
        #[arg(long, default_value_t = 1)]
        scanner: usize,
    },
    /// Scan into the space: --area a4|a5|letter|id|receipt|auto|x,y,w,h (mm).
    Scan {
        #[arg(long, default_value_t = 1)]
        scanner: usize,
        #[arg(long, default_value_t = 300)]
        dpi: u32,
        #[arg(long)]
        color: bool,
        #[arg(long)]
        area: Option<String>,
        /// Use the document feeder (all pages at once).
        #[arg(long)]
        feeder: bool,
        #[arg(long)]
        duplex: bool,
        /// Flatbed pages to scan into one document (asks before each page).
        #[arg(long, default_value_t = 1)]
        pages: usize,
        #[arg(long)]
        title: Option<String>,
        #[arg(long = "type")]
        doc_type: Option<String>,
    },
}

/// Default space folder: $WIKICRAFT_DOCSPACE or %LOCALAPPDATA%\wikicraft\docspaces\default.
pub fn default_space() -> PathBuf {
    if let Some(p) = std::env::var_os("WIKICRAFT_DOCSPACE") {
        return PathBuf::from(p);
    }
    std::env::var("LOCALAPPDATA")
        .map(PathBuf::from)
        .unwrap_or_else(|_| PathBuf::from("."))
        .join("wikicraft")
        .join("docspaces")
        .join("default")
}

fn passphrase(prompt: &str) -> Result<SecretString, String> {
    if let Ok(p) = std::env::var("WIKICRAFT_DOCS_PASSPHRASE") {
        return Ok(SecretString::from(p));
    }
    rpassword::prompt_password(prompt)
        .map(SecretString::from)
        .map_err(|e| format!("could not read the passphrase: {e}"))
}

fn new_passphrase() -> Result<SecretString, String> {
    use wikicraft_docs::keys::expose;
    let a = passphrase("New passphrase: ")?;
    if std::env::var("WIKICRAFT_DOCS_PASSPHRASE").is_err() {
        let b = passphrase("Repeat it: ")?;
        if expose(&a) != expose(&b) {
            return Err("the passphrases differ".into());
        }
    }
    if expose(&a).chars().count() < 8 {
        return Err("use at least 8 characters".into());
    }
    Ok(a)
}

fn unlock(root: &Path, member: Option<&str>) -> Result<DocSpace, String> {
    let info = wikicraft_docs::SpaceInfo::load(root).map_err(|e| e.to_string())?;
    let member = match member {
        Some(m) => m.to_string(),
        None if info.members.len() == 1 => info.members[0].id.clone(),
        None => {
            let ids: Vec<&str> = info.members.iter().map(|m| m.id.as_str()).collect();
            return Err(format!(
                "several members ({}); pass --member",
                ids.join(", ")
            ));
        }
    };
    let p = passphrase(&format!("Passphrase for {} ({member}): ", info.name))?;
    DocSpace::unlock(root, &member, &p).map_err(|e| e.to_string())
}

fn pick_member(info: &wikicraft_docs::SpaceInfo, member: Option<&str>) -> Result<String, String> {
    match member {
        Some(m) => Ok(m.to_string()),
        None if info.members.len() == 1 => Ok(info.members[0].id.clone()),
        None => {
            let ids: Vec<&str> = info.members.iter().map(|m| m.id.as_str()).collect();
            Err(format!(
                "several members ({}); pass --member",
                ids.join(", ")
            ))
        }
    }
}

/// The recovery key in a file: the saved HTML sheet or plain text.
fn recovery_key_in(text: &str) -> Option<String> {
    text.split(|c: char| !(c.is_ascii_alphanumeric() || c == '-'))
        .find(|t| t.starts_with("AGE-SECRET-KEY-"))
        .map(str::to_string)
}

fn write_sheet(path: &Path, sheet: &wikicraft_docs::RecoverySheet) -> Result<(), String> {
    let html = sheet.to_html().map_err(|e| e.to_string())?;
    std::fs::write(path, html).map_err(|e| format!("{}: {e}", path.display()))
}

fn err(e: DocsError) -> String {
    e.to_string()
}

pub fn run(
    cmd: DocsCmd,
    space: Option<PathBuf>,
    member: Option<String>,
    as_json: bool,
) -> ExitCode {
    let root = space.unwrap_or_else(default_space);
    match run_inner(cmd, &root, member.as_deref()) {
        Ok(v) => {
            if as_json {
                println!("{}", serde_json::to_string_pretty(&v).unwrap_or_default());
            } else {
                print_human(&v);
            }
            ExitCode::SUCCESS
        }
        Err(e) => {
            eprintln!("docs: {e}");
            ExitCode::FAILURE
        }
    }
}

fn print_human(v: &Value) {
    match v {
        Value::Object(m) if m.contains_key("message") => {
            if let Some(s) = m.get("message").and_then(Value::as_str) {
                println!("{s}");
            }
            for (k, val) in m.iter().filter(|(k, _)| k.as_str() != "message") {
                match val {
                    Value::String(s) => println!("  {k}: {s}"),
                    Value::Array(a) => {
                        println!("  {k}:");
                        for item in a {
                            println!("    {}", one_line(item));
                        }
                    }
                    other => println!("  {k}: {other}"),
                }
            }
        }
        other => println!(
            "{}",
            serde_json::to_string_pretty(other).unwrap_or_default()
        ),
    }
}

fn one_line(v: &Value) -> String {
    match v {
        Value::Object(m) => m
            .iter()
            .map(|(k, x)| match x {
                Value::String(s) => format!("{k}={s}"),
                other => format!("{k}={other}"),
            })
            .collect::<Vec<_>>()
            .join("  "),
        Value::String(s) => s.clone(),
        other => other.to_string(),
    }
}

fn run_inner(cmd: DocsCmd, root: &Path, member: Option<&str>) -> Result<Value, String> {
    match cmd {
        DocsCmd::Create {
            name,
            member,
            recovery_out,
            business,
        } => {
            let p = new_passphrase()?;
            let (mut space, sheet) =
                DocSpace::create(root, &name, &member, &p, KdfCost::default()).map_err(err)?;
            if business {
                space
                    .set_flavour(wikicraft_docs::Flavour::Business)
                    .map_err(err)?;
            }
            write_sheet(&recovery_out, &sheet)?;
            space.lock().map_err(err)?;
            Ok(json!({
                "message": "Space created. Print the recovery sheet, keep it with your papers, delete the file, then run `docs confirm-recovery`.",
                "space": root.display().to_string(),
                "recovery_sheet": recovery_out.display().to_string(),
            }))
        }
        DocsCmd::ConfirmRecovery => {
            let mut s = unlock(root, member)?;
            s.confirm_recovery().map_err(err)?;
            s.lock().map_err(err)?;
            Ok(json!({"message": "Recovery sheet confirmed. The space accepts documents now."}))
        }
        DocsCmd::AddMember { name, recovery_out } => {
            let mut s = unlock(root, member)?;
            eprintln!("Passphrase for the new member {name}:");
            let p = new_passphrase()?;
            let sheet = s.add_member(&name, &p, KdfCost::default()).map_err(err)?;
            write_sheet(&recovery_out, &sheet)?;
            s.lock().map_err(err)?;
            Ok(json!({
                "message": "Member added; every document was re-encrypted for them.",
                "recovery_sheet": recovery_out.display().to_string(),
            }))
        }
        DocsCmd::Import {
            files,
            title,
            doc_type,
            issuer,
            owner,
            tags,
            no_text,
        } => {
            if files.is_empty() {
                return Err("no files given".into());
            }
            let mut s = unlock(root, member)?;
            let mut out = Vec::new();
            for f in &files {
                let meta = NewDocument {
                    title: title.clone().unwrap_or_default(),
                    doc_type: doc_type.clone(),
                    owner: owner.clone(),
                    issuer: issuer.clone(),
                    tags: tags.clone(),
                    ..NewDocument::default()
                };
                let r = s.import_file(f, &meta).map_err(err)?;
                let text = if no_text {
                    "skipped".to_string()
                } else {
                    s.extract_text_now(&r.id)
                        .map(|ex| {
                            format!("{} ({} chars)", ex.source.as_str(), ex.text.chars().count())
                        })
                        .unwrap_or_else(|e| format!("failed: {e}"))
                };
                out.push(json!({
                    "id": r.id,
                    "file": f.display().to_string(),
                    "duplicate_of": r.duplicate_of,
                    "text": text,
                }));
            }
            s.lock().map_err(err)?;
            Ok(
                json!({"message": format!("Imported {} file(s) into the Inbox.", out.len()), "documents": out}),
            )
        }
        DocsCmd::List { inbox } => {
            let mut s = unlock(root, member)?;
            let docs: Vec<Value> = s
                .list()
                .map_err(err)?
                .into_iter()
                .filter(|d| !inbox || d.inbox)
                .map(|d| {
                    json!({
                        "id": d.id, "title": d.title, "type": d.doc_type, "issuer": d.issuer,
                        "added": d.added_at, "inbox": d.inbox, "file": d.file_name,
                    })
                })
                .collect();
            s.lock().map_err(err)?;
            Ok(json!({"message": format!("{} document(s)", docs.len()), "documents": docs}))
        }
        DocsCmd::Search { query } => {
            let mut s = unlock(root, member)?;
            let ids = s.search(&query).map_err(err)?;
            let all = s.list().map_err(err)?;
            let hits: Vec<Value> = ids
                .iter()
                .filter_map(|id| all.iter().find(|d| &d.id == id))
                .map(|d| json!({"id": d.id, "title": d.title, "type": d.doc_type}))
                .collect();
            s.lock().map_err(err)?;
            Ok(json!({"message": format!("{} hit(s) for {query:?}", hits.len()), "hits": hits}))
        }
        DocsCmd::Show { id } => {
            let mut s = unlock(root, member)?;
            let d = s
                .list()
                .map_err(err)?
                .into_iter()
                .find(|d| d.id == id)
                .ok_or_else(|| format!("no document {id}"))?;
            let (text, source) = s.text(&id).map_err(err)?;
            s.lock().map_err(err)?;
            Ok(json!({
                "message": d.title,
                "id": d.id, "type": d.doc_type, "issuer": d.issuer, "owner": d.owner,
                "file": d.file_name, "mime": d.mime, "size": d.size, "inbox": d.inbox,
                "text_source": source, "text": text,
            }))
        }
        DocsCmd::Text { id } => {
            let mut s = unlock(root, member)?;
            let ids = match id {
                Some(i) => vec![i],
                None => s.needs_text().map_err(err)?,
            };
            let mut out = Vec::new();
            for i in ids {
                let r = s.extract_text_now(&i);
                out.push(match r {
                    Ok(ex) => json!({"id": i, "source": ex.source.as_str(), "chars": ex.text.chars().count()}),
                    Err(e) => json!({"id": i, "error": e.to_string()}),
                });
            }
            s.lock().map_err(err)?;
            Ok(
                json!({"message": format!("Text extracted for {} document(s).", out.len()), "documents": out}),
            )
        }
        DocsCmd::File { id } => {
            let mut s = unlock(root, member)?;
            s.file(&id).map_err(err)?;
            s.lock().map_err(err)?;
            Ok(json!({"message": "Filed (out of the Inbox)."}))
        }
        DocsCmd::Export { id, dest } => {
            let mut s = unlock(root, member)?;
            let p = s.export(&id, &dest).map_err(err)?;
            s.lock().map_err(err)?;
            Ok(json!({
                "message": "Exported a READABLE copy. Delete it when you no longer need it.",
                "file": p.display().to_string(),
            }))
        }
        DocsCmd::Verify => {
            let mut s = unlock(root, member)?;
            let n = s.verify().map_err(err)?;
            s.lock().map_err(err)?;
            Ok(
                json!({"message": format!("All {n} document file(s) and the database decrypt correctly.")}),
            )
        }
        DocsCmd::VerifyBackup {
            path,
            recovery_file,
        } => {
            use wikicraft_docs::{verify_backup, BackupKey};
            let report = match recovery_file {
                Some(f) => {
                    let text =
                        std::fs::read_to_string(&f).map_err(|e| format!("{}: {e}", f.display()))?;
                    let key = recovery_key_in(&text)
                        .ok_or("no recovery key (AGE-SECRET-KEY-...) in that file")?;
                    verify_backup(&path, BackupKey::Recovery(&key))
                }
                None => {
                    let info = wikicraft_docs::SpaceInfo::load(&path).map_err(err)?;
                    let m = pick_member(&info, member)?;
                    let p = passphrase(&format!("Passphrase for {} ({m}): ", info.name))?;
                    verify_backup(
                        &path,
                        BackupKey::Passphrase {
                            member: &m,
                            passphrase: &p,
                        },
                    )
                }
            }
            .map_err(err)?;
            if !report.is_ok() {
                return Err(format!(
                    "Backup has problems: {} of {} document(s) readable; missing {:?}; damaged {:?}.",
                    report.readable, report.documents, report.missing, report.damaged
                ));
            }
            Ok(json!({
                "message": format!("Backup is good: all {} document(s) decrypt and match. Nothing was written to it.", report.documents),
                "space": report.space,
                "stray_files": report.orphans.len(),
                "agent_entries_not_merged": report.pending_audit,
            }))
        }
        DocsCmd::Ocr => {
            let dir = wikicraft_docs::text::tessdata_dir();
            Ok(json!({
                "available": wikicraft_docs::ocr_available(),
                "languages": "deu+eng",
                "models": dir.map(|d| d.display().to_string()),
                "message": if wikicraft_docs::ocr_available() {
                    "OCR is ready."
                } else {
                    "OCR models not found: put deu.traineddata and eng.traineddata in a tessdata folder beside wikicraft-mcp.exe (the setup.exe does this)."
                },
            }))
        }
        DocsCmd::Audit => {
            let s = unlock(root, member)?;
            let log: Vec<Value> = s
                .audit_log()
                .map_err(err)?
                .into_iter()
                .map(|e| json!({"at": e.at, "who": e.actor, "action": e.action, "doc": e.doc_id, "granted": e.granted}))
                .collect();
            s.lock().map_err(err)?;
            Ok(json!({"message": format!("{} audit entries", log.len()), "entries": log}))
        }
        DocsCmd::Agent { level } => {
            let mut s = unlock(root, member)?;
            if let Some(l) = level {
                let lvl = wikicraft_docs::AgentLevel::parse(&l)
                    .ok_or_else(|| format!("level is off, dates, metadata or content, not {l}"))?;
                s.set_agent_level(lvl).map_err(err)?;
            }
            let lvl = s.agent_level().map_err(err)?;
            let member_id = s.member().to_string();
            s.lock().map_err(err)?;
            let remembered = DocSpace::has_remembered_key(root, &member_id);
            Ok(json!({
                "message": format!("Agents may see: {}.", lvl.as_str()),
                "remembered_on_this_pc": remembered,
                "note": if remembered || lvl == wikicraft_docs::AgentLevel::Off { "" } else { "Agents can only open the space when its key is remembered: docs remember on" },
            }))
        }
        DocsCmd::Remember { state } => {
            let mut s = unlock(root, member)?;
            let msg = match state.trim().to_lowercase().as_str() {
                "on" => {
                    s.remember_key().map_err(err)?;
                    "Key remembered on this PC. Anyone signed in to this Windows account can now open the space without the passphrase; the agent level still limits what agents see."
                }
                "off" => {
                    s.forget_key().map_err(err)?;
                    "Remembered key removed. Agents can no longer open the space."
                }
                other => return Err(format!("on or off, not {other}")),
            };
            s.lock().map_err(err)?;
            Ok(json!({ "message": msg }))
        }
        DocsCmd::RemoveMember { member_id } => {
            let mut s = unlock(root, member)?;
            s.remove_member(&member_id).map_err(err)?;
            s.lock().map_err(err)?;
            Ok(json!({
                "message": format!("{member_id} removed; every document was re-encrypted without them."),
                "note": "Copies or backups they made before today stay readable with their old key.",
            }))
        }
        DocsCmd::Flavour { flavour } => {
            let f = wikicraft_docs::Flavour::parse(&flavour)
                .ok_or_else(|| format!("personal or business, not {flavour}"))?;
            let mut s = unlock(root, member)?;
            s.set_flavour(f).map_err(err)?;
            s.lock().map_err(err)?;
            Ok(json!({"message": format!("Space is now {}.", f.as_str())}))
        }
        DocsCmd::Retention { days } => {
            let mut s = unlock(root, member)?;
            let items = s
                .retention(wikicraft_docs::dates::today(), days)
                .map_err(err)?;
            s.lock().map_err(err)?;
            Ok(json!({
                "message": format!("{} retention end(s). Past ones may be destroyed; WikiCraft never deletes. Check with your Steuerberater.", items.len()),
                "due": due_json(&items),
            }))
        }
        DocsCmd::ExportYear { year, dest, types } => {
            let mut s = unlock(root, member)?;
            let filter = (!types.is_empty()).then_some(types.as_slice());
            let rep = s.export_year(year, filter, &dest).map_err(err)?;
            s.lock().map_err(err)?;
            Ok(json!({
                "message": format!("Exported {} READABLE file(s) for {year}. Hand them over, then delete the folder.", rep.files.len()),
                "folder": rep.dir.display().to_string(),
                "index": rep.index.display().to_string(),
            }))
        }
        DocsCmd::Types => {
            let rules = wikicraft_docs::Rules::built_in().map_err(err)?;
            let types: Vec<Value> = rules
                .types
                .iter()
                .map(|t| {
                    json!({
                        "name": t.name,
                        "flavour": t.flavour,
                        "keep": t.retention.as_ref().map(|r| format!("{} years ({:?})", r.years, r.from)),
                        "note": t.retention.as_ref().map(|r| r.note.clone()),
                        "reminders": t.reminder_days(),
                    })
                })
                .collect();
            Ok(json!({
                "message": "Document types. Retention periods are a reading of the rules, not legal advice; check them with your Steuerberater.",
                "types": types,
            }))
        }
        DocsCmd::Edit {
            id,
            title,
            doc_type,
            issuer,
            doc_date,
            valid_from,
            expires,
            renew,
            renew_every,
            notice,
            notice_from,
            retain_until,
        } => {
            use wikicraft_docs::dates::parse_date;
            let date = |s: &Option<String>| -> Result<Option<Option<chrono::NaiveDate>>, String> {
                match s.as_deref() {
                    None => Ok(None),
                    Some("" | "-") => Ok(Some(None)),
                    Some(v) => parse_date(v)
                        .map(|d| Some(Some(d)))
                        .ok_or_else(|| format!("not a date: {v}")),
                }
            };
            let mut s = unlock(root, member)?;
            if title.is_some() || doc_type.is_some() || issuer.is_some() {
                let some = |v: Option<String>| {
                    v.map(|x| {
                        if x.is_empty() || x == "-" {
                            None
                        } else {
                            Some(x)
                        }
                    })
                };
                s.update_meta(
                    &id,
                    &wikicraft_docs::MetaUpdate {
                        title,
                        doc_type: some(doc_type),
                        issuer: some(issuer),
                        ..Default::default()
                    },
                )
                .map_err(err)?;
            }
            let mut d = s.dates(&id).map_err(err)?;
            if let Some(v) = date(&doc_date)? {
                d.doc_date = v;
            }
            if let Some(v) = date(&valid_from)? {
                d.valid_from = v;
            }
            if let Some(v) = date(&expires)? {
                d.expires_on = v;
            }
            if let Some(v) = date(&renew)? {
                d.renew_on = v;
            }
            if let Some(v) = date(&retain_until)? {
                d.retain_manual = v.is_some();
                d.retain_until = v;
            }
            if let Some(n) = renew_every {
                d.renew_every_months = (n > 0).then_some(n);
            }
            if let Some(n) = notice.as_deref() {
                d.notice = if n == "-" {
                    None
                } else {
                    Some(
                        wikicraft_docs::Notice::parse(n)
                            .ok_or_else(|| format!("not a notice period: {n}"))?,
                    )
                };
            }
            if let Some(a) = notice_from.as_deref() {
                d.notice_anchor = Some(
                    wikicraft_docs::Anchor::parse(a)
                        .ok_or_else(|| format!("notice-from is renew or expires, not {a}"))?,
                );
            }
            s.set_dates(&id, &d).map_err(err)?;
            let d = s.dates(&id).map_err(err)?;
            s.lock().map_err(err)?;
            Ok(json!({
                "message": "Saved.",
                "dates": dates_json(&d),
            }))
        }
        DocsCmd::Suggest { id, apply } => {
            let mut s = unlock(root, member)?;
            let today = wikicraft_docs::dates::today();
            let sug = s.suggest(&id, today).map_err(err)?;
            let applied = if apply {
                s.apply_suggestion(&id, &sug).map_err(err)?
            } else {
                Vec::new()
            };
            s.lock().map_err(err)?;
            let iso = |d: Option<chrono::NaiveDate>| d.map(wikicraft_docs::dates::iso);
            Ok(json!({
                "message": if sug.is_empty() { "Nothing to suggest (run `docs text` first?).".to_string() }
                           else if apply { format!("Applied to empty fields: {}", if applied.is_empty() { "none".to_string() } else { applied.join(", ") }) }
                           else { "Suggestions (add --apply to fill the empty fields):".to_string() },
                "type": sug.doc_type, "issuer": sug.issuer,
                "doc_date": iso(sug.doc_date), "valid_from": iso(sug.valid_from),
                "expires": iso(sug.expires_on), "renew": iso(sug.renew_on),
                "renew_every_months": sug.renew_every_months,
                "notice": sug.notice.map(|n| n.to_string()),
                "notice_from": sug.notice_anchor.map(|a| a.as_str()),
                "evidence": sug.evidence,
            }))
        }
        DocsCmd::Due { days } => {
            let mut s = unlock(root, member)?;
            let items = s.due(wikicraft_docs::dates::today(), days).map_err(err)?;
            s.lock().map_err(err)?;
            Ok(
                json!({"message": format!("{} date(s) in the next {days} days (and recent ones)", items.len()), "due": due_json(&items)}),
            )
        }
        DocsCmd::Reminders => {
            let mut s = unlock(root, member)?;
            let items = s.reminders(wikicraft_docs::dates::today()).map_err(err)?;
            s.lock().map_err(err)?;
            Ok(
                json!({"message": format!("{} reminder(s) today", items.len()), "due": due_json(&items)}),
            )
        }
        DocsCmd::Ics { file, days, titles } => {
            let mut s = unlock(root, member)?;
            let text = s
                .ics(wikicraft_docs::dates::today(), days, titles)
                .map_err(err)?;
            s.lock().map_err(err)?;
            std::fs::write(&file, text).map_err(|e| format!("{}: {e}", file.display()))?;
            Ok(json!({
                "message": if titles { "Calendar written WITH document titles (plain text file)." } else { "Calendar written (types only, no titles)." },
                "file": file.display().to_string(),
            }))
        }
        DocsCmd::Scanners => scanners(),
        DocsCmd::Prescan { scanner } => prescan(scanner),
        DocsCmd::Scan {
            scanner,
            dpi,
            color,
            area,
            feeder,
            duplex,
            pages,
            title,
            doc_type,
        } => scan_into(
            root,
            member,
            ScanArgs {
                scanner,
                dpi,
                color,
                area,
                feeder,
                duplex,
                pages,
                title,
                doc_type,
            },
        ),
    }
}

fn dates_json(d: &wikicraft_docs::DocDates) -> Value {
    let iso = |x: Option<chrono::NaiveDate>| x.map(wikicraft_docs::dates::iso);
    json!({
        "doc_date": iso(d.doc_date), "valid_from": iso(d.valid_from), "expires": iso(d.expires_on),
        "renew": iso(d.renew_on), "renew_every_months": d.renew_every_months,
        "notice": d.notice.map(|n| n.to_string()), "notice_from": d.notice_anchor.map(|a| a.as_str()),
        "retain_until": iso(d.retain_until), "retain_set_by_hand": d.retain_manual,
    })
}

fn due_json(items: &[wikicraft_docs::DueItem]) -> Vec<Value> {
    items
        .iter()
        .map(|i| {
            let when = if i.days_left < 0 {
                format!("{} days ago", -i.days_left)
            } else {
                format!("in {} days", i.days_left)
            };
            json!({
                "date": wikicraft_docs::dates::iso(i.date),
                "when": when,
                "what": i.kind.label(),
                "title": i.title,
                "id": i.doc_id,
            })
        })
        .collect()
}

/// MCP entry point for the `wiki_docs_*` tools: open the default space with
/// its remembered key, run the tool at the space's agent level, lock again.
pub fn mcp_call(name: &str, args: &Value) -> Result<Value, String> {
    let root = default_space();
    if name == "wiki_docs_status" {
        let Ok(info) = wikicraft_docs::SpaceInfo::load(&root) else {
            return Ok(json!({ "space": "none", "level": "off" }));
        };
        let remembered: Vec<&str> = info
            .members
            .iter()
            .filter(|m| DocSpace::has_remembered_key(&root, &m.id))
            .map(|m| m.id.as_str())
            .collect();
        let level = if remembered.is_empty() {
            "off (no remembered key)".to_string()
        } else {
            match DocSpace::unlock_remembered(&root, None) {
                Ok(s) => {
                    let l = s
                        .agent_level()
                        .map(|l| l.as_str().to_string())
                        .unwrap_or_else(|e| e.to_string());
                    let _ = s.lock();
                    l
                }
                Err(e) => format!("unavailable: {e}"),
            }
        };
        return Ok(json!({ "space": info.name, "level": level }));
    }
    let mut space = DocSpace::unlock_remembered(&root, None).map_err(|e| match e {
        DocsError::NotASpace(_) => "There is no document space.".to_string(),
        DocsError::NotFound(_) => "Agent access is off: the user has not turned on 'Remember on this PC' for the document space.".to_string(),
        other => other.to_string(),
    })?;
    let result = space.agent_call(name, args);
    let _ = space.lock();
    result
}

struct ScanArgs {
    scanner: usize,
    dpi: u32,
    color: bool,
    area: Option<String>,
    feeder: bool,
    duplex: bool,
    pages: usize,
    title: Option<String>,
    doc_type: Option<String>,
}

use wikicraft_docs::scanner;

fn pick_scanner(n: usize) -> Result<scanner::ScannerInfo, String> {
    let list = scanner::list().map_err(err)?;
    if list.is_empty() {
        return Err("no scanner found (is it switched on and connected?)".into());
    }
    list.into_iter()
        .nth(n.saturating_sub(1))
        .ok_or_else(|| format!("there is no scanner {n}; see `docs scanners`"))
}

fn scanners() -> Result<Value, String> {
    let list = scanner::list().map_err(err)?;
    let items: Vec<Value> = list
        .iter()
        .enumerate()
        .map(|(i, s)| json!({"no": i + 1, "name": s.name, "flatbed": s.flatbed, "feeder": s.feeder, "duplex": s.duplex}))
        .collect();
    Ok(json!({"message": format!("{} scanner(s)", items.len()), "scanners": items}))
}

fn prescan(n: usize) -> Result<Value, String> {
    let s = pick_scanner(n)?;
    eprintln!(
        "Prescanning on {} at {} dpi ...",
        s.name,
        scanner::PRESCAN_DPI
    );
    let img = scanner::prescan(&s.id).map_err(err)?;
    let gray = img.into_luma8();
    let mm = |px: u32| px as f32 / scanner::PRESCAN_DPI as f32 * 25.4;
    let bed = format!("{:.0} x {:.0} mm", mm(gray.width()), mm(gray.height()));
    match scanner::content_area(&gray, scanner::PRESCAN_DPI) {
        Some(a) => Ok(json!({
            "message": "Paper found. Scan it with the area below (or use --area auto).",
            "bed": bed,
            "area": format!("{:.0},{:.0},{:.0},{:.0}", a.x, a.y, a.w, a.h),
        })),
        None => Ok(json!({"message": "The glass looks empty.", "bed": bed})),
    }
}

fn scan_into(root: &Path, member: Option<&str>, a: ScanArgs) -> Result<Value, String> {
    let dev = pick_scanner(a.scanner)?;
    // Unlock first, so a wrong passphrase fails before the scanner moves.
    let mut space = unlock(root, member)?;
    let area = match a.area.as_deref() {
        None => None,
        Some("auto") => {
            eprintln!("Prescanning to find the paper ...");
            let pre = scanner::prescan(&dev.id).map_err(err)?.into_luma8();
            scanner::content_area(&pre, scanner::PRESCAN_DPI)
        }
        Some(s) => Some(scanner::AreaMm::parse(s).ok_or_else(|| format!("unknown area {s:?}"))?),
    };
    let mut req = scanner::ScanRequest::new(&dev.id);
    req.dpi = a.dpi;
    req.color = a.color;
    req.feeder = a.feeder;
    req.duplex = a.duplex;
    req.area = area;
    let rounds = if a.feeder { 1 } else { a.pages.max(1) };
    let mut pages = Vec::new();
    let mut warning = None;
    for i in 0..rounds {
        if i > 0 {
            eprintln!(
                "Put page {} on the glass and press Enter (or type q and Enter to stop).",
                i + 1
            );
            let mut line = String::new();
            let _ = std::io::stdin().read_line(&mut line);
            if line.trim().eq_ignore_ascii_case("q") {
                break;
            }
        }
        eprintln!("Scanning page {} at {} dpi ...", i + 1, a.dpi);
        let r = scanner::scan(&req).map_err(err)?;
        pages.extend(r.pages);
        if r.error.is_some() {
            warning = r.error;
            break;
        }
    }
    let stem = format!("scan-{}", chrono_stamp());
    let (name, bytes) = scanner::to_document(&pages, a.dpi, &stem).map_err(err)?;
    let meta = NewDocument {
        title: a.title.unwrap_or_default(),
        doc_type: a.doc_type,
        ..NewDocument::default()
    };
    let r = space.import_bytes(&name, &bytes, &meta).map_err(err)?;
    drop(bytes);
    let text = space
        .extract_text_now(&r.id)
        .map(|ex| format!("{} ({} chars)", ex.source.as_str(), ex.text.chars().count()))
        .unwrap_or_else(|e| format!("failed: {e}"));
    space.lock().map_err(err)?;
    Ok(json!({
        "message": format!("Scanned {} page(s) into the Inbox (nothing readable was written to disk).", pages.len()),
        "id": r.id,
        "file": name,
        "area": area.map(|a| format!("{:.0},{:.0},{:.0},{:.0} mm", a.x, a.y, a.w, a.h)),
        "text": text,
        "warning": warning,
    }))
}

fn chrono_stamp() -> String {
    // Local time is not needed; a sortable UTC stamp names the file.
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs().to_string())
        .unwrap_or_default()
}

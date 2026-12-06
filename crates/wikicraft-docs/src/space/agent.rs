//! Agent (MCP) access to a document space (Tier 7 D5, design section 6 as
//! decided on 2026-12-06): the space key can be remembered in the OS
//! credential store ("Remember on this PC", off by default) so the MCP
//! server can open the space without the window. What an agent may see is a
//! level stored inside the encrypted database, changed only by the user.
//! Agents only read; every call is audited with the actor `agent`.

use super::DocSpace;
use crate::dates::{iso, today};
use crate::error::DocsError;
use crate::keys;
use crate::layout::SpaceInfo;
use crate::rules::fold;
use age::secrecy::ExposeSecret;
use rusqlite::OptionalExtension;
use serde_json::{json, Value};
use std::path::Path;

/// What agents may see, in increasing order.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum AgentLevel {
    /// No agent access (default).
    Off,
    /// Type, title, owner, issuer and the date fields.
    Dates,
    /// Plus tags and notes.
    Metadata,
    /// Plus the document text (OCR or text layer) and full-text search.
    Content,
}

impl AgentLevel {
    pub fn as_str(self) -> &'static str {
        match self {
            AgentLevel::Off => "off",
            AgentLevel::Dates => "dates",
            AgentLevel::Metadata => "metadata",
            AgentLevel::Content => "content",
        }
    }

    pub fn parse(s: &str) -> Option<AgentLevel> {
        match s.trim().to_lowercase().as_str() {
            "off" | "none" => Some(AgentLevel::Off),
            "dates" => Some(AgentLevel::Dates),
            "metadata" | "meta" => Some(AgentLevel::Metadata),
            "content" | "text" => Some(AgentLevel::Content),
            _ => None,
        }
    }
}

/// Service name of the remembered keys in the OS credential store.
pub const KEYRING_SERVICE: &str = "wikicraft-docspace";

fn keyring_account(root: &Path, member: &str) -> String {
    let root = root.canonicalize().unwrap_or_else(|_| root.to_path_buf());
    format!("{}|{member}", root.display())
}

#[cfg(feature = "remember")]
fn entry(root: &Path, member: &str) -> Result<keyring::Entry, DocsError> {
    keyring::Entry::new(KEYRING_SERVICE, &keyring_account(root, member))
        .map_err(|e| DocsError::Config(format!("credential store: {e}")))
}

impl DocSpace {
    /// The agent level stored in the space (default `Off`).
    pub fn agent_level(&self) -> Result<AgentLevel, DocsError> {
        let v: Option<Vec<u8>> = self
            .conn
            .query_row(
                "SELECT value FROM meta WHERE key = 'agent_level'",
                [],
                |r| {
                    r.get::<_, String>(0)
                        .map(String::into_bytes)
                        .or_else(|_| r.get::<_, Vec<u8>>(0))
                },
            )
            .optional()?;
        Ok(
            v.and_then(|b| AgentLevel::parse(&String::from_utf8_lossy(&b)))
                .unwrap_or(AgentLevel::Off),
        )
    }

    /// Set the agent level. A user action (window or CLI), never an agent's.
    pub fn set_agent_level(&mut self, level: AgentLevel) -> Result<(), DocsError> {
        self.conn.execute(
            "INSERT INTO meta(key, value) VALUES ('agent_level', ?1)
             ON CONFLICT(key) DO UPDATE SET value = excluded.value",
            [level.as_str()],
        )?;
        self.audit("agent level", None, true, level.as_str())?;
        self.save()
    }

    /// Store this member's key in the OS credential store so the space can be
    /// opened without the passphrase (by the MCP server). Anyone signed in to
    /// this Windows account can then open it; that is the trade-off.
    #[cfg(feature = "remember")]
    pub fn remember_key(&mut self) -> Result<(), DocsError> {
        let text = self.identity.to_string();
        entry(&self.root, &self.member)?
            .set_password(text.expose_secret())
            .map_err(|e| DocsError::Config(format!("credential store: {e}")))?;
        self.audit("key remembered on this PC", None, true, "")?;
        self.commit()
    }

    /// Remove the remembered key (if any).
    #[cfg(feature = "remember")]
    pub fn forget_key(&mut self) -> Result<(), DocsError> {
        match entry(&self.root, &self.member)?.delete_credential() {
            Ok(()) | Err(keyring::Error::NoEntry) => {}
            Err(e) => return Err(DocsError::Config(format!("credential store: {e}"))),
        }
        self.audit("remembered key removed", None, true, "")?;
        self.commit()
    }

    /// True when a key for this member of the space is remembered.
    #[cfg(feature = "remember")]
    pub fn has_remembered_key(root: &Path, member: &str) -> bool {
        entry(root, member)
            .and_then(|e| {
                e.get_password()
                    .map_err(|err| DocsError::Config(err.to_string()))
            })
            .is_ok()
    }

    /// Open the space with a remembered key: the given member, or the first
    /// member that has one.
    #[cfg(feature = "remember")]
    pub fn unlock_remembered(root: &Path, member: Option<&str>) -> Result<DocSpace, DocsError> {
        let info = SpaceInfo::load(root)?;
        let candidates: Vec<String> = match member {
            Some(m) => vec![m.to_string()],
            None => info.members.iter().map(|m| m.id.clone()).collect(),
        };
        for m in candidates {
            let Ok(secret) = entry(root, &m)?.get_password() else {
                continue;
            };
            let identity = keys::parse_identity(&secret)?;
            let recipient = info
                .member(&m)
                .map(|x| x.recipient.clone())
                .unwrap_or_default();
            if identity.to_public().to_string() != recipient {
                return Err(DocsError::WrongRecoveryKey);
            }
            // Agents read only: no write to db.age, audit goes to pending/.
            return Self::open_with(root, info, m, identity, true);
        }
        Err(DocsError::NotFound(
            "no remembered key for this space (turn on \"Remember on this PC\")".into(),
        ))
    }

    /// Run one agent tool against this unlocked space, enforcing the agent
    /// level, and record it in the audit log as `agent`. Read only.
    pub fn agent_call(&mut self, tool: &str, args: &Value) -> Result<Value, String> {
        let level = self.agent_level().map_err(|e| e.to_string())?;
        let doc = args.get("id").and_then(Value::as_str).map(str::to_string);
        let need = match tool {
            "wiki_docs_list" | "wiki_docs_due" | "wiki_docs_show" => AgentLevel::Dates,
            "wiki_docs_read" => AgentLevel::Content,
            other => {
                // Every attempt is recorded, including tools that do not exist.
                let _ = self.audit_as(
                    "agent",
                    &format!("agent:{other}"),
                    doc.as_deref(),
                    false,
                    "unknown tool",
                );
                let _ = self.commit();
                return Err(format!("unknown document tool: {other}"));
            }
        };
        if level < need {
            let _ = self.audit_as(
                "agent",
                &format!("agent:{tool}"),
                doc.as_deref(),
                false,
                level.as_str(),
            );
            let _ = self.commit();
            return Err(format!(
                "Not allowed: this space allows agents level '{}', {tool} needs '{}'. Only the user can change it, in WikiCraft or with `wikicraft-mcp docs agent --level`.",
                level.as_str(),
                need.as_str()
            ));
        }
        let result = self.agent_tool(tool, args, level);
        let granted = result.is_ok();
        self.audit_as(
            "agent",
            &format!("agent:{tool}"),
            doc.as_deref(),
            granted,
            level.as_str(),
        )
        .map_err(|e| e.to_string())?;
        self.commit().map_err(|e| e.to_string())?;
        result
    }

    fn agent_tool(&mut self, tool: &str, args: &Value, level: AgentLevel) -> Result<Value, String> {
        let e = |x: DocsError| x.to_string();
        match tool {
            "wiki_docs_list" => {
                let query = args
                    .get("query")
                    .and_then(Value::as_str)
                    .unwrap_or("")
                    .trim();
                let inbox_only = args
                    .get("inbox_only")
                    .and_then(Value::as_bool)
                    .unwrap_or(false);
                let limit = args
                    .get("limit")
                    .and_then(Value::as_u64)
                    .unwrap_or(50)
                    .clamp(1, 500) as usize;
                let all = self.list().map_err(e)?;
                // Full-text search reads document text: only at Content level.
                // Below it, match title, type, issuer (and tags at Metadata).
                let ids: Option<Vec<String>> = if query.is_empty() {
                    None
                } else if level >= AgentLevel::Content {
                    Some(self.search(query).map_err(e)?)
                } else {
                    let q = fold(query);
                    Some(
                        all.iter()
                            .filter(|d| {
                                let mut hay = format!(
                                    "{} {} {}",
                                    d.title,
                                    d.doc_type.clone().unwrap_or_default(),
                                    d.issuer.clone().unwrap_or_default()
                                );
                                if level >= AgentLevel::Metadata {
                                    hay.push(' ');
                                    hay.push_str(&d.tags.join(" "));
                                }
                                fold(&hay).contains(&q)
                            })
                            .map(|d| d.id.clone())
                            .collect(),
                    )
                };
                let docs: Vec<Value> = all
                    .iter()
                    .filter(|d| !inbox_only || d.inbox)
                    .filter(|d| ids.as_ref().is_none_or(|ids| ids.contains(&d.id)))
                    .take(limit)
                    .map(|d| {
                        let mut v = json!({
                            "id": d.id, "title": d.title, "type": d.doc_type, "owner": d.owner,
                            "issuer": d.issuer, "doc_date": d.doc_date, "inbox": d.inbox,
                        });
                        if level >= AgentLevel::Metadata {
                            v["tags"] = json!(d.tags);
                        }
                        v
                    })
                    .collect();
                Ok(json!({ "level": level.as_str(), "count": docs.len(), "documents": docs }))
            }
            "wiki_docs_due" => {
                let days = args
                    .get("days")
                    .and_then(Value::as_i64)
                    .unwrap_or(90)
                    .clamp(1, 3660);
                let items = self.due(today(), days).map_err(e)?;
                let due: Vec<Value> = items
                    .iter()
                    .map(|i| {
                        json!({
                            "date": iso(i.date), "days_left": i.days_left, "what": i.kind.label(),
                            "id": i.doc_id, "title": i.title, "type": i.doc_type,
                        })
                    })
                    .collect();
                Ok(json!({ "today": iso(today()), "due": due }))
            }
            "wiki_docs_show" => {
                let id = args.get("id").and_then(Value::as_str).ok_or("missing id")?;
                let d = self
                    .list()
                    .map_err(e)?
                    .into_iter()
                    .find(|d| d.id == id)
                    .ok_or_else(|| format!("no document {id}"))?;
                let dates = self.dates(id).map_err(e)?;
                let isoo = |x: Option<chrono::NaiveDate>| x.map(iso);
                let mut v = json!({
                    "id": d.id, "title": d.title, "type": d.doc_type, "owner": d.owner,
                    "issuer": d.issuer, "inbox": d.inbox, "added": d.added_at,
                    "dates": {
                        "doc_date": isoo(dates.doc_date), "valid_from": isoo(dates.valid_from),
                        "expires": isoo(dates.expires_on), "renew": isoo(dates.renew_on),
                        "renew_every_months": dates.renew_every_months,
                        "notice": dates.notice.map(|n| n.to_string()),
                        "notice_from": dates.notice_anchor.map(|a| a.as_str()),
                        "retain_until": isoo(dates.retain_until),
                    },
                });
                if level >= AgentLevel::Metadata {
                    v["tags"] = json!(d.tags);
                    v["notes"] = json!(self.notes_of(id).map_err(e)?);
                }
                if level >= AgentLevel::Content {
                    let (text, source) = self.text(id).map_err(e)?;
                    v["text_source"] = json!(source);
                    v["text_chars"] = json!(text.chars().count());
                }
                Ok(v)
            }
            "wiki_docs_read" => {
                let id = args.get("id").and_then(Value::as_str).ok_or("missing id")?;
                let max = args
                    .get("max_chars")
                    .and_then(Value::as_u64)
                    .unwrap_or(20_000)
                    .clamp(100, 200_000) as usize;
                let (text, source) = self.text(id).map_err(e)?;
                let total = text.chars().count();
                let text: String = text.chars().take(max).collect();
                Ok(
                    json!({ "id": id, "text_source": source, "chars": total, "truncated": total > max, "text": text }),
                )
            }
            other => Err(format!("unknown document tool: {other}")),
        }
    }
}

/// MCP tool descriptors for document spaces. No tool changes or deletes anything.
pub fn agent_tools() -> Vec<Value> {
    let t = |name: &str, desc: &str, props: Value, required: &[&str]| {
        json!({
            "name": name,
            "description": desc,
            "inputSchema": { "type": "object", "properties": props, "required": required },
        })
    };
    vec![
        t(
            "wiki_docs_status",
            "Whether a WikiCraft document space is reachable for agents and at which level (off, dates, metadata, content). The user sets this; agents cannot.",
            json!({}),
            &[],
        ),
        t(
            "wiki_docs_list",
            "List documents in the user's encrypted document space (papers like policies, contracts, invoices). Needs level 'dates'. query matches title, type and issuer (and the document text at level 'content').",
            json!({
                "query": {"type": "string"},
                "inbox_only": {"type": "boolean"},
                "limit": {"type": "integer", "minimum": 1, "maximum": 500}
            }),
            &[],
        ),
        t(
            "wiki_docs_due",
            "Upcoming document dates: expiry, renewal, last day to give notice, end of retention. Needs level 'dates'.",
            json!({ "days": {"type": "integer", "minimum": 1, "maximum": 3660} }),
            &[],
        ),
        t(
            "wiki_docs_show",
            "One document's details and dates (tags and notes at level 'metadata'). Needs level 'dates'.",
            json!({ "id": {"type": "string"} }),
            &["id"],
        ),
        t(
            "wiki_docs_read",
            "The text of a document (OCR or PDF text layer). Needs level 'content'.",
            json!({ "id": {"type": "string"}, "max_chars": {"type": "integer"} }),
            &["id"],
        ),
    ]
}

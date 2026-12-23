use crate::adapters::{is_noise_cwd, AgentAdapter};
use crate::model::{NormalizedMessage, Session, SyncState};
use anyhow::Result;
use chrono::{DateTime, Utc};
use regex::Regex;
use serde_json::Value;
use std::collections::{BTreeSet, HashMap};
use std::fs;
use std::path::Path;
use std::sync::OnceLock;

/// Adapter for open-source Cline CLI (`~/.cline/data/sessions/<sid>/<sid>.messages.json` + read-only `sessions.db`).
pub struct ClineAdapter;

impl AgentAdapter for ClineAdapter {
    fn id(&self) -> &str {
        "cline"
    }

    fn display_name(&self) -> &str {
        "Cline"
    }

    fn discover_sessions(&self, host_id: &str, include_noise: bool) -> Result<Vec<Session>> {
        let mut sessions = Vec::new();
        let Some(home) = dirs::home_dir() else {
            return Ok(sessions);
        };
        let data_dir = home.join(".cline").join("data");
        let sessions_dir = data_dir.join("sessions");
        if !sessions_dir.is_dir() {
            return Ok(sessions);
        }

        let db_meta = read_sqlite_meta(&data_dir.join("db").join("sessions.db"));

        for entry in fs::read_dir(sessions_dir)?.flatten() {
            let folder = entry.path();
            if !folder.is_dir() {
                continue;
            }
            let sid = folder
                .file_name()
                .and_then(|s| s.to_str())
                .unwrap_or_default()
                .to_string();
            let msg_path = folder.join(format!("{sid}.messages.json"));
            if !msg_path.is_file() {
                continue;
            }
            let meta = fs::metadata(&msg_path).ok();
            let mtime_dt: DateTime<Utc> = meta
                .and_then(|m| m.modified().ok())
                .map(DateTime::<Utc>::from)
                .unwrap_or_else(Utc::now);

            let (cwd, db_title, status, model) = db_meta
                .get(&sid)
                .cloned()
                .unwrap_or_else(|| (String::new(), String::new(), "saved".into(), String::new()));

            if !include_noise && is_noise_cwd(&cwd) {
                continue;
            }

            let msgs = self.parse_messages(&msg_path).unwrap_or_default();
            let raw_title = if !db_title.is_empty() {
                db_title
            } else {
                msgs.iter()
                    .find(|m| m.role == "user" && !m.text.trim().is_empty())
                    .and_then(|m| m.text.lines().next())
                    .map(|l| l.trim().chars().take(100).collect())
                    .unwrap_or_else(|| format!("Cline session ({sid})"))
            };
            let used_tools: Vec<String> = msgs
                .iter()
                .flat_map(|m| m.tools.iter().cloned())
                .collect::<BTreeSet<_>>()
                .into_iter()
                .take(12)
                .collect();

            sessions.push(Session {
                id: sid,
                agent: self.id().to_string(),
                host: host_id.to_string(),
                is_remote: false,
                shared: false,
                sync_state: SyncState::Local,
                raw_title,
                summary: String::new(),
                tags: Vec::new(),
                favorite: false,
                cwd,
                status,
                model,
                updated_at: mtime_dt.to_rfc3339(),
                mtime: mtime_dt.timestamp() as f64,
                messages_path: Some(msg_path),
                touched_files: Vec::new(),
                used_tools,
                env_fingerprint: None,
                lineage: None,
            });
        }
        Ok(sessions)
    }

    fn parse_messages(&self, path: &Path) -> Result<Vec<NormalizedMessage>> {
        let raw = fs::read_to_string(path)?;
        self.parse_messages_bytes(raw.as_bytes())
    }

    fn parse_messages_bytes(&self, bytes: &[u8]) -> Result<Vec<NormalizedMessage>> {
        let raw = String::from_utf8_lossy(bytes);
        let parsed: Value = serde_json::from_str(&raw).unwrap_or(Value::Array(vec![]));
        static TAG_RE: OnceLock<Regex> = OnceLock::new();
        static THINK_RE: OnceLock<Regex> = OnceLock::new();
        let tag_re = Some(TAG_RE.get_or_init(|| {
            Regex::new(r#"^\s*<user_input(?:\s+mode="([^"]*)")?\s*>([\s\S]*?)</user_input>\s*$"#)
                .expect("cline tag regex")
        }));
        let think_re = Some(THINK_RE.get_or_init(|| {
            Regex::new(r"(?is)<thinking>[\s\S]*?</thinking>").expect("cline think regex")
        }));
        let mut out = Vec::new();
        if let Some(arr) = parsed.as_array() {
            for item in arr {
                let role = item
                    .get("role")
                    .and_then(|r| r.as_str())
                    .unwrap_or("message")
                    .to_lowercase();
                let mut tools = Vec::new();
                let mut text = match item.get("content") {
                    Some(Value::String(s)) => s.clone(),
                    Some(Value::Array(blocks)) => {
                        let mut parts = Vec::new();
                        for b in blocks {
                            let bt = b.get("type").and_then(|t| t.as_str()).unwrap_or("");
                            if bt == "tool_use" || bt == "tool_call" {
                                if let Some(n) = b.get("name").and_then(|x| x.as_str()) {
                                    tools.push(n.to_string());
                                }
                            } else if bt == "text" {
                                if let Some(t) = b.get("text").and_then(|x| x.as_str()) {
                                    parts.push(t.to_string());
                                }
                            }
                        }
                        parts.join("\n")
                    }
                    _ => String::new(),
                };
                if let Some(re) = think_re {
                    text = re.replace_all(&text, "").trim().to_string();
                }
                let mut mode = None;
                if let Some(re) = tag_re {
                    if let Some(caps) = re.captures(&text) {
                        mode = caps.get(1).map(|m| m.as_str().to_string());
                        text = caps
                            .get(2)
                            .map(|m| m.as_str().trim().to_string())
                            .unwrap_or_default();
                    }
                }
                if !text.trim().is_empty() || !tools.is_empty() {
                    out.push(NormalizedMessage {
                        role,
                        mode,
                        text,
                        tools,
                    });
                }
            }
        }
        Ok(out)
    }

    fn resume_command(&self, session_id: &str, _cwd: &str) -> Vec<String> {
        vec!["cline".into(), "--id".into(), session_id.into()]
    }

    fn interactive_launch_command(&self) -> Vec<String> {
        vec!["cline".into()]
    }
}

fn read_sqlite_meta(db_path: &Path) -> HashMap<String, (String, String, String, String)> {
    let mut map = HashMap::new();
    if !db_path.is_file() {
        return map;
    }
    let Ok(conn) = super::declarative::open_sqlite_readonly(db_path) else {
        return map;
    };
    let Ok(mut stmt) = conn.prepare("SELECT sessionId, cwd, title, status, model FROM sessions")
    else {
        return map;
    };
    if let Ok(rows) = stmt.query_map([], |row| {
        Ok((
            row.get::<_, String>(0).unwrap_or_default(),
            row.get::<_, String>(1).unwrap_or_default(),
            row.get::<_, String>(2).unwrap_or_default(),
            row.get::<_, String>(3).unwrap_or_else(|_| "saved".into()),
            row.get::<_, String>(4).unwrap_or_default(),
        ))
    }) {
        for r in rows.flatten() {
            if !r.0.is_empty() {
                map.insert(r.0, (r.1, r.2, r.3, r.4));
            }
        }
    }
    map
}

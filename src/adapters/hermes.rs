use crate::adapters::{is_noise_cwd, AgentAdapter};
use crate::model::{NormalizedMessage, Session, SyncState};
use anyhow::Result;
use chrono::{DateTime, TimeZone, Utc};
use rusqlite::{Connection, OpenFlags};
use serde_json::Value;
use std::collections::BTreeSet;
use std::fs;
use std::path::{Path, PathBuf};

/// Built-in read-only adapter for Nous Research Hermes Agent (`~/.hermes/state.db`).
pub struct HermesAdapter;

fn open_hermes_readonly(db_path: &Path) -> Result<Connection> {
    if let Ok(conn) = Connection::open_with_flags(
        db_path,
        OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NO_MUTEX,
    ) {
        let _ = conn.busy_timeout(std::time::Duration::from_millis(1500));
        return Ok(conn);
    }
    let abs = fs::canonicalize(db_path).unwrap_or_else(|_| db_path.to_path_buf());
    let mut s = abs.to_string_lossy().replace('\\', "/");
    if let Some(stripped) = s.strip_prefix("//?/") {
        s = stripped.to_string();
    }
    let encoded = s
        .replace('%', "%25")
        .replace('?', "%3F")
        .replace('#', "%23");
    let uri = format!("file:{encoded}?immutable=1");
    let conn = Connection::open_with_flags(
        uri,
        OpenFlags::SQLITE_OPEN_READ_ONLY
            | OpenFlags::SQLITE_OPEN_URI
            | OpenFlags::SQLITE_OPEN_NO_MUTEX,
    )?;
    let _ = conn.busy_timeout(std::time::Duration::from_millis(1500));
    Ok(conn)
}

fn hermes_db_candidates() -> Vec<PathBuf> {
    let mut out = Vec::new();
    if let Ok(hh) = std::env::var("HERMES_HOME") {
        if !hh.trim().is_empty() {
            out.push(PathBuf::from(hh).join("state.db"));
        }
    }
    if let Some(home) = dirs::home_dir() {
        out.push(home.join(".hermes").join("state.db"));
    }
    out
}

fn parse_hermes_messages_with_conn(conn: &Connection, session_id: &str) -> Result<Vec<NormalizedMessage>> {
    let mut stmt = conn.prepare(
        "SELECT COALESCE(role, ''), COALESCE(content, ''), COALESCE(tool_calls, ''), COALESCE(tool_name, '') \
         FROM messages WHERE session_id = ?1 ORDER BY id ASC",
    )?;
    let rows: Vec<(String, String, String, String)> = stmt
        .query_map([session_id], |r| {
            Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?))
        })?
        .filter_map(|r| r.ok())
        .collect();

    let mut out = Vec::new();
    for (role_raw, content, tool_calls_json, tool_name) in rows {
        let role = role_raw.to_ascii_lowercase();
        if role != "user" && role != "assistant" {
            continue;
        }
        let mut tools = BTreeSet::new();
        if !tool_name.trim().is_empty() {
            tools.insert(tool_name.trim().to_string());
        }
        if !tool_calls_json.trim().is_empty() {
            if let Ok(Value::Array(arr)) = serde_json::from_str::<Value>(&tool_calls_json) {
                for tc in arr {
                    if let Some(name) = tc
                        .get("name")
                        .or_else(|| tc.pointer("/function/name"))
                        .and_then(|n| n.as_str())
                    {
                        if !name.is_empty() {
                            tools.insert(name.to_string());
                        }
                    }
                }
            }
        }
        let text = content.trim().to_string();
        if !text.is_empty() || !tools.is_empty() {
            out.push(NormalizedMessage {
                role,
                mode: None,
                text,
                tools: tools.into_iter().collect(),
            });
        }
    }
    Ok(out)
}

impl AgentAdapter for HermesAdapter {
    fn id(&self) -> &str {
        "hermes"
    }

    fn display_name(&self) -> &str {
        "Hermes"
    }

    fn discover_sessions(&self, host_id: &str, include_noise: bool) -> Result<Vec<Session>> {
        let mut sessions = Vec::new();
        let mut seen_db = BTreeSet::new();

        for db_path in hermes_db_candidates() {
            if !db_path.is_file() {
                continue;
            }
            let canon = fs::canonicalize(&db_path).unwrap_or_else(|_| db_path.clone());
            if !seen_db.insert(canon) {
                continue;
            }
            let Ok(conn) = open_hermes_readonly(&db_path) else {
                continue;
            };
            let Ok(mut stmt) = conn.prepare(
                "SELECT id, COALESCE(title, display_name, ''), COALESCE(model, ''), COALESCE(cwd, ''), \
                        COALESCE(last_activity_at, ended_at, started_at, 0.0) \
                 FROM sessions ORDER BY COALESCE(last_activity_at, ended_at, started_at, 0.0) DESC",
            ) else {
                continue;
            };
            let rows: Vec<(String, String, String, String, f64)> = match stmt.query_map([], |r| {
                Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?))
            }) {
                Ok(it) => it.filter_map(|r| r.ok()).collect(),
                Err(_) => continue,
            };

            for (sid, title, model, cwd, ts) in rows {
                if sid.is_empty() {
                    continue;
                }
                if !include_noise && is_noise_cwd(&cwd) {
                    continue;
                }
                let msgs = parse_hermes_messages_with_conn(&conn, &sid).unwrap_or_default();
                let mut tools = BTreeSet::new();
                for m in &msgs {
                    for t in &m.tools {
                        tools.insert(t.clone());
                    }
                }
                let raw_title = if !title.trim().is_empty() {
                    title.trim().chars().take(100).collect()
                } else {
                    msgs.iter()
                        .find(|m| m.role == "user" && !m.text.trim().is_empty())
                        .map(|m| m.text.lines().next().unwrap_or("").trim().chars().take(100).collect())
                        .unwrap_or_else(|| format!("Hermes session ({sid})"))
                };
                let secs = ts as i64;
                let dt: DateTime<Utc> = Utc
                    .timestamp_opt(secs, 0)
                    .single()
                    .unwrap_or_else(Utc::now);
                let msg_path_with_id = PathBuf::from(format!("{}#{sid}", db_path.display()));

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
                    status: "saved".to_string(),
                    model,
                    updated_at: dt.to_rfc3339(),
                    mtime: ts,
                    messages_path: Some(msg_path_with_id),
                    touched_files: Vec::new(),
                    used_tools: tools.into_iter().take(24).collect(),
                    env_fingerprint: None,
                    lineage: None,
                });
            }
        }
        Ok(sessions)
    }

    fn parse_messages(&self, path: &Path) -> Result<Vec<NormalizedMessage>> {
        let s = path.to_string_lossy();
        if let Some((db_part, sid)) = s.rsplit_once('#') {
            if !path.is_file() && Path::new(db_part).is_file() {
                return self.parse_messages_for_id(Path::new(db_part), sid);
            }
        }
        Ok(Vec::new())
    }

    fn parse_messages_for_id(&self, path: &Path, session_id: &str) -> Result<Vec<NormalizedMessage>> {
        let s = path.to_string_lossy();
        let db_path = if let Some((db_part, _)) = s.rsplit_once('#') {
            if !path.is_file() && Path::new(db_part).is_file() {
                Path::new(db_part)
            } else {
                path
            }
        } else {
            path
        };
        if !db_path.is_file() {
            return Ok(Vec::new());
        }
        let conn = open_hermes_readonly(db_path)?;
        parse_hermes_messages_with_conn(&conn, session_id)
    }

    fn resume_command(&self, session_id: &str, _cwd: &str) -> Vec<String> {
        vec!["hermes".into(), "chat".into(), "--resume".into(), session_id.into()]
    }

    fn interactive_launch_command(&self) -> Vec<String> {
        vec!["hermes".into(), "chat".into()]
    }
}

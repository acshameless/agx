use crate::adapters::{is_noise_cwd, AgentAdapter};
use crate::model::{NormalizedMessage, Session, SyncState};
use anyhow::Result;
use chrono::{DateTime, TimeZone, Utc};
use rusqlite::{Connection, OpenFlags};
use serde_json::Value;
use std::collections::BTreeSet;
use std::fs;
use std::path::{Path, PathBuf};

/// Built-in read-only adapter for OpenCode (`~/.local/share/opencode/opencode.db`).
pub struct OpenCodeAdapter;

fn open_opencode_readonly(db_path: &Path) -> Result<Connection> {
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

fn opencode_db_candidates() -> Vec<PathBuf> {
    let mut out = Vec::new();
    if let Ok(xdg) = std::env::var("XDG_DATA_HOME") {
        if !xdg.trim().is_empty() {
            out.push(PathBuf::from(xdg).join("opencode").join("opencode.db"));
        }
    }
    if let Some(home) = dirs::home_dir() {
        out.push(home.join(".local/share/opencode/opencode.db"));
        out.push(home.join("Library/Application Support/opencode/opencode.db"));
    }
    out
}

fn ms_to_rfc3339(ts_ms: i64) -> (String, f64) {
    let secs = if ts_ms > 1_000_000_000_000 {
        ts_ms / 1000
    } else {
        ts_ms
    };
    let dt: DateTime<Utc> = Utc
        .timestamp_opt(secs, 0)
        .single()
        .unwrap_or_else(Utc::now);
    (dt.to_rfc3339(), secs as f64)
}

fn parse_opencode_messages_with_conn(conn: &Connection, session_id: &str) -> Result<Vec<NormalizedMessage>> {
    let mut stmt = conn.prepare(
        "SELECT m.id, m.data FROM message m WHERE m.session_id = ?1 ORDER BY m.time_created ASC, m.id ASC",
    )?;
    let msg_rows: Vec<(String, String)> = stmt
        .query_map([session_id], |row| {
            Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?))
        })?
        .filter_map(|r| r.ok())
        .collect();

    let mut part_stmt = conn.prepare(
        "SELECT data FROM part WHERE message_id = ?1 ORDER BY time_created ASC, id ASC",
    )?;

    let mut out = Vec::new();
    for (msg_id, msg_data) in msg_rows {
        let mv: Value = serde_json::from_str(&msg_data).unwrap_or(Value::Null);
        let role = mv
            .get("role")
            .and_then(|v| v.as_str())
            .unwrap_or("assistant")
            .to_ascii_lowercase();
        let mode = mv
            .get("mode")
            .and_then(|v| v.as_str())
            .map(String::from);

        let mut texts = Vec::new();
        let mut tools = BTreeSet::new();

        if let Ok(rows) = part_stmt.query_map([&msg_id], |r| r.get::<_, String>(0)) {
            for p_raw in rows.flatten() {
                let Ok(pv) = serde_json::from_str::<Value>(&p_raw) else {
                    continue;
                };
                let ptype = pv.get("type").and_then(|v| v.as_str()).unwrap_or("");
                match ptype {
                    "text" => {
                        if let Some(t) = pv.get("text").and_then(|v| v.as_str()) {
                            let cleaned = t.trim().trim_matches('"').trim();
                            if !cleaned.is_empty() {
                                texts.push(cleaned.to_string());
                            }
                        }
                    }
                    "tool" | "tool-invocation" | "tool_use" => {
                        if let Some(name) = pv
                            .get("tool")
                            .or_else(|| pv.get("name"))
                            .and_then(|v| v.as_str())
                        {
                            tools.insert(name.to_string());
                        }
                    }
                    _ => {}
                }
            }
        }

        let joined = texts.join("\n").trim().to_string();
        if !joined.is_empty() || !tools.is_empty() {
            out.push(NormalizedMessage {
                role: if role == "user" || role == "assistant" {
                    role
                } else {
                    "assistant".into()
                },
                mode,
                text: joined,
                tools: tools.into_iter().collect(),
            });
        }
    }
    Ok(out)
}

fn parse_legacy_opencode_json(bytes: &[u8]) -> Result<Vec<NormalizedMessage>> {
    let v: Value = serde_json::from_slice(bytes)?;
    let mut out = Vec::new();
    if let Some(arr) = v.get("messages").and_then(|m| m.as_array()) {
        for item in arr {
            let role = item
                .get("role")
                .and_then(|r| r.as_str())
                .unwrap_or("assistant")
                .to_ascii_lowercase();
            let text = item
                .get("content")
                .or_else(|| item.get("text"))
                .and_then(|t| t.as_str())
                .unwrap_or("")
                .trim()
                .to_string();
            let tools: Vec<String> = item
                .get("tools")
                .and_then(|t| t.as_array())
                .map(|a| {
                    a.iter()
                        .filter_map(|x| x.as_str().map(String::from))
                        .collect()
                })
                .unwrap_or_default();
            if !text.is_empty() || !tools.is_empty() {
                out.push(NormalizedMessage {
                    role: if role == "user" || role == "assistant" {
                        role
                    } else {
                        "assistant".into()
                    },
                    mode: None,
                    text,
                    tools,
                });
            }
        }
    }
    Ok(out)
}

impl AgentAdapter for OpenCodeAdapter {
    fn id(&self) -> &str {
        "opencode"
    }

    fn display_name(&self) -> &str {
        "OpenCode"
    }

    fn discover_sessions(&self, host_id: &str, include_noise: bool) -> Result<Vec<Session>> {
        let mut sessions = Vec::new();
        let mut seen_db = BTreeSet::new();

        for db_path in opencode_db_candidates() {
            if !db_path.is_file() {
                continue;
            }
            let canon = fs::canonicalize(&db_path).unwrap_or_else(|_| db_path.clone());
            if !seen_db.insert(canon) {
                continue;
            }
            let Ok(conn) = open_opencode_readonly(&db_path) else {
                continue;
            };
            let Ok(mut stmt) = conn.prepare(
                "SELECT id, COALESCE(directory, ''), COALESCE(title, ''), COALESCE(model, ''), COALESCE(time_updated, time_created, 0) FROM session ORDER BY time_updated DESC",
            ) else {
                continue;
            };
            let rows: Vec<(String, String, String, String, i64)> = match stmt.query_map([], |row| {
                Ok((
                    row.get(0)?,
                    row.get(1)?,
                    row.get(2)?,
                    row.get(3)?,
                    row.get(4)?,
                ))
            }) {
                Ok(it) => it.filter_map(|r| r.ok()).collect(),
                Err(_) => continue,
            };

            for (sid, cwd, title, model, updated_ms) in rows {
                if sid.is_empty() {
                    continue;
                }
                if !include_noise && is_noise_cwd(&cwd) {
                    continue;
                }
                let msgs = parse_opencode_messages_with_conn(&conn, &sid).unwrap_or_default();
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
                        .unwrap_or_else(|| format!("OpenCode session ({sid})"))
                };
                let (updated_at, mtime) = ms_to_rfc3339(updated_ms);
                let msg_path_with_id = PathBuf::from(format!("{}#{sid}", db_path.display()));

                let clean_model = if model.trim_start().starts_with('{') {
                    serde_json::from_str::<Value>(&model)
                        .ok()
                        .and_then(|v| {
                            let id = v.get("id").and_then(|x| x.as_str()).unwrap_or("");
                            let prov = v.get("providerID").and_then(|x| x.as_str()).unwrap_or("");
                            if !prov.is_empty() && !id.is_empty() {
                                Some(format!("{prov}/{id}"))
                            } else if !id.is_empty() {
                                Some(id.to_string())
                            } else {
                                None
                            }
                        })
                        .unwrap_or_else(|| model.clone())
                } else {
                    model
                };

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
                    model: clean_model,
                    updated_at,
                    mtime,
                    messages_path: Some(msg_path_with_id),
                    touched_files: Vec::new(),
                    used_tools: tools.into_iter().take(24).collect(),
                    env_fingerprint: None,
                    lineage: None,
                });
            }
        }

        // Legacy OpenCode JSON session files (`~/.opencode/sessions/*.json` and `~/.local/share/opencode/storage/session/*.json`)
        if let Some(home) = dirs::home_dir() {
            let legacy_dirs = [
                home.join(".opencode").join("sessions"),
                home.join(".local/share/opencode/storage/session"),
            ];
            for dir in legacy_dirs {
                let Ok(entries) = fs::read_dir(&dir) else {
                    continue;
                };
                for entry in entries.flatten() {
                    let path = entry.path();
                    if !path.is_file() || path.extension().and_then(|e| e.to_str()) != Some("json") {
                        continue;
                    }
                    let Ok(raw) = fs::read(&path) else {
                        continue;
                    };
                    let Ok(v) = serde_json::from_slice::<Value>(&raw) else {
                        continue;
                    };
                    let sid = v
                        .get("id")
                        .and_then(|x| x.as_str())
                        .map(String::from)
                        .unwrap_or_else(|| {
                            path.file_stem()
                                .and_then(|s| s.to_str())
                                .unwrap_or_default()
                                .to_string()
                        });
                    if sid.is_empty() || sessions.iter().any(|s| s.id == sid) {
                        continue;
                    }
                    let cwd = v
                        .get("directory")
                        .or_else(|| v.get("cwd"))
                        .and_then(|x| x.as_str())
                        .unwrap_or("")
                        .to_string();
                    if !include_noise && is_noise_cwd(&cwd) {
                        continue;
                    }
                    let title = v
                        .get("title")
                        .and_then(|x| x.as_str())
                        .unwrap_or("")
                        .trim()
                        .to_string();
                    let model = v
                        .get("model")
                        .and_then(|x| x.as_str())
                        .unwrap_or("")
                        .to_string();
                    let msgs = parse_legacy_opencode_json(&raw).unwrap_or_default();
                    let mut tools = BTreeSet::new();
                    for m in &msgs {
                        for t in &m.tools {
                            tools.insert(t.clone());
                        }
                    }
                    let meta = fs::metadata(&path).ok();
                    let mtime_dt: DateTime<Utc> = meta
                        .and_then(|m| m.modified().ok())
                        .map(DateTime::<Utc>::from)
                        .unwrap_or_else(Utc::now);
                    sessions.push(Session {
                        id: sid.clone(),
                        agent: self.id().to_string(),
                        host: host_id.to_string(),
                        is_remote: false,
                        shared: false,
                        sync_state: SyncState::Local,
                        raw_title: if title.is_empty() {
                            format!("OpenCode session ({sid})")
                        } else {
                            title.chars().take(100).collect()
                        },
                        summary: String::new(),
                        tags: Vec::new(),
                        favorite: false,
                        cwd,
                        status: "saved".to_string(),
                        model,
                        updated_at: mtime_dt.to_rfc3339(),
                        mtime: mtime_dt.timestamp() as f64,
                        messages_path: Some(path),
                        touched_files: Vec::new(),
                        used_tools: tools.into_iter().take(24).collect(),
                        env_fingerprint: None,
                        lineage: None,
                    });
                }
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
        if path.is_file() && path.extension().and_then(|e| e.to_str()) == Some("json") {
            let raw = fs::read(path)?;
            return parse_legacy_opencode_json(&raw);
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
        if db_path.extension().and_then(|e| e.to_str()) == Some("json") {
            let raw = fs::read(db_path)?;
            return parse_legacy_opencode_json(&raw);
        }
        let conn = open_opencode_readonly(db_path)?;
        parse_opencode_messages_with_conn(&conn, session_id)
    }

    fn parse_messages_bytes(&self, bytes: &[u8]) -> Result<Vec<NormalizedMessage>> {
        parse_legacy_opencode_json(bytes)
    }

    fn resume_command(&self, session_id: &str, _cwd: &str) -> Vec<String> {
        vec!["opencode".into(), "--session".into(), session_id.into()]
    }

    fn interactive_launch_command(&self) -> Vec<String> {
        vec!["opencode".into()]
    }
}

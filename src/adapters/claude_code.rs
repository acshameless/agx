use crate::adapters::AgentAdapter;
use crate::model::{NormalizedMessage, Session, SyncState};
use anyhow::Result;
use chrono::{DateTime, Utc};
use serde_json::Value;
use std::fs;
use std::path::Path;

/// Adapter for Claude Code (`~/.claude/projects/<encoded-cwd>/<session-id>.jsonl`).
pub struct ClaudeCodeAdapter;

impl AgentAdapter for ClaudeCodeAdapter {
    fn id(&self) -> &'static str {
        "claude-code"
    }

    fn display_name(&self) -> &'static str {
        "Claude"
    }

    fn discover_sessions(&self, host_id: &str, _include_noise: bool) -> Result<Vec<Session>> {
        let mut sessions = Vec::new();
        let Some(home) = dirs::home_dir() else {
            return Ok(sessions);
        };
        let projects_dir = home.join(".claude").join("projects");
        if !projects_dir.is_dir() {
            return Ok(sessions);
        }

        for proj_entry in fs::read_dir(projects_dir)?.flatten() {
            let proj_path = proj_entry.path();
            if !proj_path.is_dir() {
                continue;
            }
            for file_entry in fs::read_dir(&proj_path)?.flatten() {
                let path = file_entry.path();
                if path.extension().and_then(|e| e.to_str()) != Some("jsonl") {
                    continue;
                }
                let sid = path
                    .file_stem()
                    .and_then(|s| s.to_str())
                    .unwrap_or_default()
                    .to_string();
                if sid.is_empty() {
                    continue;
                }
                let meta = fs::metadata(&path).ok();
                let mtime_dt: DateTime<Utc> = meta
                    .and_then(|m| m.modified().ok())
                    .map(DateTime::<Utc>::from)
                    .unwrap_or_else(Utc::now);

                let (cwd, raw_title, model) = peek_claude_jsonl(&path);
                sessions.push(Session {
                    id: sid.clone(),
                    agent: self.id().to_string(),
                    host: host_id.to_string(),
                    is_remote: false,
                    shared: false,
                    sync_state: SyncState::Local,
                    raw_title: if raw_title.is_empty() {
                        format!("Claude session ({sid})")
                    } else {
                        raw_title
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
                    used_tools: Vec::new(),
                    env_fingerprint: None,
                    lineage: None,
                });
            }
        }
        Ok(sessions)
    }

    fn parse_messages(&self, path: &Path) -> Result<Vec<NormalizedMessage>> {
        let raw = fs::read_to_string(path)?;
        let mut out = Vec::new();
        for line in raw.lines() {
            let Ok(v) = serde_json::from_str::<Value>(line) else {
                continue;
            };
            let msg = v.get("message").unwrap_or(&v);
            let role = msg
                .get("role")
                .or_else(|| v.get("type"))
                .and_then(|r| r.as_str())
                .unwrap_or("")
                .to_lowercase();
            if role != "user" && role != "assistant" {
                continue;
            }
            let text = extract_content_text(msg.get("content"));
            if !text.trim().is_empty() {
                out.push(NormalizedMessage {
                    role,
                    mode: None,
                    text,
                    tools: Vec::new(),
                });
            }
        }
        Ok(out)
    }

    fn resume_command(&self, session_id: &str, _cwd: &str) -> Vec<String> {
        vec!["claude".into(), "--resume".into(), session_id.into()]
    }

    fn interactive_launch_command(&self) -> Vec<String> {
        vec!["claude".into()]
    }
}

fn peek_claude_jsonl(path: &Path) -> (String, String, String) {
    let Ok(raw) = fs::read_to_string(path) else {
        return (String::new(), String::new(), String::new());
    };
    let mut cwd = String::new();
    let mut title = String::new();
    let mut model = String::new();
    for line in raw.lines().take(60) {
        let Ok(v) = serde_json::from_str::<Value>(line) else {
            continue;
        };
        if cwd.is_empty() {
            if let Some(c) = v.get("cwd").and_then(|x| x.as_str()) {
                cwd = c.to_string();
            }
        }
        if model.is_empty() {
            if let Some(m) = v
                .pointer("/message/model")
                .or_else(|| v.get("model"))
                .and_then(|x| x.as_str())
            {
                model = m.to_string();
            }
        }
        if title.is_empty() && v.get("type").and_then(|x| x.as_str()) == Some("user") {
            let txt = extract_content_text(v.pointer("/message/content"));
            if let Some(first) = txt.lines().find(|l| !l.trim().is_empty()) {
                title = first.trim().chars().take(100).collect();
            }
        }
    }
    (cwd, title, model)
}

fn extract_content_text(val: Option<&Value>) -> String {
    match val {
        Some(Value::String(s)) => s.clone(),
        Some(Value::Array(arr)) => arr
            .iter()
            .filter_map(|b| {
                if b.get("type").and_then(|t| t.as_str()) == Some("text") {
                    b.get("text").and_then(|t| t.as_str()).map(String::from)
                } else {
                    None
                }
            })
            .collect::<Vec<_>>()
            .join("\n"),
        _ => String::new(),
    }
}

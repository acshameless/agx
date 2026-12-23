use crate::adapters::{is_noise_cwd, AgentAdapter};
use crate::model::{NormalizedMessage, Session, SyncState};
use anyhow::Result;
use chrono::{DateTime, Utc};
use serde_json::Value;
use std::collections::BTreeSet;
use std::fs;
use std::path::Path;

/// Adapter for Claude Code (`~/.claude/projects/<encoded-cwd>/<session-id>.jsonl`).
pub struct ClaudeCodeAdapter;

impl AgentAdapter for ClaudeCodeAdapter {
    fn id(&self) -> &str {
        "claude-code"
    }

    fn display_name(&self) -> &str {
        "Claude"
    }

    fn discover_sessions(&self, host_id: &str, include_noise: bool) -> Result<Vec<Session>> {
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
            let Ok(file_entries) = fs::read_dir(&proj_path) else {
                continue;
            };
            for file_entry in file_entries.flatten() {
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

                let (cwd, raw_title, model, used_tools, touched_files) = peek_claude_jsonl(&path);
                if !include_noise && is_noise_cwd(&cwd) {
                    continue;
                }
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
                    touched_files,
                    used_tools,
                    env_fingerprint: None,
                    lineage: None,
                });
            }
        }
        Ok(sessions)
    }

    fn parse_messages(&self, path: &Path) -> Result<Vec<NormalizedMessage>> {
        let raw = fs::read(path)?;
        self.parse_messages_bytes(&raw)
    }

    fn parse_messages_bytes(&self, bytes: &[u8]) -> Result<Vec<NormalizedMessage>> {
        let raw = String::from_utf8_lossy(bytes);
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
            let (text, tools) = extract_content_and_tools(msg.get("content"));
            if !text.trim().is_empty() || !tools.is_empty() {
                out.push(NormalizedMessage {
                    role,
                    mode: None,
                    text,
                    tools,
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

fn peek_claude_jsonl(path: &Path) -> (String, String, String, Vec<String>, Vec<String>) {
    let lines = super::read_first_lines(path, 200);
    if lines.is_empty() {
        return (
            String::new(),
            String::new(),
            String::new(),
            Vec::new(),
            Vec::new(),
        );
    }
    let mut cwd = String::new();
    let mut title = String::new();
    let mut model = String::new();
    let mut tools = BTreeSet::new();
    let mut files = BTreeSet::new();

    for line in &lines {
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
        let msg = v.get("message").unwrap_or(&v);
        if title.is_empty()
            && (v.get("type").and_then(|x| x.as_str()) == Some("user")
                || msg.get("role").and_then(|x| x.as_str()) == Some("user"))
        {
            let (txt, _) = extract_content_and_tools(msg.get("content"));
            if let Some(first) = txt.lines().find(|l| !l.trim().is_empty()) {
                title = first.trim().chars().take(100).collect();
            }
        }
        if let Some(Value::Array(arr)) = msg.get("content") {
            for b in arr {
                if b.get("type").and_then(|t| t.as_str()) == Some("tool_use") {
                    if let Some(name) = b.get("name").and_then(|n| n.as_str()) {
                        tools.insert(name.to_string());
                    }
                    if let Some(inp) = b.get("input").and_then(|i| i.as_object()) {
                        for key in ["file_path", "path", "target_file"] {
                            if let Some(fp) = inp.get(key).and_then(|x| x.as_str()) {
                                if !fp.is_empty() {
                                    let base = Path::new(fp)
                                        .file_name()
                                        .and_then(|f| f.to_str())
                                        .unwrap_or(fp);
                                    files.insert(base.to_string());
                                }
                            }
                        }
                    }
                }
            }
        }
    }
    (
        cwd,
        title,
        model,
        tools.into_iter().take(24).collect(),
        files.into_iter().take(16).collect(),
    )
}

fn extract_content_and_tools(val: Option<&Value>) -> (String, Vec<String>) {
    let mut texts = Vec::new();
    let mut tools = Vec::new();
    match val {
        Some(Value::String(s)) => texts.push(s.clone()),
        Some(Value::Array(arr)) => {
            for b in arr {
                match b.get("type").and_then(|t| t.as_str()) {
                    Some("text") => {
                        if let Some(t) = b.get("text").and_then(|t| t.as_str()) {
                            texts.push(t.to_string());
                        }
                    }
                    Some("tool_use") => {
                        if let Some(name) = b.get("name").and_then(|n| n.as_str()) {
                            tools.push(name.to_string());
                        }
                    }
                    _ => {}
                }
            }
        }
        _ => {}
    }
    (texts.join("\n"), tools)
}

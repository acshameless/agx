use crate::adapters::{is_noise_cwd, AgentAdapter};
use crate::model::{NormalizedMessage, Session, SyncState};
use anyhow::Result;
use chrono::{DateTime, Utc};
use serde_json::Value;
use std::collections::BTreeSet;
use std::fs;
use std::path::Path;

/// Built-in read-only adapter for Reasonix (`~/.reasonix/projects/*/sessions/*.jsonl`).
pub struct ReasonixAdapter;

fn strip_reasonix_xml_tags(raw: &str) -> (String, Option<String>) {
    let mut cwd = None;
    // Extract workspace path from `<workspace>\nCurrent workspace: "/path/..."`
    if let Some(ws_start) = raw.find("Current workspace: \"") {
        let rest = &raw[ws_start + "Current workspace: \"".len()..];
        if let Some(end_q) = rest.find('"') {
            let candidate = rest[..end_q].trim();
            if !candidate.is_empty() {
                cwd = Some(candidate.to_string());
            }
        }
    }

    // Strip leading XML metadata blocks like `<workspace>...</workspace>` and `<current-date>...</current-date>`
    let mut text = raw.trim();
    loop {
        let trimmed = text.trim_start();
        if let Some(after_lt) = trimmed.strip_prefix('<') {
            if let Some(gt) = after_lt.find('>') {
                let tag = after_lt[..gt].trim();
                if !tag.is_empty() && !tag.contains(' ') && !tag.starts_with('/') {
                    let close = format!("</{tag}>");
                    if let Some(close_pos) = trimmed.find(&close) {
                        text = trimmed[close_pos + close.len()..].trim();
                        continue;
                    }
                }
            }
        }
        break;
    }
    (text.to_string(), cwd)
}

fn peek_reasonix_session(path: &Path) -> (String, String, String, String, Vec<String>, Vec<String>) {
    let mut sid = path
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or_default()
        .to_string();
    let mut cwd = String::new();
    let mut title = String::new();
    let mut model = String::new();
    let mut tools = BTreeSet::new();
    let mut files = BTreeSet::new();

    // Read sibling `.jsonl.meta` when present
    let meta_path = path.with_extension("jsonl.meta");
    if let Ok(raw_meta) = fs::read_to_string(&meta_path) {
        if let Ok(mv) = serde_json::from_str::<Value>(&raw_meta) {
            if let Some(id) = mv.get("id").and_then(|v| v.as_str()) {
                if !id.is_empty() {
                    sid = id.to_string();
                }
            }
            if let Some(m) = mv.get("model").and_then(|v| v.as_str()) {
                model = m.to_string();
            }
            if let Some(c) = mv
                .get("cwd")
                .or_else(|| mv.get("workspace"))
                .and_then(|v| v.as_str())
            {
                cwd = c.to_string();
            }
        }
    }

    if let Ok(raw) = fs::read_to_string(path) {
        for line in raw.lines().take(200) {
            let Ok(v) = serde_json::from_str::<Value>(line) else {
                continue;
            };
            if model.is_empty() {
                if let Some(m) = v
                    .get("modelRef")
                    .or_else(|| v.get("model"))
                    .and_then(|x| x.as_str())
                {
                    model = m.to_string();
                }
            }
            let role = v.get("role").and_then(|r| r.as_str()).unwrap_or("");
            if role == "user" {
                if let Some(content) = v.get("content").and_then(|c| c.as_str()) {
                    let (cleaned, extracted_cwd) = strip_reasonix_xml_tags(content);
                    if cwd.is_empty() {
                        if let Some(ec) = extracted_cwd {
                            cwd = ec;
                        }
                    }
                    if title.is_empty() {
                        if let Some(first) = cleaned.lines().find(|l| !l.trim().is_empty()) {
                            title = first.trim().chars().take(100).collect();
                        }
                    }
                }
            }
            if let Some(tcs) = v.get("tool_calls").and_then(|x| x.as_array()) {
                for tc in tcs {
                    if let Some(name) = tc.get("name").and_then(|n| n.as_str()) {
                        tools.insert(name.to_string());
                    }
                    if let Some(args_s) = tc.get("arguments").and_then(|a| a.as_str()) {
                        if let Ok(av) = serde_json::from_str::<Value>(args_s) {
                            for key in ["path", "file_path", "target"] {
                                if let Some(fp) = av.get(key).and_then(|x| x.as_str()) {
                                    let base = Path::new(fp)
                                        .file_name()
                                        .and_then(|f| f.to_str())
                                        .unwrap_or(fp);
                                    if !base.is_empty() {
                                        files.insert(base.to_string());
                                    }
                                }
                            }
                        }
                    }
                }
            }
        }
    }

    (
        sid,
        cwd,
        title,
        model,
        tools.into_iter().take(24).collect(),
        files.into_iter().take(16).collect(),
    )
}

impl AgentAdapter for ReasonixAdapter {
    fn id(&self) -> &str {
        "reasonix"
    }

    fn display_name(&self) -> &str {
        "Reasonix"
    }

    fn discover_sessions(&self, host_id: &str, include_noise: bool) -> Result<Vec<Session>> {
        let mut sessions = Vec::new();
        let Some(home) = dirs::home_dir() else {
            return Ok(sessions);
        };
        let projects_root = home.join(".reasonix").join("projects");
        let Ok(proj_entries) = fs::read_dir(&projects_root) else {
            return Ok(sessions);
        };

        for p_entry in proj_entries.flatten() {
            let sessions_dir = p_entry.path().join("sessions");
            let Ok(s_entries) = fs::read_dir(&sessions_dir) else {
                continue;
            };
            for s_entry in s_entries.flatten() {
                let path = s_entry.path();
                if !path.is_file() {
                    continue;
                }
                let fname = s_entry.file_name().to_string_lossy().to_string();
                if !fname.ends_with(".jsonl") || fname.ends_with(".events.jsonl") {
                    continue;
                }

                let meta = fs::metadata(&path).ok();
                let mtime_dt: DateTime<Utc> = meta
                    .and_then(|m| m.modified().ok())
                    .map(DateTime::<Utc>::from)
                    .unwrap_or_else(Utc::now);

                let (sid, cwd, raw_title, model, used_tools, touched_files) =
                    peek_reasonix_session(&path);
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
                        format!("Reasonix session ({sid})")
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
        let raw = fs::read_to_string(path)?;
        self.parse_messages_bytes(raw.as_bytes())
    }

    fn parse_messages_bytes(&self, bytes: &[u8]) -> Result<Vec<NormalizedMessage>> {
        let raw = String::from_utf8_lossy(bytes);
        let mut out = Vec::new();
        for line in raw.lines() {
            let Ok(v) = serde_json::from_str::<Value>(line) else {
                continue;
            };
            let role = v
                .get("role")
                .and_then(|r| r.as_str())
                .unwrap_or("")
                .to_ascii_lowercase();
            if role != "user" && role != "assistant" {
                continue;
            }
            let raw_text = v
                .get("content")
                .and_then(|c| c.as_str())
                .unwrap_or("");
            let text = if role == "user" {
                strip_reasonix_xml_tags(raw_text).0
            } else {
                raw_text.trim().to_string()
            };
            let mut tools = Vec::new();
            if let Some(tcs) = v.get("tool_calls").and_then(|x| x.as_array()) {
                for tc in tcs {
                    if let Some(name) = tc.get("name").and_then(|n| n.as_str()) {
                        tools.push(name.to_string());
                    }
                }
            }
            if !text.is_empty() || !tools.is_empty() {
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
        vec!["reasonix".into(), "--resume".into(), session_id.into()]
    }

    fn interactive_launch_command(&self) -> Vec<String> {
        vec!["reasonix".into()]
    }
}

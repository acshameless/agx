use crate::adapters::{is_noise_cwd, AgentAdapter};
use crate::model::{NormalizedMessage, Session, SyncState};
use anyhow::Result;
use chrono::{DateTime, Utc};
use serde_json::Value;
use std::collections::BTreeSet;
use std::fs;
use std::path::Path;

/// Built-in read-only adapter for Google Antigravity
/// (`~/.gemini/antigravity/brain/<conversation-id>/.system_generated/logs/transcript.jsonl`).
pub struct AntigravityAdapter;

fn extract_user_request(raw: &str) -> String {
    if let Some(start) = raw.find("<USER_REQUEST>") {
        let rest = &raw[start + "<USER_REQUEST>".len()..];
        if let Some(end) = rest.find("</USER_REQUEST>") {
            return rest[..end].trim().to_string();
        }
    }
    raw.trim().to_string()
}

fn peek_antigravity_transcript(path: &Path) -> (String, String, String, Vec<String>, Vec<String>) {
    let Ok(raw) = fs::read_to_string(path) else {
        return (
            String::new(),
            String::new(),
            String::new(),
            Vec::new(),
            Vec::new(),
        );
    };
    let mut cwd = String::new();
    let mut title = String::new();
    let mut model = String::new();
    let mut tools = BTreeSet::new();
    let mut files = BTreeSet::new();

    for line in raw.lines().take(250) {
        let Ok(v) = serde_json::from_str::<Value>(line) else {
            continue;
        };
        let ev_type = v.get("type").and_then(|t| t.as_str()).unwrap_or("");
        if ev_type == "USER_INPUT" && title.is_empty() {
            if let Some(c) = v.get("content").and_then(|x| x.as_str()) {
                let req = extract_user_request(c);
                if let Some(first) = req.lines().find(|l| !l.trim().is_empty()) {
                    title = first.trim().chars().take(100).collect();
                }
            }
        } else if ev_type == "PLANNER_RESPONSE" {
            if model.is_empty() {
                if let Some(m) = v.get("model").and_then(|x| x.as_str()) {
                    model = m.to_string();
                }
            }
            if let Some(tcs) = v.get("tool_calls").and_then(|x| x.as_array()) {
                for tc in tcs {
                    if let Some(name) = tc.get("name").and_then(|n| n.as_str()) {
                        tools.insert(name.to_string());
                    }
                    if let Some(args) = tc.get("args").and_then(|a| a.as_object()) {
                        for key in ["Path", "path", "file_path", "Cwd"] {
                            if let Some(val) = args.get(key).and_then(|x| x.as_str()) {
                                let clean = val.trim_matches('"');
                                if key == "Cwd" && cwd.is_empty() {
                                    cwd = clean.to_string();
                                } else if !clean.is_empty() {
                                    if cwd.is_empty() {
                                        if let Some(parent) = Path::new(clean).parent() {
                                            cwd = parent.to_string_lossy().into_owned();
                                        }
                                    }
                                    if let Some(base) =
                                        Path::new(clean).file_name().and_then(|f| f.to_str())
                                    {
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
        cwd,
        title,
        model,
        tools.into_iter().take(24).collect(),
        files.into_iter().take(16).collect(),
    )
}

impl AgentAdapter for AntigravityAdapter {
    fn id(&self) -> &str {
        "antigravity"
    }

    fn display_name(&self) -> &str {
        "Antigravity"
    }

    fn discover_sessions(&self, host_id: &str, include_noise: bool) -> Result<Vec<Session>> {
        let mut sessions = Vec::new();
        let Some(home) = dirs::home_dir() else {
            return Ok(sessions);
        };
        let brain_dir = home.join(".gemini").join("antigravity").join("brain");
        let Ok(entries) = fs::read_dir(&brain_dir) else {
            return Ok(sessions);
        };

        for entry in entries.flatten() {
            let conv_dir = entry.path();
            if !conv_dir.is_dir() {
                continue;
            }
            let transcript = conv_dir
                .join(".system_generated")
                .join("logs")
                .join("transcript.jsonl");
            if !transcript.is_file() {
                continue;
            }
            let sid = entry.file_name().to_string_lossy().to_string();
            let meta = fs::metadata(&transcript).ok();
            let mtime_dt: DateTime<Utc> = meta
                .and_then(|m| m.modified().ok())
                .map(DateTime::<Utc>::from)
                .unwrap_or_else(Utc::now);

            let (cwd, raw_title, model, used_tools, touched_files) =
                peek_antigravity_transcript(&transcript);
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
                    format!("Antigravity session ({sid})")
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
                messages_path: Some(transcript),
                touched_files,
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
        let mut out = Vec::new();
        for line in raw.lines() {
            let Ok(v) = serde_json::from_str::<Value>(line) else {
                continue;
            };
            let ev_type = v.get("type").and_then(|t| t.as_str()).unwrap_or("");
            match ev_type {
                "USER_INPUT" => {
                    if let Some(c) = v.get("content").and_then(|x| x.as_str()) {
                        let req = extract_user_request(c);
                        if !req.is_empty() {
                            out.push(NormalizedMessage {
                                role: "user".into(),
                                mode: None,
                                text: req,
                                tools: Vec::new(),
                            });
                        }
                    }
                }
                "PLANNER_RESPONSE" => {
                    let text = v
                        .get("content")
                        .and_then(|x| x.as_str())
                        .unwrap_or("")
                        .trim()
                        .to_string();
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
                            role: "assistant".into(),
                            mode: None,
                            text,
                            tools,
                        });
                    }
                }
                _ => {}
            }
        }
        Ok(out)
    }

    fn resume_command(&self, _session_id: &str, _cwd: &str) -> Vec<String> {
        vec!["agy".into()]
    }

    fn interactive_launch_command(&self) -> Vec<String> {
        vec!["agy".into()]
    }
}

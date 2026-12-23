use crate::adapters::{is_noise_cwd, AgentAdapter};
use crate::model::{NormalizedMessage, Session, SyncState};
use anyhow::Result;
use chrono::{DateTime, Utc};
use serde_json::Value;
use std::fs;
use std::path::Path;

/// Adapter for Gemini CLI (`~/.gemini/tmp/<project-hash>/chats/session-*.json`).
pub struct GeminiAdapter;

impl AgentAdapter for GeminiAdapter {
    fn id(&self) -> &str {
        "gemini"
    }

    fn display_name(&self) -> &str {
        "Gemini"
    }

    fn discover_sessions(&self, host_id: &str, include_noise: bool) -> Result<Vec<Session>> {
        let mut sessions = Vec::new();
        let Some(home) = dirs::home_dir() else {
            return Ok(sessions);
        };
        let tmp_root = home.join(".gemini").join("tmp");
        if !tmp_root.is_dir() {
            return Ok(sessions);
        }
        for proj in fs::read_dir(tmp_root)?.flatten() {
            let chats_dir = proj.path().join("chats");
            if !chats_dir.is_dir() {
                continue;
            }
            let Ok(chat_entries) = fs::read_dir(chats_dir) else {
                continue;
            };
            for entry in chat_entries.flatten() {
                let path = entry.path();
                if path.extension().and_then(|e| e.to_str()) != Some("json") {
                    continue;
                }
                let Ok(raw) = fs::read_to_string(&path) else {
                    continue;
                };
                let Ok(val) = serde_json::from_str::<Value>(&raw) else {
                    continue;
                };
                let sid = val
                    .get("sessionId")
                    .and_then(|v| v.as_str())
                    .map(String::from)
                    .unwrap_or_else(|| {
                        path.file_stem()
                            .and_then(|s| s.to_str())
                            .unwrap_or_default()
                            .to_string()
                    });
                let cwd = val
                    .get("cwd")
                    .or_else(|| val.get("projectPath"))
                    .and_then(|v| v.as_str())
                    .unwrap_or("")
                    .to_string();
                if !include_noise && is_noise_cwd(&cwd) {
                    continue;
                }
                let msgs = self
                    .parse_messages_bytes(raw.as_bytes())
                    .unwrap_or_default();
                let raw_title = msgs
                    .iter()
                    .find(|m| m.role == "user" && !m.text.trim().is_empty())
                    .and_then(|m| m.text.lines().next())
                    .map(|l| l.trim().chars().take(100).collect())
                    .unwrap_or_else(|| format!("Gemini session ({sid})"));
                let meta = fs::metadata(&path).ok();
                let mtime_dt: DateTime<Utc> = meta
                    .and_then(|m| m.modified().ok())
                    .map(DateTime::<Utc>::from)
                    .unwrap_or_else(Utc::now);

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
                    model: "gemini".to_string(),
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
        self.parse_messages_bytes(raw.as_bytes())
    }

    fn parse_messages_bytes(&self, bytes: &[u8]) -> Result<Vec<NormalizedMessage>> {
        let raw = String::from_utf8_lossy(bytes);
        let val: Value = serde_json::from_str(&raw)?;
        let mut out = Vec::new();
        if let Some(arr) = val.get("messages").and_then(|v| v.as_array()) {
            for item in arr {
                let raw_role = item
                    .get("type")
                    .or_else(|| item.get("role"))
                    .and_then(|v| v.as_str())
                    .unwrap_or("message")
                    .to_lowercase();
                let role = if raw_role == "gemini" || raw_role == "model" {
                    "assistant".into()
                } else {
                    raw_role
                };
                let text = item
                    .get("content")
                    .and_then(|v| v.as_str())
                    .unwrap_or("")
                    .to_string();
                let tools: Vec<String> = item
                    .get("toolCalls")
                    .and_then(|v| v.as_array())
                    .map(|calls| {
                        calls
                            .iter()
                            .filter_map(|c| {
                                c.get("name").and_then(|n| n.as_str()).map(String::from)
                            })
                            .collect()
                    })
                    .unwrap_or_default();
                if !text.trim().is_empty() || !tools.is_empty() {
                    out.push(NormalizedMessage {
                        role,
                        mode: None,
                        text,
                        tools,
                    });
                }
            }
        }
        Ok(out)
    }

    fn resume_command(&self, session_id: &str, _cwd: &str) -> Vec<String> {
        vec!["gemini".into(), "--resume".into(), session_id.into()]
    }

    fn interactive_launch_command(&self) -> Vec<String> {
        vec!["gemini".into()]
    }
}

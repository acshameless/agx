use crate::adapters::AgentAdapter;
use crate::model::{NormalizedMessage, Session, SyncState};
use anyhow::Result;
use chrono::{DateTime, Utc};
use serde_json::Value;
use std::fs;
use std::path::Path;

/// Adapter for open-source Cline CLI (`~/.cline/data/sessions/<sid>/<sid>.messages.json`).
pub struct ClineAdapter;

impl AgentAdapter for ClineAdapter {
    fn id(&self) -> &'static str {
        "cline"
    }

    fn display_name(&self) -> &'static str {
        "Cline"
    }

    fn discover_sessions(&self, host_id: &str, _include_noise: bool) -> Result<Vec<Session>> {
        let mut sessions = Vec::new();
        let Some(home) = dirs::home_dir() else {
            return Ok(sessions);
        };
        let sessions_dir = home.join(".cline").join("data").join("sessions");
        if !sessions_dir.is_dir() {
            return Ok(sessions);
        }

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

            sessions.push(Session {
                id: sid.clone(),
                agent: self.id().to_string(),
                host: host_id.to_string(),
                is_remote: false,
                shared: false,
                sync_state: SyncState::Local,
                raw_title: format!("Cline session ({sid})"),
                summary: String::new(),
                tags: Vec::new(),
                favorite: false,
                cwd: String::new(),
                status: "saved".to_string(),
                model: String::new(),
                updated_at: mtime_dt.to_rfc3339(),
                mtime: mtime_dt.timestamp() as f64,
                messages_path: Some(msg_path),
                touched_files: Vec::new(),
                used_tools: Vec::new(),
                env_fingerprint: None,
                lineage: None,
            });
        }
        Ok(sessions)
    }

    fn parse_messages(&self, path: &Path) -> Result<Vec<NormalizedMessage>> {
        let raw = fs::read_to_string(path)?;
        let parsed: Value = serde_json::from_str(&raw).unwrap_or(Value::Array(vec![]));
        let mut out = Vec::new();
        if let Some(arr) = parsed.as_array() {
            for item in arr {
                let role = item
                    .get("role")
                    .and_then(|r| r.as_str())
                    .unwrap_or("message")
                    .to_lowercase();
                let text = match item.get("content") {
                    Some(Value::String(s)) => s.clone(),
                    Some(Value::Array(blocks)) => blocks
                        .iter()
                        .filter_map(|b| b.get("text").and_then(|t| t.as_str()).map(String::from))
                        .collect::<Vec<_>>()
                        .join("\n"),
                    _ => String::new(),
                };
                if !text.trim().is_empty() {
                    out.push(NormalizedMessage {
                        role,
                        mode: None,
                        text,
                        tools: Vec::new(),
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

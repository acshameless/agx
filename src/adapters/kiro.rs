use crate::adapters::{is_noise_cwd, AgentAdapter};
use crate::model::{NormalizedMessage, Session, SyncState};
use anyhow::Result;
use chrono::{DateTime, Utc};
use serde_json::Value;
use std::fs;
use std::path::{Path, PathBuf};

/// Adapter for Kiro CLI / Kiro IDE sessions (`~/.kiro/sessions/**/*.json` & `~/.kiro/chats/**/*.json`).
pub struct KiroAdapter;

impl AgentAdapter for KiroAdapter {
    fn id(&self) -> &str {
        "kiro"
    }

    fn display_name(&self) -> &str {
        "Kiro"
    }

    fn discover_sessions(&self, host_id: &str, include_noise: bool) -> Result<Vec<Session>> {
        let mut sessions = Vec::new();
        let Some(home) = dirs::home_dir() else {
            return Ok(sessions);
        };
        let roots = [
            home.join(".kiro").join("sessions"),
            home.join(".kiro").join("chats"),
        ];
        let mut files = Vec::new();
        for r in roots {
            if r.is_dir() {
                collect_json(&r, &mut files);
            }
        }
        for path in files {
            let sid = path
                .file_stem()
                .and_then(|s| s.to_str())
                .unwrap_or_default()
                .to_string();
            if sid.is_empty() {
                continue;
            }
            let Ok(raw) = fs::read_to_string(&path) else {
                continue;
            };
            let Ok(val) = serde_json::from_str::<Value>(&raw) else {
                continue;
            };
            let cwd = val
                .get("cwd")
                .or_else(|| val.get("workspacePath"))
                .and_then(|v| v.as_str())
                .unwrap_or("")
                .to_string();
            if !include_noise && is_noise_cwd(&cwd) {
                continue;
            }
            let title = val
                .get("title")
                .and_then(|v| v.as_str())
                .unwrap_or("")
                .to_string();
            let model = val
                .get("model")
                .and_then(|v| v.as_str())
                .unwrap_or("")
                .to_string();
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
                    format!("Kiro session ({sid})")
                } else {
                    title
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
        Ok(sessions)
    }

    fn parse_messages(&self, path: &Path) -> Result<Vec<NormalizedMessage>> {
        let raw = fs::read_to_string(path)?;
        self.parse_messages_bytes(raw.as_bytes())
    }

    fn parse_messages_bytes(&self, bytes: &[u8]) -> Result<Vec<NormalizedMessage>> {
        let raw = String::from_utf8_lossy(bytes);
        let val: Value = serde_json::from_str(&raw)?;
        let arr = val
            .get("messages")
            .or_else(|| val.get("history"))
            .and_then(|v| v.as_array())
            .or_else(|| val.as_array());
        let mut out = Vec::new();
        if let Some(items) = arr {
            for item in items {
                let role = item
                    .get("role")
                    .and_then(|v| v.as_str())
                    .unwrap_or("message")
                    .to_lowercase();
                let text = item
                    .get("content")
                    .or_else(|| item.get("text"))
                    .and_then(|v| v.as_str())
                    .unwrap_or("")
                    .to_string();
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
        vec![
            "kiro-cli".into(),
            "chat".into(),
            "--resume".into(),
            session_id.into(),
        ]
    }

    fn interactive_launch_command(&self) -> Vec<String> {
        vec!["kiro-cli".into(), "chat".into()]
    }
}

fn collect_json(dir: &Path, out: &mut Vec<PathBuf>) {
    collect_json_bounded(dir, out, 0);
}

fn collect_json_bounded(dir: &Path, out: &mut Vec<PathBuf>, depth: usize) {
    if depth > 10 {
        return;
    }
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let Ok(ft) = entry.file_type() else {
            continue;
        };
        if ft.is_symlink() {
            continue;
        }
        let p = entry.path();
        if ft.is_dir() {
            collect_json_bounded(&p, out, depth + 1);
        } else if ft.is_file() && p.extension().and_then(|e| e.to_str()) == Some("json") {
            out.push(p);
        }
    }
}

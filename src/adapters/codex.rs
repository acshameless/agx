use crate::adapters::AgentAdapter;
use crate::model::{NormalizedMessage, Session, SyncState};
use anyhow::Result;
use chrono::{DateTime, Utc};
use serde_json::Value;
use std::fs;
use std::path::{Path, PathBuf};

/// Adapter for OpenAI Codex CLI (`~/.codex/sessions/YYYY/MM/DD/rollout-*.jsonl`).
pub struct CodexAdapter;

impl AgentAdapter for CodexAdapter {
    fn id(&self) -> &'static str {
        "codex"
    }

    fn display_name(&self) -> &'static str {
        "Codex"
    }

    fn discover_sessions(&self, host_id: &str, _include_noise: bool) -> Result<Vec<Session>> {
        let mut sessions = Vec::new();
        let Some(home) = dirs::home_dir() else {
            return Ok(sessions);
        };
        let root = home.join(".codex").join("sessions");
        if !root.is_dir() {
            return Ok(sessions);
        }

        let mut files = Vec::new();
        collect_jsonl(&root, &mut files);
        for path in files {
            let sid = path
                .file_stem()
                .and_then(|s| s.to_str())
                .unwrap_or_default()
                .to_string();
            let meta = fs::metadata(&path).ok();
            let mtime_dt: DateTime<Utc> = meta
                .and_then(|m| m.modified().ok())
                .map(DateTime::<Utc>::from)
                .unwrap_or_else(Utc::now);

            let (cwd, raw_title, model) = peek_codex_jsonl(&path);
            sessions.push(Session {
                id: sid.clone(),
                agent: self.id().to_string(),
                host: host_id.to_string(),
                is_remote: false,
                shared: false,
                sync_state: SyncState::Local,
                raw_title: if raw_title.is_empty() {
                    format!("Codex session ({sid})")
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
        Ok(sessions)
    }

    fn parse_messages(&self, path: &Path) -> Result<Vec<NormalizedMessage>> {
        let raw = fs::read_to_string(path)?;
        let mut out = Vec::new();
        for line in raw.lines() {
            let Ok(v) = serde_json::from_str::<Value>(line) else {
                continue;
            };
            let role = v
                .pointer("/payload/role")
                .or_else(|| v.get("role"))
                .and_then(|r| r.as_str())
                .unwrap_or("")
                .to_lowercase();
            if role != "user" && role != "assistant" {
                continue;
            }
            let text = v
                .pointer("/payload/content")
                .or_else(|| v.get("content"))
                .and_then(|c| c.as_str())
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
        Ok(out)
    }

    fn resume_command(&self, session_id: &str, _cwd: &str) -> Vec<String> {
        vec!["codex".into(), "resume".into(), session_id.into()]
    }

    fn interactive_launch_command(&self) -> Vec<String> {
        vec!["codex".into()]
    }
}

fn collect_jsonl(dir: &Path, out: &mut Vec<PathBuf>) {
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let p = entry.path();
        if p.is_dir() {
            collect_jsonl(&p, out);
        } else if p.extension().and_then(|e| e.to_str()) == Some("jsonl") {
            out.push(p);
        }
    }
}

fn peek_codex_jsonl(path: &Path) -> (String, String, String) {
    let Ok(raw) = fs::read_to_string(path) else {
        return (String::new(), String::new(), String::new());
    };
    let mut cwd = String::new();
    let mut title = String::new();
    let mut model = String::new();
    for line in raw.lines().take(50) {
        let Ok(v) = serde_json::from_str::<Value>(line) else {
            continue;
        };
        if cwd.is_empty() {
            if let Some(c) = v.pointer("/payload/cwd").or_else(|| v.get("cwd")).and_then(|x| x.as_str()) {
                cwd = c.to_string();
            }
        }
        if model.is_empty() {
            if let Some(m) = v.pointer("/payload/model").or_else(|| v.get("model")).and_then(|x| x.as_str()) {
                model = m.to_string();
            }
        }
        if title.is_empty() {
            if let Some(t) = v.pointer("/payload/text").or_else(|| v.get("prompt")).and_then(|x| x.as_str()) {
                if let Some(first) = t.lines().find(|l| !l.trim().is_empty()) {
                    title = first.trim().chars().take(100).collect();
                }
            }
        }
    }
    (cwd, title, model)
}

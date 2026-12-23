use crate::adapters::{is_noise_cwd, AgentAdapter};
use crate::model::{NormalizedMessage, Session, SyncState};
use anyhow::Result;
use chrono::{DateTime, Utc};
use serde_json::Value;
use std::collections::BTreeSet;
use std::fs;
use std::path::{Path, PathBuf};

/// Adapter for OpenAI Codex CLI (`~/.codex/sessions/YYYY/MM/DD/rollout-*.jsonl`).
pub struct CodexAdapter;

impl AgentAdapter for CodexAdapter {
    fn id(&self) -> &str {
        "codex"
    }

    fn display_name(&self) -> &str {
        "Codex"
    }

    fn discover_sessions(&self, host_id: &str, include_noise: bool) -> Result<Vec<Session>> {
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

            let (cwd, raw_title, model, used_tools, touched_files) = peek_codex_jsonl(&path);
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
                touched_files,
                used_tools,
                env_fingerprint: None,
                lineage: None,
            });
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
            let payload = v.get("payload").unwrap_or(&v);
            let ptype = payload
                .get("type")
                .or_else(|| v.get("type"))
                .and_then(|t| t.as_str())
                .unwrap_or("");
            if ptype == "function_call" {
                if let Some(name) = payload.get("name").and_then(|n| n.as_str()) {
                    out.push(NormalizedMessage {
                        role: "assistant".into(),
                        mode: None,
                        text: String::new(),
                        tools: vec![name.to_string()],
                    });
                }
                continue;
            }
            let role = payload
                .get("role")
                .or_else(|| v.get("role"))
                .and_then(|r| r.as_str())
                .unwrap_or("")
                .to_lowercase();
            if role != "user" && role != "assistant" {
                continue;
            }
            let text = extract_codex_text(payload.get("content").or_else(|| v.get("content")));
            if !text.trim().is_empty() && !(role == "user" && is_codex_boilerplate(&text)) {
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

fn is_codex_boilerplate(text: &str) -> bool {
    let t = text.trim_start();
    t.starts_with("<environment_context>")
        || t.starts_with("<permissions")
        || t.starts_with("<collaboration_mode>")
        || t.starts_with("<user_instructions>")
        || t.starts_with("<INSTRUCTIONS>")
        || t.starts_with("# AGENTS.md")
}

fn collect_jsonl(dir: &Path, out: &mut Vec<PathBuf>) {
    collect_jsonl_depth(dir, out, 0);
}

fn collect_jsonl_depth(dir: &Path, out: &mut Vec<PathBuf>, depth: usize) {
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
        let p = entry.path();
        if ft.is_dir() {
            collect_jsonl_depth(&p, out, depth + 1);
        } else if ft.is_file() && p.extension().and_then(|e| e.to_str()) == Some("jsonl") {
            out.push(p);
        }
    }
}

fn extract_codex_text(val: Option<&Value>) -> String {
    match val {
        Some(Value::String(s)) => s.clone(),
        Some(Value::Array(arr)) => arr
            .iter()
            .filter_map(|b| {
                b.get("text")
                    .or_else(|| b.get("input_text"))
                    .or_else(|| b.get("output_text"))
                    .and_then(|t| t.as_str())
                    .map(String::from)
            })
            .collect::<Vec<_>>()
            .join("\n"),
        _ => String::new(),
    }
}

fn peek_codex_jsonl(path: &Path) -> (String, String, String, Vec<String>, Vec<String>) {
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
        let payload = v.get("payload").unwrap_or(&v);
        if cwd.is_empty() {
            if let Some(c) = payload
                .get("cwd")
                .or_else(|| v.get("cwd"))
                .and_then(|x| x.as_str())
            {
                cwd = c.to_string();
            }
        }
        if model.is_empty() {
            if let Some(m) = payload
                .get("model")
                .or_else(|| v.get("model"))
                .and_then(|x| x.as_str())
            {
                model = m.to_string();
            }
        }
        if title.is_empty() {
            let role = payload.get("role").and_then(|r| r.as_str()).unwrap_or("");
            let candidate = if role == "user" {
                extract_codex_text(payload.get("content"))
            } else {
                payload
                    .get("text")
                    .or_else(|| v.get("prompt"))
                    .and_then(|x| x.as_str())
                    .unwrap_or("")
                    .to_string()
            };
            if !candidate.trim().is_empty() && !is_codex_boilerplate(&candidate) {
                if let Some(first) = candidate.lines().find(|l| !l.trim().is_empty()) {
                    title = first.trim().chars().take(100).collect();
                }
            }
        }
        if payload.get("type").and_then(|t| t.as_str()) == Some("function_call") {
            if let Some(name) = payload.get("name").and_then(|n| n.as_str()) {
                tools.insert(name.to_string());
            }
            if let Some(args_s) = payload.get("arguments").and_then(|a| a.as_str()) {
                if let Ok(args_v) = serde_json::from_str::<Value>(args_s) {
                    for key in ["path", "file_path", "target"] {
                        if let Some(fp) = args_v.get(key).and_then(|x| x.as_str()) {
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
    (
        cwd,
        title,
        model,
        tools.into_iter().take(24).collect(),
        files.into_iter().take(16).collect(),
    )
}

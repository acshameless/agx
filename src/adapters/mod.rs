pub mod claude_code;
pub mod cline;
pub mod codex;
pub mod gemini;
pub mod kiro;

use crate::model::{NormalizedMessage, Session, SyncState};
use crate::store::{load_store, store_key};
use anyhow::Result;
use std::path::Path;

/// Pluggable read-only adapter trait for every supported AI coding agent.
///
/// Design invariant: adapters MUST NEVER mutate or delete an agent's native
/// session files. All enrichment (summaries, tags, favorites, sync staging)
/// lives exclusively under `~/.agx/`.
pub trait AgentAdapter: Send + Sync {
    fn id(&self) -> &'static str;
    fn display_name(&self) -> &'static str;
    fn discover_sessions(&self, host_id: &str, include_noise: bool) -> Result<Vec<Session>>;
    fn parse_messages(&self, path: &Path) -> Result<Vec<NormalizedMessage>>;
    fn resume_command(&self, session_id: &str, cwd: &str) -> Vec<String>;
    fn interactive_launch_command(&self) -> Vec<String>;
}

pub fn builtin_adapters() -> Vec<Box<dyn AgentAdapter>> {
    vec![
        Box::new(claude_code::ClaudeCodeAdapter),
        Box::new(codex::CodexAdapter),
        Box::new(cline::ClineAdapter),
        Box::new(kiro::KiroAdapter),
        Box::new(gemini::GeminiAdapter),
    ]
}

pub fn find_adapter(agent_id: &str) -> Option<Box<dyn AgentAdapter>> {
    builtin_adapters()
        .into_iter()
        .find(|a| a.id().eq_ignore_ascii_case(agent_id))
}

pub fn parse_messages_for_session(session: &Session) -> Vec<NormalizedMessage> {
    let Some(path) = session.messages_path.as_deref() else {
        return Vec::new();
    };
    if let Some(adapter) = find_adapter(&session.agent) {
        if let Ok(msgs) = adapter.parse_messages(path) {
            if !msgs.is_empty() {
                return msgs;
            }
        }
    }
    // Generic fallback for remote or unknown JSON/JSONL formats
    claude_code::ClaudeCodeAdapter
        .parse_messages(path)
        .or_else(|_| cline::ClineAdapter.parse_messages(path))
        .unwrap_or_default()
}

pub fn is_noise_cwd(cwd: &str) -> bool {
    let low = cwd.to_lowercase().replace('\\', "/");
    low.starts_with("/tmp/")
        || low.contains("/temp/")
        || low.contains("cline-autonomy-")
        || low.contains("agx-summarize-tmp")
}

pub fn discover_all_sessions(
    host_id: &str,
    include_noise: bool,
    include_remote: bool,
) -> Vec<Session> {
    let store = load_store();
    let mut all = Vec::new();
    for adapter in builtin_adapters() {
        if let Ok(items) = adapter.discover_sessions(host_id, include_noise) {
            for mut s in items {
                let k = store_key(host_id, &s.agent, &s.id, false);
                if let Some(c) = store.get(&k) {
                    if !c.summary.is_empty() {
                        s.summary = c.summary.clone();
                    }
                    if !c.tags.is_empty() {
                        s.tags = c.tags.clone();
                    }
                    s.favorite = c.favorite;
                    s.shared = c.shared;
                    if !c.touched_files.is_empty() {
                        s.touched_files = c.touched_files.clone();
                    }
                    if !c.used_tools.is_empty() {
                        s.used_tools = c.used_tools.clone();
                    }
                    s.env_fingerprint = c.env_fingerprint.clone();
                    s.lineage = c.lineage.clone();
                    s.sync_state = if s.shared {
                        if c.synced_mtime > 0.0 && s.mtime <= c.synced_mtime + 1.0 {
                            SyncState::Shared
                        } else {
                            SyncState::Dirty
                        }
                    } else {
                        SyncState::Local
                    };
                }
                all.push(s);
            }
        }
    }

    if include_remote {
        let mut remote = crate::sync::load_remote_shared_sessions(host_id, &store);
        all.append(&mut remote);
    }

    all.sort_by(|a, b| {
        b.favorite
            .cmp(&a.favorite)
            .then_with(|| b.updated_at.cmp(&a.updated_at))
    });
    all
}

pub fn heuristic_summary(session: &Session, msgs: &[NormalizedMessage]) -> String {
    let meaningful = msgs
        .iter()
        .filter(|m| m.role == "user" && m.text.trim().len() >= 8)
        .last()
        .or_else(|| msgs.iter().filter(|m| m.role == "user").last());
    let base = meaningful
        .and_then(|m| m.text.lines().find(|l| !l.trim().is_empty()))
        .map(|l| l.trim().chars().take(68).collect::<String>())
        .unwrap_or_else(|| session.raw_title.clone());
    if !session.touched_files.is_empty() {
        let hint = session
            .touched_files
            .iter()
            .take(2)
            .cloned()
            .collect::<Vec<_>>()
            .join(", ");
        if !base.contains(&hint) {
            return format!("{base} [{hint}]");
        }
    }
    base
}

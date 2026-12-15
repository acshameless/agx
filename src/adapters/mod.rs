pub mod claude_code;
pub mod cline;
pub mod codex;
pub mod gemini;
pub mod kiro;

use crate::model::{NormalizedMessage, Session};
use anyhow::Result;
use std::path::Path;

/// Pluggable read-only adapter trait for every supported AI coding agent.
///
/// Design invariant: adapters MUST NEVER mutate or delete an agent's native
/// session files. All enrichment (summaries, tags, favorites, sync staging)
/// lives exclusively under `~/.agent-relay/`.
pub trait AgentAdapter: Send + Sync {
    /// Stable short identifier, e.g. `"claude-code"`, `"codex"`, `"cline"`, `"kiro"`.
    fn id(&self) -> &'static str;

    /// Human-readable display badge shown in the k9s TUI.
    fn display_name(&self) -> &'static str;

    /// Discover all local sessions belonging to this agent (read-only).
    fn discover_sessions(&self, host_id: &str, include_noise: bool) -> Result<Vec<Session>>;

    /// Parse native session storage into normalized messages for preview,
    /// summarization, and indexed `transcript.md` generation.
    fn parse_messages(&self, path: &Path) -> Result<Vec<NormalizedMessage>>;

    /// Build the native interactive resume command for same-agent continuation.
    fn resume_command(&self, session_id: &str, cwd: &str) -> Vec<String>;

    /// Build the interactive launch command when this agent is the *target* of
    /// a Cross-Agent Handoff (no positional prompt arg to avoid headless YOLO mode).
    fn interactive_launch_command(&self) -> Vec<String>;
}

/// Returns all built-in first-class adapters in discovery order.
pub fn builtin_adapters() -> Vec<Box<dyn AgentAdapter>> {
    vec![
        Box::new(claude_code::ClaudeCodeAdapter),
        Box::new(codex::CodexAdapter),
        Box::new(cline::ClineAdapter),
        Box::new(kiro::KiroAdapter),
        Box::new(gemini::GeminiAdapter),
    ]
}

pub fn discover_all_local(host_id: &str, include_noise: bool) -> Vec<Session> {
    let mut all = Vec::new();
    for adapter in builtin_adapters() {
        if let Ok(mut items) = adapter.discover_sessions(host_id, include_noise) {
            all.append(&mut items);
        }
    }
    all.sort_by(|a, b| b.updated_at.cmp(&a.updated_at));
    all
}

use crate::adapters::AgentAdapter;
use crate::model::{NormalizedMessage, Session};
use anyhow::Result;
use std::path::Path;

/// Adapter for Gemini CLI (`~/.gemini/tmp/*/chats/session-*.json`).
pub struct GeminiAdapter;

impl AgentAdapter for GeminiAdapter {
    fn id(&self) -> &'static str {
        "gemini"
    }

    fn display_name(&self) -> &'static str {
        "Gemini"
    }

    fn discover_sessions(&self, _host_id: &str, _include_noise: bool) -> Result<Vec<Session>> {
        // TODO(v0.1.0): Scan ~/.gemini/tmp/*/chats/session-*.json
        Ok(Vec::new())
    }

    fn parse_messages(&self, _path: &Path) -> Result<Vec<NormalizedMessage>> {
        Ok(Vec::new())
    }

    fn resume_command(&self, session_id: &str, _cwd: &str) -> Vec<String> {
        vec!["gemini".into(), "--resume".into(), session_id.into()]
    }

    fn interactive_launch_command(&self) -> Vec<String> {
        vec!["gemini".into()]
    }
}

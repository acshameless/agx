use crate::adapters::AgentAdapter;
use crate::model::{NormalizedMessage, Session};
use anyhow::Result;
use std::path::Path;

/// Adapter for Kiro CLI / Kiro IDE sessions (`~/.kiro/`).
pub struct KiroAdapter;

impl AgentAdapter for KiroAdapter {
    fn id(&self) -> &'static str {
        "kiro"
    }

    fn display_name(&self) -> &'static str {
        "Kiro"
    }

    fn discover_sessions(&self, _host_id: &str, _include_noise: bool) -> Result<Vec<Session>> {
        // TODO(v0.1.0): Scan ~/.kiro/sessions & platform Kiro storage SQLite/JSON
        Ok(Vec::new())
    }

    fn parse_messages(&self, _path: &Path) -> Result<Vec<NormalizedMessage>> {
        Ok(Vec::new())
    }

    fn resume_command(&self, session_id: &str, _cwd: &str) -> Vec<String> {
        vec!["kiro-cli".into(), "chat".into(), "--resume".into(), session_id.into()]
    }

    fn interactive_launch_command(&self) -> Vec<String> {
        vec!["kiro-cli".into(), "chat".into()]
    }
}

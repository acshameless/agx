use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::path::PathBuf;

/// Normalized coding-agent session across Claude Code, Codex, Cline, Kiro, Gemini CLI, etc.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Session {
    pub id: String,
    pub agent: String,        // "claude-code" | "codex" | "cline" | "kiro" | "gemini"
    pub host: String,         // originating host_id
    pub is_remote: bool,
    pub shared: bool,
    pub sync_state: SyncState,
    pub raw_title: String,
    pub summary: String,
    pub tags: Vec<String>,
    pub favorite: bool,
    pub cwd: String,
    pub status: String,       // "idle" | "completed" | "remote" | "saved"
    pub model: String,
    pub updated_at: String,
    pub mtime: f64,
    pub messages_path: Option<PathBuf>,
    pub touched_files: Vec<String>,
    pub used_tools: Vec<String>,
    pub env_fingerprint: Option<EnvFingerprint>,
    pub lineage: Option<Lineage>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum SyncState {
    Local,
    Shared,
    Dirty,
    Remote,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct NormalizedMessage {
    pub role: String,         // "user" | "assistant" | "tool" | "system"
    pub mode: Option<String>, // e.g. "act" | "plan"
    pub text: String,
    pub tools: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct GitInfo {
    pub repo_anchor: String,
    pub repo_rel_cwd: String,
    pub branch: String,
    pub commit: String,
    pub dirty: bool,
    pub dirty_files: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct NamedHash {
    pub scope: String,
    pub sha: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct McpSafeInfo {
    pub enabled: bool,
    pub command: String,
    /// Only environment variable key names; secret values are NEVER collected.
    pub env_keys: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct EnvFingerprint {
    pub host: String,
    pub agent: String,
    pub os: String,
    pub arch: String,
    pub shell: String,
    pub cwd_display: String,
    pub git: GitInfo,
    pub skills: BTreeMap<String, NamedHash>,
    pub rules: BTreeMap<String, NamedHash>,
    pub workflows: BTreeMap<String, NamedHash>,
    pub mcp_servers: BTreeMap<String, McpSafeInfo>,
    pub collected_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct EnvDiff {
    pub critical: Vec<String>,
    pub warn: Vec<String>,
    pub info: Vec<String>,
    pub missing_mcps: Vec<String>,
    pub missing_skills: Vec<String>,
    pub missing_rules: Vec<String>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct Lineage {
    #[serde(default)]
    pub root_session_id: String,
    #[serde(default)]
    pub origin_host: String,
    #[serde(default)]
    pub origin_agent: String,
    #[serde(default)]
    pub branch: String,
    #[serde(default)]
    pub parent: Option<String>,
    #[serde(default)]
    pub fork_turn: Option<usize>,
}

pub const CANONICAL_SCHEMA_VERSION: &str = "1.0.0";

fn default_canonical_schema_version() -> String {
    CANONICAL_SCHEMA_VERSION.to_string()
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
pub struct CanonicalMessage {
    pub turn: usize,
    pub role: String,
    #[serde(default)]
    pub mode: Option<String>,
    #[serde(default)]
    pub text: String,
    #[serde(default)]
    pub tools: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct CanonicalMessagesEnvelope {
    #[serde(default = "default_canonical_schema_version")]
    pub schema_version: String,
    #[serde(default)]
    pub messages: Vec<CanonicalMessage>,
}

impl Default for CanonicalMessagesEnvelope {
    fn default() -> Self {
        Self {
            schema_version: default_canonical_schema_version(),
            messages: Vec::new(),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CanonicalSession {
    #[serde(default = "default_canonical_schema_version")]
    pub schema_version: String,
    pub id: String,
    pub agent: String,
    pub host: String,
    #[serde(default)]
    pub cwd: String,
    #[serde(default)]
    pub model: String,
    #[serde(default)]
    pub status: String,
    #[serde(default)]
    pub raw_title: String,
    #[serde(default)]
    pub summary: String,
    #[serde(default)]
    pub tags: Vec<String>,
    #[serde(default)]
    pub updated_at: String,
    #[serde(default)]
    pub mtime: f64,
    #[serde(default)]
    pub turn_range: Option<[usize; 2]>,
    #[serde(default)]
    pub touched_files: Vec<String>,
    #[serde(default)]
    pub used_tools: Vec<String>,
    #[serde(default)]
    pub decisions: Vec<String>,
    #[serde(default)]
    pub lessons: Vec<String>,
    #[serde(default)]
    pub env_fingerprint: Option<EnvFingerprint>,
    #[serde(default)]
    pub lineage: Option<Lineage>,
    #[serde(default)]
    pub messages: Vec<CanonicalMessage>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
pub struct DistillationOutput {
    #[serde(default)]
    pub summary: String,
    #[serde(default)]
    pub decisions: Vec<String>,
    #[serde(default)]
    pub lessons: Vec<String>,
    #[serde(default)]
    pub tags: Vec<String>,
    #[serde(default)]
    pub root_causes: Vec<String>,
    #[serde(default)]
    pub actions: Vec<String>,
    #[serde(default)]
    pub turn_summaries: Vec<String>,
}

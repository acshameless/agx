use anyhow::Result;
use serde::{Deserialize, Serialize};
use std::fs;
use std::path::PathBuf;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct EmbeddingConfig {
    /// "offline" (default, 100% zero-network) | "ollama" | "openai"
    #[serde(default = "default_embedding_mode")]
    pub mode: String,
    #[serde(default)]
    pub endpoint: String,
    #[serde(default)]
    pub model: String,
    #[serde(default)]
    pub api_key_env: String,
    #[serde(default = "default_embedding_timeout")]
    pub timeout_secs: u64,
}

fn default_embedding_mode() -> String {
    "offline".into()
}

fn default_embedding_timeout() -> u64 {
    10
}

impl Default for EmbeddingConfig {
    fn default() -> Self {
        Self {
            mode: default_embedding_mode(),
            endpoint: String::new(),
            model: String::new(),
            api_key_env: String::new(),
            timeout_secs: default_embedding_timeout(),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DistillerConfig {
    #[serde(default = "default_distiller_mode")]
    pub mode: String, // "offline" | "http"
    #[serde(default)]
    pub endpoint: String,
    #[serde(default)]
    pub model: String,
    #[serde(default)]
    pub api_key_env: String,
    #[serde(default = "default_distiller_timeout")]
    pub timeout_secs: u64,
}

fn default_distiller_mode() -> String {
    "offline".into()
}

fn default_distiller_timeout() -> u64 {
    15
}

impl Default for DistillerConfig {
    fn default() -> Self {
        Self {
            mode: default_distiller_mode(),
            endpoint: String::new(),
            model: String::new(),
            api_key_env: String::new(),
            timeout_secs: default_distiller_timeout(),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AutoSyncRules {
    #[serde(default)]
    pub enabled: bool,
    #[serde(default)]
    pub agents: Vec<String>,
    #[serde(default)]
    pub cwd_prefixes: Vec<String>,
    #[serde(default = "default_min_turns")]
    pub min_turns: usize,
    #[serde(default)]
    pub require_tag: Option<String>,
    #[serde(default)]
    pub auto_share_on_match: bool,
}

fn default_min_turns() -> usize {
    2
}

impl Default for AutoSyncRules {
    fn default() -> Self {
        Self {
            enabled: false,
            agents: Vec::new(),
            cwd_prefixes: Vec::new(),
            min_turns: default_min_turns(),
            require_tag: None,
            auto_share_on_match: false,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct E2eeConfig {
    #[serde(default)]
    pub enabled: bool,
    #[serde(default)]
    pub key_file: String,
    #[serde(default = "default_passphrase_env")]
    pub passphrase_env: String,
}

fn default_passphrase_env() -> String {
    "AGX_E2EE_PASSPHRASE".into()
}

impl Default for E2eeConfig {
    fn default() -> Self {
        Self {
            enabled: false,
            key_file: String::new(),
            passphrase_env: default_passphrase_env(),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AgxConfig {
    /// Active sync backend: "git" | "local" | "s3" (AWS S3, Cloudflare R2, MinIO, etc.)
    #[serde(default = "default_sync_backend")]
    pub sync_backend: String,
    #[serde(default)]
    pub repo: String,
    #[serde(default)]
    pub local_sync_dir: String,
    /// S3-compatible object storage configuration (AWS S3, Cloudflare R2, MinIO, B2, OSS...)
    #[serde(default)]
    pub s3_endpoint: String,
    #[serde(default)]
    pub s3_bucket: String,
    #[serde(default = "default_s3_region")]
    pub s3_region: String,
    #[serde(default)]
    pub s3_prefix: String,
    #[serde(default)]
    pub s3_access_key_id: String,
    #[serde(default)]
    pub s3_secret_access_key: String,
    #[serde(default = "default_host_name")]
    pub host_name: String,
    #[serde(default)]
    pub auto_sync: bool,
    #[serde(default = "default_branch")]
    pub default_branch: String,
    #[serde(default = "default_redact_secrets")]
    pub redact_secrets: bool,
    #[serde(default)]
    pub distiller: DistillerConfig,
    #[serde(default)]
    pub embedding: EmbeddingConfig,
    #[serde(default)]
    pub auto_sync_rules: AutoSyncRules,
    #[serde(default)]
    pub e2ee: E2eeConfig,
}

fn default_sync_backend() -> String {
    "git".into()
}

fn default_s3_region() -> String {
    "auto".into()
}

fn default_host_name() -> String {
    let host = std::env::var("HOSTNAME")
        .or_else(|_| std::env::var("COMPUTERNAME"))
        .unwrap_or_else(|_| "local-host".into());
    sanitize_host_id(&host)
}

fn default_branch() -> String {
    "main".into()
}

fn default_redact_secrets() -> bool {
    true
}

impl Default for AgxConfig {
    fn default() -> Self {
        Self {
            sync_backend: default_sync_backend(),
            repo: String::new(),
            local_sync_dir: String::new(),
            s3_endpoint: String::new(),
            s3_bucket: String::new(),
            s3_region: default_s3_region(),
            s3_prefix: String::new(),
            s3_access_key_id: String::new(),
            s3_secret_access_key: String::new(),
            host_name: default_host_name(),
            auto_sync: false,
            default_branch: default_branch(),
            redact_secrets: default_redact_secrets(),
            distiller: DistillerConfig::default(),
            embedding: EmbeddingConfig::default(),
            auto_sync_rules: AutoSyncRules::default(),
            e2ee: E2eeConfig::default(),
        }
    }
}

impl AgxConfig {
    pub fn active_backend(&self) -> &'static str {
        let b = self.sync_backend.trim().to_lowercase();
        if b == "s3" {
            "s3"
        } else if b == "local" {
            "local"
        } else if b == "git" {
            if !self.repo.trim().is_empty() {
                "git"
            } else if !self.s3_bucket.trim().is_empty() {
                "s3"
            } else if !self.local_sync_dir.trim().is_empty() {
                "local"
            } else {
                "git"
            }
        } else {
            "git"
        }
    }

    pub fn is_local_backend(&self) -> bool {
        self.active_backend() == "local"
    }

    pub fn is_s3_backend(&self) -> bool {
        self.active_backend() == "s3"
    }

    pub fn is_sync_configured(&self) -> bool {
        match self.active_backend() {
            "local" => !self.local_sync_dir.trim().is_empty(),
            "s3" => !self.s3_bucket.trim().is_empty(),
            _ => !self.repo.trim().is_empty(),
        }
    }

    pub fn active_sync_root(&self) -> PathBuf {
        match self.active_backend() {
            "local" if !self.local_sync_dir.trim().is_empty() => {
                expand_tilde(self.local_sync_dir.trim())
            }
            "s3" => s3_cache_dir(),
            _ => sync_repo_dir(),
        }
    }

    pub fn redacted_view(&self) -> Self {
        let mut safe = self.clone();
        if !safe.s3_secret_access_key.is_empty() {
            safe.s3_secret_access_key = "[REDACTED]".into();
        }
        if !safe.s3_access_key_id.is_empty() {
            safe.s3_access_key_id = "[REDACTED]".into();
        }
        if !safe.repo.is_empty() {
            safe.repo = redact_url_userinfo(&safe.repo);
        }
        safe
    }
}

/// Redact embedded credentials (`scheme://user:pass@host` or `scheme://token@host`) from a URL.
pub fn redact_url_userinfo(url: &str) -> String {
    let Some(scheme_end) = url.find("://") else {
        return url.to_string();
    };
    let rest = &url[scheme_end + 3..];
    let authority_end = rest.find('/').unwrap_or(rest.len());
    let authority = &rest[..authority_end];
    let Some(at_pos) = authority.rfind('@') else {
        return url.to_string();
    };
    format!(
        "{}://[REDACTED]@{}",
        &url[..scheme_end],
        &rest[at_pos + 1..]
    )
}

pub fn expand_tilde(raw: &str) -> PathBuf {
    if let Some(rest) = raw.strip_prefix("~/").or_else(|| raw.strip_prefix("~\\")) {
        if let Some(home) = dirs::home_dir() {
            return home.join(rest);
        }
    } else if raw == "~" {
        if let Some(home) = dirs::home_dir() {
            return home;
        }
    }
    PathBuf::from(raw)
}

pub fn agx_dir() -> PathBuf {
    if let Ok(explicit) = std::env::var("AGX_HOME") {
        let trimmed = explicit.trim();
        if !trimmed.is_empty() {
            return PathBuf::from(trimmed);
        }
    }
    dirs::home_dir()
        .unwrap_or_else(|| PathBuf::from("."))
        .join(".agx")
}

/// Native agent data roots that agx MUST NEVER overwrite via `export -o`, `pr -o`, or `distill -o`.
pub fn native_agent_roots() -> Vec<PathBuf> {
    let mut roots = Vec::new();
    let Some(home) = dirs::home_dir() else {
        return roots;
    };
    for rel in [
        ".claude",
        ".codex",
        ".cline",
        ".kiro",
        ".gemini",
        ".hermes",
        ".reasonix",
        ".antigravity",
        ".local/share/opencode",
    ] {
        roots.push(home.join(rel));
    }
    roots
}

/// Fail-closed guard preventing output commands (`export -o`, `pr -o`, `distill -o`) from
/// writing into or overwriting any native agent history directory (including through symlinks).
pub fn assert_safe_output_path(path: &std::path::Path) -> Result<()> {
    let abs = if path.is_absolute() {
        path.to_path_buf()
    } else {
        std::env::current_dir()
            .unwrap_or_else(|_| PathBuf::from("."))
            .join(path)
    };
    // Canonicalize the deepest existing ancestor to resolve symlinks on the parent chain.
    let mut probe = abs.clone();
    let mut suffix_parts: Vec<std::ffi::OsString> = Vec::new();
    while !probe.exists() {
        if let Some(name) = probe.file_name() {
            suffix_parts.push(name.to_os_string());
        } else {
            break;
        }
        if !probe.pop() {
            break;
        }
    }
    let mut resolved = fs::canonicalize(&probe).unwrap_or(probe);
    for part in suffix_parts.into_iter().rev() {
        resolved.push(part);
    }

    for root in native_agent_roots() {
        let root_canon = fs::canonicalize(&root).unwrap_or(root);
        if resolved == root_canon || resolved.starts_with(&root_canon) {
            return Err(anyhow::anyhow!(
                "Refusing to write output inside read-only native agent directory: {}",
                path.display()
            ));
        }
    }
    Ok(())
}

pub fn config_path() -> PathBuf {
    agx_dir().join("config.json")
}

pub fn sync_repo_dir() -> PathBuf {
    agx_dir().join("sync-repo")
}

pub fn s3_cache_dir() -> PathBuf {
    agx_dir().join("s3-cache")
}

pub fn handoffs_dir() -> PathBuf {
    agx_dir().join("handoffs")
}

pub fn index_db_path() -> PathBuf {
    agx_dir().join("index.db")
}

pub fn forks_dir() -> PathBuf {
    agx_dir().join("forks")
}

pub fn adapters_dir() -> PathBuf {
    agx_dir().join("adapters")
}

pub fn hook_queue_dir() -> PathBuf {
    agx_dir().join("hook-queue")
}

pub fn distilled_dir() -> PathBuf {
    agx_dir().join("distilled")
}

pub fn sanitize_host_id(raw: &str) -> String {
    let cleaned: String = raw
        .trim()
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '_' || c == '-' {
                c.to_ascii_lowercase()
            } else {
                '-'
            }
        })
        .collect();
    let trimmed = cleaned.trim_matches('-');
    if trimmed.is_empty() {
        "local-host".into()
    } else {
        trimmed.chars().take(48).collect()
    }
}

pub fn load_config_checked() -> Result<AgxConfig> {
    let path = config_path();
    match fs::read_to_string(&path) {
        Ok(raw) => {
            if raw.trim().is_empty() {
                return Ok(AgxConfig::default());
            }
            serde_json::from_str(&raw).map_err(|e| {
                anyhow::anyhow!(
                    "Refusing to overwrite corrupted config {}: {e}",
                    path.display()
                )
            })
        }
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(AgxConfig::default()),
        Err(e) => Err(anyhow::anyhow!(
            "Failed to read config {}: {e}",
            path.display()
        )),
    }
}

pub fn load_config() -> AgxConfig {
    load_config_checked().unwrap_or_default()
}

pub fn save_config(cfg: &AgxConfig) -> Result<()> {
    use std::io::Write;
    use std::time::{SystemTime, UNIX_EPOCH};

    let path = config_path();
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    let tmp = path.with_extension(format!("json.{}.{}.tmp", std::process::id(), nanos));
    let payload = serde_json::to_string_pretty(cfg)?;
    {
        let mut opts = fs::OpenOptions::new();
        opts.write(true).create_new(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            opts.mode(0o600);
        }
        let mut f = opts.open(&tmp)?;
        f.write_all(payload.as_bytes())?;
        f.sync_all()?;
    }
    if let Err(e) = fs::rename(&tmp, &path) {
        let _ = fs::remove_file(&tmp);
        return Err(e.into());
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_legacy_config_backward_compatibility_and_redaction() {
        let legacy_json = r#"{
            "sync_backend": "s3",
            "repo": "",
            "s3_bucket": "my-bucket",
            "s3_secret_access_key": "super_secret_sk",
            "host_name": "mac-dev",
            "auto_sync": false,
            "default_branch": "main",
            "redact_secrets": true
        }"#;
        let cfg: AgxConfig = serde_json::from_str(legacy_json).unwrap();
        assert_eq!(cfg.distiller.mode, "offline");
        assert_eq!(cfg.distiller.timeout_secs, 15);
        assert!(!cfg.auto_sync_rules.enabled);
        assert_eq!(cfg.auto_sync_rules.min_turns, 2);
        assert!(!cfg.e2ee.enabled);
        assert_eq!(cfg.e2ee.passphrase_env, "AGX_E2EE_PASSPHRASE");

        let safe = cfg.redacted_view();
        assert_eq!(safe.s3_secret_access_key, "[REDACTED]");
        assert_eq!(cfg.s3_secret_access_key, "super_secret_sk");
    }

    #[test]
    fn test_new_path_helpers() {
        let idx = index_db_path();
        assert!(idx.ends_with(".agx/index.db") || idx.ends_with(".agx\\index.db"));
        assert!(forks_dir().ends_with("forks"));
        assert!(adapters_dir().ends_with("adapters"));
        assert!(hook_queue_dir().ends_with("hook-queue"));
        assert!(distilled_dir().ends_with("distilled"));
    }
}

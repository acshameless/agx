use anyhow::Result;
use serde::{Deserialize, Serialize};
use std::fs;
use std::path::PathBuf;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AgxConfig {
    /// Active sync backend: "git" (GitHub/GitLab/Gitea) or "local" (iCloud/Dropbox/OneDrive/Syncthing/NAS/folder)
    #[serde(default = "default_sync_backend")]
    pub sync_backend: String,
    pub repo: String,
    #[serde(default)]
    pub local_sync_dir: String,
    pub host_name: String,
    pub auto_sync: bool,
    pub default_branch: String,
    pub redact_secrets: bool,
}

fn default_sync_backend() -> String {
    "git".into()
}

impl Default for AgxConfig {
    fn default() -> Self {
        let host = std::env::var("HOSTNAME")
            .or_else(|_| std::env::var("COMPUTERNAME"))
            .unwrap_or_else(|_| "local-host".into());
        Self {
            sync_backend: "git".into(),
            repo: String::new(),
            local_sync_dir: String::new(),
            host_name: sanitize_host_id(&host),
            auto_sync: false,
            default_branch: "main".into(),
            redact_secrets: true,
        }
    }
}

impl AgxConfig {
    pub fn is_local_backend(&self) -> bool {
        self.sync_backend.eq_ignore_ascii_case("local")
            || (self.repo.trim().is_empty() && !self.local_sync_dir.trim().is_empty())
    }

    pub fn is_sync_configured(&self) -> bool {
        if self.is_local_backend() {
            !self.local_sync_dir.trim().is_empty()
        } else {
            !self.repo.trim().is_empty()
        }
    }

    pub fn active_sync_root(&self) -> PathBuf {
        if self.is_local_backend() && !self.local_sync_dir.trim().is_empty() {
            expand_tilde(self.local_sync_dir.trim())
        } else {
            sync_repo_dir()
        }
    }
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
    dirs::home_dir()
        .unwrap_or_else(|| PathBuf::from("."))
        .join(".agx")
}

pub fn config_path() -> PathBuf {
    agx_dir().join("config.json")
}

pub fn sync_repo_dir() -> PathBuf {
    agx_dir().join("sync-repo")
}

pub fn handoffs_dir() -> PathBuf {
    agx_dir().join("handoffs")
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

pub fn load_config() -> AgxConfig {
    let path = config_path();
    fs::read_to_string(path)
        .ok()
        .and_then(|s| serde_json::from_str(&s).ok())
        .unwrap_or_default()
}

pub fn save_config(cfg: &AgxConfig) -> Result<()> {
    let path = config_path();
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }
    let tmp = path.with_extension("json.tmp");
    fs::write(&tmp, serde_json::to_string_pretty(cfg)?)?;
    fs::rename(tmp, path)?;
    Ok(())
}

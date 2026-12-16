use anyhow::Result;
use serde::{Deserialize, Serialize};
use std::fs;
use std::path::PathBuf;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AgxConfig {
    /// Active sync backend: "git" | "local" | "s3" (AWS S3, Cloudflare R2, MinIO, etc.)
    #[serde(default = "default_sync_backend")]
    pub sync_backend: String,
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
    pub host_name: String,
    pub auto_sync: bool,
    pub default_branch: String,
    pub redact_secrets: bool,
}

fn default_sync_backend() -> String {
    "git".into()
}

fn default_s3_region() -> String {
    "auto".into()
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
            s3_endpoint: String::new(),
            s3_bucket: String::new(),
            s3_region: "auto".into(),
            s3_prefix: String::new(),
            s3_access_key_id: String::new(),
            s3_secret_access_key: String::new(),
            host_name: sanitize_host_id(&host),
            auto_sync: false,
            default_branch: "main".into(),
            redact_secrets: true,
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

pub fn s3_cache_dir() -> PathBuf {
    agx_dir().join("s3-cache")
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
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = fs::set_permissions(&tmp, fs::Permissions::from_mode(0o600));
    }
    fs::rename(tmp, path)?;
    Ok(())
}

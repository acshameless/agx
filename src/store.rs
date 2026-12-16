use crate::config::agx_dir;
use crate::model::{EnvFingerprint, Lineage};
use anyhow::Result;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::fs;
use std::path::PathBuf;

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct CachedSessionMeta {
    #[serde(default)]
    pub summary: String,
    #[serde(default)]
    pub tags: Vec<String>,
    #[serde(default)]
    pub favorite: bool,
    #[serde(default)]
    pub shared: bool,
    #[serde(default)]
    pub source: String, // "manual" | "llm" | "heuristic"
    #[serde(default)]
    pub cwd: String,
    #[serde(default)]
    pub mtime: f64,
    #[serde(default)]
    pub synced_mtime: f64,
    #[serde(default)]
    pub touched_files: Vec<String>,
    #[serde(default)]
    pub used_tools: Vec<String>,
    #[serde(default)]
    pub env_fingerprint: Option<EnvFingerprint>,
    #[serde(default)]
    pub lineage: Option<Lineage>,
    #[serde(default)]
    pub updated_at: String,
}

pub type SummaryStore = BTreeMap<String, CachedSessionMeta>;

pub fn summaries_path() -> PathBuf {
    agx_dir().join("summaries.json")
}

pub fn load_store() -> SummaryStore {
    let p = summaries_path();
    fs::read_to_string(p)
        .ok()
        .and_then(|s| serde_json::from_str(&s).ok())
        .unwrap_or_default()
}

pub fn save_store(store: &SummaryStore) -> Result<()> {
    let p = summaries_path();
    if let Some(parent) = p.parent() {
        fs::create_dir_all(parent)?;
    }
    let tmp = p.with_extension("json.tmp");
    fs::write(&tmp, serde_json::to_string_pretty(store)?)?;
    fs::rename(tmp, p)?;
    Ok(())
}

pub fn store_key(host: &str, agent: &str, sid: &str, is_remote: bool) -> String {
    if is_remote {
        format!("{host}:{agent}:{sid}")
    } else {
        format!("{agent}:{sid}")
    }
}

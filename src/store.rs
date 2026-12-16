use crate::config::agx_dir;
use crate::model::{EnvFingerprint, Lineage};
use anyhow::{anyhow, Result};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::fs::{self, OpenOptions};
use std::io::{ErrorKind, Write};
use std::path::PathBuf;
use std::thread;
use std::time::{Duration, Instant, SystemTime};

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
    #[serde(default)]
    pub decisions: Vec<String>,
    #[serde(default)]
    pub lessons: Vec<String>,
    #[serde(default)]
    pub distilled_at: String,
    #[serde(default)]
    pub shared_turn_range: Option<[usize; 2]>,
    #[serde(default)]
    pub encrypted: bool,
}

pub type SummaryStore = BTreeMap<String, CachedSessionMeta>;

pub fn summaries_path() -> PathBuf {
    agx_dir().join("summaries.json")
}

pub fn summaries_lock_path() -> PathBuf {
    agx_dir().join("summaries.lock")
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

struct StoreLockGuard(PathBuf);

impl Drop for StoreLockGuard {
    fn drop(&mut self) {
        let _ = fs::remove_file(&self.0);
    }
}

/// Acquire `~/.agx/summaries.lock` with stale-lock recovery (>30s), load `summaries.json`,
/// run `f(&mut store)`, atomically write via `.json.tmp` + `rename`, and release lock on drop.
pub fn update_store<F>(f: F) -> Result<()>
where
    F: FnOnce(&mut SummaryStore),
{
    let lock_path = summaries_lock_path();
    if let Some(parent) = lock_path.parent() {
        fs::create_dir_all(parent)?;
    }

    let stale_after = Duration::from_secs(30);
    let wait_timeout = Duration::from_secs(15);
    let started = Instant::now();
    let mut backoff_ms = 10u64;

    let _guard = loop {
        match OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&lock_path)
        {
            Ok(mut file) => {
                let _ = writeln!(file, "pid={}", std::process::id());
                break StoreLockGuard(lock_path.clone());
            }
            Err(e) if e.kind() == ErrorKind::AlreadyExists => {
                let is_stale = fs::metadata(&lock_path)
                    .and_then(|m| m.modified())
                    .ok()
                    .and_then(|mtime| SystemTime::now().duration_since(mtime).ok())
                    .map(|age| age > stale_after)
                    .unwrap_or(false);
                if is_stale {
                    let _ = fs::remove_file(&lock_path);
                    continue;
                }
                if started.elapsed() >= wait_timeout {
                    return Err(anyhow!(
                        "Timed out waiting for advisory lock {}",
                        lock_path.display()
                    ));
                }
                thread::sleep(Duration::from_millis(backoff_ms));
                backoff_ms = (backoff_ms * 2).min(50);
            }
            Err(e) => return Err(e.into()),
        }
    };

    let mut store = load_store();
    f(&mut store);
    save_store(&store)
}

pub fn store_key(host: &str, agent: &str, sid: &str, is_remote: bool) -> String {
    if is_remote {
        format!("{host}:{agent}:{sid}")
    } else {
        format!("{agent}:{sid}")
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs::File;
    use std::sync::{Arc, Barrier};

    #[test]
    fn test_backward_compat_deserialization() {
        let old_json = r#"{
            "claude-code:cc-1": {
                "summary": "Legacy summary",
                "tags": ["auth"],
                "favorite": true,
                "shared": false
            }
        }"#;
        let parsed: SummaryStore = serde_json::from_str(old_json).unwrap();
        let entry = &parsed["claude-code:cc-1"];
        assert_eq!(entry.summary, "Legacy summary");
        assert!(entry.decisions.is_empty());
        assert!(entry.lessons.is_empty());
        assert!(entry.distilled_at.is_empty());
        assert_eq!(entry.shared_turn_range, None);
        assert!(!entry.encrypted);
    }

    #[test]
    fn test_update_store_concurrent_and_stale_lock() {
        let _guard = crate::ENV_TEST_LOCK.lock().unwrap();
        let old_home = std::env::var("HOME").ok();
        let tmp_home = std::env::temp_dir().join(format!(
            "agx_store_test_{}_{}",
            std::process::id(),
            chrono::Utc::now().timestamp_nanos_opt().unwrap_or(0)
        ));
        fs::create_dir_all(tmp_home.join(".agx")).unwrap();
        std::env::set_var("HOME", &tmp_home);

        let barrier = Arc::new(Barrier::new(4));
        let mut handles = Vec::new();
        for idx in 0..4 {
            let b = Arc::clone(&barrier);
            handles.push(thread::spawn(move || {
                b.wait();
                update_store(|store| {
                    let k = format!("claude-code:s-{idx}");
                    store.insert(
                        k,
                        CachedSessionMeta {
                            summary: format!("summary {idx}"),
                            decisions: vec![format!("decision {idx}")],
                            ..Default::default()
                        },
                    );
                })
                .unwrap();
            }));
        }
        for h in handles {
            h.join().unwrap();
        }

        let loaded = load_store();
        assert_eq!(loaded.len(), 4);
        assert!(!summaries_lock_path().exists());

        // Verify stale lock (>30s old) is automatically recovered
        let stale_file = File::create(summaries_lock_path()).unwrap();
        let old_time = SystemTime::now() - Duration::from_secs(45);
        stale_file.set_modified(old_time).unwrap();
        drop(stale_file);

        update_store(|store| {
            store.insert(
                "codex:stale-recovered".into(),
                CachedSessionMeta {
                    summary: "recovered".into(),
                    ..Default::default()
                },
            );
        })
        .unwrap();
        assert_eq!(load_store()["codex:stale-recovered"].summary, "recovered");
        assert!(!summaries_lock_path().exists());

        if let Some(h) = old_home {
            std::env::set_var("HOME", h);
        }
        let _ = fs::remove_dir_all(&tmp_home);
    }
}

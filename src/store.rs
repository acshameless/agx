use crate::config::agx_dir;
use crate::model::{EnvFingerprint, Lineage};
use anyhow::{anyhow, Result};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::fs::{self, OpenOptions};
use std::io::{ErrorKind, Write};
use std::path::{Path, PathBuf};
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
    pub turn_summaries: Vec<String>,
    #[serde(default)]
    pub distilled_at: String,
    #[serde(default)]
    pub shared_turn_range: Option<[usize; 2]>,
    #[serde(default)]
    pub encrypted: bool,
    #[serde(default)]
    pub sync_revision: u64,
}

pub type SummaryStore = BTreeMap<String, CachedSessionMeta>;

pub fn summaries_path() -> PathBuf {
    agx_dir().join("summaries.json")
}

pub fn summaries_lock_path() -> PathBuf {
    agx_dir().join("summaries.lock")
}

pub fn load_store() -> SummaryStore {
    load_store_checked().unwrap_or_default()
}

pub fn load_store_checked() -> Result<SummaryStore> {
    let p = summaries_path();
    match fs::read_to_string(&p) {
        Ok(raw) => {
            if raw.trim().is_empty() {
                return Ok(SummaryStore::new());
            }
            serde_json::from_str(&raw).map_err(|e| {
                anyhow!(
                    "Refusing to overwrite corrupted summary store {}: {e}",
                    p.display()
                )
            })
        }
        Err(e) if e.kind() == ErrorKind::NotFound => Ok(SummaryStore::new()),
        Err(e) => Err(anyhow!("Failed to read summary store {}: {e}", p.display())),
    }
}

/// Atomically write `bytes` to `path` using a unique PID+nanos temp file, `0600` mode on Unix,
/// `sync_all()`, and atomic rename.
pub fn atomic_write_bytes(path: &Path, bytes: &[u8]) -> Result<()> {
    if let Some(parent) = path.parent() {
        if !parent.as_os_str().is_empty() {
            fs::create_dir_all(parent)?;
        }
    }
    let nanos = SystemTime::now()
        .duration_since(SystemTime::UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    let ext = path
        .extension()
        .and_then(|e| e.to_str())
        .unwrap_or("agx");
    let tmp = path.with_extension(format!("{ext}.{}.{}.tmp", std::process::id(), nanos));
    {
        let mut opts = OpenOptions::new();
        opts.write(true).create_new(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            opts.mode(0o600);
        }
        let mut file = opts.open(&tmp)?;
        if let Err(e) = file.write_all(bytes).and_then(|_| file.sync_all()) {
            drop(file);
            let _ = fs::remove_file(&tmp);
            return Err(e.into());
        }
    }
    if let Err(e) = fs::rename(&tmp, path) {
        let _ = fs::remove_file(&tmp);
        return Err(e.into());
    }
    Ok(())
}

pub fn save_store(store: &SummaryStore) -> Result<()> {
    let p = summaries_path();
    let payload = serde_json::to_string_pretty(store)?;
    atomic_write_bytes(&p, payload.as_bytes())
}

pub struct AdvisoryLock {
    path: PathBuf,
    token: String,
}

impl Drop for AdvisoryLock {
    fn drop(&mut self) {
        if let Ok(raw) = fs::read_to_string(&self.path) {
            if raw.trim() == self.token {
                let _ = fs::remove_file(&self.path);
            }
        }
    }
}

pub fn acquire_advisory_lock(
    lock_path: &Path,
    stale_after: Duration,
    wait_timeout: Duration,
) -> Result<AdvisoryLock> {
    if let Some(parent) = lock_path.parent() {
        fs::create_dir_all(parent)?;
    }
    let started = Instant::now();
    let mut backoff_ms = 10u64;

    loop {
        let nanos = SystemTime::now()
            .duration_since(SystemTime::UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0);
        let token = format!("pid={};ts={}", std::process::id(), nanos);
        match OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(lock_path)
        {
            Ok(mut file) => {
                let _ = writeln!(file, "{token}");
                let _ = file.sync_all();
                return Ok(AdvisoryLock {
                    path: lock_path.to_path_buf(),
                    token,
                });
            }
            Err(e) if e.kind() == ErrorKind::AlreadyExists => {
                let holder_alive = fs::read_to_string(lock_path)
                    .ok()
                    .and_then(|raw| parse_lock_pid(&raw))
                    .map(is_pid_alive)
                    .unwrap_or(false);
                let is_stale = !holder_alive
                    && fs::metadata(lock_path)
                        .and_then(|m| m.modified())
                        .ok()
                        .and_then(|mtime| SystemTime::now().duration_since(mtime).ok())
                        .map(|age| age > stale_after)
                        .unwrap_or(false);
                if is_stale {
                    let stale_claim = lock_path.with_extension(format!(
                        "lock.stale.{}.{}",
                        std::process::id(),
                        nanos
                    ));
                    if fs::rename(lock_path, &stale_claim).is_ok() {
                        let _ = fs::remove_file(&stale_claim);
                    }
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
    }
}

/// Acquire `~/.agx/summaries.lock` with stale-lock recovery (>30s), load `summaries.json`
/// (failing fast on corruption instead of wiping), run `f(&mut store)`, atomically write via
/// unique `0600` temp file + `sync_all` + `rename`, and release lock on drop.
pub fn update_store<F>(f: F) -> Result<()>
where
    F: FnOnce(&mut SummaryStore),
{
    let lock_path = summaries_lock_path();
    let _guard = acquire_advisory_lock(&lock_path, Duration::from_secs(30), Duration::from_secs(15))?;
    let mut store = load_store_checked()?;
    f(&mut store);
    save_store(&store)
}

fn parse_lock_pid(raw: &str) -> Option<u32> {
    let trimmed = raw.trim();
    let rest = trimmed.strip_prefix("pid=")?;
    let num = rest.split(';').next()?;
    num.parse::<u32>().ok()
}

pub fn is_pid_alive(pid: u32) -> bool {
    if pid == 0 {
        return false;
    }
    if pid == std::process::id() {
        return true;
    }
    #[cfg(target_os = "linux")]
    {
        return Path::new(&format!("/proc/{pid}")).exists();
    }
    #[cfg(all(unix, not(target_os = "linux")))]
    {
        return std::process::Command::new("/bin/kill")
            .args(["-0", &pid.to_string()])
            .status()
            .map(|s| s.success())
            .unwrap_or(false);
    }
    #[cfg(not(unix))]
    {
        let _ = pid;
        false
    }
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

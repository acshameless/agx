use crate::adapters::{discover_all_sessions, find_adapter, parse_messages_for_session};
use crate::config::{hook_queue_dir, sanitize_host_id, AgxConfig};
use crate::distill::distill_and_save;
use crate::model::{NormalizedMessage, Session, SyncState};
use crate::store::{load_store, store_key, update_store};
use crate::sync::sync_push;
use anyhow::{anyhow, Context, Result};
use chrono::Utc;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::fs::{self, OpenOptions};
use std::io::{ErrorKind, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

static HOOK_SEQ: AtomicU64 = AtomicU64::new(1);
const WORKER_LOCK_STALE_MS: u64 = 60_000;
const ACTIVITY_LOG_MAX_LINES: usize = 50;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct HookEvent {
    pub id: String,
    pub agent: String,
    pub event: String,
    #[serde(default)]
    pub session_id: String,
    #[serde(default)]
    pub transcript_path: Option<String>,
    #[serde(default)]
    pub cwd: String,
    #[serde(default)]
    pub hints: Vec<String>,
    pub received_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct HookIngestionResult {
    pub event_id: String,
    pub agent: String,
    pub event: String,
    pub queued_path: PathBuf,
    pub worker_spawned: bool,
    pub processed_sync: bool,
    pub summary: Option<String>,
    pub decisions: Vec<String>,
    pub lessons: Vec<String>,
    pub auto_synced: bool,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct HookProcessOutcome {
    pub distilled: bool,
    pub auto_synced: bool,
    pub summary: Option<String>,
    pub decisions: Vec<String>,
    pub lessons: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct WorkerLockInfo {
    pid: u32,
    started_at_ms: u64,
}

struct WorkerLockGuard {
    path: PathBuf,
    pid: u32,
}

impl Drop for WorkerLockGuard {
    fn drop(&mut self) {
        // Only remove the lock file if we still own it (PID matches)
        let owned = fs::read_to_string(&self.path)
            .ok()
            .and_then(|s| serde_json::from_str::<WorkerLockInfo>(&s).ok())
            .map(|info| info.pid == self.pid)
            .unwrap_or(false);
        if owned {
            let _ = fs::remove_file(&self.path);
        }
    }
}

fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}

fn str_field(val: &Value, keys: &[&str]) -> Option<String> {
    for k in keys {
        if let Some(s) = val.get(*k).and_then(|v| v.as_str()) {
            let trimmed = s.trim();
            if !trimmed.is_empty() {
                return Some(trimmed.to_string());
            }
        }
    }
    None
}

/// Normalize Claude Code (`Stop`/`SessionEnd`), Cline (`TaskComplete`), or Codex (`stop`/`notify`)
/// hook JSON payloads into a uniform `HookEvent`. Strictly read-only.
pub fn normalize_hook_payload(
    kind: &str,
    action: Option<&str>,
    raw_json: Option<&str>,
    session_hint: Option<&str>,
    cwd_hint: Option<&str>,
) -> Result<HookEvent> {
    let val: Value = match raw_json {
        Some(raw) if !raw.trim().is_empty() => {
            serde_json::from_str(raw.trim()).context("Invalid hook JSON payload")?
        }
        _ => serde_json::json!({}),
    };

    let kind_norm = kind.trim().to_ascii_lowercase();
    let action_norm = action.unwrap_or("").trim().to_ascii_lowercase();

    let (agent, default_event) = match kind_norm.as_str() {
        "claude-code" | "claude" => {
            let ev = match action_norm.as_str() {
                "session-end" | "sessionend" => "SessionEnd",
                "" | "stop" => "Stop",
                other => {
                    return Err(anyhow!(
                        "Unsupported claude-code hook action `{other}` (expected `stop` or `session-end`)"
                    ))
                }
            };
            ("claude-code".to_string(), ev.to_string())
        }
        "cline" => {
            let ev = match action_norm.as_str() {
                "" | "task-complete" | "taskcomplete" => "TaskComplete",
                other => {
                    return Err(anyhow!(
                        "Unsupported cline hook action `{other}` (expected `task-complete`)"
                    ))
                }
            };
            ("cline".to_string(), ev.to_string())
        }
        "codex" => {
            let ev = match action_norm.as_str() {
                "" | "stop" => "stop",
                "notify" => "notify",
                other => {
                    return Err(anyhow!(
                        "Unsupported codex hook action `{other}` (expected `stop` or `notify`)"
                    ))
                }
            };
            ("codex".to_string(), ev.to_string())
        }
        other => {
            return Err(anyhow!(
                "Unsupported hook kind `{other}` (supported: claude-code, cline, codex, pre-handoff, worker, snippet, status)"
            ));
        }
    };

    let event_name =
        str_field(&val, &["hook_event_name", "event", "type"]).unwrap_or(default_event);

    let transcript_path = str_field(&val, &["transcript_path", "transcriptPath"]);

    let mut session_id = match agent.as_str() {
        "claude-code" => str_field(&val, &["session_id", "sessionId"]),
        "cline" => str_field(&val, &["taskId", "sessionId", "session_id", "task_id"]),
        "codex" => str_field(&val, &["thread-id", "thread_id", "session_id", "sessionId"]),
        _ => None,
    }
    .unwrap_or_default();

    if session_id.is_empty() {
        if let Some(hint) = session_hint.filter(|s| !s.trim().is_empty()) {
            session_id = hint.trim().to_string();
        } else if let Some(ref tp) = transcript_path {
            if let Some(stem) = Path::new(tp).file_stem().and_then(|s| s.to_str()) {
                session_id = stem.to_string();
            }
        }
    }

    let mut cwd = str_field(&val, &["cwd", "workspaceRoot", "workspace_root"]).unwrap_or_default();
    if cwd.is_empty() {
        if let Some(arr) = val.get("workspaceRoots").and_then(|v| v.as_array()) {
            if let Some(first) = arr.iter().find_map(|v| v.as_str()) {
                cwd = first.trim().to_string();
            }
        } else if let Some(s) = val.get("workspaceRoots").and_then(|v| v.as_str()) {
            cwd = s.trim().to_string();
        }
    }
    if cwd.is_empty() {
        if let Some(hint) = cwd_hint.filter(|s| !s.trim().is_empty()) {
            cwd = hint.trim().to_string();
        }
    }

    let mut hints = Vec::new();
    if let Some(inp) = val
        .get("input-messages")
        .or_else(|| val.get("input_messages"))
    {
        match inp {
            Value::Array(arr) => {
                for item in arr {
                    if let Some(s) = item.as_str() {
                        if !s.trim().is_empty() {
                            hints.push(format!("user: {}", s.trim()));
                        }
                    } else if let Some(txt) = item
                        .get("text")
                        .or_else(|| item.get("content"))
                        .and_then(|v| v.as_str())
                    {
                        if !txt.trim().is_empty() {
                            hints.push(format!("user: {}", txt.trim()));
                        }
                    }
                }
            }
            Value::String(s) if !s.trim().is_empty() => {
                hints.push(format!("user: {}", s.trim()));
            }
            _ => {}
        }
    }
    if let Some(last_msg) = str_field(
        &val,
        &[
            "last-assistant-message",
            "last_assistant_message",
            "message",
        ],
    ) {
        hints.push(format!("assistant: {last_msg}"));
    }

    let ts = now_ms();
    let seq = HOOK_SEQ.fetch_add(1, Ordering::Relaxed);
    let id = format!("{ts:013}-{seq:04}-{}", std::process::id());

    Ok(HookEvent {
        id,
        agent,
        event: event_name,
        session_id,
        transcript_path,
        cwd,
        hints,
        received_at: Utc::now().to_rfc3339(),
    })
}

/// Atomically enqueue a normalized `HookEvent` into `~/.agx/hook-queue/`.
pub fn enqueue_hook_event(event: &HookEvent) -> Result<PathBuf> {
    let queue_dir = hook_queue_dir();
    fs::create_dir_all(&queue_dir)?;
    let safe_id: String = event
        .id
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '-' || c == '_' {
                c
            } else {
                '_'
            }
        })
        .collect();
    let final_path = queue_dir.join(format!("{safe_id}.json"));
    let content = serde_json::to_string_pretty(event)? + "\n";
    crate::store::atomic_write_bytes(&final_path, content.as_bytes())?;
    Ok(final_path)
}

pub fn resolve_worker_binary() -> String {
    if let Ok(explicit) = std::env::var("AGX_BIN") {
        let trimmed = explicit.trim();
        if !trimmed.is_empty() {
            return trimmed.to_string();
        }
    }
    if let Ok(exe) = std::env::current_exe() {
        let parent_is_deps = exe
            .parent()
            .and_then(|p| p.file_name())
            .and_then(|n| n.to_str())
            == Some("deps");
        let stem_ok = exe
            .file_stem()
            .and_then(|s| s.to_str())
            .map(|s| s.to_ascii_lowercase().starts_with("agx"))
            .unwrap_or(false);
        if !parent_is_deps && stem_ok {
            return exe.to_string_lossy().into_owned();
        }
    }
    "agx".to_string()
}

fn is_pid_alive(pid: u32) -> bool {
    crate::store::is_pid_alive(pid)
}

fn is_lock_held_by_live_worker(queue_dir: &Path) -> bool {
    let lock_path = queue_dir.join(".worker.lock");
    let Ok(raw) = fs::read_to_string(&lock_path) else {
        return false;
    };
    let Ok(info) = serde_json::from_str::<WorkerLockInfo>(&raw) else {
        return false;
    };
    let age_ms = now_ms().saturating_sub(info.started_at_ms);
    if age_ms > WORKER_LOCK_STALE_MS {
        return false;
    }
    is_pid_alive(info.pid)
}

fn try_acquire_worker_lock(queue_dir: &Path) -> Result<Option<WorkerLockGuard>> {
    let lock_path = queue_dir.join(".worker.lock");
    for attempt in 0..2 {
        match OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&lock_path)
        {
            Ok(mut file) => {
                let pid = std::process::id();
                let info = WorkerLockInfo {
                    pid,
                    started_at_ms: now_ms(),
                };
                let _ = writeln!(file, "{}", serde_json::to_string(&info)?);
                let _ = file.sync_all();
                return Ok(Some(WorkerLockGuard {
                    path: lock_path,
                    pid,
                }));
            }
            Err(e) if e.kind() == ErrorKind::AlreadyExists => {
                if attempt == 0 {
                    let stale = match fs::read_to_string(&lock_path)
                        .ok()
                        .and_then(|s| serde_json::from_str::<WorkerLockInfo>(&s).ok())
                    {
                        Some(info) => {
                            let age_ms = now_ms().saturating_sub(info.started_at_ms);
                            age_ms > WORKER_LOCK_STALE_MS
                                || (!is_pid_alive(info.pid) && age_ms > 2_000)
                        }
                        None => fs::metadata(&lock_path)
                            .and_then(|m| m.modified())
                            .ok()
                            .and_then(|t| SystemTime::now().duration_since(t).ok())
                            .map(|d| d.as_millis() as u64 > WORKER_LOCK_STALE_MS)
                            .unwrap_or(false),
                    };
                    if stale {
                        // Atomic rename prevents racing workers from unlinking a freshly acquired lock
                        let claim = queue_dir.join(format!(
                            ".worker.lock.stale.{}.{}",
                            std::process::id(),
                            now_ms()
                        ));
                        if fs::rename(&lock_path, &claim).is_ok() {
                            let _ = fs::remove_file(&claim);
                        }
                        continue;
                    }
                }
                return Ok(None);
            }
            Err(e) => return Err(e.into()),
        }
    }
    Ok(None)
}

/// Spawn detached `<bin> hook worker run` if `.worker.lock` is not held by a live worker.
pub fn spawn_detached_worker() -> Result<bool> {
    let queue_dir = hook_queue_dir();
    fs::create_dir_all(&queue_dir)?;
    if is_lock_held_by_live_worker(&queue_dir) {
        return Ok(false);
    }
    let bin = resolve_worker_binary();
    let mut cmd = Command::new(&bin);
    cmd.args(["hook", "worker", "run"])
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());

    #[cfg(unix)]
    {
        use std::os::unix::process::CommandExt;
        cmd.process_group(0);
    }

    match cmd.spawn() {
        Ok(_child) => Ok(true),
        Err(e) if e.kind() == ErrorKind::NotFound => {
            eprintln!("[agx hook] worker binary `{bin}` not found; event left queued");
            Ok(false)
        }
        Err(e) => Err(e).with_context(|| format!("Failed to spawn hook worker `{bin}`")),
    }
}

fn list_queued_json_files(queue_dir: &Path) -> Vec<PathBuf> {
    let Ok(entries) = fs::read_dir(queue_dir) else {
        return Vec::new();
    };
    let mut files: Vec<PathBuf> = entries
        .flatten()
        .map(|e| e.path())
        .filter(|p| {
            p.is_file()
                && p.file_name()
                    .and_then(|n| n.to_str())
                    .map(|n| !n.starts_with('.') && n.ends_with(".json"))
                    .unwrap_or(false)
        })
        .collect();
    files.sort();
    files
}

fn move_to_deadletter(queue_dir: &Path, path: &Path) {
    let dead_dir = queue_dir.join("deadletter");
    if fs::create_dir_all(&dead_dir).is_ok() {
        if let Some(fname) = path.file_name() {
            if fs::rename(path, dead_dir.join(fname)).is_ok() {}
        }
    }
    // Fail-closed: if moving to deadletter fails, preserve the source event instead of deleting it.
}

fn append_activity_log(queue_dir: &Path, line: &str) {
    let log_path = queue_dir.join("activity.log");
    let mut lines: Vec<String> = fs::read_to_string(&log_path)
        .map(|s| s.lines().map(String::from).collect())
        .unwrap_or_default();
    lines.push(line.to_string());
    if lines.len() > ACTIVITY_LOG_MAX_LINES {
        let start = lines.len() - ACTIVITY_LOG_MAX_LINES;
        lines = lines[start..].to_vec();
    }
    let payload = lines.join("\n") + "\n";
    let _ = crate::store::atomic_write_bytes(&log_path, payload.as_bytes());
}

fn resolve_session_and_messages(
    event: &HookEvent,
    host_id: &str,
) -> Option<(Session, Vec<NormalizedMessage>)> {
    let discovered = discover_all_sessions(host_id, true, false);

    // 1. Match by transcript_path if provided
    if let Some(ref tp) = event.transcript_path {
        let tp_path = Path::new(tp);
        if let Some(found) = discovered.iter().find(|s| {
            s.agent.eq_ignore_ascii_case(&event.agent)
                && s.messages_path
                    .as_deref()
                    .map(|p| p == tp_path)
                    .unwrap_or(false)
        }) {
            let msgs = parse_messages_for_session(found);
            return Some((found.clone(), msgs));
        }
    }

    // 2. Match by agent + session_id
    if !event.session_id.is_empty() {
        if let Some(found) = discovered
            .iter()
            .find(|s| s.agent.eq_ignore_ascii_case(&event.agent) && s.id == event.session_id)
        {
            let msgs = parse_messages_for_session(found);
            return Some((found.clone(), msgs));
        }
    }

    // 3. Direct read-only parse of transcript_path if regular non-symlink file exists
    if let Some(ref tp) = event.transcript_path {
        let tp_path = Path::new(tp);
        let parent_not_symlink = tp_path
            .parent()
            .and_then(|p| fs::symlink_metadata(p).ok())
            .map(|m| !m.file_type().is_symlink())
            .unwrap_or(false);
        let is_safe_file = parent_not_symlink
            && fs::symlink_metadata(tp_path)
                .map(|m| !m.file_type().is_symlink() && m.file_type().is_file())
                .unwrap_or(false);
        if is_safe_file {
            let sid = if !event.session_id.is_empty() {
                event.session_id.clone()
            } else {
                tp_path
                    .file_stem()
                    .and_then(|s| s.to_str())
                    .unwrap_or("hook-session")
                    .to_string()
            };
            let mut msgs = if let Some(adapter) = find_adapter(&event.agent) {
                adapter.parse_messages(tp_path).unwrap_or_default()
            } else {
                Vec::new()
            };
            if msgs.is_empty() {
                let dummy = Session {
                    id: sid.clone(),
                    agent: event.agent.clone(),
                    host: host_id.to_string(),
                    is_remote: false,
                    shared: false,
                    sync_state: SyncState::Local,
                    raw_title: format!("{} session ({sid})", event.agent),
                    summary: String::new(),
                    tags: Vec::new(),
                    favorite: false,
                    cwd: event.cwd.clone(),
                    status: "completed".into(),
                    model: String::new(),
                    updated_at: Utc::now().to_rfc3339(),
                    mtime: Utc::now().timestamp() as f64,
                    messages_path: Some(tp_path.to_path_buf()),
                    touched_files: Vec::new(),
                    used_tools: Vec::new(),
                    env_fingerprint: None,
                    lineage: None,
                };
                msgs = parse_messages_for_session(&dummy);
            }
            let raw_title = msgs
                .iter()
                .find(|m| m.role == "user" && !m.text.trim().is_empty())
                .and_then(|m| m.text.lines().next())
                .map(|l| l.trim().chars().take(100).collect())
                .unwrap_or_else(|| format!("{} session ({sid})", event.agent));
            let session = Session {
                id: sid,
                agent: event.agent.clone(),
                host: host_id.to_string(),
                is_remote: false,
                shared: false,
                sync_state: SyncState::Local,
                raw_title,
                summary: String::new(),
                tags: Vec::new(),
                favorite: false,
                cwd: event.cwd.clone(),
                status: "completed".into(),
                model: String::new(),
                updated_at: Utc::now().to_rfc3339(),
                mtime: Utc::now().timestamp() as f64,
                messages_path: Some(tp_path.to_path_buf()),
                touched_files: Vec::new(),
                used_tools: Vec::new(),
                env_fingerprint: None,
                lineage: None,
            };
            return Some((session, msgs));
        }
    }

    // 4. Match by agent + cwd (most recent) ONLY when no explicit session_id was provided.
    // Fail-closed: if the hook named a specific session_id that was not found, never guess another session.
    if event.session_id.is_empty() && !event.cwd.is_empty() {
        let mut by_cwd: Vec<&Session> = discovered
            .iter()
            .filter(|s| s.agent.eq_ignore_ascii_case(&event.agent) && s.cwd == event.cwd)
            .collect();
        by_cwd.sort_by(|a, b| {
            b.mtime
                .partial_cmp(&a.mtime)
                .unwrap_or(std::cmp::Ordering::Equal)
        });
        if let Some(found) = by_cwd.first() {
            let msgs = parse_messages_for_session(found);
            return Some(((*found).clone(), msgs));
        }
    }

    // 5. Fallback for Codex notify payloads that carry hints without a session file
    if !event.hints.is_empty() {
        let sid = if event.session_id.is_empty() {
            event.id.clone()
        } else {
            event.session_id.clone()
        };
        let msgs: Vec<NormalizedMessage> = event
            .hints
            .iter()
            .map(|h| {
                if let Some(rest) = h.strip_prefix("user: ") {
                    NormalizedMessage {
                        role: "user".into(),
                        mode: None,
                        text: rest.to_string(),
                        tools: Vec::new(),
                    }
                } else if let Some(rest) = h.strip_prefix("assistant: ") {
                    NormalizedMessage {
                        role: "assistant".into(),
                        mode: None,
                        text: rest.to_string(),
                        tools: Vec::new(),
                    }
                } else {
                    NormalizedMessage {
                        role: "assistant".into(),
                        mode: None,
                        text: h.clone(),
                        tools: Vec::new(),
                    }
                }
            })
            .collect();
        let raw_title = msgs
            .iter()
            .find(|m| m.role == "user" && !m.text.trim().is_empty())
            .and_then(|m| m.text.lines().next())
            .map(|l| l.trim().chars().take(100).collect())
            .unwrap_or_else(|| format!("{} session ({sid})", event.agent));
        let session = Session {
            id: sid,
            agent: event.agent.clone(),
            host: host_id.to_string(),
            is_remote: false,
            shared: false,
            sync_state: SyncState::Local,
            raw_title,
            summary: String::new(),
            tags: Vec::new(),
            favorite: false,
            cwd: event.cwd.clone(),
            status: "completed".into(),
            model: String::new(),
            updated_at: Utc::now().to_rfc3339(),
            mtime: Utc::now().timestamp() as f64,
            messages_path: None,
            touched_files: Vec::new(),
            used_tools: Vec::new(),
            env_fingerprint: None,
            lineage: None,
        };
        return Some((session, msgs));
    }

    None
}

fn path_has_prefix(cwd: &str, prefix: &str) -> bool {
    let scwd = cwd.trim().replace('\\', "/");
    let pref = prefix.trim().replace('\\', "/");
    if scwd.is_empty() || pref.is_empty() {
        return false;
    }
    let scwd_norm = scwd.trim_end_matches('/');
    let pref_norm = pref.trim_end_matches('/');
    if pref_norm.is_empty() {
        // Root "/" prefix
        return scwd.starts_with('/');
    }
    if scwd_norm == pref_norm {
        return true;
    }
    scwd_norm
        .strip_prefix(pref_norm)
        .map(|rest| rest.starts_with('/'))
        .unwrap_or(false)
}

/// Evaluate rule-based auto-sync eligibility for a session.
pub fn should_auto_sync(cfg: &AgxConfig, session: &Session, turn_count: usize) -> bool {
    if session.is_remote || !cfg.is_sync_configured() {
        return false;
    }
    if !cfg.auto_sync && !cfg.auto_sync_rules.enabled {
        return false;
    }

    let rules = &cfg.auto_sync_rules;
    if rules.enabled {
        if turn_count < rules.min_turns {
            return false;
        }
        if !rules.agents.is_empty()
            && !rules
                .agents
                .iter()
                .any(|a| a.trim().eq_ignore_ascii_case(&session.agent))
        {
            return false;
        }
        if !rules.cwd_prefixes.is_empty() {
            let matched_prefix = rules
                .cwd_prefixes
                .iter()
                .any(|pref| path_has_prefix(&session.cwd, pref));
            if !matched_prefix {
                return false;
            }
        }
        if let Some(ref req_tag) = rules.require_tag {
            let rt = req_tag.trim();
            if !rt.is_empty() && !session.tags.iter().any(|t| t.eq_ignore_ascii_case(rt)) {
                return false;
            }
        }
        session.shared || rules.auto_share_on_match
    } else {
        // Legacy `auto_sync = true` without explicit rules: only push already-shared sessions
        session.shared
    }
}

/// Process a single normalized `HookEvent`:
/// 1. Resolve session strictly read-only
/// 2. Distill summary, Decisions, Lessons, and tags offline-first (or configured HTTP endpoint)
/// 3. Evaluate rule-based auto-sync and push if matched
pub fn process_hook_event(cfg: &AgxConfig, event: &HookEvent) -> Result<HookProcessOutcome> {
    let host_id = sanitize_host_id(&cfg.host_name);
    let Some((mut session, msgs)) = resolve_session_and_messages(event, &host_id) else {
        return Ok(HookProcessOutcome::default());
    };

    let distilled = distill_and_save(cfg, &session, &msgs, &host_id)?;

    // Reload shared & merged tags from store
    let store = load_store();
    let skey = store_key(&host_id, &session.agent, &session.id, false);
    session.summary = distilled.summary.clone();
    if let Some(entry) = store.get(&skey) {
        session.shared = entry.shared;
        session.tags = entry.tags.clone();
    } else {
        session.tags = distilled.tags.clone();
    }

    let mut auto_synced = false;
    if should_auto_sync(cfg, &session, msgs.len()) {
        if !session.shared && cfg.auto_sync_rules.auto_share_on_match {
            update_store(|st| {
                let entry = st.entry(skey.clone()).or_default();
                entry.shared = true;
                entry.cwd = session.cwd.clone();
                entry.mtime = session.mtime;
                entry.updated_at = Utc::now().to_rfc3339();
            })?;
            session.shared = true;
        }

        let mut all_sessions = discover_all_sessions(&host_id, false, false);
        if !all_sessions
            .iter()
            .any(|x| x.agent == session.agent && x.id == session.id)
        {
            all_sessions.push(session.clone());
        }
        sync_push(cfg, &all_sessions, false)?;
        auto_synced = true;
    }

    let queue_dir = hook_queue_dir();
    append_activity_log(
        &queue_dir,
        &format!(
            "{} | {}:{} ({}) | turns={} | auto_synced={}",
            Utc::now().to_rfc3339(),
            event.agent,
            session.id,
            event.event,
            msgs.len(),
            auto_synced
        ),
    );

    Ok(HookProcessOutcome {
        distilled: true,
        auto_synced,
        summary: Some(distilled.summary),
        decisions: distilled.decisions,
        lessons: distilled.lessons,
    })
}

fn drain_queue_once(cfg: &AgxConfig, queue_dir: &Path) -> Result<usize> {
    let mut processed = 0usize;
    let mut attempted = std::collections::HashSet::new();
    loop {
        let files: Vec<PathBuf> = list_queued_json_files(queue_dir)
            .into_iter()
            .filter(|p| !attempted.contains(p))
            .collect();
        if files.is_empty() {
            break;
        }
        for path in files {
            attempted.insert(path.clone());
            let Ok(raw) = fs::read_to_string(&path) else {
                move_to_deadletter(queue_dir, &path);
                continue;
            };
            let Ok(event) = serde_json::from_str::<HookEvent>(&raw) else {
                move_to_deadletter(queue_dir, &path);
                continue;
            };
            match process_hook_event(cfg, &event) {
                Err(e) => {
                    eprintln!(
                        "[agx hook worker] failed processing {}: {e}",
                        path.display()
                    );
                    move_to_deadletter(queue_dir, &path);
                    continue;
                }
                Ok(outcome) if !outcome.distilled => {
                    eprintln!(
                        "[agx hook worker] unresolved session for {} (agent={}, sid={}); moving to deadletter",
                        path.display(),
                        event.agent,
                        event.session_id
                    );
                    move_to_deadletter(queue_dir, &path);
                    continue;
                }
                Ok(_) => {}
            }
            let _ = fs::remove_file(&path);
            processed += 1;
        }
    }
    Ok(processed)
}

/// Drain `~/.agx/hook-queue/` under portable `.worker.lock` with post-unlock re-check
/// so concurrent hook producers never suffer lost wakeups.
pub fn run_hook_worker(cfg: &AgxConfig) -> Result<usize> {
    let queue_dir = hook_queue_dir();
    fs::create_dir_all(&queue_dir)?;
    let mut total_processed = 0usize;

    loop {
        let Some(guard) = try_acquire_worker_lock(&queue_dir)? else {
            break;
        };
        let processed = drain_queue_once(cfg, &queue_dir)?;
        total_processed += processed;
        drop(guard);

        if list_queued_json_files(&queue_dir).is_empty() {
            break;
        }
    }
    Ok(total_processed)
}

/// Handle a lifecycle hook invocation from CLI (`agx hook <kind> <action>`).
pub fn handle_hook_invocation(
    cfg: &AgxConfig,
    kind: &str,
    action: Option<&str>,
    raw_json: Option<&str>,
    sync: bool,
    session_hint: Option<&str>,
    cwd_hint: Option<&str>,
) -> Result<HookIngestionResult> {
    let event = normalize_hook_payload(kind, action, raw_json, session_hint, cwd_hint)?;

    if sync {
        // Process directly without enqueueing to hook-queue/ so a background worker
        // cannot race and double-process the same event.
        let outcome = process_hook_event(cfg, &event)?;
        return Ok(HookIngestionResult {
            event_id: event.id,
            agent: event.agent,
            event: event.event,
            queued_path: hook_queue_dir(),
            worker_spawned: false,
            processed_sync: true,
            summary: outcome.summary,
            decisions: outcome.decisions,
            lessons: outcome.lessons,
            auto_synced: outcome.auto_synced,
        });
    }

    let queued_path = enqueue_hook_event(&event)?;

    let worker_spawned = spawn_detached_worker()?;
    Ok(HookIngestionResult {
        event_id: event.id,
        agent: event.agent,
        event: event.event,
        queued_path,
        worker_spawned,
        processed_sync: false,
        summary: None,
        decisions: Vec::new(),
        lessons: Vec::new(),
        auto_synced: false,
    })
}

/// Return copy-pasteable hook configuration JSON for `claude-code`, `cline`, or `codex`.
/// Strictly read-only: never modifies native agent configuration directories.
pub fn hook_snippet(agent: &str) -> Result<String> {
    match agent.trim().to_ascii_lowercase().as_str() {
        "claude-code" | "claude" => {
            let val = serde_json::json!({
                "hooks": {
                    "Stop": [
                        {
                            "hooks": [
                                {
                                    "type": "command",
                                    "command": "agx hook claude-code stop"
                                }
                            ]
                        }
                    ],
                    "SessionEnd": [
                        {
                            "hooks": [
                                {
                                    "type": "command",
                                    "command": "agx hook claude-code session-end"
                                }
                            ]
                        }
                    ]
                }
            });
            Ok(serde_json::to_string_pretty(&val)?)
        }
        "cline" => {
            let val = serde_json::json!({
                "hooks": {
                    "TaskComplete": "agx hook cline task-complete"
                }
            });
            Ok(serde_json::to_string_pretty(&val)?)
        }
        "codex" => {
            let val = serde_json::json!({
                "notify": ["agx", "hook", "codex", "notify"]
            });
            Ok(serde_json::to_string_pretty(&val)?)
        }
        other => Err(anyhow!(
            "Unsupported agent `{other}` for hook snippet (choose: claude-code, cline, codex)"
        )),
    }
}

/// Render human-readable hook queue, distiller, auto-sync rules, and recent activity status.
pub fn hook_status(cfg: &AgxConfig) -> Result<String> {
    let queue_dir = hook_queue_dir();
    let queued = list_queued_json_files(&queue_dir).len();
    let deadletter_count = list_queued_json_files(&queue_dir.join("deadletter")).len();
    let worker_active = is_lock_held_by_live_worker(&queue_dir);

    let mut out = String::new();
    out.push_str(&format!("Queue Dir:       {}\n", queue_dir.display()));
    out.push_str(&format!("Queued Events:   {queued}\n"));
    out.push_str(&format!("Deadletter:      {deadletter_count}\n"));
    out.push_str(&format!("Worker Active:   {worker_active}\n"));
    out.push_str(&format!(
        "Distiller Mode:  {} (endpoint: {})\n",
        cfg.distiller.mode,
        if cfg.distiller.endpoint.trim().is_empty() {
            "(none)"
        } else {
            cfg.distiller.endpoint.trim()
        }
    ));
    out.push_str(&format!(
        "Auto-Sync Rules: enabled={}, min_turns={}, auto_share_on_match={}, agents={:?}\n",
        cfg.auto_sync_rules.enabled,
        cfg.auto_sync_rules.min_turns,
        cfg.auto_sync_rules.auto_share_on_match,
        cfg.auto_sync_rules.agents
    ));

    let activity_path = queue_dir.join("activity.log");
    if let Ok(raw) = fs::read_to_string(&activity_path) {
        let recent: Vec<&str> = raw.lines().rev().take(5).collect();
        if !recent.is_empty() {
            out.push_str("Recent Activity:\n");
            for line in recent.into_iter().rev() {
                out.push_str(&format!("  {line}\n"));
            }
        }
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::{save_config, AutoSyncRules, DistillerConfig};

    fn make_temp_dir(name: &str) -> PathBuf {
        let p = std::env::temp_dir().join(format!(
            "agx_hooks_unit_{}_{}_{}",
            name,
            std::process::id(),
            Utc::now().timestamp_nanos_opt().unwrap_or(0)
        ));
        let _ = fs::remove_dir_all(&p);
        fs::create_dir_all(&p).unwrap();
        p
    }

    #[test]
    fn test_normalize_claude_cline_codex_payloads() {
        let cc = normalize_hook_payload(
            "claude-code",
            Some("stop"),
            Some(r#"{"session_id":"cc-9","transcript_path":"/tmp/cc-9.jsonl","cwd":"/repo/app","hook_event_name":"Stop"}"#),
            None,
            None,
        )
        .unwrap();
        assert_eq!(cc.agent, "claude-code");
        assert_eq!(cc.event, "Stop");
        assert_eq!(cc.session_id, "cc-9");
        assert_eq!(cc.transcript_path.as_deref(), Some("/tmp/cc-9.jsonl"));
        assert_eq!(cc.cwd, "/repo/app");

        let cline = normalize_hook_payload(
            "cline",
            Some("task-complete"),
            Some(r#"{"taskId":"cl-42","workspaceRoots":["/work/proj"],"hook_event_name":"TaskComplete"}"#),
            None,
            None,
        )
        .unwrap();
        assert_eq!(cline.agent, "cline");
        assert_eq!(cline.event, "TaskComplete");
        assert_eq!(cline.session_id, "cl-42");
        assert_eq!(cline.cwd, "/work/proj");

        let codex = normalize_hook_payload(
            "codex",
            Some("notify"),
            Some(r#"{"thread-id":"cx-7","cwd":"/work/rs","input-messages":["Fix build"],"last-assistant-message":"Decided to use WAL mode. Fixed by adding pragma."}"#),
            None,
            None,
        )
        .unwrap();
        assert_eq!(codex.agent, "codex");
        assert_eq!(codex.event, "notify");
        assert_eq!(codex.session_id, "cx-7");
        assert_eq!(codex.hints.len(), 2);
    }

    #[test]
    fn test_hook_queue_deadletter_stale_lock_and_auto_sync() {
        let _guard = crate::ENV_TEST_LOCK.lock().unwrap();
        let old_home = std::env::var("HOME").ok();
        let home = make_temp_dir("home");
        let sync_dir = make_temp_dir("sync");
        std::env::set_var("HOME", &home);

        // Seed read-only Claude Code session
        let cc_dir = home.join(".claude/projects/demo");
        fs::create_dir_all(&cc_dir).unwrap();
        let transcript = cc_dir.join("cc-hook-1.jsonl");
        let cc_content = format!(
            "{}\n{}\n",
            serde_json::json!({"type":"user","cwd":"/repo/service","message":{"role":"user","content":"Fix SQLite locking issue"}}),
            serde_json::json!({"type":"assistant","cwd":"/repo/service","message":{"role":"assistant","content":"Decided to enable WAL mode. Root cause was concurrent readers; fixed by setting busy_timeout=5000."}})
        );
        fs::write(&transcript, &cc_content).unwrap();

        let cfg = AgxConfig {
            sync_backend: "local".into(),
            local_sync_dir: sync_dir.to_string_lossy().into_owned(),
            host_name: "hook-host".into(),
            distiller: DistillerConfig {
                mode: "offline".into(),
                ..Default::default()
            },
            auto_sync_rules: AutoSyncRules {
                enabled: true,
                agents: vec!["claude-code".into()],
                cwd_prefixes: vec!["/repo".into()],
                min_turns: 2,
                require_tag: None,
                auto_share_on_match: true,
            },
            ..Default::default()
        };
        save_config(&cfg).unwrap();

        // Corrupt JSON in queue -> moved to deadletter
        let qdir = hook_queue_dir();
        fs::create_dir_all(&qdir).unwrap();
        fs::write(qdir.join("0000-corrupt.json"), "{not-valid-json").unwrap();

        // Stale lock (> 60s old) -> recovered automatically
        let stale_lock = WorkerLockInfo {
            pid: 999_999,
            started_at_ms: now_ms().saturating_sub(120_000),
        };
        fs::write(
            qdir.join(".worker.lock"),
            serde_json::to_string(&stale_lock).unwrap(),
        )
        .unwrap();

        let ev = normalize_hook_payload(
            "claude-code",
            Some("stop"),
            Some(
                &serde_json::json!({
                    "session_id": "cc-hook-1",
                    "transcript_path": transcript.to_string_lossy(),
                    "cwd": "/repo/service"
                })
                .to_string(),
            ),
            None,
            None,
        )
        .unwrap();
        enqueue_hook_event(&ev).unwrap();

        let processed = run_hook_worker(&cfg).unwrap();
        assert_eq!(processed, 1);
        assert!(qdir.join("deadletter/0000-corrupt.json").is_file());
        assert!(!qdir.join(".worker.lock").exists());

        // Verify distilled decisions/lessons + shared flag saved in summaries.json
        let store = load_store();
        let entry = &store["claude-code:cc-hook-1"];
        assert!(entry.shared);
        assert!(!entry.decisions.is_empty());
        assert!(!entry.lessons.is_empty());

        // Verify auto-sync staged the session in sync_dir
        assert!(sync_dir
            .join("hosts/hook-host/sessions/claude-code__cc-hook-1/meta.json")
            .is_file());

        // Verify native Claude file untouched
        assert_eq!(fs::read_to_string(&transcript).unwrap(), cc_content);

        // Verify snippets and status work without creating native dirs
        assert!(hook_snippet("claude-code")
            .unwrap()
            .contains("agx hook claude-code stop"));
        assert!(hook_snippet("cline").unwrap().contains("TaskComplete"));
        assert!(hook_snippet("codex").unwrap().contains("notify"));
        assert!(hook_status(&cfg)
            .unwrap()
            .contains("Distiller Mode:  offline"));

        if let Some(h) = old_home {
            std::env::set_var("HOME", h);
        }
        let _ = fs::remove_dir_all(&home);
        let _ = fs::remove_dir_all(&sync_dir);
    }
}

pub mod antigravity;
pub mod claude_code;
pub mod cline;
pub mod codex;
pub mod declarative;
pub mod gemini;
pub mod hermes;
pub mod kiro;
pub mod opencode;
pub mod reasonix;

use crate::model::{CanonicalMessagesEnvelope, NormalizedMessage, Session, SyncState};
use crate::store::{load_store, store_key};
use anyhow::Result;
use rusqlite::{Connection, OpenFlags};
use serde_json::Value;
use std::collections::HashSet;
use std::fs;
use std::io::{BufRead, BufReader};
use std::path::Path;
use std::time::Duration;

/// Read at most `max_lines` from a text/JSONL file without loading multi-MB transcripts into memory.
pub fn read_first_lines(path: &Path, max_lines: usize) -> Vec<String> {
    let Ok(file) = fs::File::open(path) else {
        return Vec::new();
    };
    BufReader::new(file)
        .lines()
        .take(max_lines)
        .flatten()
        .collect()
}

/// Strictly read-only SQLite opener shared across SQLite-backed adapters (OpenCode, Hermes, etc.).
/// Falls back to `immutable=1` URI when a WAL/SHM directory is read-only.
pub fn open_sqlite_readonly(db_path: &Path) -> Result<Connection> {
    match Connection::open_with_flags(
        db_path,
        OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NO_MUTEX,
    ) {
        Ok(conn) => {
            let _ = conn.busy_timeout(Duration::from_millis(1500));
            match conn
                .prepare("SELECT 1 FROM sqlite_master LIMIT 1")
                .and_then(|mut stmt| stmt.exists([]))
            {
                Ok(_) => return Ok(conn),
                Err(rusqlite::Error::SqliteFailure(err, _))
                    if matches!(
                        err.code,
                        rusqlite::ErrorCode::DatabaseBusy | rusqlite::ErrorCode::DatabaseLocked
                    ) =>
                {
                    return Err(anyhow::anyhow!(
                        "SQLite database {} is locked/busy; refusing unsafe immutable fallback",
                        db_path.display()
                    ));
                }
                Err(_) => {}
            }
        }
        Err(rusqlite::Error::SqliteFailure(err, _))
            if matches!(
                err.code,
                rusqlite::ErrorCode::DatabaseBusy | rusqlite::ErrorCode::DatabaseLocked
            ) =>
        {
            return Err(anyhow::anyhow!(
                "SQLite database {} is locked/busy; refusing unsafe immutable fallback",
                db_path.display()
            ));
        }
        Err(_) => {}
    }
    // Refuse immutable=1 fallback if an uncheckpointed non-empty WAL exists,
    // because immutable=1 silently ignores -wal contents and returns stale/missing data.
    let wal_path = std::path::PathBuf::from(format!("{}-wal", db_path.display()));
    if let Ok(meta) = fs::metadata(&wal_path) {
        if meta.len() > 0 {
            return Err(anyhow::anyhow!(
                "SQLite database {} has an uncheckpointed WAL ({} bytes); refusing unsafe immutable fallback",
                db_path.display(),
                meta.len()
            ));
        }
    }
    let abs = fs::canonicalize(db_path).unwrap_or_else(|_| db_path.to_path_buf());
    let mut s = abs.to_string_lossy().replace('\\', "/");
    if let Some(stripped) = s.strip_prefix("//?/") {
        s = stripped.to_string();
    }
    let encoded = s
        .replace('%', "%25")
        .replace('?', "%3F")
        .replace('#', "%23");
    let uri = format!("file:{encoded}?immutable=1");
    let conn = Connection::open_with_flags(
        uri,
        OpenFlags::SQLITE_OPEN_READ_ONLY
            | OpenFlags::SQLITE_OPEN_URI
            | OpenFlags::SQLITE_OPEN_NO_MUTEX,
    )?;
    let _ = conn.busy_timeout(Duration::from_millis(1500));
    Ok(conn)
}

/// Pluggable read-only adapter trait for every supported AI coding agent.
///
/// Design invariant: adapters MUST NEVER mutate or delete an agent's native
/// session files. All enrichment (summaries, tags, favorites, sync staging)
/// lives exclusively under `~/.agx/`.
pub trait AgentAdapter: Send + Sync {
    fn id(&self) -> &str;
    fn display_name(&self) -> &str;
    fn discover_sessions(&self, host_id: &str, include_noise: bool) -> Result<Vec<Session>>;
    fn parse_messages(&self, path: &Path) -> Result<Vec<NormalizedMessage>>;
    fn parse_messages_for_id(
        &self,
        path: &Path,
        _session_id: &str,
    ) -> Result<Vec<NormalizedMessage>> {
        self.parse_messages(path)
    }
    fn parse_messages_bytes(&self, _bytes: &[u8]) -> Result<Vec<NormalizedMessage>> {
        Ok(Vec::new())
    }
    fn resume_command(&self, session_id: &str, cwd: &str) -> Vec<String>;
    fn interactive_launch_command(&self) -> Vec<String>;
}

pub fn builtin_adapters() -> Vec<Box<dyn AgentAdapter>> {
    vec![
        Box::new(claude_code::ClaudeCodeAdapter),
        Box::new(codex::CodexAdapter),
        Box::new(cline::ClineAdapter),
        Box::new(kiro::KiroAdapter),
        Box::new(gemini::GeminiAdapter),
        Box::new(opencode::OpenCodeAdapter),
        Box::new(reasonix::ReasonixAdapter),
        Box::new(hermes::HermesAdapter),
        Box::new(antigravity::AntigravityAdapter),
    ]
}

pub fn all_adapters() -> Vec<Box<dyn AgentAdapter>> {
    let mut adapters = builtin_adapters();
    let mut seen: HashSet<String> = adapters
        .iter()
        .map(|a| a.id().to_ascii_lowercase())
        .collect();

    for custom in declarative::load_custom_adapters() {
        let key = custom.id().to_ascii_lowercase();
        if seen.contains(&key) {
            eprintln!(
                "[agx] warning: custom adapter `{}` collides with built-in/earlier adapter ID; skipping",
                custom.id()
            );
            continue;
        }
        seen.insert(key);
        adapters.push(custom);
    }
    adapters
}

pub fn find_adapter(agent_id: &str) -> Option<Box<dyn AgentAdapter>> {
    all_adapters()
        .into_iter()
        .find(|a| a.id().eq_ignore_ascii_case(agent_id))
}

pub fn parse_canonical_messages(bytes: &[u8]) -> Option<Vec<NormalizedMessage>> {
    let val: Value = serde_json::from_slice(bytes).ok()?;
    let obj = val.as_object()?;
    let ver = obj.get("schema_version").and_then(|v| v.as_str())?;
    if ver != crate::model::CANONICAL_SCHEMA_VERSION {
        return None;
    }
    let msgs_arr = obj.get("messages").and_then(|v| v.as_array())?;
    for item in msgs_arr {
        let mobj = item.as_object()?;
        let turn_ok = mobj
            .get("turn")
            .and_then(|v| v.as_u64())
            .map(|t| t >= 1)
            .unwrap_or(false);
        let role_ok = mobj
            .get("role")
            .and_then(|v| v.as_str())
            .map(|r| !r.is_empty())
            .unwrap_or(false);
        let text_ok = mobj.get("text").and_then(|v| v.as_str()).is_some();
        if !turn_ok || !role_ok || !text_ok {
            return None;
        }
    }
    let env: CanonicalMessagesEnvelope = serde_json::from_value(val).ok()?;
    Some(
        env.messages
            .into_iter()
            .map(|m| NormalizedMessage {
                role: m.role,
                mode: m.mode,
                text: m.text,
                tools: m.tools,
            })
            .collect(),
    )
}

pub fn parse_messages_from_bytes(agent: &str, bytes: &[u8]) -> Vec<NormalizedMessage> {
    if let Some(msgs) = parse_canonical_messages(bytes) {
        return msgs;
    }
    if let Some(adapter) = find_adapter(agent) {
        if let Ok(msgs) = adapter.parse_messages_bytes(bytes) {
            if !msgs.is_empty() {
                return msgs;
            }
        }
    }
    // Generic fallback for remote or unknown JSON/JSONL formats
    for msgs in [
        claude_code::ClaudeCodeAdapter.parse_messages_bytes(bytes),
        cline::ClineAdapter.parse_messages_bytes(bytes),
        codex::CodexAdapter.parse_messages_bytes(bytes),
        kiro::KiroAdapter.parse_messages_bytes(bytes),
        gemini::GeminiAdapter.parse_messages_bytes(bytes),
    ]
    .into_iter()
    .flatten()
    {
        if !msgs.is_empty() {
            return msgs;
        }
    }
    Vec::new()
}

pub fn parse_messages_for_session(session: &Session) -> Vec<NormalizedMessage> {
    let Some(path) = session.messages_path.as_deref() else {
        return Vec::new();
    };
    let is_agxenc = path
        .extension()
        .and_then(|e| e.to_str())
        .map(|e| e.eq_ignore_ascii_case("agxenc"))
        .unwrap_or(false);
    if is_agxenc || session.status == "locked" {
        return match crate::sync::decrypt_session_payload(session, None) {
            Ok(bytes) => parse_messages_from_bytes(&session.agent, &bytes),
            Err(_) => Vec::new(),
        };
    }
    let is_json_like = path
        .extension()
        .and_then(|e| e.to_str())
        .map(|e| e.eq_ignore_ascii_case("json"))
        .unwrap_or(false);
    if is_json_like {
        if let Ok(bytes) = fs::read(path) {
            if let Some(msgs) = parse_canonical_messages(&bytes) {
                return msgs;
            }
        }
    }
    if let Some(adapter) = find_adapter(&session.agent) {
        if let Ok(msgs) = adapter.parse_messages_for_id(path, &session.id) {
            if !msgs.is_empty() {
                return msgs;
            }
        }
    }
    // Generic fallback for remote or unknown JSON/JSONL formats
    claude_code::ClaudeCodeAdapter
        .parse_messages(path)
        .or_else(|_| cline::ClineAdapter.parse_messages(path))
        .unwrap_or_default()
}

pub fn is_noise_cwd(cwd: &str) -> bool {
    let low = cwd.to_lowercase().replace('\\', "/");
    low.starts_with("/tmp/")
        || low.contains("/temp/")
        || low.contains("cline-autonomy-")
        || low.contains("agx-summarize-tmp")
}

pub fn discover_all_sessions(
    host_id: &str,
    include_noise: bool,
    include_remote: bool,
) -> Vec<Session> {
    let store = load_store();
    let mut all = Vec::new();
    for adapter in all_adapters() {
        match adapter.discover_sessions(host_id, include_noise) {
            Ok(items) => {
                for mut s in items {
                    let k = store_key(host_id, &s.agent, &s.id, false);
                    if let Some(c) = store.get(&k) {
                        if !c.summary.is_empty() {
                            s.summary = c.summary.clone();
                        }
                        if !c.tags.is_empty() {
                            s.tags = c.tags.clone();
                        }
                        s.favorite = c.favorite;
                        s.shared = c.shared;
                        if !c.touched_files.is_empty() {
                            s.touched_files = c.touched_files.clone();
                        }
                        if !c.used_tools.is_empty() {
                            s.used_tools = c.used_tools.clone();
                        }
                        s.env_fingerprint = c.env_fingerprint.clone();
                        s.lineage = c.lineage.clone();
                        s.sync_state = if s.shared {
                            if c.synced_mtime > 0.0 && s.mtime <= c.synced_mtime {
                                SyncState::Shared
                            } else {
                                SyncState::Dirty
                            }
                        } else {
                            SyncState::Local
                        };
                    }
                    all.push(s);
                }
            }
            Err(err) => {
                eprintln!(
                    "[agx] warning: adapter `{}` discovery failed: {err}",
                    adapter.id()
                );
            }
        }
    }

    if include_remote {
        let mut remote = crate::sync::load_remote_shared_sessions(host_id, &store);
        all.append(&mut remote);
    }

    all.sort_by(|a, b| {
        b.favorite
            .cmp(&a.favorite)
            .then_with(|| b.updated_at.cmp(&a.updated_at))
    });
    all
}

pub fn heuristic_summary(session: &Session, msgs: &[NormalizedMessage]) -> String {
    let meaningful = msgs
        .iter()
        .rfind(|m| m.role == "user" && m.text.trim().len() >= 8)
        .or_else(|| msgs.iter().rfind(|m| m.role == "user"));
    let base = meaningful
        .and_then(|m| m.text.lines().find(|l| !l.trim().is_empty()))
        .map(|l| l.trim().chars().take(68).collect::<String>())
        .unwrap_or_else(|| session.raw_title.clone());
    if !session.touched_files.is_empty() {
        let hint = session
            .touched_files
            .iter()
            .take(2)
            .cloned()
            .collect::<Vec<_>>()
            .join(", ");
        if !base.contains(&hint) {
            return format!("{base} [{hint}]");
        }
    }
    base
}

use crate::adapters::{is_noise_cwd, parse_canonical_messages, AgentAdapter};
use crate::config::{adapters_dir, expand_tilde};
use crate::model::{NormalizedMessage, Session, SyncState};
use anyhow::{anyhow, Context, Result};
use chrono::{DateTime, Utc};
use rusqlite::{params, types::ValueRef, Connection};
use serde::{Deserialize, Deserializer};
use serde_json::Value;
use std::collections::BTreeSet;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

#[derive(Debug, Clone, Deserialize)]
#[allow(clippy::large_enum_variant)]
#[serde(tag = "kind", rename_all = "lowercase")]
enum CustomAdapterSpec {
    Declarative(DeclarativeSpec),
    Plugin(PluginSpec),
}

#[derive(Debug, Clone, Deserialize)]
pub struct DeclarativeSpec {
    pub id: String,
    #[serde(default)]
    pub display_name: Option<String>,
    #[serde(default)]
    pub discovery_roots: Vec<String>,
    #[serde(default)]
    pub file_extensions: Vec<String>,
    #[serde(default)]
    pub filename_glob: Option<String>,
    pub format: String, // "json_array" | "json_object" | "jsonl" | "markdown" | "sqlite"
    #[serde(default)]
    pub messages_pointer: Option<String>,
    #[serde(default)]
    pub id_pointer: Option<String>,
    #[serde(default)]
    pub cwd_pointer: Option<String>,
    #[serde(default)]
    pub title_pointer: Option<String>,
    #[serde(default)]
    pub model_pointer: Option<String>,
    #[serde(default)]
    pub role_field: Option<String>,
    #[serde(default)]
    pub text_field: Option<String>,
    #[serde(default)]
    pub tools_field: Option<String>,
    #[serde(default)]
    pub user_roles: Option<Vec<String>>,
    #[serde(default)]
    pub assistant_roles: Option<Vec<String>>,
    #[serde(default)]
    pub sqlite_session_query: Option<String>,
    #[serde(default)]
    pub sqlite_message_query: Option<String>,
    #[serde(default)]
    pub resume_command: Vec<String>,
    #[serde(default)]
    pub launch_command: Vec<String>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct PluginSpec {
    pub id: String,
    #[serde(default)]
    pub display_name: Option<String>,
    #[serde(deserialize_with = "deserialize_command")]
    pub command: Vec<String>,
    #[serde(default)]
    pub resume_command: Vec<String>,
    #[serde(default)]
    pub launch_command: Vec<String>,
}

fn deserialize_command<'de, D>(deserializer: D) -> std::result::Result<Vec<String>, D::Error>
where
    D: Deserializer<'de>,
{
    #[derive(Deserialize)]
    #[serde(untagged)]
    enum OneOrMany {
        One(String),
        Many(Vec<String>),
    }
    match OneOrMany::deserialize(deserializer)? {
        OneOrMany::One(s) => Ok(s.split_whitespace().map(String::from).collect()),
        OneOrMany::Many(v) => Ok(v),
    }
}

pub fn load_custom_adapters() -> Vec<Box<dyn AgentAdapter>> {
    load_custom_adapters_from(&adapters_dir())
}

pub fn load_custom_adapters_from(dir: &Path) -> Vec<Box<dyn AgentAdapter>> {
    let mut out: Vec<Box<dyn AgentAdapter>> = Vec::new();
    if !dir.is_dir() {
        return out;
    }
    let Ok(entries) = fs::read_dir(dir) else {
        return out;
    };
    let mut paths: Vec<PathBuf> = entries
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.is_file() && p.extension().and_then(|e| e.to_str()) == Some("toml"))
        .collect();
    paths.sort();

    for path in paths {
        match load_adapter_file(&path) {
            Ok(adapter) => out.push(adapter),
            Err(err) => {
                eprintln!(
                    "[agx] warning: skipping custom adapter `{}`: {err}",
                    path.display()
                );
            }
        }
    }
    out
}

fn is_valid_adapter_id(id: &str) -> bool {
    !id.is_empty()
        && id != "."
        && id != ".."
        && id
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.'))
}

fn load_adapter_file(path: &Path) -> Result<Box<dyn AgentAdapter>> {
    let raw =
        fs::read_to_string(path).with_context(|| format!("failed to read {}", path.display()))?;
    let spec: CustomAdapterSpec =
        toml::from_str(&raw).with_context(|| format!("invalid TOML in {}", path.display()))?;
    match spec {
        CustomAdapterSpec::Declarative(mut dec) => {
            dec.id = dec.id.trim().to_string();
            if !is_valid_adapter_id(&dec.id) {
                return Err(anyhow!(
                    "declarative adapter has invalid `id` `{}` (allowed: [A-Za-z0-9._-]+)",
                    dec.id
                ));
            }
            let fmt = dec.format.trim().to_ascii_lowercase();
            if !matches!(
                fmt.as_str(),
                "json_array" | "json_object" | "jsonl" | "markdown" | "sqlite"
            ) {
                return Err(anyhow!("unsupported declarative format `{}`", dec.format));
            }
            if fmt == "sqlite"
                && (dec
                    .sqlite_session_query
                    .as_deref()
                    .unwrap_or("")
                    .trim()
                    .is_empty()
                    || dec
                        .sqlite_message_query
                        .as_deref()
                        .unwrap_or("")
                        .trim()
                        .is_empty())
            {
                return Err(anyhow!(
                    "sqlite adapter `{}` requires both `sqlite_session_query` and `sqlite_message_query`",
                    dec.id
                ));
            }
            dec.format = fmt;
            Ok(Box::new(DeclarativeAdapter::new(dec)))
        }
        CustomAdapterSpec::Plugin(mut plug) => {
            plug.id = plug.id.trim().to_string();
            if !is_valid_adapter_id(&plug.id) {
                return Err(anyhow!(
                    "plugin adapter has invalid `id` `{}` (allowed: [A-Za-z0-9._-]+)",
                    plug.id
                ));
            }
            if plug.command.is_empty() || plug.command[0].trim().is_empty() {
                return Err(anyhow!("plugin adapter `{}` has empty `command`", plug.id));
            }
            if !executable_exists(&plug.command[0]) {
                return Err(anyhow!("plugin executable `{}` not found", plug.command[0]));
            }
            Ok(Box::new(PluginAdapter::new(plug)))
        }
    }
}

fn executable_exists(bin: &str) -> bool {
    let expanded = expand_tilde(bin);
    if bin.contains('/') || bin.contains('\\') {
        return expanded.is_file();
    }
    if let Some(path_var) = std::env::var_os("PATH") {
        for dir in std::env::split_paths(&path_var) {
            let candidate = dir.join(bin);
            if candidate.is_file() {
                return true;
            }
        }
    }
    false
}

pub struct DeclarativeAdapter {
    spec: DeclarativeSpec,
    display: String,
    user_roles: Vec<String>,
    assistant_roles: Vec<String>,
}

impl DeclarativeAdapter {
    pub fn new(spec: DeclarativeSpec) -> Self {
        let display = spec
            .display_name
            .clone()
            .filter(|s| !s.trim().is_empty())
            .unwrap_or_else(|| spec.id.clone());
        let user_roles = spec
            .user_roles
            .clone()
            .filter(|v| !v.is_empty())
            .unwrap_or_else(|| vec!["user".into(), "human".into()])
            .into_iter()
            .map(|r| r.trim().to_ascii_lowercase())
            .collect();
        let assistant_roles = spec
            .assistant_roles
            .clone()
            .filter(|v| !v.is_empty())
            .unwrap_or_else(|| {
                vec![
                    "assistant".into(),
                    "model".into(),
                    "ai".into(),
                    "bot".into(),
                    "aider".into(),
                    "gemini".into(),
                ]
            })
            .into_iter()
            .map(|r| r.trim().to_ascii_lowercase())
            .collect();
        Self {
            spec,
            display,
            user_roles,
            assistant_roles,
        }
    }

    fn normalize_role(&self, raw: &str) -> String {
        let low = raw.trim().to_ascii_lowercase();
        if self.user_roles.iter().any(|r| r == &low) {
            "user".into()
        } else if self.assistant_roles.iter().any(|r| r == &low) {
            "assistant".into()
        } else if low.is_empty() {
            "message".into()
        } else {
            low
        }
    }

    fn collect_matching_files(&self) -> Vec<PathBuf> {
        let mut files = Vec::new();
        for root_raw in &self.spec.discovery_roots {
            let root = expand_tilde(root_raw);
            if root.is_file() {
                if self.matches_file(&root) {
                    files.push(root);
                }
            } else if root.is_dir() {
                self.walk_dir(&root, 0, &mut files);
            }
        }
        files.sort();
        files.dedup();
        files
    }

    fn walk_dir(&self, dir: &Path, depth: usize, out: &mut Vec<PathBuf>) {
        if depth > 10 {
            return;
        }
        let Ok(entries) = fs::read_dir(dir) else {
            return;
        };
        for entry in entries.flatten() {
            let Ok(ft) = entry.file_type() else {
                continue;
            };
            if ft.is_symlink() {
                continue;
            }
            let p = entry.path();
            let name = entry.file_name().to_string_lossy().to_string();
            if ft.is_dir() {
                if matches!(name.as_str(), ".git" | "node_modules" | "target") {
                    continue;
                }
                self.walk_dir(&p, depth + 1, out);
            } else if ft.is_file() && self.matches_file(&p) {
                out.push(p);
            }
        }
    }

    fn matches_file(&self, path: &Path) -> bool {
        if !self.spec.file_extensions.is_empty() {
            let ext = path
                .extension()
                .and_then(|e| e.to_str())
                .unwrap_or("")
                .to_ascii_lowercase();
            let ok = self
                .spec
                .file_extensions
                .iter()
                .any(|e| e.trim_start_matches('.').eq_ignore_ascii_case(&ext));
            if !ok {
                return false;
            }
        }
        if let Some(ref pattern) = self.spec.filename_glob {
            let fname = path.file_name().and_then(|n| n.to_str()).unwrap_or("");
            if !glob_match(pattern, fname) {
                return false;
            }
        }
        true
    }

    fn parse_json_item(&self, item: &Value) -> Option<NormalizedMessage> {
        let role_key = self.spec.role_field.as_deref().unwrap_or("role");
        let raw_role = extract_pointer(item, role_key)
            .or_else(|| item.get("role"))
            .or_else(|| item.get("type"))
            .or_else(|| item.get("sender"))
            .and_then(|v| v.as_str())
            .unwrap_or("message");
        let role = self.normalize_role(raw_role);

        let text_key = self.spec.text_field.as_deref().unwrap_or("content");
        let text_val = extract_pointer(item, text_key)
            .or_else(|| item.get("content"))
            .or_else(|| item.get("text"))
            .or_else(|| item.get("message"));
        let (text, mut tools) = extract_text_and_inline_tools(text_val);

        let tools_key = self.spec.tools_field.as_deref().unwrap_or("tools");
        if let Some(tv) = extract_pointer(item, tools_key)
            .or_else(|| item.get("toolCalls"))
            .or_else(|| item.get("tool_calls"))
        {
            for t in extract_tools_value(tv) {
                if !tools.contains(&t) {
                    tools.push(t);
                }
            }
        }

        let mode = item
            .get("mode")
            .and_then(|v| v.as_str())
            .map(|s| s.to_string())
            .filter(|s| !s.is_empty());

        if text.trim().is_empty() && tools.is_empty() {
            None
        } else {
            Some(NormalizedMessage {
                role,
                mode,
                text,
                tools,
            })
        }
    }

    fn parse_text_format(&self, raw: &str) -> Result<Vec<NormalizedMessage>> {
        match self.spec.format.as_str() {
            "json_array" => {
                let val: Value = serde_json::from_str(raw)?;
                let arr = val
                    .as_array()
                    .ok_or_else(|| anyhow!("expected JSON array"))?;
                Ok(arr
                    .iter()
                    .filter_map(|item| self.parse_json_item(item))
                    .collect())
            }
            "json_object" => {
                let val: Value = serde_json::from_str(raw)?;
                let ptr = self.spec.messages_pointer.as_deref().unwrap_or("/messages");
                let arr = extract_pointer(&val, ptr)
                    .or_else(|| val.get("messages"))
                    .or_else(|| val.get("history"))
                    .and_then(|v| v.as_array())
                    .or_else(|| val.as_array());
                let Some(items) = arr else {
                    return Ok(Vec::new());
                };
                Ok(items
                    .iter()
                    .filter_map(|item| self.parse_json_item(item))
                    .collect())
            }
            "jsonl" => {
                let mut out = Vec::new();
                for line in raw.lines() {
                    let trimmed = line.trim();
                    if trimmed.is_empty() {
                        continue;
                    }
                    let Ok(val) = serde_json::from_str::<Value>(trimmed) else {
                        continue;
                    };
                    let target = self
                        .spec
                        .messages_pointer
                        .as_deref()
                        .and_then(|p| extract_pointer(&val, p))
                        .unwrap_or(&val);
                    if let Some(msg) = self.parse_json_item(target) {
                        out.push(msg);
                    }
                }
                Ok(out)
            }
            "markdown" => Ok(parse_markdown_transcript(raw)),
            "sqlite" => Err(anyhow!(
                "sqlite format cannot be parsed from raw bytes without a database path"
            )),
            other => Err(anyhow!("unsupported declarative format `{other}`")),
        }
    }

    fn parse_sqlite_messages(
        &self,
        db_path: &Path,
        session_id: &str,
    ) -> Result<Vec<NormalizedMessage>> {
        let conn = open_sqlite_readonly(db_path)?;
        let msg_sql = self
            .spec
            .sqlite_message_query
            .as_deref()
            .ok_or_else(|| anyhow!("missing sqlite_message_query"))?;
        let sess_sql = self
            .spec
            .sqlite_session_query
            .as_deref()
            .ok_or_else(|| anyhow!("missing sqlite_session_query"))?;

        let eff_sid = if !session_id.is_empty() {
            session_id.to_string()
        } else {
            let mut s_stmt = conn.prepare(sess_sql)?;
            let first_id: Option<String> = s_stmt
                .query_map([], |row| Ok(sqlite_val_to_string(row, 0)))?
                .flatten()
                .find(|s| !s.is_empty());
            first_id.unwrap_or_default()
        };

        let mut stmt = conn.prepare(msg_sql)?;
        let rows = stmt.query_map(params![eff_sid], |row| {
            let raw_role = sqlite_val_to_string(row, 0);
            let text = sqlite_val_to_string(row, 1);
            let tools_raw = sqlite_val_to_string(row, 2);
            let mode_raw = sqlite_val_to_string(row, 3);
            Ok((raw_role, text, tools_raw, mode_raw))
        })?;

        let mut out = Vec::new();
        for r in rows.flatten() {
            let role = self.normalize_role(&r.0);
            let tools = parse_tools_str(&r.2);
            let mode = if r.3.trim().is_empty() {
                None
            } else {
                Some(r.3.trim().to_string())
            };
            if !r.1.trim().is_empty() || !tools.is_empty() {
                out.push(NormalizedMessage {
                    role,
                    mode,
                    text: r.1,
                    tools,
                });
            }
        }
        Ok(out)
    }

    fn discover_sqlite_file(
        &self,
        db_path: &Path,
        host_id: &str,
        include_noise: bool,
    ) -> Result<Vec<Session>> {
        let conn = open_sqlite_readonly(db_path)?;
        let sess_sql = self
            .spec
            .sqlite_session_query
            .as_deref()
            .ok_or_else(|| anyhow!("missing sqlite_session_query"))?;
        let mut stmt = conn.prepare(sess_sql)?;
        let rows = stmt.query_map([], |row| {
            Ok((
                sqlite_val_to_string(row, 0),
                sqlite_val_to_string(row, 1),
                sqlite_val_to_string(row, 2),
                sqlite_val_to_string(row, 3),
                sqlite_val_to_string(row, 4),
            ))
        })?;

        let meta = fs::metadata(db_path).ok();
        let file_mtime_dt: DateTime<Utc> = meta
            .and_then(|m| m.modified().ok())
            .map(DateTime::<Utc>::from)
            .unwrap_or_else(Utc::now);

        let mut out = Vec::new();
        for row in rows.flatten() {
            let (sid, cwd, title, model, updated_at) = row;
            if sid.is_empty() {
                continue;
            }
            if !include_noise && is_noise_cwd(&cwd) {
                continue;
            }
            let msgs = self
                .parse_sqlite_messages(db_path, &sid)
                .unwrap_or_default();
            let raw_title = if !title.trim().is_empty() {
                title
            } else {
                first_user_title(&msgs, &format!("{} session ({sid})", self.display))
            };
            let used_tools = collect_tools(&msgs);
            let eff_updated = if updated_at.trim().is_empty() {
                file_mtime_dt.to_rfc3339()
            } else {
                updated_at
            };
            let mtime = DateTime::parse_from_rfc3339(&eff_updated)
                .map(|dt| dt.timestamp() as f64)
                .unwrap_or_else(|_| file_mtime_dt.timestamp() as f64);

            out.push(Session {
                id: sid,
                agent: self.spec.id.clone(),
                host: host_id.to_string(),
                is_remote: false,
                shared: false,
                sync_state: SyncState::Local,
                raw_title,
                summary: String::new(),
                tags: Vec::new(),
                favorite: false,
                cwd,
                status: "saved".to_string(),
                model,
                updated_at: eff_updated,
                mtime,
                messages_path: Some(db_path.to_path_buf()),
                touched_files: Vec::new(),
                used_tools,
                env_fingerprint: None,
                lineage: None,
            });
        }
        Ok(out)
    }
}

impl AgentAdapter for DeclarativeAdapter {
    fn id(&self) -> &str {
        &self.spec.id
    }

    fn display_name(&self) -> &str {
        &self.display
    }

    fn discover_sessions(&self, host_id: &str, include_noise: bool) -> Result<Vec<Session>> {
        let mut sessions = Vec::new();
        for path in self.collect_matching_files() {
            if self.spec.format == "sqlite" {
                match self.discover_sqlite_file(&path, host_id, include_noise) {
                    Ok(mut items) => sessions.append(&mut items),
                    Err(e) => eprintln!(
                        "[agx] warning: sqlite discovery failed for {} ({}): {e}",
                        self.spec.id,
                        path.display()
                    ),
                }
                continue;
            }

            let Ok(raw) = fs::read_to_string(&path) else {
                continue;
            };

            let default_sid = path
                .file_stem()
                .and_then(|s| s.to_str())
                .unwrap_or_default()
                .trim_start_matches('.')
                .to_string();

            let mut sid = default_sid.clone();
            let mut cwd = String::new();
            let mut title = String::new();
            let mut model = String::new();

            if self.spec.format == "json_object" {
                if let Ok(val) = serde_json::from_str::<Value>(&raw) {
                    if let Some(s) = extract_str_ptr(&val, self.spec.id_pointer.as_deref()) {
                        if !s.is_empty() {
                            sid = s;
                        }
                    }
                    if let Some(c) = extract_str_ptr(&val, self.spec.cwd_pointer.as_deref()) {
                        cwd = c;
                    }
                    if let Some(t) = extract_str_ptr(&val, self.spec.title_pointer.as_deref()) {
                        title = t;
                    }
                    if let Some(m) = extract_str_ptr(&val, self.spec.model_pointer.as_deref()) {
                        model = m;
                    }
                }
            } else if self.spec.format == "jsonl" {
                for line in raw.lines().take(200) {
                    let Ok(val) = serde_json::from_str::<Value>(line) else {
                        continue;
                    };
                    if sid == default_sid {
                        if let Some(s) = extract_str_ptr(&val, self.spec.id_pointer.as_deref()) {
                            if !s.is_empty() {
                                sid = s;
                            }
                        }
                    }
                    if cwd.is_empty() {
                        if let Some(c) = extract_str_ptr(&val, self.spec.cwd_pointer.as_deref()) {
                            cwd = c;
                        }
                    }
                    if title.is_empty() {
                        if let Some(t) = extract_str_ptr(&val, self.spec.title_pointer.as_deref()) {
                            title = t;
                        }
                    }
                    if model.is_empty() {
                        if let Some(m) = extract_str_ptr(&val, self.spec.model_pointer.as_deref()) {
                            model = m;
                        }
                    }
                }
            }

            if sid.is_empty() {
                continue;
            }
            if !include_noise && is_noise_cwd(&cwd) {
                continue;
            }

            let msgs = self.parse_text_format(&raw).unwrap_or_default();
            if msgs.is_empty() && title.is_empty() {
                continue;
            }

            if title.is_empty() {
                title = first_user_title(&msgs, &format!("{} session ({sid})", self.display));
            }
            let used_tools = collect_tools(&msgs);

            let meta = fs::metadata(&path).ok();
            let mtime_dt: DateTime<Utc> = meta
                .and_then(|m| m.modified().ok())
                .map(DateTime::<Utc>::from)
                .unwrap_or_else(Utc::now);

            sessions.push(Session {
                id: sid,
                agent: self.spec.id.clone(),
                host: host_id.to_string(),
                is_remote: false,
                shared: false,
                sync_state: SyncState::Local,
                raw_title: title,
                summary: String::new(),
                tags: Vec::new(),
                favorite: false,
                cwd,
                status: "saved".to_string(),
                model,
                updated_at: mtime_dt.to_rfc3339(),
                mtime: mtime_dt.timestamp() as f64,
                messages_path: Some(path),
                touched_files: Vec::new(),
                used_tools,
                env_fingerprint: None,
                lineage: None,
            });
        }
        Ok(sessions)
    }

    fn parse_messages(&self, path: &Path) -> Result<Vec<NormalizedMessage>> {
        self.parse_messages_for_id(path, "")
    }

    fn parse_messages_for_id(
        &self,
        path: &Path,
        session_id: &str,
    ) -> Result<Vec<NormalizedMessage>> {
        if self.spec.format == "sqlite" {
            let path_str = path.to_string_lossy();
            if let Some((db_part, frag_sid)) = path_str.rsplit_once('#') {
                let sid = if session_id.is_empty() {
                    frag_sid
                } else {
                    session_id
                };
                return self.parse_sqlite_messages(Path::new(db_part), sid);
            }
            return self.parse_sqlite_messages(path, session_id);
        }
        let bytes = fs::read(path)?;
        if let Some(msgs) = parse_canonical_messages(&bytes) {
            return Ok(msgs);
        }
        self.parse_messages_bytes(&bytes)
    }

    fn parse_messages_bytes(&self, bytes: &[u8]) -> Result<Vec<NormalizedMessage>> {
        let raw = String::from_utf8_lossy(bytes);
        self.parse_text_format(&raw)
    }

    fn resume_command(&self, session_id: &str, cwd: &str) -> Vec<String> {
        if !self.spec.resume_command.is_empty() {
            return self
                .spec
                .resume_command
                .iter()
                .map(|arg| arg.replace("{id}", session_id).replace("{cwd}", cwd))
                .collect();
        }
        self.interactive_launch_command()
    }

    fn interactive_launch_command(&self) -> Vec<String> {
        if !self.spec.launch_command.is_empty() {
            self.spec.launch_command.clone()
        } else {
            vec![self.spec.id.clone()]
        }
    }
}

pub struct PluginAdapter {
    spec: PluginSpec,
    display: String,
}

impl PluginAdapter {
    pub fn new(spec: PluginSpec) -> Self {
        let display = spec
            .display_name
            .clone()
            .filter(|s| !s.trim().is_empty())
            .unwrap_or_else(|| spec.id.clone());
        Self { spec, display }
    }

    fn run_command(&self, extra_args: &[&str]) -> Result<String> {
        let (bin, base_args) = self
            .spec
            .command
            .split_first()
            .ok_or_else(|| anyhow!("empty plugin command"))?;
        let output = Command::new(bin)
            .args(base_args)
            .args(extra_args)
            .output()
            .with_context(|| format!("failed to execute plugin `{bin}`"))?;
        if !output.status.success() {
            let err = String::from_utf8_lossy(&output.stderr).trim().to_string();
            return Err(anyhow!(
                "plugin `{bin}` exited with {}: {err}",
                output.status
            ));
        }
        Ok(String::from_utf8_lossy(&output.stdout).into_owned())
    }
}

#[derive(Debug, Deserialize)]
struct PluginSessionDesc {
    id: String,
    #[serde(default)]
    cwd: String,
    #[serde(default)]
    raw_title: String,
    #[serde(default)]
    model: String,
    #[serde(default)]
    updated_at: String,
    #[serde(default)]
    messages_path: Option<String>,
    #[serde(default)]
    touched_files: Vec<String>,
    #[serde(default)]
    used_tools: Vec<String>,
}

impl AgentAdapter for PluginAdapter {
    fn id(&self) -> &str {
        &self.spec.id
    }

    fn display_name(&self) -> &str {
        &self.display
    }

    fn discover_sessions(&self, host_id: &str, include_noise: bool) -> Result<Vec<Session>> {
        let stdout = match self.run_command(&["discover"]) {
            Ok(s) => s,
            Err(err) => {
                eprintln!(
                    "[agx] warning: plugin `{}` discover failed: {err}",
                    self.spec.id
                );
                return Ok(Vec::new());
            }
        };
        let descs: Vec<PluginSessionDesc> = match serde_json::from_str(&stdout) {
            Ok(v) => v,
            Err(err) => {
                eprintln!(
                    "[agx] warning: plugin `{}` returned invalid discover JSON: {err}",
                    self.spec.id
                );
                return Ok(Vec::new());
            }
        };
        let mut sessions = Vec::new();
        for d in descs {
            if d.id.trim().is_empty() {
                continue;
            }
            if !include_noise && is_noise_cwd(&d.cwd) {
                continue;
            }
            let messages_path = d
                .messages_path
                .as_deref()
                .filter(|p| !p.trim().is_empty())
                .map(PathBuf::from);
            let updated_at = if d.updated_at.trim().is_empty() {
                Utc::now().to_rfc3339()
            } else {
                d.updated_at
            };
            let mtime = DateTime::parse_from_rfc3339(&updated_at)
                .map(|dt| dt.timestamp() as f64)
                .unwrap_or_else(|_| Utc::now().timestamp() as f64);

            sessions.push(Session {
                id: d.id.clone(),
                agent: self.spec.id.clone(),
                host: host_id.to_string(),
                is_remote: false,
                shared: false,
                sync_state: SyncState::Local,
                raw_title: if d.raw_title.is_empty() {
                    format!("{} session ({})", self.display, d.id)
                } else {
                    d.raw_title
                },
                summary: String::new(),
                tags: Vec::new(),
                favorite: false,
                cwd: d.cwd,
                status: "saved".to_string(),
                model: d.model,
                updated_at,
                mtime,
                messages_path,
                touched_files: d.touched_files,
                used_tools: d.used_tools,
                env_fingerprint: None,
                lineage: None,
            });
        }
        Ok(sessions)
    }

    fn parse_messages(&self, path: &Path) -> Result<Vec<NormalizedMessage>> {
        let p_str = path.to_string_lossy();
        let stdout = self.run_command(&["parse", &p_str])?;
        if let Some(msgs) = parse_canonical_messages(stdout.as_bytes()) {
            return Ok(msgs);
        }
        let msgs: Vec<NormalizedMessage> = serde_json::from_str(&stdout)
            .with_context(|| format!("plugin `{}` parse returned invalid JSON", self.spec.id))?;
        Ok(msgs)
    }

    fn resume_command(&self, session_id: &str, cwd: &str) -> Vec<String> {
        if !self.spec.resume_command.is_empty() {
            return self
                .spec
                .resume_command
                .iter()
                .map(|arg| arg.replace("{id}", session_id).replace("{cwd}", cwd))
                .collect();
        }
        self.interactive_launch_command()
    }

    fn interactive_launch_command(&self) -> Vec<String> {
        if !self.spec.launch_command.is_empty() {
            self.spec.launch_command.clone()
        } else {
            vec![self.spec.command[0].clone()]
        }
    }
}

pub fn open_sqlite_readonly(path: &Path) -> Result<Connection> {
    super::open_sqlite_readonly(path)
        .with_context(|| format!("failed to open sqlite DB read-only: {}", path.display()))
}

fn sqlite_val_to_string(row: &rusqlite::Row<'_>, idx: usize) -> String {
    match row.get_ref(idx) {
        Ok(ValueRef::Null) | Err(_) => String::new(),
        Ok(ValueRef::Integer(i)) => i.to_string(),
        Ok(ValueRef::Real(f)) => f.to_string(),
        Ok(ValueRef::Text(b)) => String::from_utf8_lossy(b).into_owned(),
        Ok(ValueRef::Blob(b)) => String::from_utf8_lossy(b).into_owned(),
    }
}

fn parse_tools_str(raw: &str) -> Vec<String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Vec::new();
    }
    if trimmed.starts_with('[') {
        if let Ok(vec) = serde_json::from_str::<Vec<String>>(trimmed) {
            return vec.into_iter().filter(|s| !s.trim().is_empty()).collect();
        }
    }
    trimmed
        .split(',')
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .collect()
}

fn extract_pointer<'a>(val: &'a Value, ptr: &str) -> Option<&'a Value> {
    let p = ptr.trim();
    if p.is_empty() {
        return None;
    }
    if p.starts_with('/') {
        val.pointer(p)
    } else {
        val.get(p).or_else(|| val.pointer(&format!("/{p}")))
    }
}

fn extract_str_ptr(val: &Value, ptr: Option<&str>) -> Option<String> {
    let p = ptr?;
    extract_pointer(val, p).and_then(|v| match v {
        Value::String(s) => Some(s.clone()),
        Value::Number(n) => Some(n.to_string()),
        _ => None,
    })
}

fn extract_text_and_inline_tools(val: Option<&Value>) -> (String, Vec<String>) {
    let mut texts = Vec::new();
    let mut tools = Vec::new();
    match val {
        Some(Value::String(s)) => texts.push(s.clone()),
        Some(Value::Array(arr)) => {
            for b in arr {
                if let Some(s) = b.as_str() {
                    texts.push(s.to_string());
                    continue;
                }
                let btype = b.get("type").and_then(|t| t.as_str()).unwrap_or("");
                if btype == "tool_use" || btype == "tool_call" {
                    if let Some(name) = b.get("name").and_then(|n| n.as_str()) {
                        tools.push(name.to_string());
                    }
                } else if let Some(t) = b.get("text").and_then(|t| t.as_str()) {
                    texts.push(t.to_string());
                } else if let Some(c) = b.get("content").and_then(|t| t.as_str()) {
                    texts.push(c.to_string());
                }
            }
        }
        Some(Value::Object(obj)) => {
            if let Some(t) = obj
                .get("text")
                .or_else(|| obj.get("content"))
                .and_then(|v| v.as_str())
            {
                texts.push(t.to_string());
            }
        }
        _ => {}
    }
    (texts.join("\n"), tools)
}

fn extract_tools_value(val: &Value) -> Vec<String> {
    match val {
        Value::Array(arr) => arr
            .iter()
            .filter_map(|item| match item {
                Value::String(s) => Some(s.clone()),
                Value::Object(obj) => obj
                    .get("name")
                    .or_else(|| obj.get("function").and_then(|f| f.get("name")))
                    .and_then(|n| n.as_str())
                    .map(String::from),
                _ => None,
            })
            .filter(|s| !s.trim().is_empty())
            .collect(),
        Value::String(s) => parse_tools_str(s),
        _ => Vec::new(),
    }
}

fn first_user_title(msgs: &[NormalizedMessage], fallback: &str) -> String {
    msgs.iter()
        .find(|m| m.role == "user" && !m.text.trim().is_empty())
        .or_else(|| msgs.iter().find(|m| !m.text.trim().is_empty()))
        .and_then(|m| m.text.lines().find(|l| !l.trim().is_empty()))
        .map(|l| l.trim().chars().take(100).collect())
        .unwrap_or_else(|| fallback.to_string())
}

fn collect_tools(msgs: &[NormalizedMessage]) -> Vec<String> {
    let mut set = BTreeSet::new();
    for m in msgs {
        for t in &m.tools {
            if !t.trim().is_empty() {
                set.insert(t.clone());
            }
        }
    }
    set.into_iter().take(24).collect()
}

fn glob_match(pattern: &str, text: &str) -> bool {
    let p: Vec<char> = pattern.chars().collect();
    let t: Vec<char> = text.chars().collect();
    let (mut pi, mut ti) = (0usize, 0usize);
    let (mut star_pi, mut star_ti) = (None::<usize>, 0usize);

    while ti < t.len() {
        if pi < p.len() && (p[pi] == '?' || p[pi].eq_ignore_ascii_case(&t[ti])) {
            pi += 1;
            ti += 1;
        } else if pi < p.len() && p[pi] == '*' {
            star_pi = Some(pi);
            star_ti = ti;
            pi += 1;
        } else if let Some(sp) = star_pi {
            pi = sp + 1;
            star_ti += 1;
            ti = star_ti;
        } else {
            return false;
        }
    }
    while pi < p.len() && p[pi] == '*' {
        pi += 1;
    }
    pi == p.len()
}

fn parse_markdown_transcript(raw: &str) -> Vec<NormalizedMessage> {
    let mut out = Vec::new();
    let mut cur_role: Option<String> = None;
    let mut cur_lines: Vec<String> = Vec::new();
    let mut in_fence = false;
    let mut aider_user_block = false;

    let flush =
        |role: &mut Option<String>, lines: &mut Vec<String>, out: &mut Vec<NormalizedMessage>| {
            if let Some(r) = role.take() {
                let text = lines.join("\n").trim().to_string();
                lines.clear();
                if !text.is_empty() {
                    out.push(NormalizedMessage {
                        role: r,
                        mode: None,
                        text,
                        tools: Vec::new(),
                    });
                }
            } else {
                lines.clear();
            }
        };

    for line in raw.lines() {
        let trimmed = line.trim();
        if trimmed.starts_with("```") {
            in_fence = !in_fence;
            if cur_role.is_none() && aider_user_block {
                cur_role = Some("assistant".into());
            }
            if cur_role.is_some() {
                cur_lines.push(line.to_string());
            }
            continue;
        }

        if !in_fence {
            // Aider session separator header
            if trimmed
                .to_ascii_lowercase()
                .starts_with("# aider chat started at")
            {
                flush(&mut cur_role, &mut cur_lines, &mut out);
                aider_user_block = false;
                continue;
            }

            // Explicit role heading like `### User` / `## Assistant:` / `#### user`
            if let Some((role, rest)) = parse_explicit_role_marker(trimmed) {
                flush(&mut cur_role, &mut cur_lines, &mut out);
                aider_user_block = false;
                cur_role = Some(role);
                if !rest.is_empty() {
                    cur_lines.push(rest);
                }
                continue;
            }

            // Aider-style user prompt lines (`#### <prompt>`)
            if let Some(prompt_text) = trimmed.strip_prefix("#### ") {
                if !aider_user_block || cur_role.as_deref() != Some("user") {
                    flush(&mut cur_role, &mut cur_lines, &mut out);
                    cur_role = Some("user".into());
                    aider_user_block = true;
                }
                cur_lines.push(prompt_text.to_string());
                continue;
            }

            if aider_user_block && cur_role.as_deref() == Some("user") && !trimmed.is_empty() {
                flush(&mut cur_role, &mut cur_lines, &mut out);
                cur_role = Some("assistant".into());
                aider_user_block = false;
            }
        }

        if cur_role.is_some() {
            cur_lines.push(line.to_string());
        }
    }

    flush(&mut cur_role, &mut cur_lines, &mut out);
    out
}

fn parse_explicit_role_marker(line: &str) -> Option<(String, String)> {
    let trimmed = line.trim();
    if trimmed.starts_with('#') {
        let heading = trimmed.trim_start_matches('#').trim();
        let (label, rest) = split_role_label(heading)?;
        return map_role_label(label).map(|r| (r, rest));
    }
    if let Some(after_bold) = trimmed.strip_prefix("**") {
        if let Some((label, after_close)) = after_bold.split_once("**") {
            let rest = after_close.trim_start_matches(':').trim().to_string();
            return map_role_label(label.trim_end_matches(':').trim()).map(|r| (r, rest));
        }
    }
    if let Some((label, rest)) = trimmed.split_once(':') {
        if let Some(r) = map_role_label(label.trim()) {
            return Some((r, rest.trim().to_string()));
        }
    }
    None
}

fn split_role_label(s: &str) -> Option<(&str, String)> {
    if let Some((l, r)) = s.split_once(':') {
        Some((l.trim(), r.trim().to_string()))
    } else if s.split_whitespace().count() == 1 {
        Some((s.trim(), String::new()))
    } else {
        None
    }
}

fn map_role_label(label: &str) -> Option<String> {
    match label.to_ascii_lowercase().as_str() {
        "user" | "human" | "prompt" => Some("user".into()),
        "assistant" | "ai" | "aider" | "model" | "bot" => Some("assistant".into()),
        "system" => Some("system".into()),
        "tool" => Some("tool".into()),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_test_dir(name: &str) -> PathBuf {
        let p = std::env::temp_dir().join(format!(
            "agx_decl_test_{name}_{}_{}",
            std::process::id(),
            Utc::now().timestamp_nanos_opt().unwrap_or(0)
        ));
        let _ = fs::remove_dir_all(&p);
        fs::create_dir_all(&p).unwrap();
        p
    }

    #[test]
    fn test_malformed_toml_and_missing_plugin_skipped_cleanly() {
        let dir = temp_test_dir("skip_bad");
        fs::write(dir.join("broken.toml"), "not = [valid toml").unwrap();
        fs::write(
            dir.join("missing-plugin.toml"),
            r#"
kind = "plugin"
id = "missing-plug"
command = ["/definitely/nonexistent/agx-plugin-bin"]
"#,
        )
        .unwrap();
        fs::write(
            dir.join("valid-md.toml"),
            r#"
kind = "declarative"
id = "aider-test"
display_name = "Aider"
discovery_roots = []
file_extensions = ["md"]
format = "markdown"
"#,
        )
        .unwrap();

        let loaded = load_custom_adapters_from(&dir);
        assert_eq!(loaded.len(), 1);
        assert_eq!(loaded[0].id(), "aider-test");
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn test_sqlite_declarative_readonly_and_markdown_parsing() {
        let dir = temp_test_dir("sqlite_md");
        let db_path = dir.join("sessions.db");
        {
            let conn = Connection::open(&db_path).unwrap();
            conn.execute_batch(
                "CREATE TABLE sessions (id TEXT, cwd TEXT, title TEXT, model TEXT, updated_at TEXT);
                 CREATE TABLE messages (session_id TEXT, seq INTEGER, role TEXT, text TEXT, tools TEXT, mode TEXT);
                 INSERT INTO sessions VALUES ('cur-1', '/repo/app', 'Fix Cursor SQLite', 'claude-4', '2026-12-16T01:00:00Z');
                 INSERT INTO messages VALUES ('cur-1', 1, 'user', 'Check cursor DB', '[]', 'plan');
                 INSERT INTO messages VALUES ('cur-1', 2, 'assistant', 'Opened read-only.', '[\"read_file\",\"grep\"]', 'act');",
            )
            .unwrap();
        }
        let before_bytes = fs::read(&db_path).unwrap();

        let adapter = DeclarativeAdapter::new(DeclarativeSpec {
            id: "cursor-test".into(),
            display_name: Some("Cursor".into()),
            discovery_roots: vec![db_path.to_string_lossy().into_owned()],
            file_extensions: vec!["db".into()],
            filename_glob: None,
            format: "sqlite".into(),
            messages_pointer: None,
            id_pointer: None,
            cwd_pointer: None,
            title_pointer: None,
            model_pointer: None,
            role_field: None,
            text_field: None,
            tools_field: None,
            user_roles: None,
            assistant_roles: None,
            sqlite_session_query: Some(
                "SELECT id, cwd, title, model, updated_at FROM sessions".into(),
            ),
            sqlite_message_query: Some(
                "SELECT role, text, tools, mode FROM messages WHERE session_id = ?1 ORDER BY seq ASC".into(),
            ),
            resume_command: vec!["cursor".into(), "{cwd}".into()],
            launch_command: vec!["cursor".into()],
        });

        let sessions = adapter.discover_sessions("host-a", true).unwrap();
        assert_eq!(sessions.len(), 1);
        assert_eq!(sessions[0].id, "cur-1");
        assert_eq!(sessions[0].raw_title, "Fix Cursor SQLite");
        let msgs = adapter
            .parse_messages_for_id(&db_path, &sessions[0].id)
            .unwrap();
        assert_eq!(msgs.len(), 2);
        assert_eq!(msgs[0].mode.as_deref(), Some("plan"));
        assert_eq!(msgs[1].tools, vec!["read_file", "grep"]);

        let after_bytes = fs::read(&db_path).unwrap();
        assert_eq!(before_bytes, after_bytes);

        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let wal_dir = dir.join("wal_ro");
            fs::create_dir_all(&wal_dir).unwrap();
            let wal_db = wal_dir.join("wal_sessions.db");
            {
                let conn = Connection::open(&wal_db).unwrap();
                conn.execute_batch(
                    "PRAGMA journal_mode=WAL;
                     CREATE TABLE sessions (id TEXT, cwd TEXT, title TEXT, model TEXT, updated_at TEXT);
                     INSERT INTO sessions VALUES ('wal-1', '/repo/wal', 'WAL RO test', 'gpt-5', '2026-12-16T01:00:00Z');
                     PRAGMA wal_checkpoint(TRUNCATE);",
                )
                .unwrap();
            }
            for entry in fs::read_dir(&wal_dir).unwrap().flatten() {
                fs::set_permissions(entry.path(), fs::Permissions::from_mode(0o444)).unwrap();
            }
            fs::set_permissions(&wal_dir, fs::Permissions::from_mode(0o555)).unwrap();

            let ro_conn = open_sqlite_readonly(&wal_db).unwrap();
            let title: String = ro_conn
                .query_row("SELECT title FROM sessions WHERE id = 'wal-1'", [], |r| {
                    r.get(0)
                })
                .unwrap();
            assert_eq!(title, "WAL RO test");

            fs::set_permissions(&wal_dir, fs::Permissions::from_mode(0o755)).unwrap();
            for entry in fs::read_dir(&wal_dir).unwrap().flatten() {
                fs::set_permissions(entry.path(), fs::Permissions::from_mode(0o644)).unwrap();
            }
        }

        let md = "# aider chat started at 2026-12-16 01:00:00\n\n#### Refactor cache key\n\nUpdated `cache.rs` to hash keys.\n";
        let md_msgs = parse_markdown_transcript(md);
        assert_eq!(md_msgs.len(), 2);
        assert_eq!(md_msgs[0].role, "user");
        assert_eq!(md_msgs[0].text, "Refactor cache key");
        assert_eq!(md_msgs[1].role, "assistant");
        assert!(md_msgs[1].text.contains("Updated `cache.rs`"));

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn test_reference_adapter_tomls_parse_cleanly() {
        for (name, content) in [
            (
                "cursor.toml",
                include_str!("../../docs/adapters/cursor.toml"),
            ),
            (
                "windsurf.toml",
                include_str!("../../docs/adapters/windsurf.toml"),
            ),
            ("aider.toml", include_str!("../../docs/adapters/aider.toml")),
            (
                "opencode.toml",
                include_str!("../../docs/adapters/opencode.toml"),
            ),
        ] {
            let parsed: CustomAdapterSpec =
                toml::from_str(content).unwrap_or_else(|e| panic!("failed to parse {name}: {e}"));
            match parsed {
                CustomAdapterSpec::Declarative(d) => assert!(!d.id.is_empty(), "{name} id empty"),
                CustomAdapterSpec::Plugin(_) => panic!("expected declarative in {name}"),
            }
        }
    }

    #[test]
    fn test_custom_adapter_precedence_and_parse_messages_from_bytes() {
        let _guard = crate::ENV_TEST_LOCK.lock().unwrap();
        let old_home = std::env::var("HOME").ok();
        let tmp_home = temp_test_dir("precedence_bytes");
        let adapters_dir = tmp_home.join(".agx/adapters");
        let windsurf_dir = tmp_home.join("windsurf_sessions");
        fs::create_dir_all(&adapters_dir).unwrap();
        fs::create_dir_all(&windsurf_dir).unwrap();

        // Collides with built-in "codex" -> built-in must win
        fs::write(
            adapters_dir.join("01-codex-override.toml"),
            r#"
kind = "declarative"
id = "codex"
display_name = "FakeCodex"
format = "json_array"
"#,
        )
        .unwrap();

        // Valid custom declarative adapter
        fs::write(
            adapters_dir.join("02-windsurf.toml"),
            format!(
                r#"
kind = "declarative"
id = "windsurf-unit"
display_name = "Windsurf"
discovery_roots = ["{}"]
file_extensions = ["json"]
format = "json_object"
id_pointer = "/id"
cwd_pointer = "/workspace"
title_pointer = "/title"
messages_pointer = "/messages"
"#,
                windsurf_dir.display()
            ),
        )
        .unwrap();

        fs::write(
            windsurf_dir.join("ws-1.json"),
            serde_json::json!({
                "id": "ws-1",
                "workspace": "/repo/ws",
                "title": "Add OAuth",
                "messages": [
                    {"role": "user", "content": "Add OAuth PKCE"},
                    {"role": "assistant", "content": "Added PKCE", "tools": ["write_file"]}
                ]
            })
            .to_string(),
        )
        .unwrap();

        std::env::set_var("HOME", &tmp_home);

        let all = crate::adapters::all_adapters();
        let codex = all.iter().find(|a| a.id() == "codex").unwrap();
        assert_eq!(codex.display_name(), "Codex"); // built-in took precedence

        let discovered = crate::adapters::discover_all_sessions("host-1", true, false);
        let ws = discovered
            .iter()
            .find(|s| s.agent == "windsurf-unit")
            .unwrap();
        assert_eq!(ws.id, "ws-1");
        let msgs = crate::adapters::parse_messages_for_session(ws);
        assert_eq!(msgs.len(), 2);
        assert_eq!(msgs[1].tools, vec!["write_file"]);

        // Test parse_messages_from_bytes with canonical envelope and custom format
        let canonical = serde_json::json!({
            "schema_version": "1.0.0",
            "messages": [
                {"turn": 1, "role": "user", "mode": null, "text": "Hello", "tools": []}
            ]
        });
        let parsed_canon = crate::adapters::parse_messages_from_bytes(
            "windsurf-unit",
            canonical.to_string().as_bytes(),
        );
        assert_eq!(parsed_canon.len(), 1);
        assert_eq!(parsed_canon[0].text, "Hello");

        let raw_ws = fs::read(windsurf_dir.join("ws-1.json")).unwrap();
        let parsed_ws = crate::adapters::parse_messages_from_bytes("windsurf-unit", &raw_ws);
        assert_eq!(parsed_ws.len(), 2);

        if let Some(h) = old_home {
            std::env::set_var("HOME", h);
        }
        let _ = fs::remove_dir_all(&tmp_home);
    }

    #[cfg(unix)]
    #[test]
    fn test_plugin_adapter_discover_and_parse_e2e() {
        use std::os::unix::fs::PermissionsExt;
        let _guard = crate::ENV_TEST_LOCK.lock().unwrap();
        let old_home = std::env::var("HOME").ok();
        let tmp_home = temp_test_dir("plugin_e2e");
        let adapters_dir = tmp_home.join(".agx/adapters");
        fs::create_dir_all(&adapters_dir).unwrap();

        let script_path = tmp_home.join("mock_plugin.sh");
        let msg_fixture = tmp_home.join("plug_msgs.json");
        fs::write(
            &msg_fixture,
            serde_json::json!([
                {"role": "user", "mode": null, "text": "Run plugin check", "tools": []},
                {"role": "assistant", "mode": "act", "text": "Plugin ok", "tools": ["bash"]}
            ])
            .to_string(),
        )
        .unwrap();
        fs::write(
            &script_path,
            format!(
                "#!/bin/sh\nif [ \"$1\" = \"discover\" ]; then\n  echo '[{{\"id\":\"plg-1\",\"cwd\":\"/tmp/ws\",\"raw_title\":\"Plugin Session\",\"model\":\"custom-1\",\"messages_path\":\"{}\"}}]' \nelif [ \"$1\" = \"parse\" ]; then\n  cat \"$2\"\nfi\n",
                msg_fixture.display()
            ),
        )
        .unwrap();
        let mut perms = fs::metadata(&script_path).unwrap().permissions();
        perms.set_mode(0o755);
        fs::set_permissions(&script_path, perms).unwrap();

        fs::write(
            adapters_dir.join("mock-plug.toml"),
            format!(
                r#"
kind = "plugin"
id = "mock-plug"
display_name = "MockPlugin"
command = ["{}"]
resume_command = ["mock-plug", "--resume", "{{id}}"]
"#,
                script_path.display()
            ),
        )
        .unwrap();

        std::env::set_var("HOME", &tmp_home);

        let sessions = crate::adapters::discover_all_sessions("host-p", true, false);
        let plug_sess = sessions.iter().find(|s| s.agent == "mock-plug").unwrap();
        assert_eq!(plug_sess.id, "plg-1");
        let msgs = crate::adapters::parse_messages_for_session(plug_sess);
        assert_eq!(msgs.len(), 2);
        assert_eq!(msgs[1].tools, vec!["bash"]);

        if let Some(h) = old_home {
            std::env::set_var("HOME", h);
        }
        let _ = fs::remove_dir_all(&tmp_home);
    }
}

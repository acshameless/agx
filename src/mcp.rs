use crate::adapters::{
    discover_all_sessions, find_adapter, heuristic_summary, parse_messages_for_session,
};
use crate::config::{handoffs_dir, load_config, sanitize_host_id};
use crate::distill::distill_session;
use crate::env_diff::{collect_env_fingerprint, compute_env_diff};
use crate::fork::{list_branches, load_branch, ForkBranchMeta};
use crate::handoff::{auto_match_local_cwd, run_pre_handoff_hook};
use crate::index::{session_to_indexable_doc, IndexableDoc, SearchFilter, SearchIndex, SearchMode};
use crate::model::{EnvFingerprint, NormalizedMessage, Session, SyncState};
use crate::redact::{redact_text, RedactionStats};
use crate::store::{load_store, store_key};
use anyhow::{anyhow, Result};
use chrono::{DateTime, Utc};
use serde_json::{json, Map, Value};
use std::fs;
use std::io::{BufRead, Write};
use std::path::PathBuf;

const SUPPORTED_PROTOCOLS: &[&str] = &["2024-11-05", "2025-03-26"];
const DEFAULT_PROTOCOL: &str = "2024-11-05";

#[derive(Debug, Clone, Default)]
pub struct McpServerConfig {
    pub workspace: Option<PathBuf>,
}

/// Index all discovered local/remote sessions AND forked branches (`is_fork = true`)
/// into `SearchIndex` strictly read-only on native agent directories.
pub fn sync_full_search_index(
    index: &SearchIndex,
    host_id: &str,
    include_remote: bool,
    force: bool,
) -> Result<usize> {
    let store = load_store();
    let sessions = discover_all_sessions(host_id, false, include_remote);
    let mut docs: Vec<IndexableDoc> = sessions
        .iter()
        .map(|s| {
            let msgs = parse_messages_for_session(s);
            let k = store_key(&s.host, &s.agent, &s.id, s.is_remote);
            session_to_indexable_doc(s, &msgs, store.get(&k))
        })
        .collect();

    if let Ok(branches) = list_branches(None) {
        for meta in branches {
            if let Ok((b_meta, b_msgs)) = load_branch(&meta.branch_id) {
                docs.push(branch_to_indexable_doc(&b_meta, &b_msgs));
            }
        }
    }

    index.sync_docs(&docs, force)
}

pub fn branch_to_indexable_doc(meta: &ForkBranchMeta, msgs: &[NormalizedMessage]) -> IndexableDoc {
    let mtime = DateTime::parse_from_rfc3339(&meta.updated_at)
        .map(|dt| dt.timestamp() as f64)
        .unwrap_or(0.0);
    IndexableDoc {
        session_key: format!("fork:{}", meta.branch_id),
        id: meta.branch_id.clone(),
        agent: meta.target_agent.clone(),
        host: meta.env_fingerprint.host.clone(),
        is_remote: false,
        is_fork: true,
        cwd: meta.target_cwd.clone(),
        updated_at: meta.updated_at.clone(),
        mtime,
        title: format!("[fork:{}] {}", meta.name, meta.root_session_id),
        summary: meta.summary.clone(),
        tags: vec![format!("branch:{}", meta.name)],
        decisions: meta.decisions.clone(),
        lessons: meta.lessons.clone(),
        messages: msgs.to_vec(),
    }
}

const MAX_MCP_LINE_BYTES: usize = 4 * 1024 * 1024;

pub fn serve_stdio(cfg: McpServerConfig) -> Result<()> {
    use std::io::Read;

    let stdin = std::io::stdin();
    let mut reader = stdin.lock();
    let stdout = std::io::stdout();
    let mut out = stdout.lock();

    loop {
        let mut buf = Vec::new();
        let n = (&mut reader)
            .take((MAX_MCP_LINE_BYTES + 1) as u64)
            .read_until(b'\n', &mut buf);
        match n {
            Ok(0) => break,
            Ok(_) => {
                if buf.len() > MAX_MCP_LINE_BYTES {
                    // Drain remainder of oversized line until newline so stream stays framed
                    let mut discard = Vec::new();
                    if !buf.ends_with(b"\n") {
                        let _ = reader.read_until(b'\n', &mut discard);
                    }
                    let resp = jsonrpc_error(
                        Value::Null,
                        -32600,
                        "Invalid Request: payload exceeds 4 MiB limit",
                    );
                    let encoded = serde_json::to_string(&resp)?;
                    writeln!(out, "{encoded}")?;
                    out.flush()?;
                    continue;
                }
                let line = String::from_utf8_lossy(&buf);
                if line.trim().is_empty() {
                    continue;
                }
                if let Some(resp) = handle_jsonrpc_line(&line, &cfg) {
                    let encoded = serde_json::to_string(&resp)?;
                    writeln!(out, "{encoded}")?;
                    out.flush()?;
                }
            }
            Err(e) => {
                eprintln!("[agx mcp] stdin read error: {e}");
                break;
            }
        }
    }
    Ok(())
}

pub fn handle_jsonrpc_line(line: &str, cfg: &McpServerConfig) -> Option<Value> {
    if line.trim().is_empty() {
        return None;
    }
    if line.len() > MAX_MCP_LINE_BYTES {
        return Some(jsonrpc_error(
            Value::Null,
            -32600,
            "Invalid Request: payload exceeds 4 MiB limit",
        ));
    }

    let parsed: Value = match serde_json::from_str(line) {
        Ok(v) => v,
        Err(e) => {
            return Some(jsonrpc_error(
                Value::Null,
                -32700,
                &format!("Parse error: {e}"),
            ));
        }
    };

    let Some(obj) = parsed.as_object() else {
        return Some(jsonrpc_error(
            Value::Null,
            -32600,
            "Invalid Request: expected JSON object",
        ));
    };

    let id_opt = obj.get("id").cloned();

    if obj.get("jsonrpc").and_then(|v| v.as_str()) != Some("2.0") {
        return Some(jsonrpc_error(
            id_opt.unwrap_or(Value::Null),
            -32600,
            "Invalid Request: jsonrpc must be \"2.0\"",
        ));
    }

    let Some(method) = obj
        .get("method")
        .and_then(|v| v.as_str())
        .map(str::trim)
        .filter(|s| !s.is_empty())
    else {
        return Some(jsonrpc_error(
            id_opt.unwrap_or(Value::Null),
            -32600,
            "Invalid Request: missing or invalid method",
        ));
    };

    // Notifications (no `id` field) must not produce a JSON-RPC response.
    let id = id_opt?;

    let params = match obj.get("params") {
        Some(v) => v.clone(),
        None => Value::Object(Map::new()),
    };

    match method {
        "initialize" => {
            let requested_ver = params
                .get("protocolVersion")
                .and_then(|v| v.as_str())
                .unwrap_or("");
            let negotiated = if SUPPORTED_PROTOCOLS.contains(&requested_ver) {
                requested_ver
            } else {
                DEFAULT_PROTOCOL
            };
            Some(jsonrpc_ok(
                id,
                json!({
                    "protocolVersion": negotiated,
                    "capabilities": {
                        "tools": {
                            "listChanged": false
                        }
                    },
                    "serverInfo": {
                        "name": "agx",
                        "version": env!("CARGO_PKG_VERSION")
                    }
                }),
            ))
        }
        "ping" => Some(jsonrpc_ok(id, json!({}))),
        "tools/list" => Some(jsonrpc_ok(id, json!({ "tools": tool_definitions() }))),
        "tools/call" => match handle_tools_call(&params, cfg) {
            Ok(res) => Some(jsonrpc_ok(id, res)),
            Err((code, msg)) => Some(jsonrpc_error(id, code, &msg)),
        },
        _ => Some(jsonrpc_error(
            id,
            -32601,
            &format!("Method not found: {method}"),
        )),
    }
}

fn jsonrpc_ok(id: Value, result: Value) -> Value {
    json!({
        "jsonrpc": "2.0",
        "id": id,
        "result": result
    })
}

fn jsonrpc_error(id: Value, code: i64, message: &str) -> Value {
    json!({
        "jsonrpc": "2.0",
        "id": id,
        "error": {
            "code": code,
            "message": message
        }
    })
}

fn tool_ok(text: String, structured: Value) -> Value {
    json!({
        "content": [
            {
                "type": "text",
                "text": text
            }
        ],
        "structuredContent": structured,
        "isError": false
    })
}

fn tool_error(message: &str) -> Value {
    json!({
        "content": [
            {
                "type": "text",
                "text": message
            }
        ],
        "isError": true
    })
}

fn tool_definitions() -> Value {
    json!([
        {
            "name": "search_sessions",
            "description": "Search local, remote, and forked AI coding agent sessions offline using hybrid BM25 + local semantic retrieval.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "query": { "type": "string", "description": "Search query (empty returns most recent matching sessions)" },
                    "agent": { "type": "string", "description": "Filter by agent ID (e.g. claude-code, codex, cline, kiro, gemini)" },
                    "cwd": { "type": "string", "description": "Filter by workspace directory prefix (defaults to --workspace if configured)" },
                    "mode": { "type": "string", "enum": ["hybrid", "bm25", "semantic"], "default": "hybrid" },
                    "limit": { "type": "integer", "minimum": 1, "maximum": 50, "default": 10 },
                    "include_remote": { "type": "boolean", "default": true }
                },
                "additionalProperties": false
            }
        },
        {
            "name": "get_handoff",
            "description": "Generate a cross-agent/cross-machine handoff context (EnvDiff, distilled decisions & lessons, recent turns) for a session or forked branch.",
            "inputSchema": {
                "type": "object",
                "required": ["session_id"],
                "properties": {
                    "session_id": { "type": "string", "description": "Session ID, prefix, <agent>:<id>, or branch ID" },
                    "target_agent": { "type": "string", "description": "Target agent ID (defaults to source agent)" },
                    "target_cwd": { "type": "string", "description": "Target workspace directory (defaults to --workspace or matched repo)" },
                    "start_turn": { "type": "integer", "minimum": 1 },
                    "end_turn": { "type": "integer", "minimum": 1 },
                    "branch": { "type": "string", "description": "Optional forked branch name or branch_id" },
                    "write_files": { "type": "boolean", "default": false, "description": "Write handoff.md/transcript.md under ~/.agx/handoffs/ when true" }
                },
                "additionalProperties": false
            }
        },
        {
            "name": "read_transcript_range",
            "description": "Read a specific 1-based inclusive turn range from a session or forked branch transcript without flooding context.",
            "inputSchema": {
                "type": "object",
                "required": ["session_id"],
                "properties": {
                    "session_id": { "type": "string", "description": "Session ID, prefix, <agent>:<id>, or branch ID" },
                    "start_turn": { "type": "integer", "minimum": 1, "default": 1 },
                    "end_turn": { "type": "integer", "minimum": 1 },
                    "branch": { "type": "string", "description": "Optional forked branch name or branch_id" },
                    "redact": { "type": "boolean", "default": true },
                    "max_chars_per_turn": { "type": "integer", "minimum": 1 }
                },
                "additionalProperties": false
            }
        },
        {
            "name": "list_branches",
            "description": "List forked session branches stored read-only-safely under ~/.agx/forks/.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "session_id": { "type": "string", "description": "Optional session or branch prefix filter" }
                },
                "additionalProperties": false
            }
        },
        {
            "name": "list_skills",
            "description": "List shared skills, rules, and roles across ~/.agx/skills/, ~/.agx/distilled/, agent-native skill dirs, and the active workspace.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "kind": { "type": "string", "enum": ["skill", "rule", "role"], "description": "Optional kind filter" },
                    "query": { "type": "string", "description": "Optional substring filter on name or summary" }
                },
                "additionalProperties": false
            }
        },
        {
            "name": "get_skill",
            "description": "Read a shared skill, rule, or role by name (automatically secret-redacted).",
            "inputSchema": {
                "type": "object",
                "required": ["name"],
                "properties": {
                    "name": { "type": "string", "description": "Skill, rule, or role name (or prefix)" }
                },
                "additionalProperties": false
            }
        },
        {
            "name": "save_memory",
            "description": "Save a durable engineering decision, lesson, or summary into the shared ~/.agx/ hub so other agents can recall it.",
            "inputSchema": {
                "type": "object",
                "required": ["session_id"],
                "properties": {
                    "session_id": { "type": "string", "description": "Session ID or shared memory topic key (e.g. 'claude-code:cc-01' or 'auth-architecture')" },
                    "agent": { "type": "string", "description": "Originating agent name (default: 'shared')" },
                    "summary": { "type": "string", "description": "Concise summary of the context or decision" },
                    "decisions": { "type": "array", "items": { "type": "string" }, "description": "Durable decisions to record" },
                    "lessons": { "type": "array", "items": { "type": "string" }, "description": "Pitfalls or lessons learned to record" },
                    "tags": { "type": "array", "items": { "type": "string" }, "description": "Optional tags" }
                },
                "additionalProperties": false
            }
        }
    ])
}

fn reject_unknown_args(
    args: &Map<String, Value>,
    allowed: &[&str],
) -> std::result::Result<(), (i64, String)> {
    for k in args.keys() {
        if !allowed.contains(&k.as_str()) {
            return Err((-32602, format!("Invalid params: unknown argument `{k}`")));
        }
    }
    Ok(())
}

fn handle_tools_call(
    params: &Value,
    cfg: &McpServerConfig,
) -> std::result::Result<Value, (i64, String)> {
    let Some(obj) = params.as_object() else {
        return Err((-32602, "Invalid params: expected object".into()));
    };
    let Some(name) = obj
        .get("name")
        .and_then(|v| v.as_str())
        .map(str::trim)
        .filter(|s| !s.is_empty())
    else {
        return Err((-32602, "Invalid params: missing tool name".into()));
    };

    let empty_map = Map::new();
    let args = match obj.get("arguments") {
        None | Some(Value::Null) => &empty_map,
        Some(Value::Object(m)) => m,
        Some(_) => return Err((-32602, "Invalid params: arguments must be an object".into())),
    };

    match name {
        "search_sessions" => {
            reject_unknown_args(
                args,
                &["query", "agent", "cwd", "mode", "limit", "include_remote"],
            )?;
            tool_search_sessions(args, cfg)
        }
        "get_handoff" => {
            reject_unknown_args(
                args,
                &[
                    "session_id",
                    "target_agent",
                    "target_cwd",
                    "start_turn",
                    "end_turn",
                    "branch",
                    "write_files",
                ],
            )?;
            tool_get_handoff(args, cfg)
        }
        "read_transcript_range" => {
            reject_unknown_args(
                args,
                &[
                    "session_id",
                    "start_turn",
                    "end_turn",
                    "branch",
                    "redact",
                    "max_chars_per_turn",
                ],
            )?;
            tool_read_transcript_range(args)
        }
        "list_branches" => {
            reject_unknown_args(args, &["session_id"])?;
            tool_list_branches(args)
        }
        "list_skills" => {
            reject_unknown_args(args, &["kind", "query"])?;
            tool_list_skills(args, cfg)
        }
        "get_skill" => {
            reject_unknown_args(args, &["name"])?;
            tool_get_skill(args, cfg)
        }
        "save_memory" => {
            reject_unknown_args(
                args,
                &[
                    "session_id",
                    "agent",
                    "summary",
                    "decisions",
                    "lessons",
                    "tags",
                ],
            )?;
            tool_save_memory(args)
        }
        other => Err((-32602, format!("Unknown tool: {other}"))),
    }
}

fn tool_list_skills(
    args: &Map<String, Value>,
    cfg: &McpServerConfig,
) -> std::result::Result<Value, (i64, String)> {
    let kind_filter = opt_string(args, "kind")?.map(|s| s.to_ascii_lowercase());
    let query_filter = opt_string(args, "query")?.map(|s| s.to_ascii_lowercase());
    let ws = cfg.workspace.as_deref().map(std::path::Path::new);
    let skills: Vec<_> = crate::skills::list_skills(ws)
        .into_iter()
        .filter(|s| {
            kind_filter
                .as_deref()
                .map(|k| s.kind.eq_ignore_ascii_case(k))
                .unwrap_or(true)
        })
        .filter(|s| {
            query_filter
                .as_deref()
                .map(|q| {
                    s.name.to_ascii_lowercase().contains(q)
                        || s.summary.to_ascii_lowercase().contains(q)
                })
                .unwrap_or(true)
        })
        .collect();
    let payload = json!({
        "count": skills.len(),
        "skills": skills,
    });
    let text = serde_json::to_string_pretty(&payload).unwrap_or_else(|_| "{}".into());
    Ok(tool_ok(text, payload))
}

fn tool_get_skill(
    args: &Map<String, Value>,
    cfg: &McpServerConfig,
) -> std::result::Result<Value, (i64, String)> {
    let Some(name) = opt_string(args, "name")? else {
        return Err((-32602, "Invalid params: `name` is required".into()));
    };
    let ws = cfg.workspace.as_deref().map(std::path::Path::new);
    let (record, content) = crate::skills::get_skill(&name, ws)
        .map_err(|e| (-32004, format!("Skill not found: {e}")))?;
    let payload = json!({
        "skill": record,
        "content": content,
    });
    Ok(tool_ok(content, payload))
}

fn opt_string_vec(
    args: &Map<String, Value>,
    key: &str,
) -> std::result::Result<Vec<String>, (i64, String)> {
    match args.get(key) {
        None | Some(Value::Null) => Ok(Vec::new()),
        Some(Value::Array(arr)) => {
            let mut out = Vec::new();
            for v in arr {
                let Some(s) = v.as_str() else {
                    return Err((
                        -32602,
                        format!("Invalid params: `{key}` elements must be strings"),
                    ));
                };
                let t = s.trim();
                if !t.is_empty() {
                    out.push(t.to_string());
                }
            }
            Ok(out)
        }
        Some(_) => Err((
            -32602,
            format!("Invalid params: `{key}` must be an array of strings"),
        )),
    }
}

fn tool_save_memory(args: &Map<String, Value>) -> std::result::Result<Value, (i64, String)> {
    let Some(raw_id) = opt_string(args, "session_id")? else {
        return Err((-32602, "Invalid params: `session_id` is required".into()));
    };
    let agent = opt_string(args, "agent")?.unwrap_or_else(|| "shared".into());
    let summary_in = opt_string(args, "summary")?.unwrap_or_default();
    let decisions_in = opt_string_vec(args, "decisions")?;
    let lessons_in = opt_string_vec(args, "lessons")?;
    let tags_in = opt_string_vec(args, "tags")?;

    let mut rstats = RedactionStats::default();
    let summary = redact_text(&summary_in, &mut rstats);
    let decisions: Vec<String> = decisions_in
        .iter()
        .map(|d| redact_text(d, &mut rstats))
        .collect();
    let lessons: Vec<String> = lessons_in
        .iter()
        .map(|l| redact_text(l, &mut rstats))
        .collect();
    let tags: Vec<String> = tags_in
        .iter()
        .map(|t| redact_text(t, &mut rstats))
        .collect();

    let key = if raw_id.contains(':') {
        raw_id.clone()
    } else {
        format!("{agent}:{raw_id}")
    };

    let mut decisions_added = 0usize;
    let mut lessons_added = 0usize;
    crate::store::update_store(|store| {
        let entry = store.entry(key.clone()).or_default();
        if !summary.is_empty() {
            entry.summary = summary.clone();
        }
        for d in &decisions {
            if !entry.decisions.contains(d) {
                entry.decisions.push(d.clone());
                decisions_added += 1;
            }
        }
        for l in &lessons {
            if !entry.lessons.contains(l) {
                entry.lessons.push(l.clone());
                lessons_added += 1;
            }
        }
        for t in &tags {
            if !entry.tags.contains(t) {
                entry.tags.push(t.clone());
            }
        }
        entry.updated_at = chrono::Utc::now().to_rfc3339();
    })
    .map_err(|e| (-32000, format!("Failed to save shared memory: {e}")))?;

    let payload = json!({
        "saved": true,
        "key": key,
        "redacted_secrets": rstats.redacted,
        "decisions_added": decisions_added,
        "lessons_added": lessons_added,
    });
    let text = format!(
        "Saved shared memory under `{key}` ({decisions_added} decision(s) added, {lessons_added} lesson(s) added, {} secret(s) redacted).",
        rstats.redacted
    );
    Ok(tool_ok(text, payload))
}

fn opt_string(
    args: &Map<String, Value>,
    key: &str,
) -> std::result::Result<Option<String>, (i64, String)> {
    match args.get(key) {
        None | Some(Value::Null) => Ok(None),
        Some(Value::String(s)) => Ok(Some(s.clone())),
        Some(_) => Err((-32602, format!("Invalid params: `{key}` must be a string"))),
    }
}

fn opt_bool(
    args: &Map<String, Value>,
    key: &str,
    default: bool,
) -> std::result::Result<bool, (i64, String)> {
    match args.get(key) {
        None | Some(Value::Null) => Ok(default),
        Some(Value::Bool(b)) => Ok(*b),
        Some(_) => Err((-32602, format!("Invalid params: `{key}` must be a boolean"))),
    }
}

fn opt_pos_usize(
    args: &Map<String, Value>,
    key: &str,
) -> std::result::Result<Option<usize>, (i64, String)> {
    match args.get(key) {
        None | Some(Value::Null) => Ok(None),
        Some(Value::Number(n)) => {
            let Some(v) = n.as_u64() else {
                return Err((
                    -32602,
                    format!("Invalid params: `{key}` must be an integer >= 1"),
                ));
            };
            if v == 0 {
                return Err((-32602, format!("Invalid params: `{key}` must be >= 1")));
            }
            Ok(Some(v as usize))
        }
        Some(_) => Err((
            -32602,
            format!("Invalid params: `{key}` must be an integer >= 1"),
        )),
    }
}

fn tool_search_sessions(
    args: &Map<String, Value>,
    cfg: &McpServerConfig,
) -> std::result::Result<Value, (i64, String)> {
    let query = opt_string(args, "query")?.unwrap_or_default();
    let agent = opt_string(args, "agent")?.and_then(|s| {
        let t = s.trim().to_string();
        if t.is_empty() {
            None
        } else {
            Some(t)
        }
    });
    let cwd = match opt_string(args, "cwd")? {
        Some(s) => {
            let t = s.trim().to_string();
            if t.is_empty() {
                None
            } else {
                Some(t)
            }
        }
        None => cfg
            .workspace
            .as_ref()
            .map(|p| p.to_string_lossy().into_owned()),
    };
    let mode_raw = opt_string(args, "mode")?.unwrap_or_else(|| "hybrid".into());
    let mode: SearchMode = mode_raw
        .parse()
        .map_err(|e: anyhow::Error| (-32602, format!("Invalid params: {e}")))?;
    let limit = opt_pos_usize(args, "limit")?.unwrap_or(10).min(50);
    let include_remote = opt_bool(args, "include_remote", true)?;

    let agx_cfg = load_config();
    let host_id = sanitize_host_id(&agx_cfg.host_name);

    let idx = SearchIndex::open_default()
        .map_err(|e| (-32603, format!("Failed to open search index: {e}")))?;
    if let Err(e) = sync_full_search_index(&idx, &host_id, include_remote, false) {
        eprintln!("[agx mcp] search index sync warning: {e}");
    }

    let filter = SearchFilter {
        agent,
        cwd,
        include_remote,
        include_forks: true,
    };
    let hits = idx
        .search(&query, mode, &filter, limit)
        .map_err(|e| (-32603, format!("Search failed: {e}")))?;

    let mode_str = match mode {
        SearchMode::Bm25 => "bm25",
        SearchMode::Semantic => "semantic",
        SearchMode::Hybrid => "hybrid",
    };

    let mut rstats = RedactionStats::default();
    let results_json: Vec<Value> = hits
        .iter()
        .map(|h| {
            let safe_cwd = redact_text(&h.cwd, &mut rstats);
            let safe_summary = redact_text(&h.summary, &mut rstats);
            let safe_raw_title = redact_text(&h.raw_title, &mut rstats);
            let safe_tags: Vec<String> =
                h.tags.iter().map(|t| redact_text(t, &mut rstats)).collect();
            let safe_decisions: Vec<String> = h
                .decisions
                .iter()
                .map(|d| redact_text(d, &mut rstats))
                .collect();
            let safe_lessons: Vec<String> = h
                .lessons
                .iter()
                .map(|l| redact_text(l, &mut rstats))
                .collect();
            json!({
                "id": h.id,
                "agent": h.agent,
                "host": h.host,
                "is_remote": h.is_remote,
                "is_fork": h.is_fork,
                "cwd": safe_cwd,
                "updated_at": h.updated_at,
                "summary": safe_summary,
                "raw_title": safe_raw_title,
                "tags": safe_tags,
                "decisions": safe_decisions,
                "lessons": safe_lessons,
                "turn_count": h.turn_count,
                "score": h.score
            })
        })
        .collect();

    let text = if hits.is_empty() {
        format!("No matching sessions found (mode={mode_str}).")
    } else {
        let mut lines = vec![format!(
            "Found {} session(s) (mode={mode_str}):",
            hits.len()
        )];
        for (i, r) in results_json.iter().enumerate() {
            let summary_s = r["summary"].as_str().unwrap_or("");
            let raw_title_s = r["raw_title"].as_str().unwrap_or("");
            let title = if !summary_s.is_empty() {
                summary_s
            } else {
                raw_title_s
            };
            let fork_badge = if r["is_fork"].as_bool().unwrap_or(false) {
                " [fork]"
            } else {
                ""
            };
            let remote_badge = if r["is_remote"].as_bool().unwrap_or(false) {
                " [remote]"
            } else {
                ""
            };
            lines.push(format!(
                "{}. {}:{} ({}{}{} | {} | {} turns | score={:.3}) — {}",
                i + 1,
                r["agent"].as_str().unwrap_or(""),
                r["id"].as_str().unwrap_or(""),
                r["host"].as_str().unwrap_or(""),
                remote_badge,
                fork_badge,
                r["cwd"].as_str().unwrap_or(""),
                r["turn_count"].as_u64().unwrap_or(0),
                r["score"].as_f64().unwrap_or(0.0),
                title
            ));
        }
        lines.join("\n")
    };

    Ok(tool_ok(
        text,
        json!({
            "total": hits.len(),
            "mode": mode_str,
            "results": results_json
        }),
    ))
}

struct ResolvedSessionData {
    session: Session,
    msgs: Vec<NormalizedMessage>,
    decisions: Vec<String>,
    lessons: Vec<String>,
    branch_meta: Option<ForkBranchMeta>,
}

fn branch_meta_to_session(meta: &ForkBranchMeta) -> Session {
    Session {
        id: meta.branch_id.clone(),
        agent: meta.target_agent.clone(),
        host: meta.env_fingerprint.host.clone(),
        is_remote: false,
        shared: false,
        sync_state: SyncState::Local,
        raw_title: format!("[fork:{}] {}", meta.name, meta.root_session_id),
        summary: meta.summary.clone(),
        tags: vec![format!("branch:{}", meta.name)],
        favorite: false,
        cwd: meta.target_cwd.clone(),
        status: "fork".into(),
        model: meta.parent_agent.clone(),
        updated_at: meta.updated_at.clone(),
        mtime: 0.0,
        messages_path: None,
        touched_files: meta.touched_files.clone(),
        used_tools: meta.used_tools.clone(),
        env_fingerprint: Some(meta.env_fingerprint.clone()),
        lineage: Some(meta.lineage.clone()),
    }
}

fn resolve_session_or_branch(
    session_id: &str,
    branch_opt: Option<&str>,
    host_id: &str,
) -> Result<ResolvedSessionData> {
    if let Some(branch_ref) = branch_opt.map(str::trim).filter(|s| !s.is_empty()) {
        let (meta, msgs) = load_branch(branch_ref)?;
        let session = branch_meta_to_session(&meta);
        let decisions = meta.decisions.clone();
        let lessons = meta.lessons.clone();
        return Ok(ResolvedSessionData {
            session,
            msgs,
            decisions,
            lessons,
            branch_meta: Some(meta),
        });
    }

    let sessions = discover_all_sessions(host_id, true, true);
    if let Some(exact) = sessions
        .iter()
        .find(|s| s.id == session_id || format!("{}:{}", s.agent, s.id) == session_id)
    {
        return Ok(build_resolved_from_session(exact));
    }

    let prefix_matches: Vec<&Session> = sessions
        .iter()
        .filter(|s| s.id.starts_with(session_id))
        .collect();
    match prefix_matches.len() {
        1 => return Ok(build_resolved_from_session(prefix_matches[0])),
        n if n > 1 => {
            return Err(anyhow!(
                "Ambiguous session prefix `{session_id}` ({n} matches); specify full id or <agent>:<id>"
            ));
        }
        _ => {}
    }

    if let Ok((meta, msgs)) = load_branch(session_id) {
        let session = branch_meta_to_session(&meta);
        let decisions = meta.decisions.clone();
        let lessons = meta.lessons.clone();
        return Ok(ResolvedSessionData {
            session,
            msgs,
            decisions,
            lessons,
            branch_meta: Some(meta),
        });
    }

    Err(anyhow!("Session not found: {session_id}"))
}

fn build_resolved_from_session(sess: &Session) -> ResolvedSessionData {
    let msgs = parse_messages_for_session(sess);
    let store = load_store();
    let k = store_key(&sess.host, &sess.agent, &sess.id, sess.is_remote);
    let cached = store.get(&k);
    let decisions = cached.map(|c| c.decisions.clone()).unwrap_or_default();
    let lessons = cached.map(|c| c.lessons.clone()).unwrap_or_default();
    ResolvedSessionData {
        session: sess.clone(),
        msgs,
        decisions,
        lessons,
        branch_meta: None,
    }
}

fn tool_get_handoff(
    args: &Map<String, Value>,
    cfg: &McpServerConfig,
) -> std::result::Result<Value, (i64, String)> {
    let session_id_opt = opt_string(args, "session_id")?;
    let branch_opt = opt_string(args, "branch")?;
    let target_agent_opt = opt_string(args, "target_agent")?;
    let target_cwd_opt = opt_string(args, "target_cwd")?;
    let start_turn_opt = opt_pos_usize(args, "start_turn")?;
    let end_turn_opt = opt_pos_usize(args, "end_turn")?;
    let write_files = opt_bool(args, "write_files", false)?;

    if let (Some(s), Some(e)) = (start_turn_opt, end_turn_opt) {
        if e < s {
            return Err((
                -32602,
                "Invalid params: `end_turn` must be >= `start_turn`".into(),
            ));
        }
    }

    let Some(session_id) = session_id_opt
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
    else {
        return Ok(tool_error("Missing required parameter: session_id"));
    };

    let agx_cfg = load_config();
    let host_id = sanitize_host_id(&agx_cfg.host_name);

    let resolved = match resolve_session_or_branch(&session_id, branch_opt.as_deref(), &host_id) {
        Ok(r) => r,
        Err(e) => return Ok(tool_error(&e.to_string())),
    };
    if resolved.session.status == "locked" {
        return Ok(tool_error(
            "Session is E2EE-locked; configure AGX_E2EE_PASSPHRASE or key_file first",
        ));
    }

    let total_turns = resolved.msgs.len();
    let start_turn = start_turn_opt.unwrap_or(1);
    if (total_turns > 0 && start_turn > total_turns) || (total_turns == 0 && start_turn > 1) {
        return Ok(tool_error("start_turn exceeds total_turns"));
    }
    let end_turn = if total_turns == 0 {
        0
    } else {
        end_turn_opt.unwrap_or(total_turns).min(total_turns)
    };
    let sliced_msgs: Vec<NormalizedMessage> = if total_turns == 0 {
        Vec::new()
    } else {
        resolved.msgs[(start_turn - 1)..end_turn].to_vec()
    };

    let eff_target_agent = target_agent_opt
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| resolved.session.agent.clone());

    if find_adapter(&eff_target_agent).is_none() {
        return Ok(tool_error(&format!(
            "Unsupported target agent `{eff_target_agent}`"
        )));
    }

    let eff_target_cwd = match target_cwd_opt
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
    {
        Some(c) => {
            if !std::path::Path::new(&c).is_dir() {
                return Err((
                    -32602,
                    format!(
                        "Invalid params: `target_cwd` does not exist or is not a directory: {c}"
                    ),
                ));
            }
            c
        }
        None => match cfg.workspace.as_ref() {
            Some(ws) => ws.to_string_lossy().into_owned(),
            None => {
                let fallback = std::env::current_dir()
                    .map(|p| p.to_string_lossy().into_owned())
                    .unwrap_or_default();
                auto_match_local_cwd(&resolved.session, &fallback)
            }
        },
    };

    let src_fp = resolved
        .session
        .env_fingerprint
        .clone()
        .unwrap_or_else(|| EnvFingerprint {
            host: resolved.session.host.clone(),
            agent: resolved.session.agent.clone(),
            cwd_display: resolved.session.cwd.clone(),
            ..Default::default()
        });
    let dst_fp = collect_env_fingerprint(&host_id, &eff_target_agent, &eff_target_cwd);
    let diff = compute_env_diff(&src_fp, &dst_fp, &resolved.session.used_tools);

    let is_sliced = start_turn_opt.is_some() || end_turn_opt.is_some();
    let has_cached = !is_sliced
        && !resolved.session.summary.is_empty()
        && (!resolved.decisions.is_empty() || !resolved.lessons.is_empty());
    let (summary, decisions, lessons) = if has_cached {
        (
            resolved.session.summary.clone(),
            resolved.decisions.clone(),
            resolved.lessons.clone(),
        )
    } else {
        let distilled = distill_session(&agx_cfg, &resolved.session, &sliced_msgs);
        let summary = if !resolved.session.summary.is_empty() && !is_sliced {
            resolved.session.summary.clone()
        } else if !distilled.summary.is_empty() {
            distilled.summary.clone()
        } else {
            heuristic_summary(&resolved.session, &sliced_msgs)
        };
        let decisions = if !resolved.decisions.is_empty() && !is_sliced {
            resolved.decisions.clone()
        } else {
            distilled.decisions
        };
        let lessons = if !resolved.lessons.is_empty() && !is_sliced {
            resolved.lessons.clone()
        } else {
            distilled.lessons
        };
        let (summary, decisions, lessons) = (summary, decisions, lessons);
        (summary, decisions, lessons)
    };
    let mut dto_stats = RedactionStats::default();
    let summary = redact_text(&summary, &mut dto_stats);
    let decisions: Vec<String> = decisions
        .iter()
        .map(|d| redact_text(d, &mut dto_stats))
        .collect();
    let lessons: Vec<String> = lessons
        .iter()
        .map(|l| redact_text(l, &mut dto_stats))
        .collect();
    let mut diff = diff;
    diff.critical = diff
        .critical
        .iter()
        .map(|s| redact_text(s, &mut dto_stats))
        .collect();
    diff.warn = diff
        .warn
        .iter()
        .map(|s| redact_text(s, &mut dto_stats))
        .collect();
    diff.info = diff
        .info
        .iter()
        .map(|s| redact_text(s, &mut dto_stats))
        .collect();
    let safe_target_cwd = redact_text(&eff_target_cwd, &mut dto_stats);

    let mut handoff_md_path_str: Option<String> = None;
    let mut transcript_md_path_str: Option<String> = None;

    let mut md = String::new();
    if let Some(ref bmeta) = resolved.branch_meta {
        md.push_str("# agx Forked Branch Handoff Pack\n\n");
        md.push_str(&format!("- **Branch ID**: `{}`\n", bmeta.branch_id));
        md.push_str(&format!("- **Branch Name**: `{}`\n", bmeta.name));
        md.push_str(&format!(
            "- **Root Session**: `{}` (`{}` on `{}`)\n",
            bmeta.root_session_id, bmeta.lineage.origin_agent, bmeta.lineage.origin_host
        ));
    } else {
        md.push_str("# agx Session Handoff Pack\n\n");
        md.push_str(&format!(
            "- **Source**: `{}` on `{}` (`{}`)\n",
            resolved.session.agent, resolved.session.host, resolved.session.id
        ));
    }
    md.push_str(&format!(
        "- **Target**: `{eff_target_agent}` on `{}` (`{eff_target_cwd}`)\n",
        dst_fp.host
    ));
    if total_turns > 0 {
        md.push_str(&format!(
            "- **Turn Scope**: `{start_turn}..{end_turn}` (of `{total_turns}` total turns)\n"
        ));
    }
    md.push_str(&format!(
        "- **Generated**: `{}`\n\n",
        Utc::now().to_rfc3339()
    ));

    md.push_str("## 1. Summary & Distilled Context\n\n");
    md.push_str(&format!("{summary}\n\n"));
    if !decisions.is_empty() {
        md.push_str("### Decisions\n");
        for d in &decisions {
            md.push_str(&format!("- {d}\n"));
        }
        md.push('\n');
    }
    if !lessons.is_empty() {
        md.push_str("### Lessons\n");
        for l in &lessons {
            md.push_str(&format!("- {l}\n"));
        }
        md.push('\n');
    }
    if !resolved.session.touched_files.is_empty() {
        md.push_str(&format!(
            "- **Touched Files**: `{}`\n",
            resolved.session.touched_files.join("`, `")
        ));
    }
    if !resolved.session.used_tools.is_empty() {
        md.push_str(&format!(
            "- **Tools Used in Source**: `{}`\n",
            resolved.session.used_tools.join("`, `")
        ));
    }
    md.push('\n');

    md.push_str("## 2. Environment Compatibility Diff\n\n");
    if diff.critical.is_empty() && diff.warn.is_empty() && diff.info.is_empty() {
        md.push_str("- Environments match closely (no critical/warn differences detected).\n\n");
    } else {
        for c in &diff.critical {
            md.push_str(&format!("- **[CRITICAL]** {c}\n"));
        }
        for w in &diff.warn {
            md.push_str(&format!("- **[WARN]** {w}\n"));
        }
        for i in &diff.info {
            md.push_str(&format!("- **[INFO]** {i}\n"));
        }
        md.push('\n');
    }

    if write_files {
        let dir_slug = if let Some(ref bmeta) = resolved.branch_meta {
            crate::handoff::safe_handoff_dir_slug("fork", &bmeta.branch_id)
        } else {
            crate::handoff::safe_handoff_dir_slug(&resolved.session.agent, &resolved.session.id)
        };
        let out_dir = handoffs_dir().join(dir_slug);
        if let Err(e) = fs::create_dir_all(&out_dir) {
            return Err((-32603, format!("Failed to create handoff dir: {e}")));
        }
        let transcript_path = out_dir.join("transcript.md");
        let handoff_path = out_dir.join("handoff.md");
        let latest_path = handoffs_dir().join("latest.md");

        let mut rstats = RedactionStats::default();
        let raw_transcript_md = crate::handoff::render_indexed_transcript_from(
            &resolved.session,
            &sliced_msgs,
            start_turn,
        );
        let transcript_md = redact_text(&raw_transcript_md, &mut rstats);
        if let Err(e) = crate::store::atomic_write_bytes(&transcript_path, transcript_md.as_bytes())
        {
            return Err((-32603, format!("Failed to write transcript.md: {e}")));
        }

        let hook_result =
            run_pre_handoff_hook(&resolved.session, &eff_target_agent, &eff_target_cwd, &diff);
        if hook_result.ran {
            md.push_str("## 3. PreHandoff Hook Output\n\n");
            md.push_str(&format!("- **Exit Code**: `{}`\n", hook_result.exit_code));
            if !hook_result.stdout.is_empty() {
                md.push_str(&format!(
                    "```\n{}\n```\n",
                    redact_text(&hook_result.stdout, &mut rstats)
                ));
            }
            if !hook_result.stderr.is_empty() {
                md.push_str(&format!(
                    "Stderr:\n```\n{}\n```\n",
                    redact_text(&hook_result.stderr, &mut rstats)
                ));
            }
            md.push('\n');
        }

        handoff_md_path_str = Some(handoff_path.to_string_lossy().into_owned());
        transcript_md_path_str = Some(transcript_path.to_string_lossy().into_owned());

        md.push_str("## 4. Recent Conversation Tail\n\n");
        let tail_start = sliced_msgs.len().saturating_sub(6);
        for (idx, m) in sliced_msgs.iter().enumerate().skip(tail_start) {
            let preview: String = redact_text(m.text.trim(), &mut rstats)
                .chars()
                .take(420)
                .collect();
            md.push_str(&format!(
                "- **Turn {} ({})**: {}\n",
                start_turn + idx,
                m.role,
                preview.replace('\n', " ")
            ));
        }
        md.push_str("\n## 5. Instructions for Target Agent\n\n");
        md.push_str(
            "1. Review the `[CRITICAL]` and `[WARN]` items in Section 2 before modifying files.\n",
        );
        md.push_str("2. Verify current local files on disk (git commit or uncommitted edits may have drifted).\n");
        md.push_str(&format!(
            "3. Read `{}` only for specific turns you need.\n",
            transcript_path.display()
        ));

        md = redact_text(&md, &mut rstats);
        if let Err(e) = crate::store::atomic_write_bytes(&handoff_path, md.as_bytes()) {
            return Err((-32603, format!("Failed to write handoff.md: {e}")));
        }
        let _ = crate::store::atomic_write_bytes(&latest_path, md.as_bytes());
    } else {
        let mut rstats = RedactionStats::default();
        md.push_str("## 3. Recent Conversation Tail\n\n");
        let tail_start = sliced_msgs.len().saturating_sub(6);
        for (idx, m) in sliced_msgs.iter().enumerate().skip(tail_start) {
            let preview: String = redact_text(m.text.trim(), &mut rstats)
                .chars()
                .take(420)
                .collect();
            md.push_str(&format!(
                "- **Turn {} ({})**: {}\n",
                start_turn + idx,
                m.role,
                preview.replace('\n', " ")
            ));
        }
        md = redact_text(&md, &mut rstats);
    }

    Ok(tool_ok(
        md,
        json!({
            "session_id": resolved.session.id,
            "source_agent": resolved.session.agent,
            "source_host": resolved.session.host,
            "branch": resolved.branch_meta.as_ref().map(|b| b.branch_id.clone()),
            "target_agent": eff_target_agent,
            "target_cwd": safe_target_cwd,
            "total_turns": total_turns,
            "start_turn": if total_turns == 0 { 0 } else { start_turn },
            "end_turn": end_turn,
            "summary": summary,
            "decisions": decisions,
            "lessons": lessons,
            "env_diff": diff,
            "write_files": write_files,
            "handoff_md_path": handoff_md_path_str,
            "transcript_md_path": transcript_md_path_str
        }),
    ))
}

fn tool_read_transcript_range(
    args: &Map<String, Value>,
) -> std::result::Result<Value, (i64, String)> {
    let session_id_opt = opt_string(args, "session_id")?;
    let branch_opt = opt_string(args, "branch")?;
    let start_turn = opt_pos_usize(args, "start_turn")?.unwrap_or(1);
    let end_turn_opt = opt_pos_usize(args, "end_turn")?;
    let redact = opt_bool(args, "redact", true)?;
    let max_chars_opt = Some(
        opt_pos_usize(args, "max_chars_per_turn")?
            .unwrap_or(8000)
            .min(32000),
    );

    if let Some(end_turn) = end_turn_opt {
        if end_turn < start_turn {
            return Err((
                -32602,
                "Invalid params: `end_turn` must be >= `start_turn`".into(),
            ));
        }
    }

    let Some(session_id) = session_id_opt
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
    else {
        return Ok(tool_error("Missing required parameter: session_id"));
    };

    let agx_cfg = load_config();
    let host_id = sanitize_host_id(&agx_cfg.host_name);

    let resolved = match resolve_session_or_branch(&session_id, branch_opt.as_deref(), &host_id) {
        Ok(r) => r,
        Err(e) => return Ok(tool_error(&e.to_string())),
    };
    if resolved.session.status == "locked" {
        return Ok(tool_error(
            "Session is E2EE-locked; configure AGX_E2EE_PASSPHRASE or key_file first",
        ));
    }

    let total_turns = resolved.msgs.len();
    if total_turns > 0 && start_turn > total_turns {
        return Ok(tool_error("start_turn exceeds total_turns"));
    }
    if total_turns == 0 && start_turn > 1 {
        return Ok(tool_error("start_turn exceeds total_turns"));
    }

    let effective_end = if total_turns == 0 {
        0
    } else {
        let max_end = start_turn.saturating_add(99); // Cap at 100 turns per MCP call
        end_turn_opt
            .unwrap_or(total_turns)
            .min(total_turns)
            .min(max_end)
    };

    let slice = if total_turns == 0 {
        &[][..]
    } else {
        &resolved.msgs[(start_turn - 1)..effective_end]
    };

    let mut stats = RedactionStats::default();
    let mut turns_json = Vec::with_capacity(slice.len());
    let mut text_lines = vec![format!(
        "Transcript {}:{} (turns {}..={} of {}):",
        resolved.session.agent, resolved.session.id, start_turn, effective_end, total_turns
    )];

    for (idx, m) in slice.iter().enumerate() {
        let turn_num = start_turn + idx;
        let mut msg_text = if redact {
            redact_text(&m.text, &mut stats)
        } else {
            m.text.clone()
        };
        if let Some(max_chars) = max_chars_opt {
            msg_text = msg_text.chars().take(max_chars).collect();
        }
        turns_json.push(json!({
            "turn": turn_num,
            "role": m.role,
            "mode": m.mode,
            "tools": m.tools,
            "text": msg_text
        }));
        let tools_str = if m.tools.is_empty() {
            String::new()
        } else {
            format!(" [tools: {}]", m.tools.join(", "))
        };
        text_lines.push(format!(
            "\n[Turn {} | {}{}]\n{}",
            turn_num,
            m.role.to_uppercase(),
            tools_str,
            msg_text
        ));
    }

    Ok(tool_ok(
        text_lines.join("\n"),
        json!({
            "session_id": resolved.session.id,
            "agent": resolved.session.agent,
            "total_turns": total_turns,
            "start_turn": start_turn,
            "end_turn": effective_end,
            "redacted": redact,
            "turns": turns_json
        }),
    ))
}

fn tool_list_branches(args: &Map<String, Value>) -> std::result::Result<Value, (i64, String)> {
    let session_id = opt_string(args, "session_id")?;
    let branches = list_branches(session_id.as_deref())
        .map_err(|e| (-32603, format!("Failed to list branches: {e}")))?;

    let branches_json: Vec<Value> = branches
        .iter()
        .map(|b| {
            json!({
                "branch_id": b.branch_id,
                "name": b.name,
                "root_session_id": b.root_session_id,
                "parent_id": b.parent_id,
                "parent_agent": b.parent_agent,
                "fork_turn": b.fork_turn,
                "target_agent": b.target_agent,
                "target_cwd": b.target_cwd,
                "turn_count": b.turn_count,
                "updated_at": b.updated_at,
                "summary": b.summary
            })
        })
        .collect();

    let text = if branches.is_empty() {
        "No forked branches found under ~/.agx/forks/.".to_string()
    } else {
        let mut lines = vec![format!("Found {} forked branch(es):", branches.len())];
        for b in &branches {
            lines.push(format!(
                "- {} (name={}, parent={}@{}, target={}, turns={})",
                b.branch_id, b.name, b.parent_id, b.fork_turn, b.target_agent, b.turn_count
            ));
        }
        lines.join("\n")
    };

    Ok(tool_ok(
        text,
        json!({
            "total": branches.len(),
            "branches": branches_json
        }),
    ))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::{forks_dir, handoffs_dir};
    use crate::fork::fork_session;
    use std::path::Path;

    fn make_temp_home(name: &str) -> PathBuf {
        let p = std::env::temp_dir().join(format!(
            "agx_mcp_unit_{}_{}_{}",
            name,
            std::process::id(),
            Utc::now().timestamp_nanos_opt().unwrap_or(0)
        ));
        let _ = fs::remove_dir_all(&p);
        fs::create_dir_all(&p).unwrap();
        p
    }

    fn seed_claude_session(home: &Path, sid: &str, ws: &Path) {
        let dir = home.join(".claude/projects/demo");
        fs::create_dir_all(&dir).unwrap();
        let jsonl = format!(
            "{}\n{}\n{}\n{}\n",
            json!({"type": "user", "cwd": ws, "message": {"role": "user", "content": "Investigate OAuth token refresh timeout"}}),
            json!({"type": "assistant", "cwd": ws, "message": {"role": "assistant", "content": "Decided to cache JWKS keys locally. Token was ghp_1234567890abcdefghij1234567890."}}),
            json!({"type": "user", "cwd": ws, "message": {"role": "user", "content": "Did unit tests pass?"}}),
            json!({"type": "assistant", "cwd": ws, "message": {"role": "assistant", "content": "Root cause was expired clock skew; fixed by adding 30s leeway."}})
        );
        fs::write(dir.join(format!("{sid}.jsonl")), jsonl).unwrap();
    }

    #[test]
    fn test_jsonrpc_envelope_and_errors() {
        let cfg = McpServerConfig::default();

        // Blank lines skipped silently
        assert!(handle_jsonrpc_line("", &cfg).is_none());
        assert!(handle_jsonrpc_line("   \t  ", &cfg).is_none());

        // Notification produces no response
        assert!(handle_jsonrpc_line(
            r#"{"jsonrpc":"2.0","method":"notifications/initialized"}"#,
            &cfg
        )
        .is_none());

        // Parse error -> -32700
        let parse_err = handle_jsonrpc_line("{bad json", &cfg).unwrap();
        assert_eq!(parse_err["error"]["code"], -32700);
        assert_eq!(parse_err["id"], Value::Null);

        // Invalid request -> -32600 preserving string id
        let inv_req =
            handle_jsonrpc_line(r#"{"jsonrpc":"1.0","id":"req-1","method":"ping"}"#, &cfg).unwrap();
        assert_eq!(inv_req["error"]["code"], -32600);
        assert_eq!(inv_req["id"], "req-1");

        // Method not found -> -32601 preserving numeric id
        let not_found =
            handle_jsonrpc_line(r#"{"jsonrpc":"2.0","id":42,"method":"no/such"}"#, &cfg).unwrap();
        assert_eq!(not_found["error"]["code"], -32601);
        assert_eq!(not_found["id"], 42);

        // Initialize echoes 2025-03-26 when requested, defaults to 2024-11-05 otherwise
        let init_25 = handle_jsonrpc_line(
            r#"{"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":"2025-03-26"}}"#,
            &cfg,
        )
        .unwrap();
        assert_eq!(init_25["result"]["protocolVersion"], "2025-03-26");
        assert_eq!(init_25["result"]["serverInfo"]["name"], "agx");

        let init_def = handle_jsonrpc_line(
            r#"{"jsonrpc":"2.0","id":"a","method":"initialize","params":{"protocolVersion":"1999-01-01"}}"#,
            &cfg,
        )
        .unwrap();
        assert_eq!(init_def["result"]["protocolVersion"], "2024-11-05");
        assert_eq!(init_def["id"], "a");

        // Ping -> {}
        let ping =
            handle_jsonrpc_line(r#"{"jsonrpc":"2.0","id":null,"method":"ping"}"#, &cfg).unwrap();
        assert_eq!(ping["id"], Value::Null);
        assert_eq!(ping["result"], json!({}));

        // tools/list
        let tools =
            handle_jsonrpc_line(r#"{"jsonrpc":"2.0","id":7,"method":"tools/list"}"#, &cfg).unwrap();
        let names: Vec<&str> = tools["result"]["tools"]
            .as_array()
            .unwrap()
            .iter()
            .map(|t| t["name"].as_str().unwrap())
            .collect();
        assert!(names.contains(&"search_sessions"));
        assert!(names.contains(&"get_handoff"));
        assert!(names.contains(&"read_transcript_range"));
        assert!(names.contains(&"list_branches"));
    }

    #[test]
    fn test_mcp_tools_search_handoff_transcript_and_branches() {
        let _guard = crate::ENV_TEST_LOCK.lock().unwrap();
        let old_home = std::env::var("HOME").ok();
        let home = make_temp_home("tools");
        let ws = home.join("repo/auth-svc");
        fs::create_dir_all(&ws).unwrap();
        seed_claude_session(&home, "cc-mcp-1", &ws);
        std::env::set_var("HOME", &home);

        // Fork a branch so we verify fork indexing + list_branches + branch handoff
        let branch = fork_session("cc-mcp-1", 2, "alt-jwks", Some("codex"), None, false).unwrap();
        assert!(forks_dir().join(&branch.branch_id).exists());

        let cfg = McpServerConfig {
            workspace: Some(ws.clone()),
        };

        // 1. search_sessions (uses --workspace default cwd filter, returns both session & fork)
        let search_resp = handle_jsonrpc_line(
            &json!({
                "jsonrpc": "2.0",
                "id": 10,
                "method": "tools/call",
                "params": {
                    "name": "search_sessions",
                    "arguments": { "query": "JWKS", "mode": "hybrid" }
                }
            })
            .to_string(),
            &cfg,
        )
        .unwrap();
        assert_eq!(search_resp["result"]["isError"], false);
        let hits = search_resp["result"]["structuredContent"]["results"]
            .as_array()
            .unwrap();
        assert!(!hits.is_empty());

        // 2. read_transcript_range with invalid start_turn=0 -> -32602
        let bad_turn = handle_jsonrpc_line(
            &json!({
                "jsonrpc": "2.0",
                "id": 11,
                "method": "tools/call",
                "params": {
                    "name": "read_transcript_range",
                    "arguments": { "session_id": "cc-mcp-1", "start_turn": 0 }
                }
            })
            .to_string(),
            &cfg,
        )
        .unwrap();
        assert_eq!(bad_turn["error"]["code"], -32602);

        // end_turn < start_turn -> -32602
        let bad_order = handle_jsonrpc_line(
            &json!({
                "jsonrpc": "2.0",
                "id": 12,
                "method": "tools/call",
                "params": {
                    "name": "read_transcript_range",
                    "arguments": { "session_id": "cc-mcp-1", "start_turn": 3, "end_turn": 2 }
                }
            })
            .to_string(),
            &cfg,
        )
        .unwrap();
        assert_eq!(bad_order["error"]["code"], -32602);

        // start_turn > total_turns -> isError: true
        let oob = handle_jsonrpc_line(
            &json!({
                "jsonrpc": "2.0",
                "id": 13,
                "method": "tools/call",
                "params": {
                    "name": "read_transcript_range",
                    "arguments": { "session_id": "cc-mcp-1", "start_turn": 99 }
                }
            })
            .to_string(),
            &cfg,
        )
        .unwrap();
        assert_eq!(oob["result"]["isError"], true);

        // Valid clamped read with redact=true & max_chars_per_turn=40
        let read_ok = handle_jsonrpc_line(
            &json!({
                "jsonrpc": "2.0",
                "id": 14,
                "method": "tools/call",
                "params": {
                    "name": "read_transcript_range",
                    "arguments": {
                        "session_id": "cc-mcp-1",
                        "start_turn": 2,
                        "end_turn": 50,
                        "redact": true,
                        "max_chars_per_turn": 60
                    }
                }
            })
            .to_string(),
            &cfg,
        )
        .unwrap();
        let sc = &read_ok["result"]["structuredContent"];
        assert_eq!(sc["total_turns"], 4);
        assert_eq!(sc["start_turn"], 2);
        assert_eq!(sc["end_turn"], 4);
        let turns = sc["turns"].as_array().unwrap();
        assert_eq!(turns.len(), 3);
        assert!(!turns[0]["text"]
            .as_str()
            .unwrap()
            .contains("ghp_1234567890"));
        assert!(turns[0]["text"].as_str().unwrap().chars().count() <= 60);

        // 3. get_handoff with write_files: false does NOT write ~/.agx/handoffs/
        let ho_mem = handle_jsonrpc_line(
            &json!({
                "jsonrpc": "2.0",
                "id": 15,
                "method": "tools/call",
                "params": {
                    "name": "get_handoff",
                    "arguments": {
                        "session_id": "cc-mcp-1",
                        "target_agent": "codex",
                        "start_turn": 1,
                        "end_turn": 2
                    }
                }
            })
            .to_string(),
            &cfg,
        )
        .unwrap();
        assert_eq!(ho_mem["result"]["isError"], false);
        assert_eq!(
            ho_mem["result"]["structuredContent"]["target_cwd"],
            ws.to_string_lossy().as_ref()
        );
        assert!(!handoffs_dir().join("claude-code__cc-mcp-1").exists());

        // get_handoff with write_files: true DOES write handoff.md + transcript.md
        let ho_disk = handle_jsonrpc_line(
            &json!({
                "jsonrpc": "2.0",
                "id": 16,
                "method": "tools/call",
                "params": {
                    "name": "get_handoff",
                    "arguments": {
                        "session_id": "cc-mcp-1",
                        "target_agent": "codex",
                        "write_files": true
                    }
                }
            })
            .to_string(),
            &cfg,
        )
        .unwrap();
        assert_eq!(ho_disk["result"]["isError"], false);
        assert!(handoffs_dir()
            .join("claude-code__cc-mcp-1/handoff.md")
            .is_file());

        // 4. list_branches
        let lb = handle_jsonrpc_line(
            &json!({
                "jsonrpc": "2.0",
                "id": 17,
                "method": "tools/call",
                "params": {
                    "name": "list_branches",
                    "arguments": {}
                }
            })
            .to_string(),
            &cfg,
        )
        .unwrap();
        assert_eq!(lb["result"]["structuredContent"]["total"], 1);

        if let Some(h) = old_home {
            std::env::set_var("HOME", h);
        }
        let _ = fs::remove_dir_all(&home);
    }

    #[test]
    fn test_agxenc_adapter_decrypt_and_empty_transcript_range() {
        use crate::adapters::parse_messages_for_session;
        use crate::config::{save_config, AgxConfig, E2eeConfig};
        use crate::crypto::{encrypt_bytes, session_messages_aad};
        use crate::model::{CanonicalMessage, CanonicalMessagesEnvelope, CANONICAL_SCHEMA_VERSION};

        let _guard = crate::ENV_TEST_LOCK.lock().unwrap();
        let old_home = std::env::var("HOME").ok();
        let old_pass = std::env::var("AGX_E2EE_PASSPHRASE").ok();
        let home = make_temp_home("agxenc");
        std::env::set_var("HOME", &home);
        std::env::set_var("AGX_E2EE_PASSPHRASE", "mcp-e2ee-secret");

        let cfg_agx = AgxConfig {
            e2ee: E2eeConfig {
                enabled: true,
                key_file: String::new(),
                passphrase_env: "AGX_E2EE_PASSPHRASE".into(),
            },
            ..Default::default()
        };
        save_config(&cfg_agx).unwrap();

        let env_msgs = CanonicalMessagesEnvelope {
            schema_version: CANONICAL_SCHEMA_VERSION.into(),
            messages: vec![
                CanonicalMessage {
                    turn: 1,
                    role: "user".into(),
                    mode: None,
                    text: "Encrypted user prompt".into(),
                    tools: vec![],
                },
                CanonicalMessage {
                    turn: 2,
                    role: "assistant".into(),
                    mode: None,
                    text: "Encrypted assistant reply".into(),
                    tools: vec!["read_file".into()],
                },
            ],
        };
        let plaintext = serde_json::to_vec(&env_msgs).unwrap();
        let aad = session_messages_aad("host-a", "claude-code", "cc-enc-1");
        let encrypted = encrypt_bytes(&plaintext, "mcp-e2ee-secret", &aad).unwrap();
        let enc_path = home.join("messages.agxenc");
        fs::write(&enc_path, serde_json::to_vec(&encrypted).unwrap()).unwrap();

        let sess = Session {
            id: "cc-enc-1".into(),
            agent: "claude-code".into(),
            host: "host-a".into(),
            is_remote: true,
            shared: true,
            sync_state: SyncState::Remote,
            raw_title: "Encrypted".into(),
            summary: String::new(),
            tags: vec![],
            favorite: false,
            cwd: "/tmp/proj".into(),
            status: "remote".into(),
            model: String::new(),
            updated_at: "2026-12-16T00:00:00Z".into(),
            mtime: 1.0,
            messages_path: Some(enc_path.clone()),
            touched_files: vec![],
            used_tools: vec![],
            env_fingerprint: None,
            lineage: None,
        };

        // Correct passphrase decrypts in-memory without writing plaintext files
        let parsed = parse_messages_for_session(&sess);
        assert_eq!(parsed.len(), 2);
        assert_eq!(parsed[0].text, "Encrypted user prompt");
        assert_eq!(parsed[1].tools, vec!["read_file"]);
        assert!(!home.join("messages.canonical.json").exists());

        // Wrong passphrase returns empty vec cleanly
        std::env::set_var("AGX_E2EE_PASSPHRASE", "wrong-secret");
        let parsed_wrong = parse_messages_for_session(&sess);
        assert!(parsed_wrong.is_empty());

        // Empty session read_transcript_range behavior: start_turn=1 -> empty turns, start_turn=2 -> isError
        let cc_dir = home.join(".claude/projects/empty");
        fs::create_dir_all(&cc_dir).unwrap();
        fs::write(cc_dir.join("cc-empty.jsonl"), "").unwrap();

        let mcp_cfg = McpServerConfig::default();
        let r1 = handle_jsonrpc_line(
            &json!({
                "jsonrpc": "2.0",
                "id": 20,
                "method": "tools/call",
                "params": {
                    "name": "read_transcript_range",
                    "arguments": { "session_id": "cc-empty", "start_turn": 1 }
                }
            })
            .to_string(),
            &mcp_cfg,
        )
        .unwrap();
        assert_eq!(r1["result"]["isError"], false);
        assert_eq!(r1["result"]["structuredContent"]["total_turns"], 0);
        assert!(r1["result"]["structuredContent"]["turns"]
            .as_array()
            .unwrap()
            .is_empty());

        let r2 = handle_jsonrpc_line(
            &json!({
                "jsonrpc": "2.0",
                "id": 21,
                "method": "tools/call",
                "params": {
                    "name": "read_transcript_range",
                    "arguments": { "session_id": "cc-empty", "start_turn": 2 }
                }
            })
            .to_string(),
            &mcp_cfg,
        )
        .unwrap();
        assert_eq!(r2["result"]["isError"], true);

        match old_home {
            Some(h) => std::env::set_var("HOME", h),
            None => std::env::remove_var("HOME"),
        }
        match old_pass {
            Some(p) => std::env::set_var("AGX_E2EE_PASSPHRASE", p),
            None => std::env::remove_var("AGX_E2EE_PASSPHRASE"),
        }
        let _ = fs::remove_dir_all(&home);
    }
}

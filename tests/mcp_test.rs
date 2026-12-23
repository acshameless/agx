use agx::config::{handoffs_dir, save_config, AgxConfig};
use agx::fork::fork_session;
use rusqlite::Connection;
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::collections::BTreeMap;
use std::fs;
use std::io::{BufRead, BufReader, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdin, ChildStdout, Command, Stdio};
use std::sync::Mutex;
use std::time::SystemTime;

static ENV_LOCK: Mutex<()> = Mutex::new(());

struct HomeSandbox {
    old_home: Option<String>,
    root: PathBuf,
    home: PathBuf,
}

impl HomeSandbox {
    fn new(name: &str) -> Self {
        let old_home = std::env::var("HOME").ok();
        let root = std::env::temp_dir().join(format!(
            "agx_mcp_test_{}_{}_{}",
            name,
            std::process::id(),
            chrono::Utc::now().timestamp_nanos_opt().unwrap_or(0)
        ));
        let _ = fs::remove_dir_all(&root);
        let home = root.join("home");
        fs::create_dir_all(&home).unwrap();
        std::env::set_var("HOME", &home);
        Self {
            old_home,
            root,
            home,
        }
    }

    fn home(&self) -> &Path {
        &self.home
    }
}

impl Drop for HomeSandbox {
    fn drop(&mut self) {
        match &self.old_home {
            Some(h) => std::env::set_var("HOME", h),
            None => std::env::remove_var("HOME"),
        }
        let _ = fs::remove_dir_all(&self.root);
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct FileSnapshot {
    sha256: String,
    bytes: Vec<u8>,
    mtime: Option<SystemTime>,
}

const NATIVE_AGENT_DIRS: [&str; 5] = [".claude", ".codex", ".cline", ".kiro", ".gemini"];

fn collect_tree(root: &Path, cur: &Path, out: &mut BTreeMap<String, FileSnapshot>) {
    let Ok(entries) = fs::read_dir(cur) else {
        return;
    };
    let mut sorted: Vec<_> = entries.flatten().collect();
    sorted.sort_by_key(|e| e.file_name());
    for entry in sorted {
        let path = entry.path();
        let rel = path
            .strip_prefix(root)
            .unwrap()
            .to_string_lossy()
            .replace('\\', "/");
        if path.is_dir() {
            out.insert(
                format!("{rel}/"),
                FileSnapshot {
                    sha256: "DIR".into(),
                    bytes: Vec::new(),
                    mtime: fs::metadata(&path).and_then(|m| m.modified()).ok(),
                },
            );
            collect_tree(root, &path, out);
        } else if path.is_file() {
            let bytes = fs::read(&path).unwrap();
            let mut hasher = Sha256::new();
            hasher.update(&bytes);
            out.insert(
                rel,
                FileSnapshot {
                    sha256: format!("{:x}", hasher.finalize()),
                    bytes,
                    mtime: fs::metadata(&path).and_then(|m| m.modified()).ok(),
                },
            );
        }
    }
}

fn snapshot_native_dirs(home: &Path) -> BTreeMap<String, BTreeMap<String, FileSnapshot>> {
    let mut snaps = BTreeMap::new();
    for dir_name in NATIVE_AGENT_DIRS {
        let root = home.join(dir_name);
        let mut tree = BTreeMap::new();
        if root.exists() {
            collect_tree(&root, &root, &mut tree);
        }
        snaps.insert(dir_name.to_string(), tree);
    }
    snaps
}

fn assert_native_dirs_unmodified(
    home: &Path,
    before: &BTreeMap<String, BTreeMap<String, FileSnapshot>>,
) {
    let after = snapshot_native_dirs(home);
    assert_eq!(
        &after, before,
        "Native agent directories must remain strictly unmodified"
    );
}

fn seed_mcp_fixtures(home: &Path) {
    let ws_main = "/workspace/mcp-repo";
    let ws_other = "/workspace/other-repo";
    let gh_secret = "ghp_1234567890abcdefghij1234567890";

    // 1. Claude Code (4 turns, contains a GitHub secret on turn 2 for redact=true test)
    let cc_dir = home.join(".claude/projects/mcp-repo");
    fs::create_dir_all(&cc_dir).unwrap();
    let cc_jsonl = [
        json!({"type": "user", "cwd": ws_main, "message": {"role": "user", "model": "claude-sonnet-4", "content": "Investigate OAuth JWKS key rotation failure"}}),
        json!({"type": "assistant", "cwd": ws_main, "message": {"role": "assistant", "model": "claude-sonnet-4", "content": [{"type": "text", "text": format!("Decided to cache JWKS keys locally for 300s. Saw token {gh_secret} in test env.")}, {"type": "tool_use", "name": "edit_file", "input": {"file_path": "src/jwks.rs"}}]}}),
        json!({"type": "user", "cwd": ws_main, "message": {"role": "user", "model": "claude-sonnet-4", "content": "Did integration tests pass?"}}),
        json!({"type": "assistant", "cwd": ws_main, "message": {"role": "assistant", "model": "claude-sonnet-4", "content": "Root cause was clock skew; fixed by adding 30s leeway."}}),
    ]
    .iter()
    .map(|v| v.to_string())
    .collect::<Vec<_>>()
    .join("\n")
        + "\n";
    fs::write(cc_dir.join("cc-mcp-main.jsonl"), cc_jsonl).unwrap();

    // Another Claude Code session in a different workspace (verifies --workspace filter)
    fs::write(
        cc_dir.join("cc-mcp-other.jsonl"),
        format!(
            "{}\n{}\n",
            json!({"type": "user", "cwd": ws_other, "message": {"role": "user", "content": "Separate workspace JWKS audit"}}),
            json!({"type": "assistant", "cwd": ws_other, "message": {"role": "assistant", "content": "Reviewed separate repo keys."}})
        ),
    )
    .unwrap();

    // 2. Codex in ws_main
    let cx_dir = home.join(".codex/sessions/2026/12/16");
    fs::create_dir_all(&cx_dir).unwrap();
    let cx_jsonl = format!(
        "{}\n{}\n",
        json!({"payload": {"role": "user", "cwd": ws_main, "model": "gpt-5-codex", "content": "Add SQLite FTS5 BM25 query escaping"}}),
        json!({"payload": {"role": "assistant", "content": "Decided to quote alphanumeric tokens joined with OR."}})
    );
    fs::write(cx_dir.join("rollout-cx-mcp.jsonl"), cx_jsonl).unwrap();

    // 3. Cline in ws_main + sessions.db
    let cl_dir = home.join(".cline/data/sessions/cl-mcp-main");
    let cl_db_dir = home.join(".cline/data/db");
    fs::create_dir_all(&cl_dir).unwrap();
    fs::create_dir_all(&cl_db_dir).unwrap();
    let cl_msgs = json!([
        {"role": "user", "content": [{"type": "text", "text": "<user_input>Configure container DNS resolver options</user_input>"}]},
        {"role": "assistant", "content": [
            {"type": "text", "text": "Opted to pin CoreDNS upstream forwarder in Dockerfile."},
            {"type": "tool_use", "name": "write_to_file", "input": {"path": "Dockerfile"}}
        ]}
    ]);
    fs::write(
        cl_dir.join("cl-mcp-main.messages.json"),
        serde_json::to_string_pretty(&cl_msgs).unwrap(),
    )
    .unwrap();
    {
        let conn = Connection::open(cl_db_dir.join("sessions.db")).unwrap();
        conn.execute_batch(
            "CREATE TABLE sessions (sessionId TEXT, cwd TEXT, title TEXT, status TEXT, model TEXT);
             INSERT INTO sessions VALUES ('cl-mcp-main', '/workspace/mcp-repo', 'Container DNS resolver', 'completed', 'claude-sonnet-4');",
        )
        .unwrap();
    }

    // 4 & 5. Empty/seeded Kiro & Gemini dirs to verify read-only safety across all 5 native roots
    let ki_dir = home.join(".kiro/sessions");
    fs::create_dir_all(&ki_dir).unwrap();
    fs::write(
        ki_dir.join("ki-mcp-other.json"),
        serde_json::to_string_pretty(&json!({
            "id": "ki-mcp-other",
            "cwd": ws_other,
            "messages": [{"role": "user", "content": "Kiro check"}]
        }))
        .unwrap(),
    )
    .unwrap();
    fs::create_dir_all(home.join(".gemini/tmp/mcp/chats")).unwrap();
}

struct McpClient {
    child: Child,
    stdin: Option<ChildStdin>,
    stdout: BufReader<ChildStdout>,
}

impl McpClient {
    fn spawn(home: &Path, workspace: &str) -> Self {
        let mut child = Command::new(env!("CARGO_BIN_EXE_agx"))
            .args(["mcp", "--workspace", workspace])
            .env("HOME", home)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .unwrap();
        let stdin = child.stdin.take().unwrap();
        let stdout = BufReader::new(child.stdout.take().unwrap());
        Self {
            child,
            stdin: Some(stdin),
            stdout,
        }
    }

    fn send_raw(&mut self, line: &str) {
        let stdin = self.stdin.as_mut().unwrap();
        writeln!(stdin, "{line}").unwrap();
        stdin.flush().unwrap();
    }

    fn recv_json(&mut self) -> Value {
        let mut line = String::new();
        let n = self.stdout.read_line(&mut line).unwrap();
        assert!(n > 0, "MCP server closed stdout unexpectedly");
        serde_json::from_str(line.trim()).unwrap_or_else(|e| {
            panic!("Invalid JSON from MCP stdout `{line}`: {e}");
        })
    }

    fn call_raw(&mut self, line: &str) -> Value {
        self.send_raw(line);
        self.recv_json()
    }

    fn call(&mut self, payload: Value) -> Value {
        self.call_raw(&payload.to_string())
    }

    fn close_and_wait(mut self) -> std::process::ExitStatus {
        drop(self.stdin.take());
        let output = self.child.wait_with_output().unwrap();
        output.status
    }
}

#[test]
fn test_mcp_stdio_jsonrpc_lifecycle_tools_errors_and_readonly_native_dirs() {
    let _guard = ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let sb = HomeSandbox::new("e2e");
    let home = sb.home();

    seed_mcp_fixtures(home);
    save_config(&AgxConfig {
        host_name: "mcp-host".into(),
        ..Default::default()
    })
    .unwrap();

    // Create a forked branch from turn 2 so list_branches, search_sessions, and get_handoff cover branches too
    let branch = fork_session(
        "cc-mcp-main",
        2,
        "alt-jwks",
        Some("codex"),
        Some("/workspace/mcp-repo"),
        false,
    )
    .unwrap();

    let native_before = snapshot_native_dirs(home);

    let mut client = McpClient::spawn(home, "/workspace/mcp-repo");

    // 1. initialize
    let init = client.call(json!({
        "jsonrpc": "2.0",
        "id": 1,
        "method": "initialize",
        "params": {
            "protocolVersion": "2025-03-26",
            "clientInfo": { "name": "test-harness", "version": "1.0" }
        }
    }));
    assert_eq!(init["jsonrpc"], "2.0");
    assert_eq!(init["id"], 1);
    assert_eq!(init["result"]["protocolVersion"], "2025-03-26");
    assert!(init["result"]["capabilities"]["tools"].is_object());
    assert_eq!(init["result"]["serverInfo"]["name"], "agx");

    // 2. notifications/initialized (no response) + blank line (ignored) + ping (first line back must be ping!)
    client.send_raw(
        &json!({
            "jsonrpc": "2.0",
            "method": "notifications/initialized"
        })
        .to_string(),
    );
    client.send_raw("   \t  ");
    let ping = client.call(json!({
        "jsonrpc": "2.0",
        "id": "ping-1",
        "method": "ping"
    }));
    assert_eq!(ping["id"], "ping-1");
    assert_eq!(ping["result"], json!({}));

    // 3. tools/list
    let tools_resp = client.call(json!({
        "jsonrpc": "2.0",
        "id": 2,
        "method": "tools/list"
    }));
    let tool_names: Vec<&str> = tools_resp["result"]["tools"]
        .as_array()
        .unwrap()
        .iter()
        .map(|t| t["name"].as_str().unwrap())
        .collect();
    for expected in [
        "search_sessions",
        "get_handoff",
        "read_transcript_range",
        "list_branches",
    ] {
        assert!(
            tool_names.contains(&expected),
            "missing tool `{expected}` in {:?}",
            tool_names
        );
    }

    // 4. tools/call -> search_sessions (multi-adapter hits, default --workspace filter, hybrid/bm25/semantic)
    let search_all_ws = client.call(json!({
        "jsonrpc": "2.0",
        "id": 3,
        "method": "tools/call",
        "params": {
            "name": "search_sessions",
            "arguments": { "query": "", "mode": "hybrid", "limit": 20 }
        }
    }));
    assert_eq!(search_all_ws["result"]["isError"], false);
    let ws_results = search_all_ws["result"]["structuredContent"]["results"]
        .as_array()
        .unwrap();
    let ws_ids: Vec<&str> = ws_results
        .iter()
        .map(|r| r["id"].as_str().unwrap())
        .collect();
    assert!(
        ws_ids.contains(&"cc-mcp-main"),
        "missing claude-code hit: {:?}",
        ws_ids
    );
    assert!(
        ws_ids.contains(&"rollout-cx-mcp"),
        "missing codex hit: {:?}",
        ws_ids
    );
    assert!(
        ws_ids.contains(&"cl-mcp-main"),
        "missing cline hit: {:?}",
        ws_ids
    );
    assert!(
        ws_ids.contains(&branch.branch_id.as_str()),
        "missing fork hit: {:?}",
        ws_ids
    );
    assert!(
        !ws_ids.contains(&"cc-mcp-other"),
        "default --workspace filter must exclude other-repo: {:?}",
        ws_ids
    );

    // Explicit cwd="" bypasses default --workspace filter
    let search_unfiltered = client.call(json!({
        "jsonrpc": "2.0",
        "id": 4,
        "method": "tools/call",
        "params": {
            "name": "search_sessions",
            "arguments": { "query": "Separate workspace", "cwd": "", "mode": "bm25" }
        }
    }));
    let unf_ids: Vec<&str> = search_unfiltered["result"]["structuredContent"]["results"]
        .as_array()
        .unwrap()
        .iter()
        .map(|r| r["id"].as_str().unwrap())
        .collect();
    assert!(unf_ids.contains(&"cc-mcp-other"));

    // Semantic mode: "login authentication" matches OAuth JWKS session; "kubernetes" matches Dockerfile session
    let search_sem = client.call(json!({
        "jsonrpc": "2.0",
        "id": 5,
        "method": "tools/call",
        "params": {
            "name": "search_sessions",
            "arguments": { "query": "kubernetes pod", "mode": "semantic" }
        }
    }));
    assert_eq!(
        search_sem["result"]["structuredContent"]["mode"],
        "semantic"
    );
    let sem_ids: Vec<&str> = search_sem["result"]["structuredContent"]["results"]
        .as_array()
        .unwrap()
        .iter()
        .map(|r| r["id"].as_str().unwrap())
        .collect();
    assert!(
        sem_ids.contains(&"cl-mcp-main"),
        "semantic hits: {:?}",
        sem_ids
    );

    // 5. tools/call -> read_transcript_range
    let read_slice = client.call(json!({
        "jsonrpc": "2.0",
        "id": 6,
        "method": "tools/call",
        "params": {
            "name": "read_transcript_range",
            "arguments": {
                "session_id": "cc-mcp-main",
                "start_turn": 2,
                "end_turn": 3,
                "redact": true,
                "max_chars_per_turn": 90
            }
        }
    }));
    assert_eq!(read_slice["result"]["isError"], false);
    let rsc = &read_slice["result"]["structuredContent"];
    assert_eq!(rsc["total_turns"], 4);
    assert_eq!(rsc["start_turn"], 2);
    assert_eq!(rsc["end_turn"], 3);
    assert_eq!(rsc["redacted"], true);
    let turns = rsc["turns"].as_array().unwrap();
    assert_eq!(turns.len(), 2);
    assert_eq!(turns[0]["turn"], 2);
    assert_eq!(turns[1]["turn"], 3);
    let t2_text = turns[0]["text"].as_str().unwrap();
    assert!(!t2_text.contains("ghp_1234567890"));
    assert!(t2_text.contains("[REDACTED:GITHUB_TOKEN:"));
    assert!(t2_text.chars().count() <= 90);

    // Out-of-bounds start_turn > total_turns -> isError: true
    let oob_resp = client.call(json!({
        "jsonrpc": "2.0",
        "id": 7,
        "method": "tools/call",
        "params": {
            "name": "read_transcript_range",
            "arguments": { "session_id": "cc-mcp-main", "start_turn": 99 }
        }
    }));
    assert_eq!(oob_resp["result"]["isError"], true);

    // Invalid start_turn: 0 -> JSON-RPC -32602
    let zero_resp = client.call(json!({
        "jsonrpc": "2.0",
        "id": 8,
        "method": "tools/call",
        "params": {
            "name": "read_transcript_range",
            "arguments": { "session_id": "cc-mcp-main", "start_turn": 0 }
        }
    }));
    assert_eq!(zero_resp["error"]["code"], -32602);
    assert_eq!(zero_resp["id"], 8);

    // 6. tools/call -> get_handoff
    // Turn-sliced with write_files: false does NOT create handoff files
    let ho_mem = client.call(json!({
        "jsonrpc": "2.0",
        "id": 9,
        "method": "tools/call",
        "params": {
            "name": "get_handoff",
            "arguments": {
                "session_id": "cc-mcp-main",
                "target_agent": "codex",
                "start_turn": 1,
                "end_turn": 2,
                "write_files": false
            }
        }
    }));
    assert_eq!(ho_mem["result"]["isError"], false);
    assert_eq!(ho_mem["result"]["structuredContent"]["start_turn"], 1);
    assert_eq!(ho_mem["result"]["structuredContent"]["end_turn"], 2);
    assert_eq!(
        ho_mem["result"]["structuredContent"]["target_cwd"],
        "/workspace/mcp-repo"
    );
    assert!(ho_mem["result"]["content"][0]["text"]
        .as_str()
        .unwrap()
        .contains("agx Session Handoff Pack"));
    assert!(!handoffs_dir().join("claude-code__cc-mcp-main").exists());

    // Branch handoff with write_files: true DOES create handoff files
    let ho_branch = client.call(json!({
        "jsonrpc": "2.0",
        "id": 10,
        "method": "tools/call",
        "params": {
            "name": "get_handoff",
            "arguments": {
                "session_id": "cc-mcp-main",
                "branch": "alt-jwks",
                "target_agent": "gemini",
                "write_files": true
            }
        }
    }));
    assert_eq!(ho_branch["result"]["isError"], false);
    assert_eq!(
        ho_branch["result"]["structuredContent"]["branch"],
        branch.branch_id
    );
    assert!(ho_branch["result"]["content"][0]["text"]
        .as_str()
        .unwrap()
        .contains("agx Forked Branch Handoff Pack"));
    assert!(handoffs_dir()
        .join(format!("fork__{}/handoff.md", branch.branch_id))
        .is_file());
    assert!(handoffs_dir()
        .join(format!("fork__{}/transcript.md", branch.branch_id))
        .is_file());

    // 7. tools/call -> list_branches
    let lb = client.call(json!({
        "jsonrpc": "2.0",
        "id": 11,
        "method": "tools/call",
        "params": {
            "name": "list_branches",
            "arguments": {}
        }
    }));
    assert_eq!(lb["result"]["isError"], false);
    assert_eq!(lb["result"]["structuredContent"]["total"], 1);
    assert_eq!(
        lb["result"]["structuredContent"]["branches"][0]["branch_id"],
        branch.branch_id
    );

    // 8. Error cases: invalid JSON (-32700), unknown method (-32601), unknown tool (-32602)
    let parse_err = client.call_raw("{not valid json");
    assert_eq!(parse_err["error"]["code"], -32700);
    assert_eq!(parse_err["id"], Value::Null);

    let unknown_method = client.call(json!({
        "jsonrpc": "2.0",
        "id": "m-404",
        "method": "unknown/method"
    }));
    assert_eq!(unknown_method["error"]["code"], -32601);
    assert_eq!(unknown_method["id"], "m-404");

    let unknown_tool = client.call(json!({
        "jsonrpc": "2.0",
        "id": 99,
        "method": "tools/call",
        "params": { "name": "nonexistent_tool", "arguments": {} }
    }));
    assert_eq!(unknown_tool["error"]["code"], -32602);
    assert_eq!(unknown_tool["id"], 99);

    // 9. Close stdin and verify clean exit status 0
    let status = client.close_and_wait();
    assert!(
        status.success(),
        "agx mcp exited with non-zero status: {status:?}"
    );

    // Native agent directories remain strictly unmodified
    assert_native_dirs_unmodified(home, &native_before);
}

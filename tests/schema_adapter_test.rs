use agx::adapters::{
    all_adapters, builtin_adapters, discover_all_sessions, parse_messages_for_session,
};
use agx::model::Lineage;
use agx::schema::{schema_value, session_to_canonical, validate_canonical_session};
use agx::store::{store_key, update_store};
use rusqlite::Connection;
use serde_json::Value;
use sha2::{Digest, Sha256};
use std::collections::{BTreeMap, HashSet};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::SystemTime;

static ENV_LOCK: Mutex<()> = Mutex::new(());

struct HomeGuard {
    old_home: Option<String>,
    tmp_home: PathBuf,
}

impl HomeGuard {
    fn new(prefix: &str) -> Self {
        let old_home = std::env::var("HOME").ok();
        let tmp_home = std::env::temp_dir().join(format!(
            "agx_sa_test_{}_{}_{}",
            prefix,
            std::process::id(),
            chrono::Utc::now().timestamp_nanos_opt().unwrap_or(0)
        ));
        let _ = fs::remove_dir_all(&tmp_home);
        fs::create_dir_all(&tmp_home).unwrap();
        std::env::set_var("HOME", &tmp_home);
        Self { old_home, tmp_home }
    }

    fn path(&self) -> &Path {
        &self.tmp_home
    }
}

impl Drop for HomeGuard {
    fn drop(&mut self) {
        match &self.old_home {
            Some(h) => std::env::set_var("HOME", h),
            None => std::env::remove_var("HOME"),
        }
        let _ = fs::remove_dir_all(&self.tmp_home);
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct FileSnapshot {
    sha256: String,
    bytes: Vec<u8>,
    mtime: Option<SystemTime>,
}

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

fn snapshot_roots(home: &Path, rel_roots: &[&str]) -> BTreeMap<String, BTreeMap<String, FileSnapshot>> {
    let mut snaps = BTreeMap::new();
    for rel in rel_roots {
        let root = home.join(rel);
        let mut tree = BTreeMap::new();
        if root.exists() {
            collect_tree(&root, &root, &mut tree);
        }
        snaps.insert((*rel).to_string(), tree);
    }
    snaps
}

fn seed_five_builtin_fixtures(home: &Path) {
    // 1. Claude Code (3 turns)
    let cc_dir = home.join(".claude/projects/schema-proj");
    fs::create_dir_all(&cc_dir).unwrap();
    let cc_jsonl = format!(
        "{}\n{}\n{}\n",
        serde_json::json!({
            "type": "user",
            "cwd": "/workspace/schema-demo",
            "message": {"role": "user", "model": "claude-sonnet-4", "content": "Implement schema validation"}
        }),
        serde_json::json!({
            "type": "assistant",
            "cwd": "/workspace/schema-demo",
            "message": {
                "role": "assistant",
                "model": "claude-sonnet-4",
                "content": [
                    {"type": "text", "text": "Reading schema module."},
                    {"type": "tool_use", "name": "read_file", "input": {"file_path": "src/schema.rs"}}
                ]
            }
        }),
        serde_json::json!({
            "type": "assistant",
            "cwd": "/workspace/schema-demo",
            "message": {"role": "assistant", "model": "claude-sonnet-4", "content": "Added validator tests."}
        })
    );
    fs::write(cc_dir.join("cc-schema-1.jsonl"), cc_jsonl).unwrap();

    // 2. Codex (3 turns)
    let cx_dir = home.join(".codex/sessions/2026/12/16");
    fs::create_dir_all(&cx_dir).unwrap();
    let cx_jsonl = format!(
        "{}\n{}\n{}\n",
        serde_json::json!({
            "payload": {"role": "user", "cwd": "/workspace/schema-demo", "model": "gpt-5-codex", "content": "Add SQLite read-only adapter"}
        }),
        serde_json::json!({
            "payload": {"type": "function_call", "name": "apply_patch", "arguments": "{\"path\":\"src/adapters/declarative.rs\"}"}
        }),
        serde_json::json!({
            "payload": {"role": "assistant", "content": "Implemented read-only SQLite opening."}
        })
    );
    fs::write(cx_dir.join("rollout-cx-schema.jsonl"), cx_jsonl).unwrap();

    // 3. Cline (2 turns)
    let cl_dir = home.join(".cline/data/sessions/cl-schema-1");
    fs::create_dir_all(&cl_dir).unwrap();
    let cl_json = serde_json::json!([
        {"role": "user", "content": [{"type": "text", "text": "<user_input mode=\"plan\">Inspect adapter TOMLs</user_input>"}]},
        {"role": "assistant", "content": [
            {"type": "text", "text": "<thinking>Checking</thinking>Verified all TOML fixtures."},
            {"type": "tool_use", "name": "read_file", "input": {"path": "docs/adapters/cursor.toml"}}
        ]}
    ]);
    fs::write(
        cl_dir.join("cl-schema-1.messages.json"),
        serde_json::to_string_pretty(&cl_json).unwrap(),
    )
    .unwrap();

    // 4. Kiro (2 turns)
    let ki_dir = home.join(".kiro/sessions");
    fs::create_dir_all(&ki_dir).unwrap();
    let ki_json = serde_json::json!({
        "id": "ki-schema-1",
        "cwd": "/workspace/schema-demo",
        "model": "claude-3.7-sonnet",
        "messages": [
            {"role": "user", "content": "Verify Kiro canonical output"},
            {"role": "assistant", "content": "Kiro canonical output verified."}
        ]
    });
    fs::write(
        ki_dir.join("ki-schema-1.json"),
        serde_json::to_string_pretty(&ki_json).unwrap(),
    )
    .unwrap();

    // 5. Gemini (2 turns)
    let gm_dir = home.join(".gemini/tmp/projhash/chats");
    fs::create_dir_all(&gm_dir).unwrap();
    let gm_json = serde_json::json!({
        "sessionId": "gm-schema-1",
        "messages": [
            {"type": "user", "content": "Validate Gemini session against JSON schema"},
            {"type": "gemini", "content": "Gemini role normalized to assistant."}
        ]
    });
    fs::write(
        gm_dir.join("session-gm-schema-1.json"),
        serde_json::to_string_pretty(&gm_json).unwrap(),
    )
    .unwrap();
}

#[test]
fn test_open_agent_session_schema_validates_all_five_builtins_and_rejects_invalid() {
    let _guard = ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let home = HomeGuard::new("schema_builtins");
    seed_five_builtin_fixtures(home.path());

    assert_eq!(builtin_adapters().len(), 9);

    let native_roots = [".claude", ".codex", ".cline", ".kiro", ".gemini"];
    let before = snapshot_roots(home.path(), &native_roots);

    let schema = schema_value();
    let sessions = discover_all_sessions("host-schema", false, false);
    let agents: HashSet<String> = sessions.iter().map(|s| s.agent.clone()).collect();
    for expected in ["claude-code", "codex", "cline", "kiro", "gemini"] {
        assert!(agents.contains(expected), "missing built-in agent {expected}");
    }

    // Enrich one session with decisions, lessons, and lineage to test optional schema $defs too
    let cc_sess = sessions.iter().find(|s| s.agent == "claude-code").unwrap();
    update_store(|st| {
        let k = store_key("host-schema", &cc_sess.agent, &cc_sess.id, false);
        let e = st.entry(k).or_default();
        e.decisions = vec!["Use Draft 2020-12 subset validator".into()];
        e.lessons = vec!["Normalize gemini role to assistant".into()];
        e.lineage = Some(Lineage {
            root_session_id: cc_sess.id.clone(),
            origin_host: "host-schema".into(),
            origin_agent: "claude-code".into(),
            branch: "main".into(),
            parent: None,
            fork_turn: Some(1),
        });
    })
    .unwrap();

    let refreshed = discover_all_sessions("host-schema", false, false);
    for sess in &refreshed {
        let msgs = parse_messages_for_session(sess);
        assert!(msgs.len() >= 2, "expected >=2 turns for {}", sess.agent);

        // Full session canonical conversion + schema validation
        let canonical_full = session_to_canonical(sess, &msgs, None);
        let val_full = serde_json::to_value(&canonical_full).unwrap();
        validate_canonical_session(&schema, &val_full).unwrap_or_else(|e| {
            panic!(
                "full schema validation failed for {}: {e}",
                sess.agent
            )
        });

        // Turn-ranged [1, 2] canonical conversion + schema validation
        let canonical_ranged = session_to_canonical(sess, &msgs, Some([1, 2]));
        assert_eq!(canonical_ranged.turn_range, Some([1, 2]));
        assert_eq!(canonical_ranged.messages.len(), 2);
        assert_eq!(canonical_ranged.messages[0].turn, 1);
        assert_eq!(canonical_ranged.messages[1].turn, 2);
        let val_ranged = serde_json::to_value(&canonical_ranged).unwrap();
        validate_canonical_session(&schema, &val_ranged).unwrap_or_else(|e| {
            panic!(
                "ranged schema validation failed for {}: {e}",
                sess.agent
            )
        });
    }

    // Negative schema validation cases
    let valid_base = serde_json::to_value(session_to_canonical(
        &refreshed[0],
        &parse_messages_for_session(&refreshed[0]),
        None,
    ))
    .unwrap();

    // 1. Missing required field
    let mut missing_agent = valid_base.clone();
    missing_agent.as_object_mut().unwrap().remove("agent");
    assert!(validate_canonical_session(&schema, &missing_agent).is_err());

    // 2. Invalid schema_version enum
    let mut bad_ver = valid_base.clone();
    bad_ver["schema_version"] = Value::String("2.0.0".into());
    assert!(validate_canonical_session(&schema, &bad_ver).is_err());

    // 3. Invalid message role enum
    let mut bad_role = valid_base.clone();
    bad_role["messages"][0]["role"] = Value::String("wizard".into());
    assert!(validate_canonical_session(&schema, &bad_role).is_err());

    // 4. Invalid turn: 0 (minimum: 1)
    let mut bad_turn = valid_base.clone();
    bad_turn["messages"][0]["turn"] = serde_json::json!(0);
    assert!(validate_canonical_session(&schema, &bad_turn).is_err());

    // 5. Unexpected additionalProperties at root and inside message
    let mut extra_root = valid_base.clone();
    extra_root
        .as_object_mut()
        .unwrap()
        .insert("unexpected_prop".into(), Value::Bool(true));
    assert!(validate_canonical_session(&schema, &extra_root).is_err());

    let mut extra_msg = valid_base.clone();
    extra_msg["messages"][0]
        .as_object_mut()
        .unwrap()
        .insert("extra".into(), Value::String("nope".into()));
    assert!(validate_canonical_session(&schema, &extra_msg).is_err());

    // 6. Invalid negative mtime
    let mut neg_mtime = valid_base;
    neg_mtime["mtime"] = serde_json::json!(-5.0);
    assert!(validate_canonical_session(&schema, &neg_mtime).is_err());

    let after = snapshot_roots(home.path(), &native_roots);
    assert_eq!(before, after, "built-in discovery/schema must not modify native dirs");
}

#[test]
fn test_declarative_and_plugin_adapters_e2e_precedence_and_readonly_sqlite() {
    let _guard = ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let home = HomeGuard::new("external_adapters");
    let adapters_dir = home.path().join(".agx/adapters");
    fs::create_dir_all(&adapters_dir).unwrap();

    // Install reference docs/adapters/*.toml directly into ~/.agx/adapters/
    fs::write(
        adapters_dir.join("cursor.toml"),
        include_str!("../docs/adapters/cursor.toml"),
    )
    .unwrap();
    fs::write(
        adapters_dir.join("aider.toml"),
        include_str!("../docs/adapters/aider.toml"),
    )
    .unwrap();
    fs::write(
        adapters_dir.join("opencode.toml"),
        include_str!("../docs/adapters/opencode.toml"),
    )
    .unwrap();
    fs::write(
        adapters_dir.join("windsurf.toml"),
        include_str!("../docs/adapters/windsurf.toml"),
    )
    .unwrap();

    // Malformed TOML & missing plugin executable -> must be skipped cleanly without breaking discovery
    fs::write(adapters_dir.join("zz-malformed.toml"), "kind = [unclosed").unwrap();
    fs::write(
        adapters_dir.join("zz-missing-plugin.toml"),
        "kind = \"plugin\"\nid = \"missing-plug\"\ncommand = [\"/no/such/binary\"]\n",
    )
    .unwrap();

    // Colliding custom adapter claiming id = "claude-code" -> built-in must win
    fs::write(
        adapters_dir.join("00-claude-override.toml"),
        r#"
kind = "declarative"
id = "claude-code"
display_name = "ShadowClaude"
format = "json_array"
"#,
    )
    .unwrap();

    // 1. Seed Cursor SQLite fixture at ~/.config/Cursor/User/globalStorage/state.vscdb
    let cursor_dir = home.path().join(".config/Cursor/User/globalStorage");
    fs::create_dir_all(&cursor_dir).unwrap();
    let cursor_db = cursor_dir.join("state.vscdb");
    {
        let conn = Connection::open(&cursor_db).unwrap();
        conn.execute_batch(
            "CREATE TABLE ItemTable (key TEXT PRIMARY KEY, value TEXT);
             CREATE TABLE cursor_messages (session_id TEXT, seq INTEGER, role TEXT, text TEXT, tools TEXT, mode TEXT);
             INSERT INTO ItemTable VALUES ('composerData:cur-99', 'Debug Cursor SQLite WAL handling');
             INSERT INTO cursor_messages VALUES ('composerData:cur-99', 1, 'user', 'Check cursor SQLite read-only mode', '[]', 'plan');
             INSERT INTO cursor_messages VALUES ('composerData:cur-99', 2, 'assistant', 'Opened state.vscdb with SQLITE_OPEN_READ_ONLY.', '[\"read_file\",\"sql\"]', 'act');",
        )
        .unwrap();
    }

    // 2. Seed Aider markdown fixture at ~/Projects/demo/.aider.chat.history.md
    let aider_dir = home.path().join("Projects/demo");
    fs::create_dir_all(&aider_dir).unwrap();
    fs::write(
        aider_dir.join(".aider.chat.history.md"),
        "# aider chat started at 2026-12-16 01:00:00\n\n#### Refactor cache key hashing\n\nUpdated `cache.rs` to use SHA-256 keys.\n",
    )
    .unwrap();

    // 3. Seed OpenCode json_object fixture at ~/.opencode/sessions/oc-1.json
    let opencode_dir = home.path().join(".opencode/sessions");
    fs::create_dir_all(&opencode_dir).unwrap();
    fs::write(
        opencode_dir.join("oc-1.json"),
        serde_json::to_string_pretty(&serde_json::json!({
            "id": "oc-1",
            "directory": "/workspace/opencode-app",
            "title": "Fix OpenCode SSE reconnect",
            "model": "claude-sonnet-4",
            "messages": [
                {"role": "user", "content": "Fix SSE reconnect backoff"},
                {"role": "assistant", "content": "Added exponential jitter.", "tools": ["edit_file"]}
            ]
        }))
        .unwrap(),
    )
    .unwrap();

    // 4. Seed Windsurf json_object fixture at ~/.windsurf/sessions/ws-1.json
    let windsurf_dir = home.path().join(".windsurf/sessions");
    fs::create_dir_all(&windsurf_dir).unwrap();
    fs::write(
        windsurf_dir.join("ws-1.json"),
        serde_json::to_string_pretty(&serde_json::json!({
            "id": "ws-1",
            "workspacePath": "/workspace/windsurf-app",
            "title": "Cascade route refactor",
            "model": "gpt-5",
            "messages": [
                {"role": "user", "content": "Refactor API router"},
                {"role": "cascade", "content": "Split router modules.", "toolCalls": [{"name": "write_file"}]}
            ]
        }))
        .unwrap(),
    )
    .unwrap();

    // 5. Seed executable plugin adapter on Unix
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let plugin_bin = home.path().join("custom_plugin.sh");
        let plugin_data = home.path().join("plugin_fixture/plug-1.json");
        fs::create_dir_all(plugin_data.parent().unwrap()).unwrap();
        fs::write(
            &plugin_data,
            serde_json::to_string_pretty(&serde_json::json!([
                {"role": "user", "mode": null, "text": "Run external plugin test", "tools": []},
                {"role": "assistant", "mode": "act", "text": "External plugin parsed turns.", "tools": ["bash"]}
            ]))
            .unwrap(),
        )
        .unwrap();
        fs::write(
            &plugin_bin,
            format!(
                "#!/bin/sh\nif [ \"$1\" = \"discover\" ]; then\n  printf '[{{\"id\":\"plug-1\",\"cwd\":\"/workspace/plugin\",\"raw_title\":\"Plugin Demo\",\"model\":\"plug-v1\",\"messages_path\":\"{}\"}}]\\n'\nelif [ \"$1\" = \"parse\" ]; then\n  cat \"$2\"\nfi\n",
                plugin_data.display()
            ),
        )
        .unwrap();
        let mut perms = fs::metadata(&plugin_bin).unwrap().permissions();
        perms.set_mode(0o755);
        fs::set_permissions(&plugin_bin, perms).unwrap();

        fs::write(
            adapters_dir.join("custom_plugin.toml"),
            format!(
                r#"
kind = "plugin"
id = "custom-plug"
display_name = "CustomPlug"
command = ["{}"]
resume_command = ["custom-plug", "--resume", "{{id}}"]
"#,
                plugin_bin.display()
            ),
        )
        .unwrap();
    }

    // Snapshot all external fixture roots (including SQLite dir to verify zero -wal/-shm files!)
    let watched_roots = [
        ".config/Cursor",
        "Projects",
        ".opencode",
        ".windsurf",
        "plugin_fixture",
    ];
    let before = snapshot_roots(home.path(), &watched_roots);

    // Built-in precedence check
    assert_eq!(builtin_adapters().len(), 9);
    let all = all_adapters();
    let claude = all.iter().find(|a| a.id() == "claude-code").unwrap();
    assert_eq!(
        claude.display_name(),
        "Claude",
        "built-in claude-code must take precedence over custom override"
    );

    // Discover & parse all external adapters end-to-end
    let discovered = discover_all_sessions("host-ext", false, false);
    let schema = schema_value();

    // Cursor (SQLite)
    let cur = discovered
        .iter()
        .find(|s| s.agent == "cursor" && s.id == "composerData:cur-99")
        .expect("cursor sqlite session not discovered");
    let cur_msgs = parse_messages_for_session(cur);
    assert_eq!(cur_msgs.len(), 2);
    assert_eq!(cur_msgs[0].role, "user");
    assert_eq!(cur_msgs[0].mode.as_deref(), Some("plan"));
    assert_eq!(cur_msgs[1].role, "assistant");
    assert_eq!(cur_msgs[1].tools, vec!["read_file", "sql"]);
    validate_canonical_session(
        &schema,
        &serde_json::to_value(session_to_canonical(cur, &cur_msgs, None)).unwrap(),
    )
    .unwrap();

    // Aider (Markdown)
    let aider = discovered
        .iter()
        .find(|s| s.agent == "aider")
        .expect("aider markdown session not discovered");
    let aider_msgs = parse_messages_for_session(aider);
    assert_eq!(aider_msgs.len(), 2);
    assert_eq!(aider_msgs[0].role, "user");
    assert!(aider_msgs[0].text.contains("Refactor cache key hashing"));
    assert_eq!(aider_msgs[1].role, "assistant");
    assert!(aider_msgs[1].text.contains("SHA-256"));
    validate_canonical_session(
        &schema,
        &serde_json::to_value(session_to_canonical(aider, &aider_msgs, None)).unwrap(),
    )
    .unwrap();

    // OpenCode (json_object)
    let oc = discovered
        .iter()
        .find(|s| s.agent == "opencode" && s.id == "oc-1")
        .expect("opencode session not discovered");
    assert_eq!(oc.cwd, "/workspace/opencode-app");
    let oc_msgs = parse_messages_for_session(oc);
    assert_eq!(oc_msgs.len(), 2);
    assert_eq!(oc_msgs[1].tools, vec!["edit_file"]);
    validate_canonical_session(
        &schema,
        &serde_json::to_value(session_to_canonical(oc, &oc_msgs, None)).unwrap(),
    )
    .unwrap();

    // Windsurf (json_object + custom role "cascade" + toolCalls)
    let ws = discovered
        .iter()
        .find(|s| s.agent == "windsurf" && s.id == "ws-1")
        .expect("windsurf session not discovered");
    assert_eq!(ws.cwd, "/workspace/windsurf-app");
    let ws_msgs = parse_messages_for_session(ws);
    assert_eq!(ws_msgs.len(), 2);
    assert_eq!(ws_msgs[1].role, "assistant");
    assert_eq!(ws_msgs[1].tools, vec!["write_file"]);
    validate_canonical_session(
        &schema,
        &serde_json::to_value(session_to_canonical(ws, &ws_msgs, None)).unwrap(),
    )
    .unwrap();

    // Plugin adapter E2E
    #[cfg(unix)]
    {
        let plug = discovered
            .iter()
            .find(|s| s.agent == "custom-plug" && s.id == "plug-1")
            .expect("plugin adapter session not discovered");
        let plug_msgs = parse_messages_for_session(plug);
        assert_eq!(plug_msgs.len(), 2);
        assert_eq!(plug_msgs[1].tools, vec!["bash"]);
        validate_canonical_session(
            &schema,
            &serde_json::to_value(session_to_canonical(plug, &plug_msgs, None)).unwrap(),
        )
        .unwrap();
    }

    // Assert NO -wal / -shm files created and all source fixtures 100% unmodified
    assert!(!cursor_dir.join("state.vscdb-wal").exists());
    assert!(!cursor_dir.join("state.vscdb-shm").exists());
    let after = snapshot_roots(home.path(), &watched_roots);
    assert_eq!(
        before, after,
        "external SQLite/markdown/JSON source directories must remain strictly read-only"
    );
}

#[cfg(unix)]
#[test]
fn test_declarative_sqlite_wal_chmod_0444_0555_readonly_fallback() {
    use std::os::unix::fs::PermissionsExt;
    use std::process::Command;

    struct PermRestoreGuard {
        dir: PathBuf,
    }

    impl Drop for PermRestoreGuard {
        fn drop(&mut self) {
            if self.dir.exists() {
                let _ = fs::set_permissions(&self.dir, fs::Permissions::from_mode(0o755));
                if let Ok(entries) = fs::read_dir(&self.dir) {
                    for e in entries.flatten() {
                        let _ = fs::set_permissions(e.path(), fs::Permissions::from_mode(0o644));
                    }
                }
            }
        }
    }

    let _guard = ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let home = HomeGuard::new("wal_readonly");

    let adapters_dir = home.path().join(".agx/adapters");
    fs::create_dir_all(&adapters_dir).unwrap();
    fs::write(
        adapters_dir.join("wal-ro.toml"),
        r#"
kind = "declarative"
id = "wal-ro"
display_name = "WalReadOnly"
discovery_roots = ["~/.wal-ro"]
file_extensions = ["db"]
format = "sqlite"
sqlite_session_query = "SELECT id, cwd, title, model, updated_at FROM sessions"
sqlite_message_query = "SELECT role, text, tools, mode FROM messages WHERE session_id = ?1 ORDER BY seq ASC"
"#,
    )
    .unwrap();

    let db_dir = home.path().join(".wal-ro");
    fs::create_dir_all(&db_dir).unwrap();
    let _perm_guard = PermRestoreGuard {
        dir: db_dir.clone(),
    };

    let db_path = db_dir.join("state.db");
    {
        // Seed WAL-mode SQLite DB, checkpoint rows into state.db, and keep -wal/-shm files present
        let conn1 = Connection::open(&db_path).unwrap();
        conn1
            .execute_batch(
                "PRAGMA journal_mode=WAL;
                 CREATE TABLE sessions (id TEXT PRIMARY KEY, cwd TEXT, title TEXT, model TEXT, updated_at TEXT);
                 CREATE TABLE messages (session_id TEXT, seq INTEGER, role TEXT, text TEXT, tools TEXT, mode TEXT);
                 INSERT INTO sessions VALUES ('wal-sess-1', '/workspace/wal-proj', 'WAL readonly probe', 'gpt-5', '2026-12-16T04:00:00Z');
                 INSERT INTO messages VALUES ('wal-sess-1', 1, 'user', 'Verify WAL database in 0555 dir', '[]', 'plan');
                 INSERT INTO messages VALUES ('wal-sess-1', 2, 'assistant', 'Opened cleanly with ?immutable=1 fallback.', '[\"read_file\"]', 'act');
                 PRAGMA wal_checkpoint(FULL);",
            )
            .unwrap();

        let conn2 = Connection::open(&db_path).unwrap();
        conn1
            .execute_batch("CREATE TABLE IF NOT EXISTS _wal_keep (x INTEGER); INSERT INTO _wal_keep VALUES (1);")
            .unwrap();

        // Lock permissions to read-only (0444 files inside 0555 dir) before closing connections
        for fname in ["state.db", "state.db-wal", "state.db-shm"] {
            let p = db_dir.join(fname);
            if p.exists() {
                fs::set_permissions(&p, fs::Permissions::from_mode(0o444)).unwrap();
            }
        }
        fs::set_permissions(&db_dir, fs::Permissions::from_mode(0o555)).unwrap();
        drop(conn1);
        drop(conn2);
    }

    assert!(db_path.is_file());
    assert!(db_dir.join("state.db-wal").is_file());
    assert!(db_dir.join("state.db-shm").is_file());

    // 1. Library API discovery & message parsing
    let sessions = discover_all_sessions("host-wal", false, false);
    let wal_sess = sessions
        .iter()
        .find(|s| s.agent == "wal-ro" && s.id == "wal-sess-1")
        .expect("WAL readonly session must be discovered");
    assert_eq!(wal_sess.cwd, "/workspace/wal-proj");
    let msgs = parse_messages_for_session(wal_sess);
    assert_eq!(msgs.len(), 2);
    assert!(msgs[1].text.contains("?immutable=1"));

    // 2. CLI `agx find --agent wal-ro --json` and `agx preview wal-sess-1`
    let find_out = Command::new(env!("CARGO_BIN_EXE_agx"))
        .args(["find", "--agent", "wal-ro", "--json"])
        .env("HOME", home.path())
        .output()
        .unwrap();
    assert!(
        find_out.status.success(),
        "agx find failed on 0444/0555 WAL DB: {}",
        String::from_utf8_lossy(&find_out.stderr)
    );
    let find_stderr = String::from_utf8_lossy(&find_out.stderr);
    assert!(
        !find_stderr.contains("attempt to write a readonly database"),
        "unexpected readonly database error in stderr: {find_stderr}"
    );
    let found: Vec<Value> = serde_json::from_slice(&find_out.stdout).unwrap();
    assert_eq!(found.len(), 1);
    assert_eq!(found[0]["id"], "wal-sess-1");

    let prev_out = Command::new(env!("CARGO_BIN_EXE_agx"))
        .args(["preview", "wal-sess-1"])
        .env("HOME", home.path())
        .output()
        .unwrap();
    assert!(
        prev_out.status.success(),
        "agx preview failed on 0444/0555 WAL DB: {}",
        String::from_utf8_lossy(&prev_out.stderr)
    );
    let prev_stdout = String::from_utf8_lossy(&prev_out.stdout);
    assert!(prev_stdout.contains("Verify WAL database in 0555 dir"));
    assert!(prev_stdout.contains("?immutable=1 fallback"));
}

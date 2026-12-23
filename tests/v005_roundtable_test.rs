use agx::adapters::all_adapters;
use agx::config::{load_config, save_config, AgxConfig};
use agx::doctor::run_doctor;
use agx::index::{IndexableDoc, SearchFilter, SearchIndex, SearchMode};
use agx::mcp::{handle_jsonrpc_line, McpServerConfig};
use agx::model::{NormalizedMessage, Session, SyncState};
use agx::setup::{run_init, InitOptions};
use agx::skills::{get_skill, install_skill_to_agents, list_skills, save_skill};
use agx::store::{load_store, store_key, update_store};
use agx::sync::{load_remote_shared_sessions_from, mark_session_shared, sync_push};
use rusqlite::Connection;
use serde_json::json;
use std::fs;
use std::sync::Mutex;

static V005_LOCK: Mutex<()> = Mutex::new(());

fn with_isolated_home<F: FnOnce(&std::path::Path)>(f: F) {
    let _guard = V005_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let dir = std::env::temp_dir().join(format!(
        "agx-v005-test-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    fs::create_dir_all(&dir).unwrap();
    let prev_agx = std::env::var("AGX_HOME").ok();
    let prev_home = std::env::var("HOME").ok();
    std::env::set_var("AGX_HOME", dir.join(".agx"));
    std::env::set_var("HOME", &dir);
    f(&dir);
    match prev_agx {
        Some(v) => std::env::set_var("AGX_HOME", v),
        None => std::env::remove_var("AGX_HOME"),
    }
    match prev_home {
        Some(v) => std::env::set_var("HOME", v),
        None => std::env::remove_var("HOME"),
    }
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn v005_mcp_rejects_unknown_args_and_redacts_handoff_0600() {
    with_isolated_home(|dir| {
        let cfg = McpServerConfig {
            workspace: Some(dir.to_path_buf()),
        };
        // 1. Unknown argument rejected with -32602
        let bad = handle_jsonrpc_line(
            &json!({
                "jsonrpc": "2.0",
                "id": 10,
                "method": "tools/call",
                "params": {
                    "name": "read_transcript_range",
                    "arguments": { "id": "wrong-key", "turns": "1..2" }
                }
            })
            .to_string(),
            &cfg,
        )
        .unwrap();
        assert_eq!(bad["error"]["code"], -32602);

        // 2. get_handoff redacts secrets in returned markdown & written 0600 files
        let claude_proj = dir.join(".claude/projects/demo");
        fs::create_dir_all(&claude_proj).unwrap();
        let sess_file = claude_proj.join("cc-secret-handoff.jsonl");
        let lines = [
            json!({"type": "user", "cwd": dir.to_string_lossy(), "message": {"role": "user", "content": "Check key sk-proj-999999999999999999999999"}}),
            json!({"type": "assistant", "message": {"role": "assistant", "content": "Using {\"api_key\": \"json_secret_leak_test_1234\"}"}}),
        ];
        fs::write(
            &sess_file,
            lines
                .iter()
                .map(|v| v.to_string())
                .collect::<Vec<_>>()
                .join("\n")
                + "\n",
        )
        .unwrap();

        let resp = handle_jsonrpc_line(
            &json!({
                "jsonrpc": "2.0",
                "id": 11,
                "method": "tools/call",
                "params": {
                    "name": "get_handoff",
                    "arguments": {
                        "session_id": "cc-secret-handoff",
                        "target_agent": "codex",
                        "write_files": true
                    }
                }
            })
            .to_string(),
            &cfg,
        )
        .unwrap();
        let text = resp["result"]["content"][0]["text"].as_str().unwrap();
        assert!(!text.contains("sk-proj-999999999999999999999999"));
        assert!(!text.contains("json_secret_leak_test_1234"));

        let handoff_path = resp["result"]["structuredContent"]["handoff_md_path"]
            .as_str()
            .unwrap();
        let written = fs::read_to_string(handoff_path).unwrap();
        assert!(!written.contains("sk-proj-999999999999999999999999"));
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = fs::metadata(handoff_path).unwrap().permissions().mode() & 0o777;
            assert_eq!(mode, 0o600);
        }
    });
}

#[test]
fn v005_skills_blocks_symlinks_and_installs_to_expanded_agents() {
    with_isolated_home(|dir| {
        #[cfg(unix)]
        {
            let secret_target = dir.join("host_secret.txt");
            fs::write(&secret_target, "TOP_SECRET_HOST_CONTENT").unwrap();
            std::os::unix::fs::symlink(&secret_target, dir.join("CLAUDE.md")).unwrap();
            let listed = list_skills(Some(dir));
            assert!(
                !listed.iter().any(|s| s.name == "CLAUDE.md"),
                "symlinked workspace CLAUDE.md must not be indexed"
            );
            assert!(get_skill("CLAUDE.md", Some(dir)).is_err());
        }

        save_skill(
            "wal-rule",
            "skill",
            "# WAL Rule\nNever hold write tx across HTTP.\n",
        )
        .unwrap();
        let installed = install_skill_to_agents(
            "wal-rule",
            &[
                "gemini".into(),
                "opencode".into(),
                "cursor".into(),
                "kiro".into(),
                "windsurf".into(),
            ],
            Some(dir),
            false,
        )
        .unwrap();
        assert_eq!(installed.len(), 5);
        assert!(dir.join(".gemini/skills/wal-rule/SKILL.md").is_file());
        assert!(dir
            .join(".config/opencode/skills/wal-rule/SKILL.md")
            .is_file());
        assert!(dir.join(".cursor/rules/wal-rule.md").is_file());
    });
}

#[test]
fn v005_doctor_recognizes_distiller_preset_and_all_mcp_agents() {
    with_isolated_home(|dir| {
        let mut cfg = AgxConfig::default();
        cfg.distiller.mode = "openai".into();
        cfg.distiller.endpoint = "https://api.deepseek.com/v1/chat/completions".into();
        cfg.distiller.model = "deepseek-chat".into();
        save_config(&cfg).unwrap();

        fs::create_dir_all(dir.join(".gemini")).unwrap();
        fs::create_dir_all(dir.join(".codex")).unwrap();
        let _ = run_init(&InitOptions {
            agent_filter: Some("gemini".into()),
            dry_run: false,
            mcp_only: true,
            hooks_only: false,
            agx_bin_override: Some("/usr/local/bin/agx".into()),
        })
        .unwrap();
        assert!(dir.join(".gemini/settings.json").is_file());

        let report = run_doctor(Some(dir)).unwrap();
        let dist = report
            .checks
            .iter()
            .find(|c| c.category == "distiller")
            .unwrap();
        assert_eq!(dist.status, "ok");
        assert!(dist.detail.contains("deepseek-chat"));
        let mcp = report.checks.iter().find(|c| c.category == "mcp").unwrap();
        assert_eq!(mcp.status, "ok");
        assert!(mcp.detail.contains("gemini"));
    });
}

#[test]
fn v005_sync_preserves_remote_distill_and_skips_unchanged_e2ee() {
    with_isolated_home(|dir| {
        let sync_dir = dir.join("shared-sync");
        let mut cfg = load_config();
        cfg.host_name = "host-a".into();
        cfg.sync_backend = "local".into();
        cfg.local_sync_dir = sync_dir.to_string_lossy().to_string();
        cfg.e2ee.enabled = true;
        std::env::set_var(&cfg.e2ee.passphrase_env, "test-passphrase-v005-strong");
        save_config(&cfg).unwrap();

        let msg_path = dir.join("msg.jsonl");
        fs::write(
            &msg_path,
            format!(
                "{}\n{}\n",
                json!({"type": "user", "message": {"role": "user", "content": "Fix race"}}),
                json!({"type": "assistant", "message": {"role": "assistant", "content": "Fixed with RefreshGuard"}})
            ),
        )
        .unwrap();

        let s = Session {
            id: "cc-e2ee-1".into(),
            agent: "claude-code".into(),
            host: "host-a".into(),
            is_remote: false,
            shared: true,
            sync_state: SyncState::Dirty,
            raw_title: "Fix race".into(),
            summary: "Fixed OAuth race".into(),
            tags: vec!["auth".into()],
            favorite: false,
            cwd: dir.to_string_lossy().to_string(),
            status: "saved".into(),
            model: "claude".into(),
            updated_at: "2026-12-21T00:00:00Z".into(),
            mtime: 12345.0,
            messages_path: Some(msg_path),
            touched_files: vec![],
            used_tools: vec![],
            env_fingerprint: None,
            lineage: None,
        };
        let skey = store_key("host-a", "claude-code", "cc-e2ee-1", false);
        mark_session_shared(&s, true, "host-a").unwrap();
        update_store(|st| {
            let e = st.entry(skey.clone()).or_default();
            e.decisions = vec!["Use watch channel".into()];
            e.lessons = vec!["Check 30s skew".into()];
            e.turn_summaries = vec!["1. Fix race → RefreshGuard".into()];
        })
        .unwrap();

        // First push encrypts and writes messages.agxenc
        let rep1 = sync_push(&cfg, std::slice::from_ref(&s), false).unwrap();
        assert_eq!(rep1.pushed_count, 1);
        let enc_file =
            sync_dir.join("hosts/host-a/sessions/claude-code__cc-e2ee-1/messages.agxenc");
        let first_cipher = fs::read_to_string(&enc_file).unwrap();

        // Second push produces fresh ciphertext (new random nonce + incremented revision) so
        // turn-range narrowing, passphrase rotation, and metadata edits are never silently skipped.
        let rep2 = sync_push(&cfg, std::slice::from_ref(&s), false).unwrap();
        assert_eq!(rep2.pushed_count, 1);
        let second_cipher = fs::read_to_string(&enc_file).unwrap();
        assert_ne!(
            first_cipher, second_cipher,
            "E2EE push should emit a fresh nonce/ciphertext"
        );

        // E2EE remote load must NOT leak decrypted distill fields to plaintext summaries.json
        let remote_e2ee = load_remote_shared_sessions_from(&sync_dir, "host-b", &load_store());
        assert_eq!(remote_e2ee.len(), 1);
        let rkey = store_key("host-a", "claude-code", "cc-e2ee-1", true);
        assert!(
            !load_store().contains_key(&rkey),
            "E2EE remote load must not write decrypted metadata to plaintext summaries.json"
        );

        // Plaintext sync push + remote load DOES cache decisions, lessons, and turn_summaries
        let mut cfg_plain = cfg.clone();
        cfg_plain.e2ee.enabled = false;
        let sync_dir_plain = dir.join("sync_plain");
        fs::create_dir_all(&sync_dir_plain).unwrap();
        cfg_plain.local_sync_dir = sync_dir_plain.to_string_lossy().to_string();
        let rep_plain = sync_push(&cfg_plain, &[s], false).unwrap();
        assert_eq!(rep_plain.pushed_count, 1);

        let remote_plain =
            load_remote_shared_sessions_from(&sync_dir_plain, "host-b", &load_store());
        assert_eq!(remote_plain.len(), 1);
        let store_after = load_store();
        let cached = store_after
            .get(&rkey)
            .expect("remote plaintext distill cached in store");
        assert_eq!(cached.decisions, vec!["Use watch channel"]);
        assert_eq!(cached.lessons, vec!["Check 30s skew"]);
        assert_eq!(cached.turn_summaries, vec!["1. Fix race → RefreshGuard"]);
    });
}

#[test]
fn v005_index_sql_filter_and_stale_pruning() {
    with_isolated_home(|dir| {
        let idx = SearchIndex::open(&dir.join("index.db")).unwrap();
        let make_doc = |id: &str, agent: &str| IndexableDoc {
            session_key: format!("{agent}:{id}"),
            id: id.into(),
            agent: agent.into(),
            host: "h1".into(),
            is_remote: false,
            is_fork: false,
            cwd: "/repo".into(),
            updated_at: "2026-12-21T00:00:00Z".into(),
            mtime: 100.0,
            summary: format!("OAuth token refresh {id}"),
            title: format!("OAuth {id}"),
            tags: vec![],
            decisions: vec![],
            lessons: vec![],
            messages: vec![NormalizedMessage {
                role: "user".into(),
                text: "oauth refresh race".into(),
                tools: vec![],
                mode: None,
            }],
        };

        let docs = vec![make_doc("s1", "claude-code"), make_doc("s2", "opencode")];
        idx.sync_docs(&docs, false).unwrap();

        let hits = idx
            .search(
                "oauth refresh",
                SearchMode::Bm25,
                &SearchFilter {
                    agent: Some("opencode".into()),
                    ..Default::default()
                },
                10,
            )
            .unwrap();
        assert_eq!(hits.len(), 1);
        assert_eq!(hits[0].id, "s2");

        // Now remove s2 from live docs -> sync_docs must prune ghost row
        idx.sync_docs(&[make_doc("s1", "claude-code")], false)
            .unwrap();
        let hits_after = idx
            .search(
                "oauth refresh",
                SearchMode::Bm25,
                &SearchFilter {
                    agent: Some("opencode".into()),
                    ..Default::default()
                },
                10,
            )
            .unwrap();
        assert!(
            hits_after.is_empty(),
            "deleted session must be pruned from index"
        );
    });
}

#[test]
fn v005_hermes_ms_timestamp_and_all_9_builtin_adapters_loaded() {
    with_isolated_home(|dir| {
        let hermes_dir = dir.join(".hermes");
        fs::create_dir_all(&hermes_dir).unwrap();
        let db = hermes_dir.join("state.db");
        let conn = Connection::open(&db).unwrap();
        conn.execute_batch(
            "CREATE TABLE sessions (id TEXT PRIMARY KEY, title TEXT, display_name TEXT, model TEXT, cwd TEXT, started_at REAL, ended_at REAL, last_activity_at REAL);
             CREATE TABLE messages (id INTEGER PRIMARY KEY, session_id TEXT, role TEXT, content TEXT, tool_calls TEXT, tool_name TEXT, timestamp REAL);
             INSERT INTO sessions VALUES ('hm-1', 'Hermes MS Test', NULL, 'deepseek-chat', '/repo/app', 1766200000000.0, NULL, NULL);
             INSERT INTO messages VALUES (1, 'hm-1', 'user', 'Check ms epoch', NULL, NULL, 1766200000000.0);",
        )
        .unwrap();
        drop(conn);

        let adapters = all_adapters();
        assert!(adapters.len() >= 9);
        let hermes = adapters.iter().find(|a| a.id() == "hermes").unwrap();
        let found = hermes.discover_sessions("h1", false).unwrap();
        assert_eq!(found.len(), 1);
        assert!(
            found[0].mtime < 10_000_000_000.0,
            "ms timestamp should normalize to seconds"
        );
    });
}

use agx::adapters::{builtin_adapters, discover_all_sessions, parse_messages_for_session};
use agx::config::{save_config, sync_repo_dir, AgxConfig};
use agx::env_diff::compute_env_diff;
use agx::handoff::{generate_handoff_pack, init_pre_handoff_hook};
use agx::model::{EnvFingerprint, GitInfo, McpSafeInfo, NamedHash, Session, SyncState};
use agx::redact::sanitize_session_content;
use agx::sync::{mark_session_shared, sync_pull, sync_push};
use agx::tui::{InputMode, TuiAction, TuiApp, ViewMode};
use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use ratatui::backend::TestBackend;
use ratatui::Terminal;
use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::Mutex;

static ENV_LOCK: Mutex<()> = Mutex::new(());

fn temp_dir(name: &str) -> PathBuf {
    let p = std::env::temp_dir().join(format!(
        "agx_test_{}_{}_{}",
        name,
        std::process::id(),
        chrono::Utc::now().timestamp_nanos_opt().unwrap_or(0)
    ));
    let _ = fs::remove_dir_all(&p);
    fs::create_dir_all(&p).unwrap();
    p
}

fn seed_five_agent_fixtures(home: &Path, ws_path: &str) {
    // 1. Claude Code
    let cc_dir = home.join(".claude/projects/demo-proj");
    fs::create_dir_all(&cc_dir).unwrap();
    let cc_jsonl = format!(
        "{}\n{}\n",
        serde_json::json!({
            "type": "user",
            "cwd": ws_path,
            "message": {
                "role": "user",
                "model": "claude-sonnet-4",
                "content": "Fix OAuth token refresh using ghp_1234567890abcdefghij1234567890"
            }
        }),
        serde_json::json!({
            "type": "assistant",
            "cwd": ws_path,
            "message": {
                "role": "assistant",
                "model": "claude-sonnet-4",
                "content": [
                    {"type": "text", "text": "Inspecting auth.rs now."},
                    {"type": "tool_use", "name": "read_file", "input": {"file_path": "src/auth.rs"}},
                    {"type": "tool_use", "name": "mcp_postgres_query", "input": {"sql": "SELECT 1"}}
                ]
            }
        })
    );
    fs::write(cc_dir.join("cc-001.jsonl"), cc_jsonl).unwrap();

    // Noise session (should be filtered out when include_noise=false)
    fs::write(
        cc_dir.join("cc-noise.jsonl"),
        serde_json::json!({"type": "user", "cwd": "/tmp/agx-summarize-tmp/1", "message": {"role": "user", "content": "tmp"}}).to_string() + "\n",
    )
    .unwrap();

    // 2. OpenAI Codex
    let cx_dir = home.join(".codex/sessions/2026/12/16");
    fs::create_dir_all(&cx_dir).unwrap();
    let cx_jsonl = format!(
        "{}\n{}\n",
        serde_json::json!({
            "payload": {
                "role": "user",
                "cwd": ws_path,
                "model": "gpt-5-codex",
                "content": "Refactor Rust table widget"
            }
        }),
        serde_json::json!({
            "payload": {
                "type": "function_call",
                "name": "apply_patch",
                "arguments": "{\"path\":\"src/tui.rs\"}"
            }
        })
    );
    fs::write(cx_dir.join("rollout-cx-001.jsonl"), cx_jsonl).unwrap();

    // 3. Cline CLI
    let cl_dir = home.join(".cline/data/sessions/cl-001");
    fs::create_dir_all(&cl_dir).unwrap();
    let cl_json = serde_json::json!([
        {"role": "user", "content": [{"type": "text", "text": "<user_input>Migrate Dockerfile to multi-stage build</user_input>"}]},
        {"role": "assistant", "content": [
            {"type": "text", "text": "<thinking>Checking layers</thinking>Updated Dockerfile."},
            {"type": "tool_use", "name": "write_to_file", "input": {"path": "Dockerfile"}}
        ]}
    ]);
    fs::write(
        cl_dir.join("cl-001.messages.json"),
        serde_json::to_string_pretty(&cl_json).unwrap(),
    )
    .unwrap();

    // 4. Kiro
    let ki_dir = home.join(".kiro/sessions");
    fs::create_dir_all(&ki_dir).unwrap();
    let ki_json = serde_json::json!({
        "id": "ki-001",
        "cwd": ws_path,
        "model": "claude-3.7-sonnet",
        "messages": [
            {"role": "user", "content": "Add spec-driven validation for API"},
            {"role": "assistant", "content": "Added JSON schema checks."}
        ]
    });
    fs::write(
        ki_dir.join("ki-001.json"),
        serde_json::to_string_pretty(&ki_json).unwrap(),
    )
    .unwrap();

    // 5. Gemini CLI
    let gm_dir = home.join(".gemini/tmp/projhash/chats");
    fs::create_dir_all(&gm_dir).unwrap();
    let gm_json = serde_json::json!({
        "sessionId": "gm-001",
        "messages": [
            {"type": "user", "content": "Benchmark SIMD parser latency"},
            {"type": "gemini", "content": "Measured 4.2x speedup on AVX2."}
        ]
    });
    fs::write(
        gm_dir.join("session-gm-001.json"),
        serde_json::to_string_pretty(&gm_json).unwrap(),
    )
    .unwrap();
}

#[test]
fn test_redaction_and_blob_trimming() {
    let huge_b64 = "A".repeat(5000);
    let huge_tool = "X".repeat(40000);
    let raw = serde_json::json!({
        "messages": [
            {
                "role": "user",
                "content": [
                    {"type": "text", "text": "ghp_1234567890abcdefghij1234567890 sk-proj-abcdefghijklmnopqrstuvwxyz1234 AKIAIOSFODNN7EXAMPLE Bearer supersecrettokenvalue1234 postgres://admin:s3cr3tp@ss@db.local/app API_KEY=my_very_secret_key_987654"},
                    {"type": "image", "source": {"type": "base64", "media_type": "image/png", "data": huge_b64}}
                ]
            },
            {
                "role": "tool",
                "type": "tool_result",
                "content": huge_tool
            }
        ]
    })
    .to_string();

    let (sanitized, stats) = sanitize_session_content(&raw, false, true);
    assert!(stats.blocked.is_empty());
    assert!(stats.redacted >= 6, "expected >=6 redacted secrets, got {}", stats.redacted);
    assert_eq!(stats.omitted_blobs, 1);
    assert_eq!(stats.trimmed_outputs, 1);
    assert!(!sanitized.contains("ghp_1234567890"));
    assert!(!sanitized.contains("sk-proj-abcdef"));
    assert!(!sanitized.contains("AKIAIOSFODNN7EXAMPLE"));
    assert!(!sanitized.contains("supersecrettokenvalue1234"));
    assert!(!sanitized.contains("s3cr3tp@ss"));
    assert!(!sanitized.contains("my_very_secret_key_987654"));
    assert!(sanitized.contains("omitted_base64"));
    assert!(sanitized.contains("TRUNCATED"));
}

#[test]
fn test_env_diff_three_levels_and_cross_agent() {
    let mut src_mcp = BTreeMap::new();
    src_mcp.insert(
        "postgres".to_string(),
        McpSafeInfo {
            enabled: true,
            command: "npx".into(),
            env_keys: vec!["DATABASE_URL".into()],
        },
    );
    let mut src_skills = BTreeMap::new();
    src_skills.insert(
        "rust-perf".to_string(),
        NamedHash {
            scope: "global".into(),
            sha: "aaaaaaaaaaaa".into(),
        },
    );

    let src = EnvFingerprint {
        host: "linux-a".into(),
        agent: "claude-code".into(),
        os: "linux".into(),
        arch: "x86_64".into(),
        shell: "zsh".into(),
        cwd_display: "~/code/demo".into(),
        git: GitInfo {
            repo_anchor: "github.com/acme/demo".into(),
            repo_rel_cwd: String::new(),
            branch: "feat/oauth".into(),
            commit: "111111111111".into(),
            dirty: true,
            dirty_files: vec!["src/auth.rs".into()],
        },
        skills: src_skills,
        rules: BTreeMap::new(),
        workflows: BTreeMap::new(),
        mcp_servers: src_mcp,
        collected_at: String::new(),
    };
    let dst = EnvFingerprint {
        host: "win-b".into(),
        agent: "codex".into(),
        os: "windows".into(),
        arch: "x86_64".into(),
        shell: "pwsh".into(),
        cwd_display: "~/work/demo".into(),
        git: GitInfo {
            repo_anchor: "github.com/acme/demo".into(),
            repo_rel_cwd: String::new(),
            branch: "main".into(),
            commit: "222222222222".into(),
            dirty: false,
            dirty_files: Vec::new(),
        },
        skills: BTreeMap::new(),
        rules: BTreeMap::new(),
        workflows: BTreeMap::new(),
        mcp_servers: BTreeMap::new(),
        collected_at: String::new(),
    };

    let diff = compute_env_diff(&src, &dst, &["mcp_postgres_query".to_string()]);
    assert!(
        diff.critical.iter().any(|c| c.contains("USED_IN_SOURCE_BUT_MISSING_ON_B")),
        "expected critical missing used MCP: {:?}",
        diff.critical
    );
    assert!(diff.critical.iter().any(|c| c.contains("uncommitted changes")));
    assert!(diff.warn.iter().any(|w| w.contains("OS changed")));
    assert!(diff.warn.iter().any(|w| w.contains("Git branch differs")));
    assert!(diff.warn.iter().any(|w| w.contains("Missing Skills")));
    assert!(diff.info.iter().any(|i| i.contains("Cross-Agent Handoff: claude-code -> codex")));
}

#[test]
fn test_five_adapters_two_host_git_sync_and_handoff() {
    let _guard = ENV_LOCK.lock().unwrap();
    let old_home = std::env::var("HOME").ok();

    let bare_repo = temp_dir("bare_remote");
    assert!(Command::new("git")
        .args(["init", "--bare", "-b", "main"])
        .current_dir(&bare_repo)
        .status()
        .unwrap()
        .success());

    let home_a = temp_dir("home_a");
    let ws_a = temp_dir("ws_a");
    seed_five_agent_fixtures(&home_a, "/home/dev/acme-demo");

    // Switch HOME -> home_a (linux-a)
    std::env::set_var("HOME", &home_a);
    let cfg_a = AgxConfig {
        sync_backend: "git".into(),
        repo: bare_repo.to_string_lossy().into_owned(),
        local_sync_dir: String::new(),
        host_name: "linux-a".into(),
        auto_sync: false,
        default_branch: "main".into(),
        redact_secrets: true,
    };
    save_config(&cfg_a).unwrap();

    assert_eq!(builtin_adapters().len(), 5);
    let sessions_a = discover_all_sessions("linux-a", false, false);
    assert_eq!(
        sessions_a.len(),
        5,
        "Expected 5 sessions (1 per agent, noise filtered), got {:?}",
        sessions_a.iter().map(|s| (&s.agent, &s.id)).collect::<Vec<_>>()
    );

    let cc_orig_path = home_a.join(".claude/projects/demo-proj/cc-001.jsonl");
    let cc_orig_before = fs::read_to_string(&cc_orig_path).unwrap();

    // Share ONLY cc-001 (leave rollout-cx-001 and others private)
    let cc_session = sessions_a.iter().find(|s| s.id == "cc-001").unwrap();
    assert!(cc_session.used_tools.contains(&"mcp_postgres_query".to_string()));
    assert!(cc_session.touched_files.contains(&"auth.rs".to_string()));
    mark_session_shared(cc_session, true, "linux-a").unwrap();

    let sessions_a_after = discover_all_sessions("linux-a", false, false);
    let rep_a = sync_push(&cfg_a, &sessions_a_after, false).unwrap();
    assert_eq!(rep_a.pushed_count, 1);
    assert!(rep_a.redacted_total >= 1);

    // Verify native original file was NEVER modified
    assert_eq!(cc_orig_before, fs::read_to_string(&cc_orig_path).unwrap());

    // Verify synced copy redacted secret & .gitignore allowlists ONLY cc-001
    let synced_msg = sync_repo_dir().join("hosts/linux-a/sessions/claude-code__cc-001/messages.jsonl");
    let synced_text = fs::read_to_string(&synced_msg).unwrap();
    assert!(!synced_text.contains("ghp_1234567890"));
    assert!(synced_text.contains("[REDACTED:GITHUB_TOKEN:"));

    let host_gi = fs::read_to_string(sync_repo_dir().join("hosts/linux-a/.gitignore")).unwrap();
    assert!(host_gi.contains("!sessions/claude-code__cc-001/"));
    assert!(!host_gi.contains("rollout-cx-001"));

    // Switch HOME -> home_b (win-b): pull, see linux-a's remote session, push own session, run Cross-Agent Handoff!
    let home_b = temp_dir("home_b");
    let ws_b = temp_dir("ws_b");
    fs::create_dir_all(home_b.join(".kiro/sessions")).unwrap();
    fs::write(
        home_b.join(".kiro/sessions/ki-b.json"),
        serde_json::json!({
            "id": "ki-b",
            "cwd": "/home/dev/acme-demo",
            "messages": [{"role": "user", "content": "Hello from win-b"}]
        })
        .to_string(),
    )
    .unwrap();

    std::env::set_var("HOME", &home_b);
    let cfg_b = AgxConfig {
        sync_backend: "git".into(),
        repo: bare_repo.to_string_lossy().into_owned(),
        local_sync_dir: String::new(),
        host_name: "win-b".into(),
        auto_sync: false,
        default_branch: "main".into(),
        redact_secrets: true,
    };
    save_config(&cfg_b).unwrap();
    let pull_msg = sync_pull(&cfg_b).unwrap();
    assert!(pull_msg.contains("1 remote shared session"));

    let sessions_b = discover_all_sessions("win-b", false, true);
    let remote_cc = sessions_b
        .iter()
        .find(|s| s.is_remote && s.id == "cc-001")
        .expect("win-b should see linux-a's remote shared session")
        .clone();
    assert_eq!(remote_cc.sync_state, SyncState::Remote);
    assert!(!parse_messages_for_session(&remote_cc).is_empty());

    // Host B shares its own session and pushes (verifying permanent per-host branches coexist)
    let ki_b = sessions_b.iter().find(|s| !s.is_remote && s.id == "ki-b").unwrap();
    mark_session_shared(ki_b, true, "win-b").unwrap();
    let sessions_b_refreshed = discover_all_sessions("win-b", false, true);
    let rep_b = sync_push(&cfg_b, &sessions_b_refreshed, false).unwrap();
    assert_eq!(rep_b.pushed_count, 1);

    // Verify bare repo permanently retains BOTH host/linux-a and host/win-b plus main
    let branches_out = Command::new("git")
        .args(["for-each-ref", "--format=%(refname:short)", "refs/heads"])
        .current_dir(&bare_repo)
        .output()
        .unwrap();
    let branches = String::from_utf8_lossy(&branches_out.stdout);
    assert!(branches.contains("main"), "branches: {branches}");
    assert!(branches.contains("host/linux-a"), "branches: {branches}");
    assert!(branches.contains("host/win-b"), "branches: {branches}");

    // Test PreHandoff hook + Cross-Agent Handoff (claude-code -> codex)
    let hook_path = init_pre_handoff_hook().unwrap();
    assert!(hook_path.is_file());
    let pack = generate_handoff_pack(&remote_cc, "win-b", "codex", &ws_b.to_string_lossy()).unwrap();
    assert!(pack.handoff_md_path.is_file());
    assert!(pack.transcript_md_path.is_file());
    assert!(pack.latest_md_path.is_file());
    assert!(pack.hook_result.ran);
    assert_eq!(pack.hook_result.exit_code, 0);

    let handoff_md = fs::read_to_string(&pack.handoff_md_path).unwrap();
    assert!(handoff_md.contains("Cross-Agent Handoff: claude-code -> codex"));
    assert!(handoff_md.contains("PreHandoff Hook Output"));
    let transcript_md = fs::read_to_string(&pack.transcript_md_path).unwrap();
    assert!(transcript_md.contains("## Turn Index"));
    assert!(transcript_md.contains("| 1 | USER | L"));

    // Host A unshares cc-001 -> removed from sync-repo, native original still intact
    std::env::set_var("HOME", &home_a);
    mark_session_shared(cc_session, false, "linux-a").unwrap();
    let sessions_a_unshared = discover_all_sessions("linux-a", false, true);
    let rep_un = sync_push(&cfg_a, &sessions_a_unshared, false).unwrap();
    assert_eq!(rep_un.unshared_removed, 1);
    assert!(!synced_msg.exists());
    assert!(cc_orig_path.is_file());

    // Restore HOME & cleanup
    if let Some(h) = old_home {
        std::env::set_var("HOME", h);
    }
    let _ = fs::remove_dir_all(&bare_repo);
    let _ = fs::remove_dir_all(&home_a);
    let _ = fs::remove_dir_all(&home_b);
    let _ = fs::remove_dir_all(&ws_a);
    let _ = fs::remove_dir_all(&ws_b);
}

#[test]
fn test_local_folder_sync_two_hosts_and_handoff() {
    let _guard = ENV_LOCK.lock().unwrap();
    let old_home = std::env::var("HOME").ok();

    let shared_folder = temp_dir("local_cloud_drive");
    let home_a = temp_dir("local_home_a");
    let home_b = temp_dir("local_home_b");
    let ws_b = temp_dir("local_ws_b");

    seed_five_agent_fixtures(&home_a, "/home/dev/acme-demo");

    // Host A uses local folder backend (e.g. Syncthing / iCloud / NAS)
    std::env::set_var("HOME", &home_a);
    let cfg_a = AgxConfig {
        sync_backend: "local".into(),
        repo: String::new(),
        local_sync_dir: shared_folder.to_string_lossy().into_owned(),
        host_name: "mac-a".into(),
        auto_sync: false,
        default_branch: "main".into(),
        redact_secrets: true,
    };
    save_config(&cfg_a).unwrap();

    let sessions_a = discover_all_sessions("mac-a", false, false);
    let cc_session = sessions_a.iter().find(|s| s.id == "cc-001").unwrap().clone();
    mark_session_shared(&cc_session, true, "mac-a").unwrap();

    let sessions_a_shared = discover_all_sessions("mac-a", false, false);
    let rep_a = sync_push(&cfg_a, &sessions_a_shared, false).unwrap();
    assert_eq!(rep_a.backend, "local");
    assert_eq!(rep_a.pushed_count, 1);
    assert!(rep_a.redacted_total >= 1);

    // Secret redacted in local shared folder; unshared sessions NOT written
    let synced_msg = shared_folder.join("hosts/mac-a/sessions/claude-code__cc-001/messages.jsonl");
    assert!(synced_msg.is_file());
    let synced_text = fs::read_to_string(&synced_msg).unwrap();
    assert!(!synced_text.contains("ghp_1234567890"));
    assert!(synced_text.contains("[REDACTED:GITHUB_TOKEN:"));
    assert!(!shared_folder.join("hosts/mac-a/sessions/codex__rollout-cx-001").exists());

    // Host B points to the SAME local/mounted folder, pulls, sees mac-a's remote session, and hands off
    fs::create_dir_all(home_b.join(".kiro/sessions")).unwrap();
    fs::write(
        home_b.join(".kiro/sessions/ki-local.json"),
        serde_json::json!({
            "id": "ki-local",
            "cwd": "/home/dev/acme-demo",
            "messages": [{"role": "user", "content": "Local folder sync from win-b"}]
        })
        .to_string(),
    )
    .unwrap();

    std::env::set_var("HOME", &home_b);
    let cfg_b = AgxConfig {
        sync_backend: "local".into(),
        repo: String::new(),
        local_sync_dir: shared_folder.to_string_lossy().into_owned(),
        host_name: "win-b".into(),
        auto_sync: false,
        default_branch: "main".into(),
        redact_secrets: true,
    };
    save_config(&cfg_b).unwrap();

    let pull_msg = sync_pull(&cfg_b).unwrap();
    assert!(pull_msg.contains("[local]") && pull_msg.contains("1 remote shared session"));

    let sessions_b = discover_all_sessions("win-b", false, true);
    let remote_cc = sessions_b
        .iter()
        .find(|s| s.is_remote && s.id == "cc-001")
        .expect("win-b should discover mac-a session from local sync folder")
        .clone();
    assert_eq!(remote_cc.sync_state, SyncState::Remote);

    let pack = generate_handoff_pack(&remote_cc, "win-b", "codex", &ws_b.to_string_lossy()).unwrap();
    assert!(pack.handoff_md_path.is_file());

    // Host B pushes its own session -> both hosts coexist cleanly under hosts/mac-a and hosts/win-b
    let ki_b = sessions_b.iter().find(|s| !s.is_remote && s.id == "ki-local").unwrap();
    mark_session_shared(ki_b, true, "win-b").unwrap();
    let rep_b = sync_push(&cfg_b, &discover_all_sessions("win-b", false, true), false).unwrap();
    assert_eq!(rep_b.pushed_count, 1);
    assert!(shared_folder.join("hosts/mac-a/host.json").is_file());
    assert!(shared_folder.join("hosts/win-b/host.json").is_file());

    // Host A unshares cc-001 -> removed from local folder while native original stays intact
    std::env::set_var("HOME", &home_a);
    mark_session_shared(&cc_session, false, "mac-a").unwrap();
    let rep_un = sync_push(&cfg_a, &discover_all_sessions("mac-a", false, true), false).unwrap();
    assert_eq!(rep_un.unshared_removed, 1);
    assert!(!synced_msg.exists());
    assert!(home_a.join(".claude/projects/demo-proj/cc-001.jsonl").is_file());

    if let Some(h) = old_home {
        std::env::set_var("HOME", h);
    }
    let _ = fs::remove_dir_all(&shared_folder);
    let _ = fs::remove_dir_all(&home_a);
    let _ = fs::remove_dir_all(&home_b);
    let _ = fs::remove_dir_all(&ws_b);
}

#[test]
fn test_tui_testbackend_all_views_and_responsive_sizes() {
    let cfg = AgxConfig {
        sync_backend: "git".into(),
        repo: "https://github.com/acme/agx-sync.git".into(),
        local_sync_dir: String::new(),
        host_name: "mac-studio".into(),
        auto_sync: true,
        default_branch: "main".into(),
        redact_secrets: true,
    };
    let sessions = vec![
        Session {
            id: "cc-101".into(),
            agent: "claude-code".into(),
            host: "mac-studio".into(),
            is_remote: false,
            shared: true,
            sync_state: SyncState::Shared,
            raw_title: "Refactor auth middleware".into(),
            summary: "Fix OAuth refresh race".into(),
            tags: vec!["auth".into(), "p0".into()],
            favorite: true,
            cwd: "/Users/dev/api-server".into(),
            status: "saved".into(),
            model: "claude-sonnet-4".into(),
            updated_at: "2026-12-16T08:00:00Z".into(),
            mtime: 1797408000.0,
            messages_path: None,
            touched_files: vec!["auth.rs".into()],
            used_tools: vec!["read_file".into()],
            env_fingerprint: None,
            lineage: None,
        },
        Session {
            id: "cx-202".into(),
            agent: "codex".into(),
            host: "linux-gpu".into(),
            is_remote: true,
            shared: true,
            sync_state: SyncState::Remote,
            raw_title: "Optimize CUDA kernel".into(),
            summary: String::new(),
            tags: vec![],
            favorite: false,
            cwd: "/home/dev/ml-core".into(),
            status: "remote".into(),
            model: "gpt-5-codex".into(),
            updated_at: "2026-12-15T19:30:00Z".into(),
            mtime: 1797363000.0,
            messages_path: None,
            touched_files: vec![],
            used_tools: vec![],
            env_fingerprint: None,
            lineage: None,
        },
    ];

    let mut app = TuiApp::new(cfg, sessions, String::new(), None);

    let key = |code: KeyCode| KeyEvent::new(code, KeyModifiers::NONE);

    // 1. Render Sessions at 120x34, 80x24, 60x18
    for (w, h) in [(120, 34), (80, 24), (60, 18)] {
        let mut term = Terminal::new(TestBackend::new(w, h)).unwrap();
        term.draw(|f| app.draw(f)).unwrap();
        let buf = term.backend().buffer().clone();
        let text: String = buf.content().iter().map(|c| c.symbol()).collect();
        assert!(text.contains("agx"), "header missing at {w}x{h}");
        assert!(text.contains("Fix OAuth refresh race"), "row missing at {w}x{h}");
    }

    // 2. Test / live filter
    app.handle_key(key(KeyCode::Char('/')));
    assert_eq!(app.input_mode, InputMode::Filter);
    for ch in "cuda".chars() {
        app.handle_key(key(KeyCode::Char(ch)));
    }
    assert_eq!(app.filtered_indices.len(), 1);
    app.handle_key(key(KeyCode::Esc));
    assert_eq!(app.filtered_indices.len(), 2);

    // 3. Test Dirs view (p) & drill-down
    app.handle_key(key(KeyCode::Char('p')));
    assert_eq!(app.view, ViewMode::Dirs);
    let mut term = Terminal::new(TestBackend::new(100, 28)).unwrap();
    term.draw(|f| app.draw(f)).unwrap();
    let dir_txt: String = term.backend().buffer().content().iter().map(|c| c.symbol()).collect();
    assert!(dir_txt.contains("Workspaces"));
    app.handle_key(key(KeyCode::Esc));
    assert_eq!(app.view, ViewMode::Sessions);

    // 4. Test Describe view (d)
    app.handle_key(key(KeyCode::Char('d')));
    assert_eq!(app.view, ViewMode::Describe);
    term.draw(|f| app.draw(f)).unwrap();
    let desc_txt: String = term.backend().buffer().content().iter().map(|c| c.symbol()).collect();
    assert!(desc_txt.contains("Describe"));
    app.handle_key(key(KeyCode::Esc));

    // 5. Test Handoff Pre-flight (H) + Tab target-agent switcher
    app.handle_key(key(KeyCode::Char('H')));
    assert_eq!(app.view, ViewMode::Handoff);
    let before_idx = app.handoff_target_idx;
    app.handle_key(key(KeyCode::Tab));
    assert_ne!(app.handoff_target_idx, before_idx);
    term.draw(|f| app.draw(f)).unwrap();
    let ho_txt: String = term.backend().buffer().content().iter().map(|c| c.symbol()).collect();
    assert!(ho_txt.contains("Handoff Pre-flight"));
    app.handle_key(key(KeyCode::Esc));

    // 6. Test Help modal (?)
    app.handle_key(key(KeyCode::Char('?')));
    assert!(app.show_help);
    term.draw(|f| app.draw(f)).unwrap();
    let help_txt: String = term.backend().buffer().content().iter().map(|c| c.symbol()).collect();
    assert!(help_txt.contains("agx Keybindings"));
    app.handle_key(key(KeyCode::Esc));
    assert!(!app.show_help);

    // 7. Test : command bar (:remote, :all, :q)
    app.handle_key(key(KeyCode::Char(':')));
    for ch in "remote".chars() {
        app.handle_key(key(KeyCode::Char(ch)));
    }
    app.handle_key(key(KeyCode::Enter));
    assert_eq!(app.filtered_indices.len(), 1);

    app.handle_key(key(KeyCode::Char(':')));
    app.handle_key(key(KeyCode::Char('q')));
    let act = app.handle_key(key(KeyCode::Enter));
    assert!(matches!(act, Some(TuiAction::Quit)));
}

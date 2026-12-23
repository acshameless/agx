use agx::adapters::discover_all_sessions;
use agx::fork::{fork_session, link_child_session_to_branch, resolve_branch};
use agx::pr::generate_pr_attachment;
use agx::setup::{run_init, InitOptions};
use agx::store::{update_store, CachedSessionMeta};
use serde_json::Value;
use std::fs;
use std::path::PathBuf;
use std::sync::Mutex;

static ENV_LOCK: Mutex<()> = Mutex::new(());

fn temp_home(tag: &str) -> PathBuf {
    let p = std::env::temp_dir().join(format!(
        "agx_p2_{}_{}_{}",
        tag,
        std::process::id(),
        chrono::Utc::now().timestamp_nanos_opt().unwrap_or(0)
    ));
    let _ = fs::remove_dir_all(&p);
    fs::create_dir_all(&p).unwrap();
    p
}

#[test]
fn test_init_auto_detect_backup_idempotent_and_readonly_sessions() {
    let _guard = ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let old_home = std::env::var("HOME").ok();
    let home = temp_home("init");

    // Seed all 5 agent directories + existing settings + a native session file
    fs::create_dir_all(home.join(".claude/projects/demo")).unwrap();
    fs::create_dir_all(home.join(".codex")).unwrap();
    fs::create_dir_all(home.join(".cline/data/settings")).unwrap();
    fs::create_dir_all(home.join(".kiro/settings")).unwrap();
    fs::create_dir_all(home.join(".gemini/config")).unwrap();

    let native_session = home.join(".claude/projects/demo/orig.jsonl");
    let native_content = "{\"type\":\"user\",\"cwd\":\"/workspace/a\",\"message\":{\"role\":\"user\",\"content\":\"hello\"}}\n";
    fs::write(&native_session, native_content).unwrap();

    fs::write(
        home.join(".claude.json"),
        serde_json::json!({"mcpServers": {"existing": {"command": "npx", "args": ["foo"]}}})
            .to_string(),
    )
    .unwrap();
    fs::write(home.join(".codex/config.toml"), "model = \"gpt-5-codex\"\n").unwrap();

    std::env::set_var("HOME", &home);

    // 1. Dry-run makes zero modifications
    let dry = run_init(&InitOptions {
        dry_run: true,
        agx_bin_override: Some("/usr/local/bin/agx".into()),
        ..Default::default()
    })
    .unwrap();
    assert_eq!(dry.detected_agents.len(), 5);
    assert!(dry.actions.iter().all(|a| a.status == "dry_run"));
    assert!(!home.join(".claude.json.agx.bak").exists());

    // 2. Real run configures MCP + hooks across all 5 agents with backup & preserves existing keys
    let applied = run_init(&InitOptions {
        dry_run: false,
        agx_bin_override: Some("/usr/local/bin/agx".into()),
        ..Default::default()
    })
    .unwrap();
    assert!(applied
        .actions
        .iter()
        .any(|a| a.agent == "claude-code" && a.component == "mcp" && a.status == "configured"));
    assert!(applied
        .actions
        .iter()
        .any(|a| a.agent == "claude-code" && a.component == "hook" && a.status == "configured"));
    assert!(applied
        .actions
        .iter()
        .any(|a| a.agent == "codex" && a.component == "mcp" && a.status == "configured"));
    assert!(applied
        .actions
        .iter()
        .any(|a| a.agent == "codex" && a.component == "hook" && a.status == "configured"));
    assert!(applied
        .actions
        .iter()
        .any(|a| a.agent == "cline" && a.component == "hook" && a.status == "configured"));

    // Verify backup created and existing MCP server preserved
    assert!(home.join(".claude.json.agx.bak").is_file());
    let claude_json: Value =
        serde_json::from_str(&fs::read_to_string(home.join(".claude.json")).unwrap()).unwrap();
    assert!(claude_json.pointer("/mcpServers/existing").is_some());
    assert_eq!(
        claude_json
            .pointer("/mcpServers/agx/command")
            .and_then(|v| v.as_str()),
        Some("/usr/local/bin/agx")
    );

    // Verify Codex config.toml parses as valid TOML
    let codex_toml_raw = fs::read_to_string(home.join(".codex/config.toml")).unwrap();
    let parsed_toml: toml::Value =
        toml::from_str(&codex_toml_raw).expect("Codex config.toml must remain valid TOML");
    assert!(parsed_toml.get("notify").is_some());
    assert!(parsed_toml
        .get("mcp_servers")
        .and_then(|m| m.get("agx"))
        .is_some());

    // Verify native session file was NEVER touched
    assert_eq!(fs::read_to_string(&native_session).unwrap(), native_content);

    // 3. Second run is 100% idempotent
    let second = run_init(&InitOptions {
        dry_run: false,
        agx_bin_override: Some("/usr/local/bin/agx".into()),
        ..Default::default()
    })
    .unwrap();
    assert!(
        second
            .actions
            .iter()
            .all(|a| a.status == "already_configured"),
        "expected idempotent second run, got: {:?}",
        second.actions
    );

    match old_home {
        Some(h) => std::env::set_var("HOME", h),
        None => std::env::remove_var("HOME"),
    }
    let _ = fs::remove_dir_all(&home);
}

#[test]
fn test_pr_attachment_redaction_and_fork_child_lineage_link() {
    let _guard = ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let old_home = std::env::var("HOME").ok();
    let home = temp_home("pr_link");

    let cc_dir = home.join(".claude/projects/api");
    let cx_dir = home.join(".codex/sessions/2026/12/17");
    fs::create_dir_all(&cc_dir).unwrap();
    fs::create_dir_all(&cx_dir).unwrap();

    let cc_jsonl = format!(
        "{}\n{}\n{}\n{}\n",
        serde_json::json!({"type":"user","cwd":"/workspace/api","message":{"role":"user","content":"Turn 1 chitchat"}}),
        serde_json::json!({"type":"assistant","cwd":"/workspace/api","message":{"role":"assistant","content":"Turn 2: Decided to add single-flight mutex using ghp_1234567890abcdefghij1234567890"}}),
        serde_json::json!({"type":"user","cwd":"/workspace/api","message":{"role":"user","content":"Turn 3: verify 401 retry edge case"}}),
        serde_json::json!({"type":"assistant","cwd":"/workspace/api","message":{"role":"assistant","content":"Turn 4: Lesson learned avoid nested lock on 401 retry"}}),
    );
    fs::write(cc_dir.join("cc-root.jsonl"), cc_jsonl).unwrap();

    let cx_jsonl = format!(
        "{}\n",
        serde_json::json!({"payload":{"role":"user","cwd":"/workspace/api","content":"Continue from fork exp-codex"}}),
    );
    fs::write(cx_dir.join("cx-child.jsonl"), cx_jsonl).unwrap();

    std::env::set_var("HOME", &home);

    update_store(|st| {
        st.insert(
            "claude-code:cc-root".into(),
            CachedSessionMeta {
                summary: "Fix OAuth refresh race".into(),
                decisions: vec!["Use single-flight mutex with 30s skew".into()],
                lessons: vec!["Avoid nested lock on 401 retry".into()],
                ..Default::default()
            },
        );
    })
    .unwrap();

    // 1a. Full PR attachment (unsliced) includes cached decisions
    let sessions = discover_all_sessions("host-a", false, false);
    let root = sessions.iter().find(|s| s.id == "cc-root").unwrap().clone();
    let pr_full = generate_pr_attachment(&root, None).unwrap();
    assert!(pr_full.markdown.contains("### Key Decisions"));
    assert!(pr_full
        .markdown
        .contains("Use single-flight mutex with 30s skew"));

    // 1b. Sliced PR attachment (turns 2..3) redacts secret, excludes turn 1 & turn 4,
    // and does NOT leak full-session cached decisions from outside the slice.
    let pr = generate_pr_attachment(&root, Some("2..3")).unwrap();
    assert_eq!(pr.included_turns, 2);
    assert_eq!(pr.total_turns, 4);
    assert!(pr.redacted_secrets >= 1);
    assert!(!pr.markdown.contains("ghp_1234567890"));
    assert!(pr.markdown.contains("[REDACTED:GITHUB_TOKEN:"));
    assert!(!pr
        .markdown
        .contains("Use single-flight mutex with 30s skew"));
    assert!(!pr.markdown.contains("Turn 1 chitchat"));

    // 2. Fork at turn 2 -> link cx-child -> verify Lineage persists and discovers cleanly
    let branch = fork_session(
        "cc-root",
        2,
        "exp-codex",
        Some("codex"),
        Some("/workspace/api"),
        false,
    )
    .unwrap();
    let child = sessions
        .iter()
        .find(|s| s.id == "cx-child")
        .unwrap()
        .clone();
    let updated_branch = link_child_session_to_branch(&branch.branch_id, &child, "host-a").unwrap();
    assert!(updated_branch
        .linked_child_sessions
        .contains(&"codex:cx-child".to_string()));

    let reloaded_branch = resolve_branch("exp-codex").unwrap();
    assert_eq!(
        reloaded_branch.linked_child_sessions,
        vec!["codex:cx-child".to_string()]
    );

    let refreshed = discover_all_sessions("host-a", false, false);
    let linked_child = refreshed.iter().find(|s| s.id == "cx-child").unwrap();
    let lin = linked_child
        .lineage
        .as_ref()
        .expect("child session should have persisted Lineage");
    assert_eq!(lin.root_session_id, "cc-root");
    assert_eq!(lin.branch, "exp-codex");
    assert_eq!(lin.parent.as_deref(), Some(branch.branch_id.as_str()));

    match old_home {
        Some(h) => std::env::set_var("HOME", h),
        None => std::env::remove_var("HOME"),
    }
    let _ = fs::remove_dir_all(&home);
}

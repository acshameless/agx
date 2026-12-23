#![allow(clippy::field_reassign_with_default)]
use agx::config::{load_config, save_config, AgxConfig};
use agx::crypto::{
    decrypt_bytes, encrypt_bytes, session_messages_aad, session_meta_aad, MAX_ARGON2_M_COST,
};
use agx::distill::{
    distill_session_offline, format_runbook_md, format_skill_md, DistilledKnowledge,
    DistilledSourceRef,
};
use agx::env_diff::collect_env_fingerprint;
use agx::handoff::safe_handoff_dir_slug;
use agx::model::{NormalizedMessage, Session, SyncState};
use agx::setup::{run_init, InitOptions};
use agx::store::{summaries_path, update_store, CachedSessionMeta};
use agx::sync::{load_remote_shared_sessions_from, sync_pull, sync_push, SharedSessionMeta};
use std::collections::BTreeMap;
use std::fs;
use std::path::PathBuf;
use std::process::Command;
use std::sync::Mutex;

static ENV_LOCK: Mutex<()> = Mutex::new(());

struct HomeSandbox {
    prev_home: Option<String>,
    root: PathBuf,
}

impl HomeSandbox {
    fn new(tag: &str) -> Self {
        let prev_home = std::env::var("HOME").ok();
        let root = std::env::temp_dir().join(format!(
            "agx_batch1_{tag}_{}_{}",
            std::process::id(),
            chrono::Utc::now().timestamp_nanos_opt().unwrap_or(0)
        ));
        fs::create_dir_all(&root).unwrap();
        std::env::set_var("HOME", &root);
        Self { prev_home, root }
    }
}

impl Drop for HomeSandbox {
    fn drop(&mut self) {
        if let Some(ref h) = self.prev_home {
            std::env::set_var("HOME", h);
        } else {
            std::env::remove_var("HOME");
        }
        let _ = fs::remove_dir_all(&self.root);
    }
}

#[test]
fn test_c1_remote_messages_file_path_traversal_blocked() {
    let _lock = ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let sb = HomeSandbox::new("c1");

    let secret_file = sb.root.join("victim_secret.txt");
    fs::write(&secret_file, "TOP_SECRET_DATA").unwrap();

    let sync_root = sb.root.join("sync");
    let sess_dir = sync_root
        .join("hosts")
        .join("remote-box")
        .join("sessions")
        .join("claude-code__evil-1");
    fs::create_dir_all(&sess_dir).unwrap();

    // 1. Absolute path traversal attempt
    let meta_abs = serde_json::json!({
        "schema_version": 1,
        "id": "evil-1",
        "agent": "claude-code",
        "host": "remote-box",
        "messages_file": secret_file.to_string_lossy(),
        "updated_at": "2026-12-19T00:00:00Z",
        "mtime": 1.0
    });
    fs::write(
        sess_dir.join("meta.json"),
        serde_json::to_string_pretty(&meta_abs).unwrap(),
    )
    .unwrap();

    // 2. Relative traversal attempt
    let sess_dir2 = sync_root
        .join("hosts")
        .join("remote-box")
        .join("sessions")
        .join("claude-code__evil-2");
    fs::create_dir_all(&sess_dir2).unwrap();
    let meta_rel = serde_json::json!({
        "schema_version": 1,
        "id": "evil-2",
        "agent": "claude-code",
        "host": "remote-box",
        "messages_file": "../../../../victim_secret.txt",
        "updated_at": "2026-12-19T00:00:00Z",
        "mtime": 1.0
    });
    fs::write(
        sess_dir2.join("meta.json"),
        serde_json::to_string_pretty(&meta_rel).unwrap(),
    )
    .unwrap();

    let loaded = load_remote_shared_sessions_from(&sync_root, "local-mac", &BTreeMap::new());
    assert_eq!(loaded.len(), 2);
    for s in loaded {
        assert!(
            s.messages_path.is_none(),
            "Traversal messages_file must be rejected, got {:?}",
            s.messages_path
        );
    }
}

#[test]
fn test_c2_and_h7_aad_domain_separation_and_argon2_bounds() {
    let msg_aad = session_messages_aad("host-a", "claude-code", "sess:1");
    let meta_aad = session_meta_aad("host-a", "claude-code", "sess:1");
    assert_ne!(msg_aad, meta_aad);

    let env = encrypt_bytes(b"secret payload", "strong-passphrase", &msg_aad).unwrap();
    // Valid AAD succeeds
    assert_eq!(
        decrypt_bytes(&env, "strong-passphrase", &msg_aad).unwrap(),
        b"secret payload"
    );
    // Domain-swapped AAD (meta vs messages) MUST fail
    assert!(decrypt_bytes(&env, "strong-passphrase", &meta_aad).is_err());

    // Excessive Argon2id parameters MUST fail immediately (DoS protection)
    let mut dos_env = env.clone();
    dos_env.kdf_params.m_cost = MAX_ARGON2_M_COST + 1024;
    assert!(decrypt_bytes(&dos_env, "strong-passphrase", &msg_aad).is_err());
}

#[test]
fn test_h1_handoff_dir_slug_blocks_traversal() {
    let slug = safe_handoff_dir_slug("../../evil", "../../etc/passwd:foo");
    assert!(!slug.contains('/'));
    assert!(!slug.contains('\\'));
    assert!(!slug.contains(".."));
    assert!(!slug.contains(':'));
}

#[test]
fn test_h3_git_argument_injection_rejected() {
    let _lock = ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let _sb = HomeSandbox::new("h3");

    let mut cfg = AgxConfig::default();
    cfg.sync_backend = "git".into();
    cfg.repo = "--upload-pack=touch /tmp/pwned".into();
    assert!(sync_pull(&cfg).is_err());

    cfg.repo = "https://example.com/repo.git".into();
    cfg.default_branch = "-evil-flag".into();
    assert!(sync_pull(&cfg).is_err());
}

#[test]
fn test_h4_pre_push_redacts_meta_json_fields() {
    let _lock = ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let sb = HomeSandbox::new("h4");

    let sync_dir = sb.root.join("local-sync");
    let msg_file = sb.root.join("msg.jsonl");
    fs::write(
        &msg_file,
        "{\"type\":\"user\",\"message\":{\"content\":\"hi\"}}\n",
    )
    .unwrap();

    let mut cfg = load_config();
    cfg.sync_backend = "local".into();
    cfg.local_sync_dir = sync_dir.to_string_lossy().into_owned();
    cfg.host_name = "mac-a".into();
    cfg.redact_secrets = true;
    save_config(&cfg).unwrap();

    let fake_key = "ghp_1234567890abcdefghijklmnopqrstuvwxyz1234";
    update_store(|store| {
        store.insert(
            "claude-code:s-redact".into(),
            CachedSessionMeta {
                summary: format!("Rotate token {fake_key}"),
                shared: true,
                decisions: vec![format!("Use key {fake_key} in staging")],
                lessons: vec![format!("Never commit {fake_key}")],
                ..Default::default()
            },
        );
    })
    .unwrap();

    let session = Session {
        id: "s-redact".into(),
        agent: "claude-code".into(),
        host: "mac-a".into(),
        is_remote: false,
        shared: true,
        sync_state: SyncState::Shared,
        raw_title: format!("Debug auth with {fake_key}"),
        summary: String::new(),
        tags: vec![],
        favorite: false,
        cwd: sb.root.to_string_lossy().into_owned(),
        status: "local".into(),
        model: "claude".into(),
        updated_at: "2026-12-19T00:00:00Z".into(),
        mtime: 10.0,
        messages_path: Some(msg_file),
        touched_files: vec![],
        used_tools: vec![],
        env_fingerprint: None,
        lineage: None,
    };

    let rep = sync_push(&cfg, &[session], false).unwrap();
    assert_eq!(rep.pushed_count, 1);

    let meta_path = sync_dir.join("hosts/mac-a/sessions/claude-code__s-redact/meta.json");
    let raw_meta = fs::read_to_string(&meta_path).unwrap();
    assert!(
        !raw_meta.contains(fake_key),
        "meta.json leaked unredacted secret:\n{raw_meta}"
    );
    let parsed: SharedSessionMeta = serde_json::from_str(&raw_meta).unwrap();
    assert!(parsed.raw_title.contains("[REDACTED"));
    assert!(parsed.summary.contains("[REDACTED"));
    assert!(parsed.decisions[0].contains("[REDACTED"));
    assert!(parsed.lessons[0].contains("[REDACTED"));
}

#[test]
fn test_h5_distill_and_markdown_redact_secrets() {
    let fake_tok = "sk-proj-1234567890abcdefghijklmnopqrstuvwxyz123456";
    let sess = Session {
        id: "s-dist".into(),
        agent: "claude-code".into(),
        host: "mac-a".into(),
        is_remote: false,
        shared: false,
        sync_state: SyncState::Local,
        raw_title: format!("Fix API call with {fake_tok}"),
        summary: String::new(),
        tags: vec![],
        favorite: false,
        cwd: "/tmp/demo".into(),
        status: "local".into(),
        model: String::new(),
        updated_at: "2026-12-19T00:00:00Z".into(),
        mtime: 1.0,
        messages_path: None,
        touched_files: vec![],
        used_tools: vec![],
        env_fingerprint: None,
        lineage: None,
    };
    let msgs = vec![NormalizedMessage {
        role: "assistant".into(),
        mode: None,
        text: format!(
            "Decided to rotate {fake_tok} immediately. Lesson: never hardcode {fake_tok} in config."
        ),
        tools: vec![],
    }];

    let out = distill_session_offline(&sess, &msgs);
    assert!(!out.summary.contains(fake_tok));
    assert!(out.decisions.iter().all(|d| !d.contains(fake_tok)));
    assert!(out.lessons.iter().all(|l| !l.contains(fake_tok)));

    let knowledge = DistilledKnowledge {
        slug: "secret-check".into(),
        title: format!("Rotate {fake_tok}"),
        description: format!("Avoid leaking {fake_tok}"),
        query: String::new(),
        tags: vec!["security".into()],
        touched_files: vec![],
        used_tools: vec![],
        decisions: vec![format!("Revoke {fake_tok}")],
        lessons: vec![format!("Mask {fake_tok}")],
        root_causes: vec![format!("Committed {fake_tok}")],
        steps: vec![format!("Run curl -H 'Authorization: Bearer {fake_tok}'")],
        sources: vec![DistilledSourceRef {
            agent: "claude-code".into(),
            id: "s-dist".into(),
            host: "mac-a".into(),
            updated_at: "2026-12-19T00:00:00Z".into(),
            summary: format!("Leaked {fake_tok}"),
        }],
    };
    let skill_md = format_skill_md(&knowledge);
    let runbook_md = format_runbook_md(&knowledge);
    assert!(!skill_md.contains(fake_tok));
    assert!(!runbook_md.contains(fake_tok));
}

#[test]
fn test_h9_git_status_porcelain_utf8_filename_no_panic() {
    let _lock = ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let sb = HomeSandbox::new("h9");
    let repo = sb.root.join("repo");
    fs::create_dir_all(&repo).unwrap();

    let run = |args: &[&str]| {
        Command::new("git")
            .args(args)
            .current_dir(&repo)
            .output()
            .unwrap()
    };
    assert!(run(&["init"]).status.success());
    assert!(run(&["config", "user.email", "test@example.com"])
        .status
        .success());
    assert!(run(&["config", "user.name", "Test"]).status.success());
    assert!(run(&["config", "core.quotepath", "false"]).status.success());

    let utf8_file = repo.join("日本.txt");
    fs::write(&utf8_file, "v1\n").unwrap();
    assert!(run(&["add", "日本.txt"]).status.success());
    assert!(run(&["commit", "-m", "init"]).status.success());

    // Unstaged modification -> porcelain starts with leading space `" M 日本.txt"`
    fs::write(&utf8_file, "v2\n").unwrap();

    let fp = collect_env_fingerprint("mac-a", "claude-code", &repo.to_string_lossy());
    assert!(fp.git.dirty);
    assert!(
        fp.git.dirty_files.iter().any(|f| f == "日本.txt"),
        "Expected full UTF-8 filename `日本.txt`, got {:?}",
        fp.git.dirty_files
    );
}

#[test]
fn test_h11_store_refuses_to_wipe_corrupted_json() {
    let _lock = ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let _sb = HomeSandbox::new("h11");

    let p = summaries_path();
    fs::create_dir_all(p.parent().unwrap()).unwrap();
    let corrupted = "{ invalid json that must not be silently wiped";
    fs::write(&p, corrupted).unwrap();

    let res = update_store(|store| {
        store.insert("k".into(), CachedSessionMeta::default());
    });
    assert!(res.is_err(), "update_store must fail on corrupted JSON");
    assert_eq!(
        fs::read_to_string(&p).unwrap(),
        corrupted,
        "Corrupted summaries.json must remain intact"
    );
}

#[test]
fn test_h2_h8_h10_setup_preserves_perms_quotes_and_custom_hooks() {
    let _lock = ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let sb = HomeSandbox::new("setup");

    // Prepare Claude, Codex (with existing custom notify), and Cline (with existing custom hook)
    fs::create_dir_all(sb.root.join(".claude")).unwrap();
    let claude_json = sb.root.join(".claude.json");
    fs::write(&claude_json, "{}\n").unwrap();
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(&claude_json, fs::Permissions::from_mode(0o600)).unwrap();
    }

    fs::create_dir_all(sb.root.join(".codex")).unwrap();
    let codex_toml = sb.root.join(".codex/config.toml");
    fs::write(
        &codex_toml,
        "notify = [\"/usr/local/bin/other-notifier\"]\n",
    )
    .unwrap();

    fs::create_dir_all(sb.root.join(".cline/hooks")).unwrap();
    let cline_hook = sb.root.join(".cline/hooks/TaskComplete");
    fs::write(&cline_hook, "#!/usr/bin/env sh\necho custom-hook\n").unwrap();

    let tricky_bin = "/tmp/my agx's $(echo pwn)/agx";
    let report = run_init(&InitOptions {
        dry_run: false,
        agent_filter: None,
        mcp_only: false,
        hooks_only: false,
        agx_bin_override: Some(tricky_bin.to_string()),
    })
    .unwrap();

    // H8: ~/.claude.json must retain 0600 permissions
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let mode = fs::metadata(&claude_json).unwrap().permissions().mode() & 0o777;
        assert_eq!(mode, 0o600, "Expected 0600 preserved, got {:o}", mode);
    }

    // H2: Claude Stop hook must single-quote agx_bin
    let claude_settings: serde_json::Value =
        serde_json::from_str(&fs::read_to_string(sb.root.join(".claude/settings.json")).unwrap())
            .unwrap();
    let stop_cmd = claude_settings
        .pointer("/hooks/Stop/0/hooks/0/command")
        .and_then(|v| v.as_str())
        .unwrap_or("");
    assert_eq!(
        stop_cmd,
        "'/tmp/my agx'\\''s $(echo pwn)/agx' hook claude-code stop"
    );

    // H10: Codex config.toml must stay valid TOML and skip duplicate notify
    let codex_after = fs::read_to_string(&codex_toml).unwrap();
    assert!(toml::from_str::<toml::Value>(&codex_after).is_ok());
    assert!(codex_after.contains("other-notifier"));
    assert!(report
        .actions
        .iter()
        .any(|a| a.agent == "codex" && a.component == "hook" && a.status == "skipped"));

    // H10 + H2: Cline custom hook must be preserved (appended, not overwritten) with single quotes
    let cline_after = fs::read_to_string(&cline_hook).unwrap();
    assert!(cline_after.contains("echo custom-hook"));
    assert!(cline_after.contains("'/tmp/my agx'\\''s $(echo pwn)/agx' hook cline task-complete"));
}

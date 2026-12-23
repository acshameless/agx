use agx::adapters::parse_canonical_messages;
use agx::config::{assert_safe_output_path, save_config, AgxConfig};
use agx::doctor::run_doctor;
use agx::handoff::resume_local_session;
use agx::index::{IndexableDoc, SearchFilter, SearchIndex, SearchMode};
use agx::mcp::{handle_jsonrpc_line, McpServerConfig};
use agx::model::{NormalizedMessage, Session, SyncState};
use agx::pr::generate_pr_attachment;
use agx::redact::{redact_text, RedactionStats};
use agx::skills::{install_skill_to_agents, install_skill_to_agents_with_force, save_skill};
use agx::store::{load_store, store_key};
use agx::sync::{
    load_remote_shared_sessions_from, mark_session_shared, session_dir_slug, sync_push,
};
use serde_json::json;
use std::fs;
use std::sync::Mutex;

static V007_LOCK: Mutex<()> = Mutex::new(());

fn with_isolated_home<F: FnOnce(&std::path::Path)>(f: F) {
    let _guard = V007_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let dir = std::env::temp_dir().join(format!(
        "agx-v007-test-{}-{}",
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
fn v007_native_output_guard_and_skills_atomic_install() {
    with_isolated_home(|dir| {
        // P1-01: Output commands must refuse to write inside native agent directories
        let native_file = dir.join(".claude/projects/demo/session.jsonl");
        fs::create_dir_all(native_file.parent().unwrap()).unwrap();
        assert!(
            assert_safe_output_path(&native_file).is_err(),
            "must refuse writing inside ~/.claude"
        );
        let safe_file = dir.join("exports/session.md");
        assert!(assert_safe_output_path(&safe_file).is_ok());

        // P1-02: skills install validates all targets upfront (no partial writes) and refuses overwrite without --force
        save_skill("gate-skill", "skill", "# Gate Skill\nSafe content\n").unwrap();
        let bad = install_skill_to_agents(
            "gate-skill",
            &["claude-code".into(), "nonexistent-target".into()],
            None,
            false,
        );
        assert!(bad.is_err());
        assert!(
            !dir.join(".claude/skills/gate-skill/SKILL.md").exists(),
            "bad target must abort BEFORE writing earlier targets"
        );

        // First install succeeds
        install_skill_to_agents("gate-skill", &["claude-code".into()], None, false).unwrap();
        let installed_path = dir.join(".claude/skills/gate-skill/SKILL.md");
        assert!(installed_path.is_file());

        // Second install without --force refuses to overwrite
        let overwrite_err =
            install_skill_to_agents("gate-skill", &["claude-code".into()], None, false);
        assert!(overwrite_err.is_err());

        // With --force creates .agx.bak backup and overwrites cleanly
        install_skill_to_agents_with_force(
            "gate-skill",
            &["claude-code".into()],
            None,
            false,
            true,
        )
        .unwrap();
        assert!(dir
            .join(".claude/skills/gate-skill/SKILL.md.agx.bak")
            .is_file());
    });
}

#[test]
fn v007_sync_store_protected_prune_slug_disambiguation_and_persistent_e2ee_rev() {
    with_isolated_home(|dir| {
        // P1-07: folded slugs must not collide
        assert_ne!(
            session_dir_slug("claude-code", "a/b"),
            session_dir_slug("claude-code", "a?b")
        );

        // P1-04 + R4-05: Missing session from input slice (adapter error or stale TUI snapshot)
        // must NOT prune an existing remote copy when summaries.json still marks it shared=true.
        let sync_dir = dir.join("sync");
        fs::create_dir_all(&sync_dir).unwrap();
        let pass_env = "AGX_V007_E2EE_PASS";
        std::env::set_var(pass_env, "v007-strong-passphrase");

        let mut cfg = AgxConfig {
            host_name: "host-a".into(),
            sync_backend: "local".into(),
            local_sync_dir: sync_dir.to_string_lossy().to_string(),
            ..Default::default()
        };
        cfg.e2ee.enabled = true;
        cfg.e2ee.passphrase_env = pass_env.into();
        save_config(&cfg).unwrap();

        let msg_path = dir.join("cc-keep.jsonl");
        fs::write(
            &msg_path,
            r#"{"type":"user","message":{"role":"user","content":"Important shared context"}}"#,
        )
        .unwrap();
        let s = Session {
            id: "cc-keep".into(),
            agent: "claude-code".into(),
            host: "host-a".into(),
            is_remote: false,
            shared: true,
            sync_state: SyncState::Dirty,
            raw_title: "Keep".into(),
            summary: "Keep".into(),
            tags: vec![],
            favorite: false,
            cwd: dir.to_string_lossy().to_string(),
            status: "saved".into(),
            model: "claude".into(),
            updated_at: "2026-12-23T00:00:00Z".into(),
            mtime: 200.0,
            messages_path: Some(msg_path),
            touched_files: vec![],
            used_tools: vec![],
            env_fingerprint: None,
            lineage: None,
        };
        mark_session_shared(&s, true, "host-a").unwrap();
        sync_push(&cfg, std::slice::from_ref(&s), false).unwrap();

        let remote_meta = sync_dir.join("hosts/host-a/sessions/claude-code__cc-keep/meta.json");
        assert!(remote_meta.is_file());

        // Simulate stale TUI snapshot or failed adapter discovery passing empty slice
        let rep = sync_push(&cfg, &[], false).unwrap();
        assert_eq!(rep.unshared_removed, 0);
        assert!(
            remote_meta.is_file(),
            "remote copy must NOT be pruned when summaries.json still marks session shared"
        );

        // P1-08: Persistent E2EE high-water mark stored in e2ee_revisions.json
        let loaded = load_remote_shared_sessions_from(&sync_dir, "host-b", &load_store());
        assert_eq!(loaded.len(), 1);
        assert_eq!(loaded[0].status, "remote");
        assert!(
            dir.join(".agx/e2ee_revisions.json").is_file(),
            "E2EE high-water revision must be persisted to disk"
        );

        // P1-03: Symlink inside sync sessions dir must be rejected fail-closed
        #[cfg(unix)]
        {
            let ext_dir = dir.join("external_native");
            fs::create_dir_all(&ext_dir).unwrap();
            let sessions_root = sync_dir.join("hosts/host-a/sessions");
            let evil_link = sessions_root.join("claude-code__evil");
            std::os::unix::fs::symlink(&ext_dir, &evil_link).unwrap();
            let mut s_evil = s.clone();
            s_evil.id = "evil".into();
            mark_session_shared(&s_evil, true, "host-a").unwrap();
            assert!(
                sync_push(&cfg, &[s, s_evil], false).is_err(),
                "symlink target inside sync sessions dir must fail-closed"
            );
        }

        std::env::remove_var(pass_env);
    });
}

#[test]
fn v007_canonical_strict_parse_locked_rejection_and_p2_fixes() {
    with_isolated_home(|dir| {
        // P1-06: Native JSON with wrong schema_version or missing text must NOT be misclassified as canonical
        let fake_canonical =
            br#"{"schema_version":"2.0.0","messages":[{"turn":1,"role":"user","content":"x"}]}"#;
        assert!(parse_canonical_messages(fake_canonical).is_none());

        // P1-09 & P1-13: Locked session rejected by PR & resume; missing cwd rejected by resume
        let locked_s = Session {
            id: "locked-1".into(),
            agent: "claude-code".into(),
            host: "host-a".into(),
            is_remote: true,
            shared: true,
            sync_state: SyncState::Remote,
            raw_title: "[LOCKED]".into(),
            summary: String::new(),
            tags: vec![],
            favorite: false,
            cwd: "/nonexistent/agx/workspace/v007".into(),
            status: "locked".into(),
            model: String::new(),
            updated_at: String::new(),
            mtime: 1.0,
            messages_path: None,
            touched_files: vec![],
            used_tools: vec![],
            env_fingerprint: None,
            lineage: None,
        };
        assert!(generate_pr_attachment(&locked_s, None).is_err());
        assert!(resume_local_session(&locked_s).is_err());

        let mut missing_cwd_s = locked_s.clone();
        missing_cwd_s.status = "saved".into();
        assert!(resume_local_session(&missing_cwd_s).is_err());

        // R2-03: Quoted multi-word passphrase and comma-containing secret redacted
        let mut st = RedactionStats::default();
        let line = r#"AGX_E2EE_PASSPHRASE = "correct horse battery staple" password = "hunter2, extra secret words""#;
        let red = redact_text(line, &mut st);
        assert!(!red.contains("correct horse"));
        assert!(!red.contains("hunter2"));
        assert!(st.redacted >= 2);

        // R3-07: BM25 --agent prefix matches claude-code
        let idx = SearchIndex::open(&dir.join("bm25.db")).unwrap();
        idx.sync_docs(
            &[IndexableDoc {
                session_key: store_key("h1", "claude-code", "s1", false),
                id: "s1".into(),
                agent: "claude-code".into(),
                host: "h1".into(),
                is_remote: false,
                is_fork: false,
                cwd: "/repo".into(),
                updated_at: "2026-12-23T00:00:00Z".into(),
                mtime: 1.0,
                summary: "nebula token fix".into(),
                title: "nebula".into(),
                tags: vec![],
                decisions: vec![],
                lessons: vec![],
                messages: vec![NormalizedMessage {
                    role: "user".into(),
                    text: "nebula token fix".into(),
                    tools: vec![],
                    mode: None,
                }],
            }],
            false,
        )
        .unwrap();
        let hits = idx
            .search(
                "nebula",
                SearchMode::Bm25,
                &SearchFilter {
                    agent: Some("claude".into()),
                    ..Default::default()
                },
                10,
            )
            .unwrap();
        assert_eq!(hits.len(), 1);

        // R4-01: save_memory reports actual deduplicated added counts
        let cfg = McpServerConfig::default();
        let req = json!({
            "jsonrpc": "2.0",
            "id": 1,
            "method": "tools/call",
            "params": {
                "name": "save_memory",
                "arguments": {
                    "session_id": "claude-code:dedup-1",
                    "decisions": ["Use watch channel", "Use watch channel"]
                }
            }
        });
        let resp = handle_jsonrpc_line(&req.to_string(), &cfg).unwrap();
        assert_eq!(resp["result"]["structuredContent"]["decisions_added"], 1);

        // P2-03: doctor reports [WARN] on corrupted config.json
        fs::create_dir_all(dir.join(".agx")).unwrap();
        fs::write(dir.join(".agx/config.json"), "{broken").unwrap();
        let doc = run_doctor(None).unwrap();
        let cfg_chk = doc.checks.iter().find(|c| c.category == "config").unwrap();
        assert_eq!(cfg_chk.status, "warn");
    });
}

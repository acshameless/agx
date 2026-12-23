#![allow(clippy::field_reassign_with_default, clippy::needless_update)]
use agx::config::{handoffs_dir, load_config_checked, redact_url_userinfo, save_config, AgxConfig};
use agx::fork::fork_session;
use agx::handoff::safe_handoff_dir_slug;
use agx::hooks::should_auto_sync;
use agx::index::{IndexableDoc, SearchFilter, SearchIndex, SearchMode};
use agx::mcp::{handle_jsonrpc_line, McpServerConfig};
use agx::model::{NormalizedMessage, Session, SyncState};
use agx::pr::generate_pr_attachment;
use agx::redact::{redact_text, RedactionStats};
use agx::store::{load_store, store_key, update_store};
use agx::sync::{
    decrypt_session_payload, load_remote_shared_sessions_from, mark_session_shared,
    mark_session_shared_with_range, sync_push,
};
use serde_json::json;
use std::fs;
use std::sync::Mutex;

static V006_LOCK: Mutex<()> = Mutex::new(());

fn with_isolated_home<F: FnOnce(&std::path::Path)>(f: F) {
    let _guard = V006_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let dir = std::env::temp_dir().join(format!(
        "agx-v006-test-{}-{}",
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
fn v006_e2ee_narrow_range_rotation_mixmatch_and_routing_invariant() {
    with_isolated_home(|dir| {
        let sync_dir = dir.join("sync");
        fs::create_dir_all(&sync_dir).unwrap();
        let pass_env = "AGX_V006_E2EE_PASS";
        std::env::set_var(pass_env, "pass-v1-strong");

        let mut cfg = AgxConfig::default();
        cfg.host_name = "host-a".into();
        cfg.sync_backend = "local".into();
        cfg.local_sync_dir = sync_dir.to_string_lossy().to_string();
        cfg.e2ee.enabled = true;
        cfg.e2ee.passphrase_env = pass_env.into();
        save_config(&cfg).unwrap();

        let msg_path = dir.join("cc-narrow.jsonl");
        fs::write(
            &msg_path,
            concat!(
                r#"{"type":"user","message":{"role":"user","content":"TURN1_PRIVATE_MARKER secret sk-proj-111122223333444455556666"}}"#,
                "\n",
                r#"{"type":"assistant","message":{"role":"assistant","content":"TURN2_SAFE_MARKER We decided to use watch channel."}}"#,
                "\n",
                r#"{"type":"user","message":{"role":"user","content":"TURN3_PRIVATE_MARKER do not share"}}"#,
                "\n",
            ),
        )
        .unwrap();

        let s = Session {
            id: "cc-narrow".into(),
            agent: "claude-code".into(),
            host: "host-a".into(),
            is_remote: false,
            shared: true,
            sync_state: SyncState::Dirty,
            raw_title: "TURN1_PRIVATE_MARKER".into(),
            summary: "Full summary mentioning TURN1_PRIVATE_MARKER".into(),
            tags: vec!["tok-sk-proj-999988887777666655554444".into()],
            favorite: false,
            cwd: dir.to_string_lossy().to_string(),
            status: "saved".into(),
            model: "claude".into(),
            updated_at: "2026-12-21T00:00:00Z".into(),
            mtime: 5000.0,
            messages_path: Some(msg_path),
            touched_files: vec!["secret_turn1.rs".into()],
            used_tools: vec!["bash".into()],
            env_fingerprint: None,
            lineage: None,
        };

        // 1. Push full [1,3]
        mark_session_shared_with_range(&s, true, "host-a", Some([1, 3])).unwrap();
        let skey = store_key("host-a", "claude-code", "cc-narrow", false);
        update_store(|st| {
            let e = st.entry(skey.clone()).or_default();
            e.decisions = vec!["TURN1_PRIVATE_MARKER decision".into()];
            e.lessons = vec!["TURN3_PRIVATE_MARKER lesson".into()];
        })
        .unwrap();
        sync_push(&cfg, std::slice::from_ref(&s), false).unwrap();

        let sess_dir = sync_dir.join("hosts/host-a/sessions/claude-code__cc-narrow");
        let old_enc = fs::read_to_string(sess_dir.join("messages.agxenc")).unwrap();
        let old_meta = fs::read_to_string(sess_dir.join("meta.json")).unwrap();

        // 2. Narrow range to [2,2] WITHOUT changing mtime -> MUST re-encrypt and exclude turns 1 & 3!
        mark_session_shared_with_range(&s, true, "host-a", Some([2, 2])).unwrap();
        sync_push(&cfg, std::slice::from_ref(&s), false).unwrap();

        let remote_v2 = load_remote_shared_sessions_from(&sync_dir, "host-b", &load_store());
        assert_eq!(remote_v2.len(), 1);
        assert_eq!(remote_v2[0].status, "remote");
        // Metadata must NOT leak out-of-range markers or secrets (P1-2 & P1-3)
        assert!(!remote_v2[0].summary.contains("TURN1_PRIVATE_MARKER"));
        assert!(!remote_v2[0].raw_title.contains("TURN1_PRIVATE_MARKER"));
        assert!(!remote_v2[0].tags.join(",").contains("sk-proj-9999"));
        assert!(remote_v2[0].touched_files.is_empty());

        let dec = String::from_utf8(decrypt_session_payload(&remote_v2[0], None).unwrap()).unwrap();
        assert!(dec.contains("TURN2_SAFE_MARKER"));
        assert!(
            !dec.contains("TURN1_PRIVATE_MARKER"),
            "narrowed E2EE must exclude turn 1"
        );
        assert!(
            !dec.contains("TURN3_PRIVATE_MARKER"),
            "narrowed E2EE must exclude turn 3"
        );

        // 3. Mix-and-match attack: replace messages.agxenc with older ciphertext while keeping new meta.json (R4-1)
        let new_enc = fs::read_to_string(sess_dir.join("messages.agxenc")).unwrap();
        fs::write(sess_dir.join("messages.agxenc"), &old_enc).unwrap();
        let tampered = load_remote_shared_sessions_from(&sync_dir, "host-b", &load_store());
        assert_eq!(tampered.len(), 1);
        assert_eq!(
            tampered[0].status, "locked",
            "meta <-> messages.agxenc hash mismatch must reject mix-and-match"
        );

        // 4. Rollback attack: restore BOTH old meta.json and old messages.agxenc (older revision) (R4-1)
        fs::write(sess_dir.join("meta.json"), &old_meta).unwrap();
        let rolled_back = load_remote_shared_sessions_from(&sync_dir, "host-b", &load_store());
        assert_eq!(rolled_back.len(), 1);
        assert_eq!(
            rolled_back[0].status, "locked",
            "rolling back to an older revision must be rejected"
        );
        // Restore new files
        fs::write(sess_dir.join("messages.agxenc"), &new_enc).unwrap();

        // 5. Passphrase rotation with unchanged mtime (R4-3)
        std::env::set_var(pass_env, "pass-v2-rotated");
        sync_push(&cfg, std::slice::from_ref(&s), false).unwrap();
        std::env::set_var(pass_env, "pass-v1-strong");
        let with_old_key = load_remote_shared_sessions_from(&sync_dir, "host-b", &load_store());
        assert_eq!(
            with_old_key[0].status, "locked",
            "old passphrase must not unlock rotated E2EE"
        );
        std::env::set_var(pass_env, "pass-v2-rotated");
        let with_new_key = load_remote_shared_sessions_from(&sync_dir, "host-b", &load_store());
        assert_eq!(with_new_key[0].status, "remote");

        // 6. Routing invariant attack: encrypted=true pointing to plaintext messages.json (P1-5)
        let mut meta_val: serde_json::Value =
            serde_json::from_str(&fs::read_to_string(sess_dir.join("meta.json")).unwrap()).unwrap();
        meta_val["messages_file"] = json!("messages.json");
        fs::write(
            sess_dir.join("messages.json"),
            r#"[{"role":"user","text":"forged"}]"#,
        )
        .unwrap();
        fs::write(
            sess_dir.join("meta.json"),
            serde_json::to_string_pretty(&meta_val).unwrap(),
        )
        .unwrap();
        let routed = load_remote_shared_sessions_from(&sync_dir, "host-b", &load_store());
        assert!(
            routed.is_empty(),
            "encrypted=true with plaintext messages_file must be rejected"
        );

        std::env::remove_var(pass_env);
    });
}

#[test]
fn v006_pr_slice_hides_full_cached_decisions_and_fork_redacts_handoff() {
    with_isolated_home(|dir| {
        let proj = dir.join(".claude/projects/pr-demo");
        fs::create_dir_all(&proj).unwrap();
        let msg_path = proj.join("cc-pr-1.jsonl");
        let secret = "sk-proj-abcdef1234567890abcdef123456";
        fs::write(
            &msg_path,
            format!(
                "{{\"type\":\"user\",\"message\":{{\"role\":\"user\",\"content\":\"Turn 1 secret {secret}\"}}}}\n\
                 {{\"type\":\"assistant\",\"message\":{{\"role\":\"assistant\",\"content\":\"Turn 2 clean fix applied.\"}}}}\n"
            ),
        )
        .unwrap();

        let s = Session {
            id: "cc-pr-1".into(),
            agent: "claude-code".into(),
            host: "local-host".into(),
            is_remote: false,
            shared: false,
            sync_state: SyncState::Local,
            raw_title: "PR test".into(),
            summary: "Full summary".into(),
            tags: vec![],
            favorite: false,
            cwd: dir.to_string_lossy().to_string(),
            status: "saved".into(),
            model: "claude".into(),
            updated_at: "2026-12-21T00:00:00Z".into(),
            mtime: 100.0,
            messages_path: Some(msg_path),
            touched_files: vec![],
            used_tools: vec![],
            env_fingerprint: None,
            lineage: None,
        };
        let skey = store_key("local-host", "claude-code", "cc-pr-1", false);
        update_store(|st| {
            let e = st.entry(skey).or_default();
            e.decisions = vec!["OUT_OF_RANGE_DECISION_FROM_TURN_1".into()];
            e.lessons = vec!["OUT_OF_RANGE_LESSON_FROM_TURN_1".into()];
        })
        .unwrap();

        let pr = generate_pr_attachment(&s, Some("2..2")).unwrap();
        assert!(!pr.markdown.contains("OUT_OF_RANGE_DECISION_FROM_TURN_1"));
        assert!(!pr.markdown.contains("OUT_OF_RANGE_LESSON_FROM_TURN_1"));
        assert!(!pr.markdown.contains(secret));

        // Fork handoff redaction (S6)
        let bmeta = fork_session(
            "cc-pr-1",
            2,
            "safe-fork",
            Some("codex"),
            Some(&dir.to_string_lossy()),
            true,
        )
        .unwrap();
        let ho_dir = handoffs_dir().join(safe_handoff_dir_slug("fork", &bmeta.branch_id));
        let ho_md = fs::read_to_string(ho_dir.join("handoff.md")).unwrap();
        let tr_md = fs::read_to_string(ho_dir.join("transcript.md")).unwrap();
        assert!(!ho_md.contains(secret), "fork handoff.md must be redacted");
        assert!(
            !tr_md.contains(secret),
            "fork transcript.md must be redacted"
        );
    });
}

#[test]
fn v006_mcp_structured_content_redacted_and_invalid_cwd_rejected() {
    with_isolated_home(|dir| {
        let proj = dir.join(".claude/projects/demo");
        fs::create_dir_all(&proj).unwrap();
        let secret = "sk-proj-777766665555444433332222";
        fs::write(
            proj.join("cc-mcp-sec.jsonl"),
            format!(
                "{{\"type\":\"user\",\"cwd\":\"{}\",\"message\":{{\"role\":\"user\",\"content\":\"Debug token {secret} in oauth\"}}}}\n\
                 {{\"type\":\"assistant\",\"cwd\":\"{}\",\"message\":{{\"role\":\"assistant\",\"content\":\"Fixed with RefreshGuard.\"}}}}\n",
                dir.display(),
                dir.display()
            ),
        )
        .unwrap();

        let cfg = McpServerConfig {
            workspace: Some(dir.to_path_buf()),
            ..Default::default()
        };

        // search_sessions must redact BOTH text AND structuredContent
        let search_req = json!({
            "jsonrpc": "2.0",
            "id": 1,
            "method": "tools/call",
            "params": {
                "name": "search_sessions",
                "arguments": { "query": "oauth", "mode": "bm25" }
            }
        });
        let search_resp = handle_jsonrpc_line(&search_req.to_string(), &cfg).unwrap();
        assert!(
            !search_resp.to_string().contains(secret),
            "search_sessions JSON-RPC response must not leak secret anywhere"
        );

        // get_handoff must redact BOTH text AND structuredContent
        let ho_req = json!({
            "jsonrpc": "2.0",
            "id": 2,
            "method": "tools/call",
            "params": {
                "name": "get_handoff",
                "arguments": { "session_id": "cc-mcp-sec" }
            }
        });
        let ho_resp = handle_jsonrpc_line(&ho_req.to_string(), &cfg).unwrap();
        assert!(
            !ho_resp.to_string().contains(secret),
            "get_handoff JSON-RPC response must not leak secret in structuredContent"
        );

        // Explicit non-existent target_cwd must fail with -32602 (S6)
        let bad_cwd_req = json!({
            "jsonrpc": "2.0",
            "id": 3,
            "method": "tools/call",
            "params": {
                "name": "get_handoff",
                "arguments": { "session_id": "cc-mcp-sec", "target_cwd": "/nonexistent/agx/path/xyz" }
            }
        });
        let bad_resp = handle_jsonrpc_line(&bad_cwd_req.to_string(), &cfg).unwrap();
        assert_eq!(bad_resp["error"]["code"], -32602);
    });
}

#[test]
fn v006_sync_fail_closed_preserves_remote_on_failure_and_corrupt_store() {
    with_isolated_home(|dir| {
        let sync_dir = dir.join("sync");
        fs::create_dir_all(&sync_dir).unwrap();
        let mut cfg = AgxConfig::default();
        cfg.host_name = "host-a".into();
        cfg.sync_backend = "local".into();
        cfg.local_sync_dir = sync_dir.to_string_lossy().to_string();
        save_config(&cfg).unwrap();

        let msg_path = dir.join("cc-fc.jsonl");
        fs::write(
            &msg_path,
            r#"{"type":"user","message":{"role":"user","content":"Keep this remote copy safe"}}"#,
        )
        .unwrap();
        let s = Session {
            id: "cc-fc".into(),
            agent: "claude-code".into(),
            host: "host-a".into(),
            is_remote: false,
            shared: true,
            sync_state: SyncState::Dirty,
            raw_title: "Fail closed test".into(),
            summary: "Fail closed".into(),
            tags: vec![],
            favorite: false,
            cwd: dir.to_string_lossy().to_string(),
            status: "saved".into(),
            model: "claude".into(),
            updated_at: "2026-12-21T00:00:00Z".into(),
            mtime: 100.0,
            messages_path: Some(msg_path.clone()),
            touched_files: vec![],
            used_tools: vec![],
            env_fingerprint: None,
            lineage: None,
        };
        mark_session_shared(&s, true, "host-a").unwrap();
        sync_push(&cfg, std::slice::from_ref(&s), false).unwrap();

        let remote_meta = sync_dir.join("hosts/host-a/sessions/claude-code__cc-fc/meta.json");
        assert!(remote_meta.is_file());

        // 1. Missing/unreadable transcript must NOT delete existing remote copy
        fs::remove_file(&msg_path).unwrap();
        let rep = sync_push(&cfg, std::slice::from_ref(&s), false).unwrap();
        assert_eq!(rep.unshared_removed, 0);
        assert!(
            remote_meta.is_file(),
            "existing remote copy must be preserved on read error"
        );

        // 2. Corrupted summaries.json must fail-closed with Err (never prune remote)
        fs::write(dir.join(".agx/summaries.json"), "{not-valid-json").unwrap();
        assert!(sync_push(&cfg, &[], false).is_err());
        assert!(
            remote_meta.is_file(),
            "remote copy must survive corrupted store"
        );
    });
}

#[test]
fn v006_hooks_sibling_cwd_redact_patterns_index_force_and_config_checked() {
    with_isolated_home(|dir| {
        // 1. Sibling CWD boundary (S3)
        let mut cfg = AgxConfig::default();
        cfg.sync_backend = "local".into();
        cfg.local_sync_dir = dir.to_string_lossy().to_string();
        cfg.auto_sync_rules.enabled = true;
        cfg.auto_sync_rules.min_turns = 1;
        cfg.auto_sync_rules.auto_share_on_match = true;
        cfg.auto_sync_rules.cwd_prefixes = vec!["/workspace/foo".into()];

        let make_s = |cwd: &str| Session {
            id: "s1".into(),
            agent: "claude-code".into(),
            host: "h1".into(),
            is_remote: false,
            shared: false,
            sync_state: SyncState::Local,
            raw_title: "t".into(),
            summary: String::new(),
            tags: vec![],
            favorite: false,
            cwd: cwd.into(),
            status: "saved".into(),
            model: String::new(),
            updated_at: String::new(),
            mtime: 1.0,
            messages_path: None,
            touched_files: vec![],
            used_tools: vec![],
            env_fingerprint: None,
            lineage: None,
        };
        assert!(should_auto_sync(&cfg, &make_s("/workspace/foo"), 2));
        assert!(should_auto_sync(&cfg, &make_s("/workspace/foo/sub"), 2));
        assert!(
            !should_auto_sync(&cfg, &make_s("/workspace/foo-secret"), 2),
            "sibling dir must NOT match cwd_prefixes"
        );

        // 2. Expanded redact patterns (R4-8)
        let mut stats = RedactionStats::default();
        let sample = concat!(
            "https://ghp_1234567890abcdefghij123456@github.com/org/repo.git ",
            "rk_live_1234567890abcdef1234 ",
            "whsec_1234567890abcdef1234 ",
            "GOCSPX-1234567890abcdefghij1234 ",
            "ya29.1234567890abcdefghij1234 ",
            "xapp-1-A0123456789-abcdef1234 ",
            "secretAccessKey = \"mySuperSecretValue12345\""
        );
        let cleaned = redact_text(sample, &mut stats);
        assert!(!cleaned.contains("ghp_123456"));
        assert!(!cleaned.contains("rk_live_123456"));
        assert!(!cleaned.contains("whsec_123456"));
        assert!(!cleaned.contains("GOCSPX-123456"));
        assert!(!cleaned.contains("ya29.123456"));
        assert!(!cleaned.contains("xapp-1-A0123456"));
        assert!(!cleaned.contains("mySuperSecretValue12345"));

        // 3. index.rs force=true stale pruning (S14)
        let idx = SearchIndex::open(&dir.join("idx.db")).unwrap();
        let mk = |id: &str, kw: &str| IndexableDoc {
            session_key: format!("claude-code:{id}"),
            id: id.into(),
            agent: "claude-code".into(),
            host: "h1".into(),
            is_remote: false,
            is_fork: false,
            cwd: "/repo".into(),
            updated_at: "2026-12-21T00:00:00Z".into(),
            mtime: 1.0,
            summary: format!("{kw} summary"),
            title: format!("{kw} title"),
            tags: vec![],
            decisions: vec![],
            lessons: vec![],
            messages: vec![NormalizedMessage {
                role: "user".into(),
                text: format!("{kw} body"),
                tools: vec![],
                mode: None,
            }],
        };
        idx.sync_docs(&[mk("keep", "zephyr"), mk("gone", "quasar")], false)
            .unwrap();
        idx.sync_docs(&[mk("keep", "zephyr")], true).unwrap();
        let gone_hits = idx
            .search("quasar", SearchMode::Bm25, &SearchFilter::default(), 10)
            .unwrap();
        assert!(
            gone_hits.is_empty(),
            "force=true must still prune deleted sessions"
        );

        // 4. config.rs load_config_checked + URL userinfo redaction (S16, N3)
        assert_eq!(
            redact_url_userinfo("https://user:secret_tok@github.com/org/repo.git"),
            "https://[REDACTED]@github.com/org/repo.git"
        );
        cfg.repo = "https://ghp_tok@github.com/org/repo.git".into();
        cfg.s3_access_key_id = "AKIA1234567890ABCDEF".into();
        let rv = cfg.redacted_view();
        assert!(!rv.repo.contains("ghp_tok"));
        assert_eq!(rv.s3_access_key_id, "[REDACTED]");

        fs::create_dir_all(dir.join(".agx")).unwrap();
        fs::write(dir.join(".agx/config.json"), "{corrupted-json").unwrap();
        assert!(load_config_checked().is_err());
    });
}

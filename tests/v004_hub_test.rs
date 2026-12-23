use agx::distill::extract_turn_summaries;
use agx::doctor::run_doctor;
use agx::mcp::{handle_jsonrpc_line, McpServerConfig};
use agx::model::{NormalizedMessage, Session, SyncState};
use agx::pr::generate_pr_attachment;
use agx::redact::{redact_text, sanitize_session_content, RedactionStats};
use agx::skills::{get_skill, list_skills, save_skill};
use agx::store::{store_key, update_store};
use serde_json::json;
use std::fs;
use std::sync::Mutex;

static TEST_ENV_LOCK: Mutex<()> = Mutex::new(());

fn with_temp_home<F: FnOnce(&std::path::Path)>(f: F) {
    let _guard = TEST_ENV_LOCK.lock().unwrap();
    let dir = std::env::temp_dir().join(format!(
        "agx-v004-test-{}-{}",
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
fn v004_json_secret_redaction_and_gemini_inline_blob() {
    let payload = r#"{"api_key": "super_secret_json_key_9999", "password": "db_password_prod_1234"} x-api-key: hdr_secret_value_8888"#;
    let mut stats = RedactionStats::default();
    let out = redact_text(payload, &mut stats);
    assert!(!out.contains("super_secret_json_key_9999"));
    assert!(!out.contains("db_password_prod_1234"));
    assert!(!out.contains("hdr_secret_value_8888"));
    assert!(stats.redacted >= 3);

    let big = "Z".repeat(5000);
    let raw = json!({
        "inlineData": { "mimeType": "image/png", "data": big }
    })
    .to_string();
    let (cleaned, st2) = sanitize_session_content(&raw, false, true);
    assert!(!cleaned.contains(&"Z".repeat(64)));
    assert_eq!(st2.omitted_blobs, 1);
}

#[test]
fn v004_distill_turn_summaries_skips_filler_lines() {
    let msgs = vec![
        NormalizedMessage {
            role: "user".into(),
            text: "Fix the OAuth 401 refresh race".into(),
            tools: vec![],
            mode: None,
        },
        NormalizedMessage {
            role: "assistant".into(),
            text: "Let me check the middleware code first.".into(),
            tools: vec!["read_file".into()],
            mode: None,
        },
        NormalizedMessage {
            role: "assistant".into(),
            text:
                "Sure, I'll update it now.\nImplemented single-flight RefreshGuard with 30s skew."
                    .into(),
            tools: vec!["edit_file".into()],
            mode: None,
        },
    ];
    let turns = extract_turn_summaries(&msgs);
    assert_eq!(turns.len(), 1);
    assert!(
        turns[0].contains("Implemented single-flight RefreshGuard"),
        "expected substantive summary, got: {}",
        turns[0]
    );
}

#[test]
fn v004_skills_hub_doctor_and_mcp_read_write_tools() {
    with_temp_home(|dir| {
        // 1. Save a skill with a secret inside -> verify auto-redaction
        let saved = save_skill(
            "oauth-guard",
            "skill",
            "---\nname: oauth-guard\ndescription: Single-flight OAuth refresh pattern\n---\nUse watch channel. api_key: sk-proj-123456789012345678901234\n",
        )
        .unwrap();
        assert!(saved.is_file());

        let listed = list_skills(Some(dir));
        assert!(listed
            .iter()
            .any(|s| s.name == "oauth-guard" && s.source == "agx-hub"));

        let (_rec, content) = get_skill("oauth-guard", Some(dir)).unwrap();
        assert!(content.contains("Single-flight OAuth refresh pattern"));
        assert!(!content.contains("sk-proj-123456789012345678901234"));

        // 2. MCP tools/list exposes 7 tools including list_skills, get_skill, save_memory
        let cfg = McpServerConfig {
            workspace: Some(dir.to_path_buf()),
        };
        let list_resp = handle_jsonrpc_line(
            &json!({"jsonrpc": "2.0", "id": 1, "method": "tools/list", "params": {}}).to_string(),
            &cfg,
        )
        .unwrap();
        let tools = list_resp["result"]["tools"].as_array().unwrap();
        let names: Vec<&str> = tools.iter().filter_map(|t| t["name"].as_str()).collect();
        assert!(names.contains(&"list_skills"));
        assert!(names.contains(&"get_skill"));
        assert!(names.contains(&"save_memory"));
        let read_tool = tools
            .iter()
            .find(|t| t["name"] == "read_transcript_range")
            .unwrap();
        assert_eq!(
            read_tool["inputSchema"]["properties"]["redact"]["default"],
            true
        );

        // 3. MCP save_memory persists redacted decision/lesson into shared hub
        let save_resp = handle_jsonrpc_line(
            &json!({
                "jsonrpc": "2.0",
                "id": 2,
                "method": "tools/call",
                "params": {
                    "name": "save_memory",
                    "arguments": {
                        "session_id": "auth-arch",
                        "agent": "claude-code",
                        "summary": "Adopted single-flight RefreshGuard",
                        "decisions": ["Use 30s expiry skew buffer"],
                        "lessons": ["Never leak token=secret_token_value_999999"]
                    }
                }
            })
            .to_string(),
            &cfg,
        )
        .unwrap();
        assert_eq!(save_resp["result"]["structuredContent"]["saved"], true);
        assert!(
            save_resp["result"]["structuredContent"]["redacted_secrets"]
                .as_u64()
                .unwrap()
                >= 1
        );

        // 4. MCP list_skills & get_skill work over JSON-RPC
        let sk_resp = handle_jsonrpc_line(
            &json!({
                "jsonrpc": "2.0",
                "id": 3,
                "method": "tools/call",
                "params": { "name": "get_skill", "arguments": { "name": "oauth-guard" } }
            })
            .to_string(),
            &cfg,
        )
        .unwrap();
        assert!(sk_resp["result"]["structuredContent"]["content"]
            .as_str()
            .unwrap()
            .contains("Single-flight OAuth"));

        // 5. Doctor runs cleanly and reports checks
        let report = run_doctor(Some(dir)).unwrap();
        assert!(report.checks.iter().any(|c| c.category == "skills"));
        assert!(report.checks.iter().any(|c| c.category == "adapters"));
    });
}

#[test]
fn v004_pr_turn_slicing_ignores_full_session_cached_summary() {
    with_temp_home(|dir| {
        let msg_path = dir.join("sess.jsonl");
        let lines = [
            json!({"type": "user", "message": {"role": "user", "content": "Early unrelated discussion"}}),
            json!({"type": "assistant", "message": {"role": "assistant", "content": "Early reply"}}),
            json!({"type": "user", "message": {"role": "user", "content": "Fix CoreDNS 5s timeout"}}),
            json!({"type": "assistant", "message": {"role": "assistant", "content": "Set ndots:2 and single-request-reopen"}}),
        ];
        fs::write(
            &msg_path,
            lines
                .iter()
                .map(|v| v.to_string())
                .collect::<Vec<_>>()
                .join("\n")
                + "\n",
        )
        .unwrap();

        let session = Session {
            id: "cc-pr-scope".into(),
            agent: "claude-code".into(),
            host: "test-host".into(),
            is_remote: false,
            shared: false,
            sync_state: SyncState::Local,
            raw_title: "Early unrelated discussion".into(),
            summary: "FULL_SESSION_CACHED_SUMMARY_SHOULD_NOT_APPEAR".into(),
            tags: vec![],
            favorite: false,
            cwd: dir.to_string_lossy().to_string(),
            status: "saved".into(),
            model: "claude".into(),
            updated_at: "2026-12-20T00:00:00Z".into(),
            mtime: 100.0,
            messages_path: Some(msg_path),
            touched_files: vec![],
            used_tools: vec![],
            env_fingerprint: None,
            lineage: None,
        };
        let skey = store_key(&session.host, &session.agent, &session.id, false);
        update_store(|st| {
            let e = st.entry(skey).or_default();
            e.summary = "FULL_SESSION_CACHED_SUMMARY_SHOULD_NOT_APPEAR".into();
        })
        .unwrap();

        let att = generate_pr_attachment(&session, Some("3..4")).unwrap();
        assert!(!att
            .markdown
            .contains("FULL_SESSION_CACHED_SUMMARY_SHOULD_NOT_APPEAR"));
        assert!(att.markdown.contains("CoreDNS") || att.markdown.contains("ndots:2"));
    });
}

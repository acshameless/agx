#![allow(clippy::field_reassign_with_default, clippy::needless_update)]
use agx::config::{save_config, AgxConfig, EmbeddingConfig};
use agx::index::{IndexableDoc, SearchIndex};
use agx::model::{NormalizedMessage, Session, SyncState};
use agx::pr::generate_pr_attachment;
use agx::redact::{redact_text, RedactionStats};
use agx::s3::S3Client;
use agx::tui::TuiApp;
use ratatui::backend::TestBackend;
use ratatui::Terminal;
use std::fs;
use std::path::PathBuf;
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
            "agx_batch2_{tag}_{}_{}",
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
fn test_redact_expanded_patterns_case_insensitive_and_redis_uri() {
    let mut stats = RedactionStats::default();
    let input = concat!(
        "Authorization: bearer my_lowercase_secret_token_123456\n",
        "api_key: supersecretvalue123456\n",
        "AGX_E2EE_PASSPHRASE=my_passphrase_value_999\n",
        "redis://:redis_password_only@127.0.0.1:6379/0\n",
        "AWS STS ASIAIOSFODNN7EXAMPLE\n",
        "glpat-1234567890abcdefghij\n",
        "eyJhbGciOiJIUzI1NiJ9.eyJzdWIiOiIxMjM0NTY3ODkwIn0.dozjgNryP4J3jVmNHl0w5N_XgL0n3I9PlFUP0THsR8U\n"
    );
    let out = redact_text(input, &mut stats);
    assert!(
        stats.redacted >= 7,
        "Expected >=7 redactions, got {}",
        stats.redacted
    );
    for forbidden in [
        "my_lowercase_secret_token_123456",
        "supersecretvalue123456",
        "my_passphrase_value_999",
        "redis_password_only",
        "ASIAIOSFODNN7EXAMPLE",
        "glpat-1234567890abcdefghij",
        "dozjgNryP4J3jVmNHl0w5N_XgL0n3I9PlFUP0THsR8U",
    ] {
        assert!(
            !out.contains(forbidden),
            "Secret leaked: {forbidden}\n{out}"
        );
    }
}

#[test]
fn test_s3_client_aws_auto_region_and_debug_redaction() {
    let _lock = ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let mut cfg = AgxConfig::default();
    cfg.s3_bucket = "my-test-bucket".into();
    cfg.s3_region = "auto".into();
    cfg.s3_endpoint = String::new();
    cfg.s3_access_key_id = "AKIA_TEST_KEY".into();
    cfg.s3_secret_access_key = "TOP_SECRET_S3_KEY_VALUE".into();

    let client = S3Client::from_config(&cfg).unwrap();
    assert_eq!(client.region, "us-east-1");
    assert_eq!(client.endpoint, "https://s3.us-east-1.amazonaws.com");

    let dbg = format!("{client:?}");
    assert!(!dbg.contains("TOP_SECRET_S3_KEY_VALUE"));
    assert!(dbg.contains("[REDACTED]"));
}

#[test]
fn test_pr_attachment_clamps_open_range_and_numbers_turns_accurately() {
    let _lock = ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let sb = HomeSandbox::new("pr");
    let msg_path = sb.root.join("s.jsonl");
    fs::write(
        &msg_path,
        concat!(
            "{\"type\":\"user\",\"message\":{\"content\":\"turn one\"}}\n",
            "{\"type\":\"assistant\",\"message\":{\"content\":\"turn two\"}}\n",
            "{\"type\":\"user\",\"message\":{\"content\":\"turn three\"}}\n"
        ),
    )
    .unwrap();

    let session = Session {
        id: "cc-pr-1".into(),
        agent: "claude-code".into(),
        host: "mac-a".into(),
        is_remote: false,
        shared: false,
        sync_state: SyncState::Local,
        raw_title: "PR test".into(),
        summary: "Summary".into(),
        tags: vec![],
        favorite: false,
        cwd: "/tmp/proj".into(),
        status: "local".into(),
        model: "claude".into(),
        updated_at: "2026-12-19T00:00:00Z".into(),
        mtime: 1.0,
        messages_path: Some(msg_path),
        touched_files: vec!["src/auth.rs".into()],
        used_tools: vec![],
        env_fingerprint: None,
        lineage: None,
    };

    let att = generate_pr_attachment(&session, Some("2..")).unwrap();
    assert!(!att.markdown.contains("18446744073709551615"));
    assert!(att.markdown.contains("turns 2..3 of 3"));
    assert!(att.markdown.contains("**Turn 2 (ASSISTANT)**"));
    assert!(att.markdown.contains("**Turn 3 (USER)**"));
}

#[test]
fn test_index_reembeds_automatically_on_provider_switch() {
    let _lock = ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let sb = HomeSandbox::new("idx");

    let mut cfg = AgxConfig::default();
    cfg.embedding = EmbeddingConfig {
        mode: "offline".into(),
        ..Default::default()
    };
    save_config(&cfg).unwrap();

    let db_path = sb.root.join("index.db");
    let idx = SearchIndex::open(&db_path).unwrap();
    let doc = IndexableDoc {
        session_key: "claude-code:s1".into(),
        id: "s1".into(),
        agent: "claude-code".into(),
        host: "mac-a".into(),
        is_remote: false,
        is_fork: false,
        cwd: "/tmp/proj".into(),
        updated_at: "2026-12-19T00:00:00Z".into(),
        mtime: 1.0,
        title: "Retry backoff".into(),
        summary: "Add cap and jitter".into(),
        tags: vec!["python".into()],
        decisions: vec![],
        lessons: vec![],
        messages: vec![NormalizedMessage {
            role: "user".into(),
            mode: None,
            text: "Fix backoff".into(),
            tools: vec![],
        }],
    };

    assert_eq!(idx.sync_docs(std::slice::from_ref(&doc), false).unwrap(), 1);
    // Second sync with same offline config -> 0 updates
    assert_eq!(idx.sync_docs(std::slice::from_ref(&doc), false).unwrap(), 0);

    // Switch embedding config to unreachable ollama -> triggers re-embed attempt
    cfg.embedding = EmbeddingConfig {
        mode: "ollama".into(),
        endpoint: "http://127.0.0.1:1/api/embed".into(),
        model: "bge-m3".into(),
        api_key_env: String::new(),
        timeout_secs: 1,
    };
    save_config(&cfg).unwrap();
    assert_eq!(idx.sync_docs(&[doc], false).unwrap(), 1);
}

#[test]
fn test_tui_handles_non_ascii_timestamp_and_narrow_terminal() {
    let cfg = AgxConfig::default();
    let sess = Session {
        id: "s-utf8".into(),
        agent: "claude-code".into(),
        host: "mac-a".into(),
        is_remote: false,
        shared: false,
        sync_state: SyncState::Local,
        raw_title: "中文标题测试".into(),
        summary: "中文摘要".into(),
        tags: vec![],
        favorite: false,
        cwd: "/tmp/中文目录".into(),
        status: "saved".into(),
        model: "deepseek-chat".into(),
        updated_at: "二零二六年十二月十九日".into(),
        mtime: 1.0,
        messages_path: None,
        touched_files: vec![],
        used_tools: vec![],
        env_fingerprint: None,
        lineage: None,
    };

    let mut app = TuiApp::new(cfg, vec![sess], String::new(), None);
    let backend = TestBackend::new(40, 12);
    let mut terminal = Terminal::new(backend).unwrap();
    terminal.draw(|f| app.draw(f)).unwrap();
    let rendered: String = terminal
        .backend()
        .buffer()
        .content
        .iter()
        .map(|c| c.symbol())
        .collect();
    assert!(
        rendered.contains("agx") || rendered.contains("中文"),
        "narrow TUI render should contain visible chrome/content"
    );
}

#[test]
fn test_per_turn_summary_list_and_expanded_agx_init() {
    let _lock = ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let sb = HomeSandbox::new("v003");

    // 1. Verify per-turn summary list extraction + redaction
    let msgs = vec![
        NormalizedMessage {
            role: "user".into(),
            mode: None,
            text: "Check retry backoff with token ghp_1234567890abcdefghijklmnopqrstuvwxyz1234"
                .into(),
            tools: vec![],
        },
        NormalizedMessage {
            role: "assistant".into(),
            mode: None,
            text: "Cap exponential backoff at 60s and add full jitter.".into(),
            tools: vec!["Read".into()],
        },
        NormalizedMessage {
            role: "user".into(),
            mode: None,
            text: "Add unit test for backoff".into(),
            tools: vec![],
        },
        NormalizedMessage {
            role: "assistant".into(),
            mode: None,
            text: "Added test_backoff_cap in tests/retry.rs".into(),
            tools: vec!["Edit".into()],
        },
    ];
    let summaries = agx::distill::extract_turn_summaries(&msgs);
    assert_eq!(summaries.len(), 2);
    assert!(summaries[0].starts_with("1. "));
    assert!(summaries[0].contains("→ Cap exponential backoff"));
    assert!(!summaries[0].contains("ghp_1234567890"));
    assert!(summaries[1].starts_with("2. Add unit test for backoff"));

    // 2. Verify expanded agx init detects Antigravity, OpenCode, Reasonix, Hermes, Cursor, Windsurf
    fs::create_dir_all(sb.root.join(".gemini/antigravity")).unwrap();
    fs::create_dir_all(sb.root.join(".config/opencode")).unwrap();
    fs::create_dir_all(sb.root.join(".reasonix")).unwrap();
    fs::create_dir_all(sb.root.join(".hermes")).unwrap();
    fs::create_dir_all(sb.root.join(".cursor")).unwrap();
    fs::create_dir_all(sb.root.join(".codeium/windsurf")).unwrap();

    let report = agx::setup::run_init(&agx::setup::InitOptions {
        dry_run: false,
        agent_filter: None,
        mcp_only: true,
        hooks_only: false,
        agx_bin_override: Some("/usr/local/bin/agx".into()),
    })
    .unwrap();

    for expected in [
        "antigravity",
        "opencode",
        "reasonix",
        "hermes",
        "cursor",
        "windsurf",
    ] {
        assert!(
            report.detected_agents.iter().any(|a| a == expected),
            "Expected {expected} detected in {:?}",
            report.detected_agents
        );
    }
    let oc_json = fs::read_to_string(sb.root.join(".config/opencode/opencode.json")).unwrap();
    assert!(oc_json.contains("\"type\": \"local\""));
    let rx_toml = fs::read_to_string(sb.root.join(".reasonix/config.toml")).unwrap();
    assert!(toml::from_str::<toml::Value>(&rx_toml).is_ok());
    assert!(rx_toml.contains("[mcp_servers.agx]"));
    let hermes_yaml = fs::read_to_string(sb.root.join(".hermes/config.yaml")).unwrap();
    assert!(hermes_yaml.contains("mcp_servers:"));
    assert!(hermes_yaml.contains("agx:"));
}

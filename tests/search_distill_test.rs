#![allow(clippy::field_reassign_with_default, clippy::needless_update)]
use agx::adapters::{discover_all_sessions, parse_messages_for_session};
use agx::config::{distilled_dir, index_db_path, save_config, AgxConfig};
use agx::distill::{
    distill_and_save, distill_multi_session, distill_session, format_runbook_md, format_skill_md,
    write_distilled_output,
};
use agx::index::{
    ensure_populated_from_discovered, index_discovered_sessions, IndexableDoc, SearchFilter,
    SearchIndex, SearchMode,
};
use agx::model::NormalizedMessage;
use agx::store::{load_store, store_key, update_store, CachedSessionMeta};
use sha2::{Digest, Sha256};
use std::collections::BTreeMap;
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
            "agx_sd_test_{}_{}_{}",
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
            let sha256 = format!("{:x}", hasher.finalize());
            let mtime = fs::metadata(&path).and_then(|m| m.modified()).ok();
            out.insert(
                rel,
                FileSnapshot {
                    sha256,
                    bytes,
                    mtime,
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
        "Native agent storage directories must remain strictly read-only"
    );
}

fn seed_multi_agent_troubleshooting_fixtures(home: &Path) {
    // 1. Claude Code: OAuth / JWT token refresh outage
    let cc_dir = home.join(".claude/projects/auth-service");
    fs::create_dir_all(&cc_dir).unwrap();
    let cc_jsonl = format!(
        "{}\n{}\n",
        serde_json::json!({
            "type": "user",
            "cwd": "/workspace/auth-service",
            "message": {
                "role": "user",
                "model": "claude-sonnet-4",
                "content": "Investigate intermittent 401 outage during OAuth JWT token refresh under load."
            }
        }),
        serde_json::json!({
            "type": "assistant",
            "cwd": "/workspace/auth-service",
            "message": {
                "role": "assistant",
                "model": "claude-sonnet-4",
                "content": [
                    {
                        "type": "text",
                        "text": "Error: concurrent API requests rotated the refresh token simultaneously and invalidated active sessions. Root cause was missing synchronization around token exchange. We decided to use a single-flight Mutex guard instead of blind retries. Fixed by serializing refresh calls and caching the new JWT for 30s. Avoid calling refresh without holding the mutex. Run `cargo test oauth_refresh` to verify."
                    },
                    {"type": "tool_use", "name": "edit_file", "input": {"file_path": "src/oauth/jwt_refresh.rs"}}
                ]
            }
        })
    );
    fs::write(cc_dir.join("cc-oauth-outage.jsonl"), cc_jsonl).unwrap();

    // 2. Codex: Docker / container DNS resolution issue
    let cx_dir = home.join(".codex/sessions/2026/12/16");
    fs::create_dir_all(&cx_dir).unwrap();
    let cx_jsonl = format!(
        "{}\n{}\n{}\n",
        serde_json::json!({
            "payload": {
                "role": "user",
                "cwd": "/workspace/infra-deploy",
                "model": "gpt-5-codex",
                "content": "Debug Docker container DNS lookup timeouts for internal service discovery."
            }
        }),
        serde_json::json!({
            "payload": {
                "role": "assistant",
                "content": "Root cause: Alpine musl resolver sent parallel A/AAAA queries that overwhelmed conntrack in the container network. We chose to configure ndots:2 and pin CoreDNS upstream forwarders in Dockerfile and compose config instead of disabling IPv6 globally. Fixed by updating resolv options and healthchecks. Run `docker compose build --no-cache` to rebuild."
            }
        }),
        serde_json::json!({
            "payload": {
                "type": "function_call",
                "name": "apply_patch",
                "arguments": "{\"path\":\"docker/Dockerfile\"}"
            }
        })
    );
    fs::write(cx_dir.join("rollout-cx-docker-dns.jsonl"), cx_jsonl).unwrap();

    // 3. Cline: SQLite WAL lock contention fix
    let cl_dir = home.join(".cline/data/sessions/cl-sqlite-wal");
    fs::create_dir_all(&cl_dir).unwrap();
    let cl_json = serde_json::json!([
        {
            "role": "user",
            "content": [{"type": "text", "text": "<user_input>Resolve SQLite WAL SQLITE_BUSY lock contention during parallel writes</user_input>"}]
        },
        {
            "role": "assistant",
            "content": [
                {
                    "type": "text",
                    "text": "<thinking>Inspecting rusqlite connection pragmas</thinking>Error: parallel workers hit SQLITE_BUSY under rollback journal mode. Root cause was default rollback locking without busy_timeout. Switched to WAL journal mode with PRAGMA busy_timeout = 5000 and an advisory file lock. Never share a single Connection across threads without synchronization. Run `sqlite3 index.db 'PRAGMA journal_mode;'` to confirm."
                },
                {"type": "tool_use", "name": "write_to_file", "input": {"path": "src/db/sqlite_pool.rs"}}
            ]
        }
    ]);
    fs::write(
        cl_dir.join("cl-sqlite-wal.messages.json"),
        serde_json::to_string_pretty(&cl_json).unwrap(),
    )
    .unwrap();

    // 4 & 5. Kiro and Gemini native fixtures (also verifies read-only invariant across all 5 native roots)
    let ki_dir = home.join(".kiro/sessions");
    fs::create_dir_all(&ki_dir).unwrap();
    fs::write(
        ki_dir.join("ki-cache-001.json"),
        serde_json::to_string_pretty(&serde_json::json!({
            "id": "ki-cache-001",
            "cwd": "/workspace/edge-cache",
            "model": "claude-3.7-sonnet",
            "messages": [
                {"role": "user", "content": "Tune LRU cache eviction threshold for telemetry ingestion"},
                {"role": "assistant", "content": "Opted to cap shard memory at 64MB and pre-size hash buckets."}
            ]
        }))
        .unwrap(),
    )
    .unwrap();

    let gm_dir = home.join(".gemini/tmp/projhash/chats");
    fs::create_dir_all(&gm_dir).unwrap();
    fs::write(
        gm_dir.join("session-gm-simd.json"),
        serde_json::to_string_pretty(&serde_json::json!({
            "sessionId": "gm-simd",
            "messages": [
                {"type": "user", "content": "Profile SIMD parser throughput regression"},
                {"type": "gemini", "content": "Eliminated intermediate Vec allocations in hot loop."}
            ]
        }))
        .unwrap(),
    )
    .unwrap();
}

#[test]
fn test_offline_hybrid_search_filters_and_readonly_native_dirs() {
    let _guard = ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let home = HomeGuard::new("search");
    seed_multi_agent_troubleshooting_fixtures(home.path());

    // Configure strictly offline mode with empty endpoint
    let mut cfg = AgxConfig::default();
    cfg.host_name = "test-host".into();
    cfg.distiller.mode = "offline".into();
    cfg.distiller.endpoint = String::new();
    save_config(&cfg).unwrap();

    let before_snap = snapshot_native_dirs(home.path());

    // 1. Lazy auto-population from discovered sessions (zero network, read-only)
    let idx = SearchIndex::open_default().unwrap();
    assert!(idx.is_empty().unwrap());

    let inserted = ensure_populated_from_discovered(&idx, &cfg.host_name).unwrap();
    assert_eq!(inserted, 5, "expected all 5 native agent fixtures indexed");
    assert!(
        index_db_path().is_file(),
        "index.db must reside under ~/.agx/"
    );

    // Second lazy call is a no-op once populated; incremental sync skips unchanged docs
    assert_eq!(
        ensure_populated_from_discovered(&idx, &cfg.host_name).unwrap(),
        0
    );
    assert_eq!(
        index_discovered_sessions(&idx, &cfg.host_name, true, false).unwrap(),
        0
    );
    assert_eq!(
        index_discovered_sessions(&idx, &cfg.host_name, true, true).unwrap(),
        5
    );

    // 2. Offline BM25 full-text search (including FTS5 punctuation / boolean operators)
    let bm25_hits = idx
        .search(
            "SQLITE_BUSY: (WAL) NOT broken",
            SearchMode::Bm25,
            &SearchFilter::default(),
            5,
        )
        .unwrap();
    assert!(!bm25_hits.is_empty());
    assert_eq!(bm25_hits[0].id, "cl-sqlite-wal");
    assert_eq!(bm25_hits[0].agent, "cline");
    assert!(bm25_hits[0].bm25_score.unwrap_or(0.0) > 0.0);

    // 3. Offline local semantic retrieval (query tokens differ from document tokens)
    // "login authentication" has zero exact token overlap with "OAuth JWT token refresh",
    // relying on concept/morphological similarity (`c:auth` + `auth` n-grams).
    let sem_auth = idx
        .search(
            "login authentication",
            SearchMode::Semantic,
            &SearchFilter::default(),
            5,
        )
        .unwrap();
    assert!(
        !sem_auth.is_empty(),
        "expected semantic hits for authentication query"
    );
    assert_eq!(
        sem_auth[0].id,
        "cc-oauth-outage",
        "unexpected semantic ranking: {:?}",
        sem_auth
            .iter()
            .map(|h| (&h.id, h.score, h.semantic_score))
            .collect::<Vec<_>>()
    );
    assert!(sem_auth[0].semantic_score.unwrap_or(0.0) > 0.0);

    // "kubernetes pod" matches Docker/Dockerfile container DNS session via c:container concept cluster
    let sem_container = idx
        .search(
            "kubernetes pod",
            SearchMode::Semantic,
            &SearchFilter::default(),
            5,
        )
        .unwrap();
    assert!(!sem_container.is_empty());
    assert_eq!(sem_container[0].id, "rollout-cx-docker-dns");

    // 4. Offline Hybrid RRF ranking combining BM25 + semantic
    let hyb_auth = idx
        .search(
            "jwt authentication refresh",
            SearchMode::Hybrid,
            &SearchFilter::default(),
            5,
        )
        .unwrap();
    assert!(!hyb_auth.is_empty());
    assert_eq!(hyb_auth[0].id, "cc-oauth-outage");
    assert!(hyb_auth[0].bm25_score.is_some());
    assert!(hyb_auth[0].semantic_score.is_some());
    assert!(hyb_auth[0].score > 0.0);

    // 5. Filters: agent, cwd, include_remote, include_forks
    // Add synthetic remote and forked IndexableDocs into index.db to exercise all filter knobs
    let remote_doc = IndexableDoc {
        session_key: "remote-host:claude-code:rem-oauth-1".into(),
        id: "rem-oauth-1".into(),
        agent: "claude-code".into(),
        host: "remote-host".into(),
        is_remote: true,
        is_fork: false,
        cwd: "/workspace/auth-service/sub".into(),
        updated_at: "2026-12-16T02:00:00Z".into(),
        mtime: 1797386400.0,
        title: "Remote OAuth JWT audit".into(),
        summary: "Audited OAuth JWT refresh flow on remote host".into(),
        tags: vec!["auth".into()],
        decisions: vec!["Enforce strict JWT issuer checks".into()],
        lessons: vec!["Never skip audience validation".into()],
        messages: vec![NormalizedMessage {
            role: "user".into(),
            mode: None,
            text: "Audit OAuth JWT refresh".into(),
            tools: vec![],
        }],
    };
    let fork_doc = IndexableDoc {
        session_key: "fork:cc-oauth-outage__alt-jwt".into(),
        id: "cc-oauth-outage__alt-jwt".into(),
        agent: "codex".into(),
        host: "test-host".into(),
        is_remote: false,
        is_fork: true,
        cwd: "/workspace/auth-service".into(),
        updated_at: "2026-12-16T02:05:00Z".into(),
        mtime: 1797386700.0,
        title: "Forked JWT Redis cache experiment".into(),
        summary: "Tested OAuth JWT refresh with distributed lock".into(),
        tags: vec!["auth".into()],
        decisions: vec!["Trialed Redis lease for OAuth refresh".into()],
        lessons: vec![],
        messages: vec![NormalizedMessage {
            role: "assistant".into(),
            mode: None,
            text: "OAuth JWT refresh alternative".into(),
            tools: vec![],
        }],
    };
    idx.upsert_doc(&remote_doc).unwrap();
    idx.upsert_doc(&fork_doc).unwrap();
    assert_eq!(idx.doc_count().unwrap(), 7);

    // Filter: agent = "codex"
    let codex_only = idx
        .search(
            "OAuth JWT",
            SearchMode::Hybrid,
            &SearchFilter {
                agent: Some("codex".into()),
                ..Default::default()
            },
            10,
        )
        .unwrap();
    assert!(codex_only.iter().all(|h| h.agent == "codex"));
    assert!(codex_only
        .iter()
        .any(|h| h.id == "cc-oauth-outage__alt-jwt"));
    assert!(!codex_only.iter().any(|h| h.id == "cc-oauth-outage"));

    // Filter: cwd prefix + include_remote=false + include_forks=false
    let local_auth_only = idx
        .search(
            "OAuth JWT",
            SearchMode::Hybrid,
            &SearchFilter {
                agent: None,
                cwd: Some("/workspace/auth-service".into()),
                include_remote: false,
                include_forks: false,
            },
            10,
        )
        .unwrap();
    assert_eq!(local_auth_only.len(), 1);
    assert_eq!(local_auth_only[0].id, "cc-oauth-outage");

    // Filter: include_remote=true, include_forks=false
    let with_remote_no_fork = idx
        .search(
            "OAuth JWT",
            SearchMode::Hybrid,
            &SearchFilter {
                agent: None,
                cwd: Some("/workspace/auth-service".into()),
                include_remote: true,
                include_forks: false,
            },
            10,
        )
        .unwrap();
    let ids: Vec<&str> = with_remote_no_fork.iter().map(|h| h.id.as_str()).collect();
    assert!(ids.contains(&"cc-oauth-outage"));
    assert!(ids.contains(&"rem-oauth-1"));
    assert!(!ids.contains(&"cc-oauth-outage__alt-jwt"));

    // Empty query falls back to filtered recent list
    let recent_cline = idx
        .search(
            "   ",
            SearchMode::Hybrid,
            &SearchFilter {
                agent: Some("cline".into()),
                ..Default::default()
            },
            10,
        )
        .unwrap();
    assert_eq!(recent_cline.len(), 1);
    assert_eq!(recent_cline[0].id, "cl-sqlite-wal");

    assert_native_dirs_unmodified(home.path(), &before_snap);
}

#[test]
fn test_single_and_multi_session_distillation_skill_runbook_and_yaml_safety() {
    let _guard = ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let home = HomeGuard::new("distill");
    seed_multi_agent_troubleshooting_fixtures(home.path());

    let mut cfg = AgxConfig::default();
    cfg.host_name = "test-host".into();
    cfg.distiller.mode = "offline".into();
    cfg.distiller.endpoint = String::new();
    save_config(&cfg).unwrap();

    let before_snap = snapshot_native_dirs(home.path());

    let sessions = discover_all_sessions(&cfg.host_name, false, false);
    assert_eq!(sessions.len(), 5);

    let oauth_sess = sessions
        .iter()
        .find(|s| s.id == "cc-oauth-outage")
        .unwrap()
        .clone();
    let oauth_msgs = parse_messages_for_session(&oauth_sess);

    let dns_sess = sessions
        .iter()
        .find(|s| s.id == "rollout-cx-docker-dns")
        .unwrap()
        .clone();
    let dns_msgs = parse_messages_for_session(&dns_sess);

    let wal_sess = sessions
        .iter()
        .find(|s| s.id == "cl-sqlite-wal")
        .unwrap()
        .clone();
    let wal_msgs = parse_messages_for_session(&wal_sess);

    // 1. Single-session distill_session (pure offline)
    let single_out = distill_session(&cfg, &oauth_sess, &oauth_msgs);
    assert!(!single_out.summary.is_empty());
    assert!(
        single_out
            .decisions
            .iter()
            .any(|d| d.contains("single-flight Mutex")),
        "expected decision extracted, got {:?}",
        single_out.decisions
    );
    assert!(
        single_out
            .lessons
            .iter()
            .any(|l| l.contains("Root cause") || l.contains("Fixed by") || l.contains("Avoid")),
        "expected lesson extracted, got {:?}",
        single_out.lessons
    );
    assert!(
        single_out
            .actions
            .iter()
            .any(|a| a.contains("cargo test oauth_refresh")),
        "expected command action extracted, got {:?}",
        single_out.actions
    );
    assert!(single_out.tags.contains(&"auth".to_string()));

    // 2. distill_and_save updates summaries.json + index.db
    distill_and_save(&cfg, &oauth_sess, &oauth_msgs, &cfg.host_name).unwrap();
    distill_and_save(&cfg, &dns_sess, &dns_msgs, &cfg.host_name).unwrap();
    distill_and_save(&cfg, &wal_sess, &wal_msgs, &cfg.host_name).unwrap();

    let store = load_store();
    let oauth_key = store_key(&cfg.host_name, &oauth_sess.agent, &oauth_sess.id, false);
    let saved_meta = &store[&oauth_key];
    assert_eq!(saved_meta.source, "heuristic");
    assert!(!saved_meta.distilled_at.is_empty());
    assert!(!saved_meta.decisions.is_empty());
    assert!(!saved_meta.lessons.is_empty());

    // SearchIndex reflects distilled decisions/lessons immediately
    let idx = SearchIndex::open_default().unwrap();
    let hits = idx
        .search(
            "single-flight Mutex",
            SearchMode::Bm25,
            &SearchFilter::default(),
            5,
        )
        .unwrap();
    assert!(!hits.is_empty());
    assert_eq!(hits[0].id, "cc-oauth-outage");
    assert!(!hits[0].decisions.is_empty());
    assert!(!hits[0].lessons.is_empty());

    // Manual summary is preserved while decisions/lessons still refresh on distill_and_save
    update_store(|s| {
        let e = s
            .entry(oauth_key.clone())
            .or_insert_with(CachedSessionMeta::default);
        e.summary = "Operator pinned manual OAuth summary".into();
        e.source = "manual".into();
    })
    .unwrap();
    distill_and_save(&cfg, &oauth_sess, &oauth_msgs, &cfg.host_name).unwrap();
    let store_after_manual = load_store();
    assert_eq!(
        store_after_manual[&oauth_key].summary,
        "Operator pinned manual OAuth summary"
    );
    assert_eq!(store_after_manual[&oauth_key].source, "manual");
    assert!(!store_after_manual[&oauth_key].decisions.is_empty());

    // 3. Multi-session distillation -> SKILL.md (with adversarial YAML characters) + RUNBOOK.md
    let adversarial_query = "incident: \"oauth\" #dns [sqlite]\nnewline: injected";
    let knowledge = distill_multi_session(
        &cfg,
        adversarial_query,
        None,
        &[
            (oauth_sess.clone(), oauth_msgs.clone()),
            (dns_sess.clone(), dns_msgs.clone()),
            (wal_sess.clone(), wal_msgs.clone()),
        ],
    );

    assert_eq!(knowledge.sources.len(), 3);
    assert!(knowledge.decisions.len() >= 2);
    assert!(knowledge.lessons.len() >= 2);
    assert!(knowledge
        .steps
        .iter()
        .any(|s| s.contains("cargo test oauth_refresh")));
    assert!(knowledge
        .steps
        .iter()
        .any(|s| s.contains("docker compose build")));
    assert!(knowledge
        .steps
        .iter()
        .any(|s| s.contains("sqlite3 index.db")));

    let skill_md = format_skill_md(&knowledge);
    let skill_lines: Vec<&str> = skill_md.lines().collect();
    assert_eq!(skill_lines[0], "---");
    assert!(skill_lines[1].starts_with("name: \""));
    assert!(skill_lines[2].starts_with("description: \""));
    assert_eq!(skill_lines[3], "---");

    // Verify both YAML frontmatter scalars are valid single-line JSON/YAML double-quoted strings
    let name_val: String =
        serde_json::from_str(skill_lines[1].strip_prefix("name: ").unwrap()).unwrap();
    let desc_val: String =
        serde_json::from_str(skill_lines[2].strip_prefix("description: ").unwrap()).unwrap();
    assert!(!name_val.is_empty());
    assert!(!name_val.contains('\n'));
    assert!(!desc_val.contains('\n'));
    assert!(desc_val.contains("oauth"));

    for required_section in [
        "## When to Use",
        "## Key Architectural Decisions",
        "## Troubleshooting & Execution Steps",
        "## Common Pitfalls & Lessons Learned",
        "## Source Sessions",
    ] {
        assert!(
            skill_md.contains(required_section),
            "SKILL.md missing section `{required_section}`"
        );
    }
    assert!(skill_md.contains("claude-code:cc-oauth-outage"));
    assert!(skill_md.contains("codex:rollout-cx-docker-dns"));
    assert!(skill_md.contains("cline:cl-sqlite-wal"));

    let runbook_md = format_runbook_md(&knowledge);
    assert!(runbook_md.starts_with("# Runbook: "));
    for required_section in [
        "## Scope & Symptoms",
        "## Environment & Tools",
        "## Diagnostic & Remediation Steps",
        "## Decisions & Tradeoffs",
        "## Lessons Learned",
        "## Source Sessions",
    ] {
        assert!(
            runbook_md.contains(required_section),
            "RUNBOOK.md missing section `{required_section}`"
        );
    }

    // Write outputs under default ~/.agx/distilled/<slug>/
    let skill_path = write_distilled_output(&knowledge, "skill", None).unwrap();
    let runbook_path = write_distilled_output(&knowledge, "runbook", None).unwrap();
    assert!(skill_path.starts_with(distilled_dir()));
    assert!(runbook_path.starts_with(distilled_dir()));
    assert_eq!(skill_path.file_name().unwrap(), "SKILL.md");
    assert_eq!(runbook_path.file_name().unwrap(), "RUNBOOK.md");
    assert_eq!(fs::read_to_string(&skill_path).unwrap(), skill_md);
    assert_eq!(fs::read_to_string(&runbook_path).unwrap(), runbook_md);

    // 4. Native agent directories remain 100% unmodified
    assert_native_dirs_unmodified(home.path(), &before_snap);
}

use agx::config::{
    hook_queue_dir, index_db_path, save_config, AgxConfig, AutoSyncRules, DistillerConfig,
};
use agx::hooks::HookIngestionResult;
use agx::index::{SearchFilter, SearchIndex, SearchMode};
use agx::store::load_store;
use rusqlite::Connection;
use serde_json::Value;
use sha2::{Digest, Sha256};
use std::collections::BTreeMap;
use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::Mutex;
use std::thread;
use std::time::{Duration, Instant, SystemTime};

static ENV_LOCK: Mutex<()> = Mutex::new(());

struct HomeSandbox {
    old_home: Option<String>,
    old_agx_bin: Option<String>,
    root: PathBuf,
    home: PathBuf,
    sync_dir: PathBuf,
}

impl HomeSandbox {
    fn new(name: &str) -> Self {
        let old_home = std::env::var("HOME").ok();
        let old_agx_bin = std::env::var("AGX_BIN").ok();
        let root = std::env::temp_dir().join(format!(
            "agx_hooks_test_{}_{}_{}",
            name,
            std::process::id(),
            chrono::Utc::now().timestamp_nanos_opt().unwrap_or(0)
        ));
        let _ = fs::remove_dir_all(&root);
        let home = root.join("home");
        let sync_dir = root.join("sync_dir");
        fs::create_dir_all(&home).unwrap();
        fs::create_dir_all(&sync_dir).unwrap();
        std::env::set_var("HOME", &home);
        std::env::set_var("AGX_BIN", env!("CARGO_BIN_EXE_agx"));
        Self {
            old_home,
            old_agx_bin,
            root,
            home,
            sync_dir,
        }
    }

    fn home(&self) -> &Path {
        &self.home
    }

    fn sync_dir(&self) -> &Path {
        &self.sync_dir
    }
}

impl Drop for HomeSandbox {
    fn drop(&mut self) {
        match &self.old_home {
            Some(h) => std::env::set_var("HOME", h),
            None => std::env::remove_var("HOME"),
        }
        match &self.old_agx_bin {
            Some(b) => std::env::set_var("AGX_BIN", b),
            None => std::env::remove_var("AGX_BIN"),
        }
        let _ = fs::remove_dir_all(&self.root);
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
        "Native agent directories must remain strictly unmodified"
    );
}

fn agx_cmd(home: &Path) -> Command {
    let mut cmd = Command::new(env!("CARGO_BIN_EXE_agx"));
    cmd.env("HOME", home);
    cmd.env("AGX_BIN", env!("CARGO_BIN_EXE_agx"));
    cmd
}

fn run_with_stdin(home: &Path, args: &[&str], stdin_payload: &str) -> std::process::Output {
    let mut child = agx_cmd(home)
        .args(args)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    {
        let mut stdin = child.stdin.take().unwrap();
        stdin.write_all(stdin_payload.as_bytes()).unwrap();
    }
    child.wait_with_output().unwrap()
}

struct HookFixtures {
    cc_sync_path: PathBuf,
    cc_stdin_path: PathBuf,
    cc_async_path: PathBuf,
    cx_stop_path: PathBuf,
}

fn seed_hook_fixtures(home: &Path) -> HookFixtures {
    // Claude Code: 3-turn matching session, 2-turn short session (below min_turns=3), async session
    let cc_dir = home.join(".claude/projects/hook-repo");
    fs::create_dir_all(&cc_dir).unwrap();

    let cc_sync_path = cc_dir.join("cc-hook-sync.jsonl");
    let cc_sync_jsonl = [
        serde_json::json!({"type": "user", "cwd": "/workspace/hook-repo", "message": {"role": "user", "model": "claude-sonnet-4", "content": "Diagnose SQLite WAL contention in hook worker"}}),
        serde_json::json!({"type": "assistant", "cwd": "/workspace/hook-repo", "message": {"role": "assistant", "model": "claude-sonnet-4", "content": [{"type": "text", "text": "Decided to use WAL mode with busy_timeout=5000 instead of default rollback journal."}, {"type": "tool_use", "name": "edit_file", "input": {"file_path": "src/db.rs"}}]}}),
        serde_json::json!({"type": "user", "cwd": "/workspace/hook-repo", "message": {"role": "user", "model": "claude-sonnet-4", "content": "Add advisory lock lesson too"}}),
        serde_json::json!({"type": "assistant", "cwd": "/workspace/hook-repo", "message": {"role": "assistant", "model": "claude-sonnet-4", "content": "Root cause was concurrent writer races; fixed by adding summaries.lock. Avoid unguarded writes."}}),
    ]
    .iter()
    .map(|v| v.to_string())
    .collect::<Vec<_>>()
    .join("\n")
        + "\n";
    fs::write(&cc_sync_path, cc_sync_jsonl).unwrap();

    // 2-turn Claude Code session (below min_turns=3 for auto-sync negative test)
    let cc_stdin_path = cc_dir.join("cc-hook-short.jsonl");
    let cc_short_jsonl = [
        serde_json::json!({"type": "user", "cwd": "/workspace/hook-repo", "message": {"role": "user", "content": "Quick check on lint warning"}}),
        serde_json::json!({"type": "assistant", "cwd": "/workspace/hook-repo", "message": {"role": "assistant", "content": "Switched to explicit match arm. Fixed by removing unused import."}}),
    ]
    .iter()
    .map(|v| v.to_string())
    .collect::<Vec<_>>()
    .join("\n")
        + "\n";
    fs::write(&cc_stdin_path, cc_short_jsonl).unwrap();

    // Claude Code async queue session
    let cc_async_path = cc_dir.join("cc-hook-async.jsonl");
    let cc_async_jsonl = [
        serde_json::json!({"type": "user", "cwd": "/workspace/hook-async", "message": {"role": "user", "content": "Fix async hook queue worker wakeup"}}),
        serde_json::json!({"type": "assistant", "cwd": "/workspace/hook-async", "message": {"role": "assistant", "content": "Decided to re-check queue directory after lock drop. Root cause was lost wakeup; fixed by post-unlock scan."}}),
    ]
    .iter()
    .map(|v| v.to_string())
    .collect::<Vec<_>>()
    .join("\n")
        + "\n";
    fs::write(&cc_async_path, cc_async_jsonl).unwrap();

    // Cline session + sessions.db
    let cl_dir = home.join(".cline/data/sessions/cl-hook-1");
    let cl_db_dir = home.join(".cline/data/db");
    fs::create_dir_all(&cl_dir).unwrap();
    fs::create_dir_all(&cl_db_dir).unwrap();
    let cl_msgs = serde_json::json!([
        {"role": "user", "content": [{"type": "text", "text": "<user_input>Harden Cline TaskComplete hook parser</user_input>"}]},
        {"role": "assistant", "content": [
            {"type": "text", "text": "Opted to normalize workspaceRoots array. Lesson: never block on interactive stdin."},
            {"type": "tool_use", "name": "write_to_file", "input": {"path": "src/hooks.rs"}}
        ]}
    ]);
    fs::write(
        cl_dir.join("cl-hook-1.messages.json"),
        serde_json::to_string_pretty(&cl_msgs).unwrap(),
    )
    .unwrap();
    {
        let conn = Connection::open(cl_db_dir.join("sessions.db")).unwrap();
        conn.execute_batch(
            "CREATE TABLE sessions (sessionId TEXT, cwd TEXT, title TEXT, status TEXT, model TEXT);
             INSERT INTO sessions VALUES ('cl-hook-1', '/workspace/hook-repo', 'Harden Cline hook parser', 'completed', 'claude-sonnet-4');",
        )
        .unwrap();
    }

    // Codex stop session (3 turns)
    let cx_dir = home.join(".codex/sessions/2026/12/16");
    fs::create_dir_all(&cx_dir).unwrap();
    let cx_stop_path = cx_dir.join("rollout-cx-hook-stop.jsonl");
    let cx_jsonl = [
        serde_json::json!({"payload": {"role": "user", "cwd": "/workspace/hook-repo", "model": "gpt-5-codex", "content": "Optimize Codex rollout parser"}}),
        serde_json::json!({"payload": {"role": "assistant", "content": "Decided to stream lines lazily instead of buffering whole file."}}),
        serde_json::json!({"payload": {"role": "assistant", "content": "Root cause of slow scan was full parse; fixed by bounded peek_codex_jsonl."}}),
    ]
    .iter()
    .map(|v| v.to_string())
    .collect::<Vec<_>>()
    .join("\n")
        + "\n";
    fs::write(&cx_stop_path, cx_jsonl).unwrap();

    // Kiro & Gemini fixtures (also verify strict read-only preservation across all 5 native roots)
    let ki_dir = home.join(".kiro/sessions");
    fs::create_dir_all(&ki_dir).unwrap();
    fs::write(
        ki_dir.join("ki-hook-1.json"),
        serde_json::to_string_pretty(&serde_json::json!({
            "id": "ki-hook-1",
            "cwd": "/workspace/hook-repo",
            "messages": [{"role": "user", "content": "Kiro hook check"}]
        }))
        .unwrap(),
    )
    .unwrap();

    let gm_dir = home.join(".gemini/tmp/hook-proj/chats");
    fs::create_dir_all(&gm_dir).unwrap();
    fs::write(
        gm_dir.join("session-gm-hook-1.json"),
        serde_json::to_string_pretty(&serde_json::json!({
            "sessionId": "gm-hook-1",
            "cwd": "/workspace/hook-repo",
            "messages": [{"type": "user", "content": "Gemini hook check"}]
        }))
        .unwrap(),
    )
    .unwrap();

    HookFixtures {
        cc_sync_path,
        cc_stdin_path,
        cc_async_path,
        cx_stop_path,
    }
}

fn wait_until_queue_drained(qdir: &Path, expected_store_key: &str, timeout: Duration) {
    let deadline = Instant::now() + timeout;
    loop {
        let pending_json = fs::read_dir(qdir)
            .ok()
            .into_iter()
            .flatten()
            .flatten()
            .filter(|e| {
                let p = e.path();
                p.is_file()
                    && p.file_name()
                        .and_then(|n| n.to_str())
                        .map(|n| !n.starts_with('.') && n.ends_with(".json"))
                        .unwrap_or(false)
            })
            .count();
        let lock_exists = qdir.join(".worker.lock").exists();
        let store = load_store();
        let has_distilled = store
            .get(expected_store_key)
            .map(|m| !m.distilled_at.is_empty() && !m.summary.is_empty())
            .unwrap_or(false);

        if pending_json == 0 && !lock_exists && has_distilled {
            return;
        }
        if Instant::now() >= deadline {
            panic!(
                "Timed out waiting for async hook worker to drain: pending_json={pending_json}, lock_exists={lock_exists}, store_keys={:?}",
                store.keys().collect::<Vec<_>>()
            );
        }
        thread::sleep(Duration::from_millis(50));
    }
}

#[test]
fn test_hooks_sync_async_worker_snippets_autosync_and_readonly_native_dirs() {
    let _guard = ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let sb = HomeSandbox::new("e2e");
    let home = sb.home();
    let sync_dir = sb.sync_dir();

    let fx = seed_hook_fixtures(home);
    let native_before = snapshot_native_dirs(home);

    // Configure offline distiller + local sync backend + rule-based auto-sync:
    // Matches claude-code in /workspace/hook-repo with >= 3 turns
    let cfg = AgxConfig {
        sync_backend: "local".into(),
        local_sync_dir: sync_dir.to_string_lossy().into_owned(),
        host_name: "hook-host".into(),
        distiller: DistillerConfig {
            mode: "offline".into(),
            endpoint: String::new(),
            ..Default::default()
        },
        auto_sync_rules: AutoSyncRules {
            enabled: true,
            agents: vec!["claude-code".into()],
            cwd_prefixes: vec!["/workspace/hook-repo".into()],
            min_turns: 3,
            require_tag: None,
            auto_share_on_match: true,
        },
        ..Default::default()
    };
    save_config(&cfg).unwrap();

    // 1. Snippets & status (must be read-only and valid)
    for (agent, expected_str) in [
        ("claude-code", "agx hook claude-code stop"),
        ("cline", "TaskComplete"),
        ("codex", "notify"),
    ] {
        let out = agx_cmd(home)
            .args(["hook", "snippet", agent])
            .output()
            .unwrap();
        assert!(out.status.success());
        let txt = String::from_utf8_lossy(&out.stdout);
        let parsed: Value = serde_json::from_str(&txt).unwrap();
        assert!(parsed.is_object());
        assert!(txt.contains(expected_str));
    }

    let status_out = agx_cmd(home).args(["hook", "status"]).output().unwrap();
    assert!(status_out.status.success());
    let status_txt = String::from_utf8_lossy(&status_out.stdout);
    assert!(status_txt.contains("Distiller Mode:  offline"));
    assert!(status_txt.contains("Auto-Sync Rules: enabled=true, min_turns=3"));

    // 2. Claude Code Stop (--sync + --payload) -> matches auto-sync rule (4 turns >= 3, claude-code, /workspace/hook-repo)
    let cc_payload = serde_json::json!({
        "session_id": "cc-hook-sync",
        "transcript_path": fx.cc_sync_path,
        "cwd": "/workspace/hook-repo",
        "hook_event_name": "Stop"
    })
    .to_string();
    let cc_sync_out = agx_cmd(home)
        .args([
            "hook",
            "claude-code",
            "stop",
            "--sync",
            "--payload",
            &cc_payload,
        ])
        .stdin(Stdio::null())
        .output()
        .unwrap();
    assert!(
        cc_sync_out.status.success(),
        "claude-code stop --sync failed: {}",
        String::from_utf8_lossy(&cc_sync_out.stderr)
    );
    let cc_res: HookIngestionResult = serde_json::from_slice(&cc_sync_out.stdout).unwrap();
    assert!(cc_res.processed_sync);
    assert!(!cc_res.worker_spawned);
    assert!(
        cc_res.auto_synced,
        "matching 4-turn claude-code session must auto-sync"
    );
    assert!(cc_res
        .summary
        .as_deref()
        .unwrap_or("")
        .contains("SQLite WAL"));
    assert!(cc_res.decisions.iter().any(|d| d.contains("WAL mode")));
    assert!(cc_res
        .lessons
        .iter()
        .any(|l| l.contains("Root cause") || l.contains("Avoid")));

    assert!(sync_dir
        .join("hosts/hook-host/sessions/claude-code__cc-hook-sync/meta.json")
        .is_file());

    // 3. Claude Code Stop via piped stdin (--sync) on 2-turn session -> distilled, NOT auto-synced (< min_turns=3)
    let cc_short_payload = serde_json::json!({
        "session_id": "cc-hook-short",
        "transcript_path": fx.cc_stdin_path,
        "cwd": "/workspace/hook-repo",
        "hook_event_name": "Stop"
    })
    .to_string();
    let cc_short_out = run_with_stdin(
        home,
        &["hook", "claude-code", "stop", "--sync"],
        &cc_short_payload,
    );
    assert!(cc_short_out.status.success());
    let cc_short_res: HookIngestionResult = serde_json::from_slice(&cc_short_out.stdout).unwrap();
    assert!(cc_short_res.processed_sync);
    assert!(
        !cc_short_res.auto_synced,
        "2-turn session below min_turns=3 must NOT auto-sync"
    );
    assert!(!sync_dir
        .join("hosts/hook-host/sessions/claude-code__cc-hook-short")
        .exists());

    // 4. Cline TaskComplete via piped stdin (--sync) -> distilled, NOT auto-synced (agent != claude-code)
    let cl_payload = serde_json::json!({
        "taskId": "cl-hook-1",
        "workspaceRoots": ["/workspace/hook-repo"],
        "hook_event_name": "TaskComplete"
    })
    .to_string();
    let cl_out = run_with_stdin(
        home,
        &["hook", "cline", "task-complete", "--sync"],
        &cl_payload,
    );
    assert!(
        cl_out.status.success(),
        "cline task-complete failed: {}",
        String::from_utf8_lossy(&cl_out.stderr)
    );
    let cl_res: HookIngestionResult = serde_json::from_slice(&cl_out.stdout).unwrap();
    assert!(cl_res.processed_sync);
    assert!(!cl_res.auto_synced);
    assert!(cl_res
        .decisions
        .iter()
        .any(|d| d.contains("workspaceRoots")));
    assert!(cl_res.lessons.iter().any(|l| l.contains("never block")));

    // 5. Codex stop (--sync --payload) -> 3 turns, wrong agent -> distilled, NOT auto-synced
    let cx_stop_payload = serde_json::json!({
        "thread-id": "rollout-cx-hook-stop",
        "transcript_path": fx.cx_stop_path,
        "cwd": "/workspace/hook-repo"
    })
    .to_string();
    let cx_stop_out = agx_cmd(home)
        .args([
            "hook",
            "codex",
            "stop",
            "--sync",
            "--payload",
            &cx_stop_payload,
        ])
        .stdin(Stdio::null())
        .output()
        .unwrap();
    assert!(cx_stop_out.status.success());
    let cx_stop_res: HookIngestionResult = serde_json::from_slice(&cx_stop_out.stdout).unwrap();
    assert!(cx_stop_res.processed_sync);
    assert!(!cx_stop_res.auto_synced);
    assert!(cx_stop_res
        .decisions
        .iter()
        .any(|d| d.contains("stream lines")));
    assert!(!sync_dir
        .join("hosts/hook-host/sessions/codex__rollout-cx-hook-stop")
        .exists());

    // 6. Codex notify trailing arg3 JSON (--sync) with hints (distinct cwd so hints fallback is exercised)
    let cx_notify_arg3 = serde_json::json!({
        "thread-id": "cx-notify-arg3",
        "cwd": "/workspace/hook-notify-only",
        "input-messages": ["Investigate TLS timeout in proxy"],
        "last-assistant-message": "Decided to increase upstream connect timeout. Root cause was idle pool reuse; fixed by enabling keepalive probes."
    })
    .to_string();
    let cx_notify_out = agx_cmd(home)
        .args(["hook", "codex", "notify", &cx_notify_arg3, "--sync"])
        .stdin(Stdio::null())
        .output()
        .unwrap();
    assert!(
        cx_notify_out.status.success(),
        "codex notify arg3 failed: {}",
        String::from_utf8_lossy(&cx_notify_out.stderr)
    );
    let cx_notify_res: HookIngestionResult = serde_json::from_slice(&cx_notify_out.stdout).unwrap();
    assert!(cx_notify_res.processed_sync);
    assert!(cx_notify_res
        .decisions
        .iter()
        .any(|d| d.contains("connect timeout")));
    assert!(cx_notify_res
        .lessons
        .iter()
        .any(|l| l.contains("Root cause") || l.contains("keepalive")));

    // 7. Async background queue mode (NO --sync): enqueues into ~/.agx/hook-queue/ and spawns detached `AGX_BIN hook worker run`
    let async_payload = serde_json::json!({
        "session_id": "cc-hook-async",
        "transcript_path": fx.cc_async_path,
        "cwd": "/workspace/hook-async",
        "hook_event_name": "Stop"
    })
    .to_string();
    let async_out = agx_cmd(home)
        .args(["hook", "claude-code", "stop", "--payload", &async_payload])
        .stdin(Stdio::null())
        .output()
        .unwrap();
    assert!(
        async_out.status.success(),
        "async hook failed: {}",
        String::from_utf8_lossy(&async_out.stderr)
    );
    let async_res: HookIngestionResult = serde_json::from_slice(&async_out.stdout).unwrap();
    assert!(!async_res.processed_sync);

    wait_until_queue_drained(
        &hook_queue_dir(),
        "claude-code:cc-hook-async",
        Duration::from_secs(10),
    );

    // Verify summaries.json and index.db both reflect async-distilled summary, decisions, lessons
    let store = load_store();
    let async_meta = &store["claude-code:cc-hook-async"];
    assert!(!async_meta.summary.is_empty());
    assert!(!async_meta.distilled_at.is_empty());
    assert!(async_meta
        .decisions
        .iter()
        .any(|d| d.contains("re-check queue")));
    assert!(async_meta
        .lessons
        .iter()
        .any(|l| l.contains("lost wakeup") || l.contains("post-unlock")));

    assert!(index_db_path().is_file());
    let idx = SearchIndex::open_default().unwrap();
    let hits = idx
        .search(
            "post-unlock scan",
            SearchMode::Bm25,
            &SearchFilter::default(),
            5,
        )
        .unwrap();
    assert!(!hits.is_empty());
    assert_eq!(hits[0].id, "cc-hook-async");
    assert!(!hits[0].decisions.is_empty());
    assert!(!hits[0].lessons.is_empty());

    // Native agent directories remain strictly untouched across all hook + worker + auto-sync operations
    assert_native_dirs_unmodified(home, &native_before);
}

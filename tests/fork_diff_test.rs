use agx::config::{forks_dir, handoffs_dir, load_config, sanitize_host_id, save_config, AgxConfig};
use agx::fork::{
    append_branch_turns, checkout_branch, diff_refs, fork_session, list_branches, load_branch,
    resolve_branch, ForkBranchMeta, SessionDiff,
};
use agx::model::NormalizedMessage;
use rusqlite::Connection;
use sha2::{Digest, Sha256};
use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::Mutex;
use std::time::SystemTime;

static ENV_LOCK: Mutex<()> = Mutex::new(());

struct HomeSandbox {
    old_home: Option<String>,
    root: PathBuf,
    home: PathBuf,
}

impl HomeSandbox {
    fn new(name: &str) -> Self {
        let old_home = std::env::var("HOME").ok();
        let root = std::env::temp_dir().join(format!(
            "agx_fork_diff_test_{}_{}_{}",
            name,
            std::process::id(),
            chrono::Utc::now().timestamp_nanos_opt().unwrap_or(0)
        ));
        let _ = fs::remove_dir_all(&root);
        let home = root.join("home");
        fs::create_dir_all(&home).unwrap();
        std::env::set_var("HOME", &home);
        Self {
            old_home,
            root,
            home,
        }
    }

    fn home(&self) -> &Path {
        &self.home
    }
}

impl Drop for HomeSandbox {
    fn drop(&mut self) {
        match &self.old_home {
            Some(h) => std::env::set_var("HOME", h),
            None => std::env::remove_var("HOME"),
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

fn seed_all_five_native_sessions(home: &Path) {
    // Use non-/tmp/ logical cwd strings so Linux discovery does not filter fixtures as noise.
    let cc_dir = home.join(".claude/projects/proj-alpha");
    fs::create_dir_all(&cc_dir).unwrap();
    let cc_lines = [
        serde_json::json!({
            "type": "user",
            "cwd": "/workspace/proj-alpha",
            "message": {
                "role": "user",
                "model": "claude-sonnet-4",
                "content": "Fix connection pool starvation in checkout service"
            }
        }),
        serde_json::json!({
            "type": "assistant",
            "cwd": "/workspace/proj-alpha",
            "message": {
                "role": "assistant",
                "model": "claude-sonnet-4",
                "content": [
                    {"type": "text", "text": "Decided to inspect pool size config first. Root cause may be unclosed transactions."},
                    {"type": "tool_use", "name": "read_file", "input": {"file_path": "src/pool.rs"}}
                ]
            }
        }),
        serde_json::json!({
            "type": "user",
            "cwd": "/workspace/proj-alpha",
            "message": {
                "role": "user",
                "model": "claude-sonnet-4",
                "content": "Compare bounded semaphore vs dynamic resize"
            }
        }),
        serde_json::json!({
            "type": "assistant",
            "cwd": "/workspace/proj-alpha",
            "message": {
                "role": "assistant",
                "model": "claude-sonnet-4",
                "content": [
                    {"type": "text", "text": "Switched to bounded pool with acquire timeout. Fixed by enforcing 5s checkout deadline."},
                    {"type": "tool_use", "name": "edit_file", "input": {"file_path": "src/checkout.rs"}}
                ]
            }
        }),
    ];
    let cc_jsonl = cc_lines
        .iter()
        .map(|v| v.to_string())
        .collect::<Vec<_>>()
        .join("\n")
        + "\n";
    fs::write(cc_dir.join("cc-alpha-01.jsonl"), cc_jsonl).unwrap();

    // Codex
    let cx_dir = home.join(".codex/sessions/2026/12/16");
    fs::create_dir_all(&cx_dir).unwrap();
    let cx_jsonl = format!(
        "{}\n{}\n",
        serde_json::json!({
            "payload": {
                "role": "user",
                "cwd": "/workspace/proj-alpha",
                "model": "gpt-5-codex",
                "content": "Benchmark worker queue latency"
            }
        }),
        serde_json::json!({
            "payload": {
                "type": "function_call",
                "name": "apply_patch",
                "arguments": "{\"path\":\"src/queue.rs\"}"
            }
        })
    );
    fs::write(cx_dir.join("rollout-cx-alpha.jsonl"), cx_jsonl).unwrap();

    // Cline + read-only sessions.db
    let cl_dir = home.join(".cline/data/sessions/cl-alpha");
    let cl_db_dir = home.join(".cline/data/db");
    fs::create_dir_all(&cl_dir).unwrap();
    fs::create_dir_all(&cl_db_dir).unwrap();
    let cl_msgs = serde_json::json!([
        {"role": "user", "content": [{"type": "text", "text": "<user_input>Audit retry backoff</user_input>"}]},
        {"role": "assistant", "content": [{"type": "text", "text": "Opted to cap exponential jitter at 8s."}]}
    ]);
    fs::write(
        cl_dir.join("cl-alpha.messages.json"),
        serde_json::to_string_pretty(&cl_msgs).unwrap(),
    )
    .unwrap();
    {
        let conn = Connection::open(cl_db_dir.join("sessions.db")).unwrap();
        conn.execute_batch(
            "CREATE TABLE sessions (sessionId TEXT, cwd TEXT, title TEXT, status TEXT, model TEXT);
             INSERT INTO sessions VALUES ('cl-alpha', '/workspace/proj-alpha', 'Audit retry backoff', 'completed', 'claude-sonnet-4');",
        )
        .unwrap();
    }

    // Kiro
    let ki_dir = home.join(".kiro/sessions");
    fs::create_dir_all(&ki_dir).unwrap();
    fs::write(
        ki_dir.join("ki-alpha.json"),
        serde_json::to_string_pretty(&serde_json::json!({
            "id": "ki-alpha",
            "cwd": "/workspace/proj-alpha",
            "model": "claude-3.7-sonnet",
            "messages": [
                {"role": "user", "content": "Review API schema contract"},
                {"role": "assistant", "content": "Added Draft 2020-12 checks."}
            ]
        }))
        .unwrap(),
    )
    .unwrap();

    // Gemini
    let gm_dir = home.join(".gemini/tmp/proj-alpha/chats");
    fs::create_dir_all(&gm_dir).unwrap();
    fs::write(
        gm_dir.join("session-gm-alpha.json"),
        serde_json::to_string_pretty(&serde_json::json!({
            "sessionId": "gm-alpha",
            "cwd": "/workspace/proj-alpha",
            "messages": [
                {"type": "user", "content": "Inspect TLS handshake overhead"},
                {"type": "gemini", "content": "Enabled session ticket reuse."}
            ]
        }))
        .unwrap(),
    )
    .unwrap();
}

fn agx_cmd(home: &Path) -> Command {
    let mut cmd = Command::new(env!("CARGO_BIN_EXE_agx"));
    cmd.env("HOME", home);
    cmd
}

#[test]
fn test_fork_branches_diff_timetravel_checkout_and_readonly_native_dirs() {
    let _guard = ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let sb = HomeSandbox::new("e2e");
    let home = sb.home();

    seed_all_five_native_sessions(home);
    let cfg = AgxConfig {
        host_name: "fork-host".into(),
        ..Default::default()
    };
    save_config(&cfg).unwrap();

    let native_before = snapshot_native_dirs(home);

    // Invalid fork turns must fail cleanly via CLI
    let bad_zero = agx_cmd(home)
        .args(["fork", "cc-alpha-01", "--from-turn", "0", "--name", "bad0"])
        .output()
        .unwrap();
    assert!(!bad_zero.status.success());

    let bad_oob = agx_cmd(home)
        .args([
            "fork",
            "cc-alpha-01",
            "--from-turn",
            "99",
            "--name",
            "bad99",
        ])
        .output()
        .unwrap();
    assert!(!bad_oob.status.success());

    // Fork branch_a via CLI at turn 2 with --to codex --handoff
    let fork_a = agx_cmd(home)
        .args([
            "fork",
            "cc-alpha-01",
            "--from-turn",
            "2",
            "--name",
            "branch-a-codex",
            "--to",
            "codex",
            "--cwd",
            "/workspace/proj-alpha",
            "--handoff",
        ])
        .output()
        .unwrap();
    assert!(
        fork_a.status.success(),
        "agx fork branch-a failed: {}",
        String::from_utf8_lossy(&fork_a.stderr)
    );
    let fork_a_out = String::from_utf8_lossy(&fork_a.stdout);
    assert!(fork_a_out.contains("cc-alpha-01__branch-a-codex"));

    // Fork branch_b via CLI at turn 2 with --to claude-code
    let fork_b = agx_cmd(home)
        .args([
            "fork",
            "cc-alpha-01",
            "--from-turn",
            "2",
            "--name",
            "branch-b-claude",
            "--to",
            "claude-code",
            "--cwd",
            "/workspace/proj-alpha",
        ])
        .output()
        .unwrap();
    assert!(
        fork_b.status.success(),
        "agx fork branch-b failed: {}",
        String::from_utf8_lossy(&fork_b.stderr)
    );

    // Verify forked branch files live exclusively under ~/.agx/forks/ and handoffs under ~/.agx/handoffs/
    let branch_a_dir = forks_dir().join("cc-alpha-01__branch-a-codex");
    let branch_b_dir = forks_dir().join("cc-alpha-01__branch-b-claude");
    assert!(branch_a_dir.join("branch.json").is_file());
    assert!(branch_a_dir.join("messages.json").is_file());
    assert!(branch_b_dir.join("branch.json").is_file());
    assert!(branch_b_dir.join("messages.json").is_file());

    let handoff_a_dir = handoffs_dir().join("fork__cc-alpha-01__branch-a-codex");
    assert!(handoff_a_dir.join("handoff.md").is_file());
    assert!(handoff_a_dir.join("transcript.md").is_file());

    // Diverge both branches via append_branch_turns with distinct reasoning, files, and tools
    append_branch_turns(
        "branch-a-codex",
        vec![
            NormalizedMessage {
                role: "user".into(),
                mode: None,
                text: "Explore lock-free ring buffer pool".into(),
                tools: vec![],
            },
            NormalizedMessage {
                role: "assistant".into(),
                mode: None,
                text: "Decided to use crossbeam channel pool. Lesson: avoid blocking mutex across await points.".into(),
                tools: vec!["apply_patch".into()],
            },
        ],
        &["src/ring_pool.rs".into()],
        &["cargo_bench".into()],
    )
    .unwrap();

    append_branch_turns(
        "branch-b-claude",
        vec![NormalizedMessage {
            role: "assistant".into(),
            mode: None,
            text: "Switched to tokio Semaphore with 2s timeout. Root cause was leaked permit on panic; fixed by RAII guard.".into(),
            tools: vec!["write_to_file".into()],
        }],
        &["src/semaphore_guard.rs".into()],
        &["cargo_clippy".into()],
    )
    .unwrap();

    // Verify `agx branches --json`
    let branches_out = agx_cmd(home).args(["branches", "--json"]).output().unwrap();
    assert!(branches_out.status.success());
    let branches: Vec<ForkBranchMeta> = serde_json::from_slice(&branches_out.stdout).unwrap();
    assert_eq!(branches.len(), 2);

    let meta_a = branches
        .iter()
        .find(|b| b.name == "branch-a-codex")
        .unwrap();
    assert_eq!(meta_a.branch_id, "cc-alpha-01__branch-a-codex");
    assert_eq!(meta_a.root_session_id, "cc-alpha-01");
    assert_eq!(meta_a.fork_turn, 2);
    assert_eq!(meta_a.target_agent, "codex");
    assert_eq!(meta_a.turn_count, 4);
    assert_eq!(meta_a.lineage.fork_turn, Some(2));
    assert_eq!(meta_a.lineage.branch, "branch-a-codex");

    let meta_b = branches
        .iter()
        .find(|b| b.name == "branch-b-claude")
        .unwrap();
    assert_eq!(meta_b.fork_turn, 2);
    assert_eq!(meta_b.target_agent, "claude-code");
    assert_eq!(meta_b.turn_count, 3);

    // Filtered `agx branches cc-alpha-01 --json`
    let filtered_out = agx_cmd(home)
        .args(["branches", "cc-alpha-01", "--json"])
        .output()
        .unwrap();
    assert!(filtered_out.status.success());
    let filtered: Vec<ForkBranchMeta> = serde_json::from_slice(&filtered_out.stdout).unwrap();
    assert_eq!(filtered.len(), 2);

    // Verify `agx diff branch-a-codex branch-b-claude --json`
    let diff_out = agx_cmd(home)
        .args(["diff", "branch-a-codex", "branch-b-claude", "--json"])
        .output()
        .unwrap();
    assert!(
        diff_out.status.success(),
        "agx diff failed: {}",
        String::from_utf8_lossy(&diff_out.stderr)
    );
    let diff: SessionDiff = serde_json::from_slice(&diff_out.stdout).unwrap();
    assert_eq!(diff.common_prefix_turns, 2);
    assert_eq!(diff.left_total_turns, 4);
    assert_eq!(diff.right_total_turns, 3);
    assert_eq!(diff.left_divergent_turns.len(), 2);
    assert_eq!(diff.right_divergent_turns.len(), 1);
    assert_eq!(diff.left_divergent_turns[0].0, 3);
    assert_eq!(diff.right_divergent_turns[0].0, 3);

    assert!(
        diff.decisions_added_left
            .iter()
            .any(|d| d.contains("crossbeam")),
        "expected crossbeam decision in left: {:?}",
        diff.decisions_added_left
    );
    assert!(
        diff.decisions_added_right
            .iter()
            .any(|d| d.contains("Semaphore")),
        "expected Semaphore decision in right: {:?}",
        diff.decisions_added_right
    );
    assert!(
        diff.lessons_added_left
            .iter()
            .any(|l| l.contains("blocking mutex")),
        "expected lesson in left: {:?}",
        diff.lessons_added_left
    );
    assert!(
        diff.lessons_added_right
            .iter()
            .any(|l| l.contains("RAII guard") || l.contains("Root cause")),
        "expected lesson in right: {:?}",
        diff.lessons_added_right
    );
    assert!(diff
        .files_only_left
        .contains(&"src/ring_pool.rs".to_string()));
    assert!(diff
        .files_only_right
        .contains(&"src/semaphore_guard.rs".to_string()));
    assert!(diff.tools_only_left.contains(&"apply_patch".to_string()));
    assert!(diff.tools_only_left.contains(&"cargo_bench".to_string()));
    assert!(diff.tools_only_right.contains(&"write_to_file".to_string()));
    assert!(diff.tools_only_right.contains(&"cargo_clippy".to_string()));

    // Time-travel diff: `<session>@2` vs `branch-a-codex`
    let tt_out = agx_cmd(home)
        .args(["diff", "cc-alpha-01@2", "branch-a-codex", "--json"])
        .output()
        .unwrap();
    assert!(
        tt_out.status.success(),
        "time-travel diff failed: {}",
        String::from_utf8_lossy(&tt_out.stderr)
    );
    let tt_diff: SessionDiff = serde_json::from_slice(&tt_out.stdout).unwrap();
    assert_eq!(tt_diff.left_total_turns, 2);
    assert_eq!(tt_diff.right_total_turns, 4);
    assert_eq!(tt_diff.common_prefix_turns, 2);
    assert!(tt_diff.left_divergent_turns.is_empty());
    assert_eq!(tt_diff.right_divergent_turns.len(), 2);

    // Invalid time-travel turns rejected
    let tt_zero = agx_cmd(home)
        .args(["diff", "cc-alpha-01@0", "branch-a-codex"])
        .output()
        .unwrap();
    assert!(!tt_zero.status.success());

    let tt_oob = agx_cmd(home)
        .args(["diff", "cc-alpha-01@99", "branch-a-codex"])
        .output()
        .unwrap();
    assert!(!tt_oob.status.success());

    // Checkout branch-a-codex targeting gemini via CLI and verify handoff pack refreshed
    let prev_handoff = fs::read_to_string(handoff_a_dir.join("handoff.md")).unwrap();
    assert!(prev_handoff.contains("**Target**: `codex`"));

    let co_out = agx_cmd(home)
        .args(["checkout", "branch-a-codex", "--to", "gemini"])
        .output()
        .unwrap();
    assert!(
        co_out.status.success(),
        "agx checkout failed: {}",
        String::from_utf8_lossy(&co_out.stderr)
    );
    let co_stdout = String::from_utf8_lossy(&co_out.stdout);
    assert!(co_stdout.contains("Target Agent: gemini"));

    let refreshed_handoff = fs::read_to_string(handoff_a_dir.join("handoff.md")).unwrap();
    assert!(refreshed_handoff.contains("**Target**: `gemini`"));
    assert!(handoff_a_dir.join("transcript.md").is_file());

    // Library API verification: fork from an existing branch + list_branches + load_branch + checkout_branch
    let host_id = sanitize_host_id(&load_config().host_name);
    assert_eq!(host_id, "fork-host");
    let nested =
        fork_session("branch-a-codex", 3, "nested-exp", Some("kiro"), None, false).unwrap();
    assert_eq!(nested.parent_id, "cc-alpha-01__branch-a-codex");
    assert_eq!(nested.root_session_id, "cc-alpha-01");
    assert_eq!(nested.fork_turn, 3);
    let (loaded_meta, loaded_msgs) = load_branch(&nested.branch_id).unwrap();
    assert_eq!(loaded_meta.turn_count, 3);
    assert_eq!(loaded_msgs.len(), 3);
    assert_eq!(list_branches(Some("cc-alpha-01")).unwrap().len(), 3);

    let lib_pack = checkout_branch(&nested.branch_id, Some("cline"), None).unwrap();
    assert!(lib_pack.handoff_md_path.is_file());
    assert_eq!(lib_pack.target_agent, "cline");

    // Library diff_refs matches CLI
    let lib_diff = diff_refs("cc-alpha-01@4", "branch-b-claude").unwrap();
    assert_eq!(lib_diff.common_prefix_turns, 2);
    assert_eq!(lib_diff.left_divergent_turns.len(), 2);
    assert_eq!(lib_diff.right_divergent_turns.len(), 1);

    // Ambiguous branch name across two sessions must fail while full branch_id succeeds
    let dup = fork_session("ki-alpha", 1, "branch-a-codex", None, None, false).unwrap();
    assert_eq!(dup.branch_id, "ki-alpha__branch-a-codex");
    let ambig_err = resolve_branch("branch-a-codex").unwrap_err();
    assert!(ambig_err.to_string().contains("Ambiguous"));
    assert_eq!(
        resolve_branch("cc-alpha-01__branch-a-codex")
            .unwrap()
            .branch_id,
        "cc-alpha-01__branch-a-codex"
    );

    // Native agent directories remain strictly unmodified byte-for-byte
    assert_native_dirs_unmodified(home, &native_before);
}

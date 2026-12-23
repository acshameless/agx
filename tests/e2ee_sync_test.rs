use agx::adapters::discover_all_sessions;
use agx::config::{agx_dir, save_config, AgxConfig, E2eeConfig};
use agx::model::{CanonicalMessagesEnvelope, Lineage};
use agx::store::{load_store, store_key, update_store};
use agx::sync::{
    decrypt_session_payload, load_remote_shared_sessions_from, mark_session_shared,
    mark_session_shared_with_range, parse_turn_range, sync_push, SharedSessionMeta,
};
use sha2::{Digest, Sha256};
use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::SystemTime;

static ENV_LOCK: Mutex<()> = Mutex::new(());

struct EnvSandbox {
    old_home: Option<String>,
    old_pass: Option<String>,
    root: PathBuf,
}

impl EnvSandbox {
    fn new(name: &str) -> Self {
        let old_home = std::env::var("HOME").ok();
        let old_pass = std::env::var("AGX_E2EE_PASSPHRASE").ok();
        let root = std::env::temp_dir().join(format!(
            "agx_e2ee_test_{}_{}_{}",
            name,
            std::process::id(),
            chrono::Utc::now().timestamp_nanos_opt().unwrap_or(0)
        ));
        let _ = fs::remove_dir_all(&root);
        fs::create_dir_all(&root).unwrap();
        std::env::remove_var("AGX_E2EE_PASSPHRASE");
        Self {
            old_home,
            old_pass,
            root,
        }
    }

    fn subdir(&self, name: &str) -> PathBuf {
        let p = self.root.join(name);
        fs::create_dir_all(&p).unwrap();
        p
    }
}

impl Drop for EnvSandbox {
    fn drop(&mut self) {
        match &self.old_home {
            Some(h) => std::env::set_var("HOME", h),
            None => std::env::remove_var("HOME"),
        }
        match &self.old_pass {
            Some(p) => std::env::set_var("AGX_E2EE_PASSPHRASE", p),
            None => std::env::remove_var("AGX_E2EE_PASSPHRASE"),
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
        "Native agent directories must remain strictly read-only"
    );
}

#[test]
fn test_pre_push_redaction_and_e2ee_roundtrip_env_and_keyfile() {
    let _guard = ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let sb = EnvSandbox::new("roundtrip");
    let home_a = sb.subdir("home_a");
    let home_b = sb.subdir("home_b");
    let sync_dir = sb.subdir("sync_dir");

    // Secrets & distinctive plaintext markers
    let gh_secret = "ghp_1234567890abcdefghij1234567890";
    let openai_secret = "sk-proj-abcdefghijklmnopqrstuvwxyz1234";
    let aws_secret = "AKIAIOSFODNN7EXAMPLE";

    // Seed Claude Code + Codex + empty/populated Cline/Kiro/Gemini dirs on Host A
    let cc_dir = home_a.join(".claude/projects/payments-core");
    fs::create_dir_all(&cc_dir).unwrap();
    let cc_jsonl = format!(
        "{}\n{}\n",
        serde_json::json!({
            "type": "user",
            "cwd": "/srv/secret-payments-repo",
            "message": {
                "role": "user",
                "model": "claude-opus-4-1",
                "content": format!("Rotate checkout tokens {gh_secret} and {openai_secret} in billing")
            }
        }),
        serde_json::json!({
            "type": "assistant",
            "cwd": "/srv/secret-payments-repo",
            "message": {
                "role": "assistant",
                "model": "claude-opus-4-1",
                "content": [
                    {"type": "text", "text": "Confirmed billing webhook fix and rotated credentials."},
                    {"type": "tool_use", "name": "edit_file", "input": {"file_path": "src/billing_vault.rs"}}
                ]
            }
        })
    );
    fs::write(cc_dir.join("cc-e2ee-1.jsonl"), cc_jsonl).unwrap();

    let cx_dir = home_a.join(".codex/sessions/2026/12/16");
    fs::create_dir_all(&cx_dir).unwrap();
    let cx_jsonl = format!(
        "{}\n{}\n",
        serde_json::json!({
            "payload": {
                "role": "user",
                "cwd": "/srv/cloud-infra-secret",
                "model": "gpt-5-codex",
                "content": format!("Audit IAM key {aws_secret} in terraform deploy")
            }
        }),
        serde_json::json!({
            "payload": {
                "type": "function_call",
                "name": "apply_patch",
                "arguments": "{\"path\":\"infra/iam_role.tf\"}"
            }
        })
    );
    fs::write(cx_dir.join("rollout-cx-e2ee.jsonl"), cx_jsonl).unwrap();

    fs::create_dir_all(home_a.join(".cline/data/sessions")).unwrap();
    fs::create_dir_all(home_a.join(".kiro/sessions")).unwrap();
    fs::create_dir_all(home_a.join(".gemini/tmp")).unwrap();

    let before_native_a = snapshot_native_dirs(&home_a);

    // Configure Host A with redact_secrets=true and E2EE enabled via AGX_E2EE_PASSPHRASE
    std::env::set_var("HOME", &home_a);
    let passphrase = "correct-horse-battery-staple-e2ee";
    std::env::set_var("AGX_E2EE_PASSPHRASE", passphrase);

    let cfg_a = AgxConfig {
        sync_backend: "local".into(),
        local_sync_dir: sync_dir.to_string_lossy().into_owned(),
        host_name: "host-a".into(),
        redact_secrets: true,
        e2ee: E2eeConfig {
            enabled: true,
            key_file: String::new(),
            passphrase_env: "AGX_E2EE_PASSPHRASE".into(),
        },
        ..Default::default()
    };
    save_config(&cfg_a).unwrap();

    // Enrich metadata (summary, tags, lineage, decisions, lessons) in summaries.json
    let sessions_a = discover_all_sessions("host-a", false, false);
    assert_eq!(sessions_a.len(), 2);

    let cc_sess = sessions_a
        .iter()
        .find(|s| s.id == "cc-e2ee-1")
        .unwrap()
        .clone();
    let cx_sess = sessions_a
        .iter()
        .find(|s| s.id == "rollout-cx-e2ee")
        .unwrap()
        .clone();

    update_store(|store| {
        let k = store_key("host-a", &cc_sess.agent, &cc_sess.id, false);
        let e = store.entry(k).or_default();
        e.summary = "Sensitive checkout billing summary marker".into();
        e.tags = vec!["secret-billing-tag".into()];
        e.decisions = vec!["Sensitive decision: use KMS envelope".into()];
        e.lessons = vec!["Sensitive lesson: never log bearer".into()];
        e.lineage = Some(Lineage {
            root_session_id: "root-secret-lineage".into(),
            origin_host: "host-a".into(),
            origin_agent: "claude-code".into(),
            branch: "feat/secret-branch".into(),
            parent: Some("parent-secret".into()),
            fork_turn: Some(2),
        });
    })
    .unwrap();

    mark_session_shared_with_range(&cc_sess, true, "host-a", None).unwrap();
    mark_session_shared_with_range(&cx_sess, true, "host-a", None).unwrap();

    let refreshed_a = discover_all_sessions("host-a", false, false);
    let report = sync_push(&cfg_a, &refreshed_a, false).unwrap();
    assert_eq!(report.pushed_count, 2);
    assert!(
        report.redacted_total >= 3,
        "expected >=3 secrets redacted, got {}",
        report.redacted_total
    );

    // Inspect pushed artifacts directly on sync backend
    for (slug, forbidden_markers) in [
        (
            "claude-code__cc-e2ee-1",
            vec![
                gh_secret,
                openai_secret,
                "secret-payments-repo",
                "claude-opus-4-1",
                "Sensitive checkout billing summary marker",
                "secret-billing-tag",
                "Sensitive decision",
                "Sensitive lesson",
                "root-secret-lineage",
                "feat/secret-branch",
                "billing_vault.rs",
                "Rotate checkout tokens",
                "Confirmed billing webhook fix",
            ],
        ),
        (
            "codex__rollout-cx-e2ee",
            vec![
                aws_secret,
                "cloud-infra-secret",
                "gpt-5-codex",
                "Audit IAM key",
                "iam_role.tf",
            ],
        ),
    ] {
        let dir = sync_dir.join("hosts/host-a/sessions").join(slug);
        assert!(dir.join("messages.agxenc").is_file());
        assert!(dir.join("meta.json").is_file());
        assert!(!dir.join("messages.jsonl").exists());
        assert!(!dir.join("messages.json").exists());
        assert!(!dir.join("messages.canonical.json").exists());

        let meta_raw = fs::read_to_string(dir.join("meta.json")).unwrap();
        let enc_raw = fs::read_to_string(dir.join("messages.agxenc")).unwrap();

        for marker in forbidden_markers {
            assert!(
                !meta_raw.contains(marker),
                "meta.json for {slug} leaked plaintext `{marker}`"
            );
            assert!(
                !enc_raw.contains(marker),
                "messages.agxenc for {slug} leaked plaintext `{marker}`"
            );
        }

        let meta: SharedSessionMeta = serde_json::from_str(&meta_raw).unwrap();
        assert!(meta.encrypted);
        assert_eq!(meta.messages_file, "messages.agxenc");
        assert!(meta.encrypted_meta.is_some());
        assert!(meta.raw_title.is_empty());
        assert!(meta.summary.is_empty());
        assert!(meta.cwd.is_empty());
        assert!(meta.model.is_empty());
        assert!(meta.tags.is_empty());
        assert!(meta.touched_files.is_empty());
        assert!(meta.used_tools.is_empty());
        assert!(meta.env_fingerprint.is_none());
        assert!(meta.lineage.is_none());
        assert!(meta.decisions.is_empty());
        assert!(meta.lessons.is_empty());
        assert!(meta.turn_range.is_none());
    }

    // Host B: Switch HOME, test missing key -> LOCKED & decrypt error
    std::env::set_var("HOME", &home_b);
    std::env::remove_var("AGX_E2EE_PASSPHRASE");
    let cfg_b_nokey = AgxConfig {
        sync_backend: "local".into(),
        local_sync_dir: sync_dir.to_string_lossy().into_owned(),
        host_name: "host-b".into(),
        e2ee: E2eeConfig {
            enabled: true,
            key_file: String::new(),
            passphrase_env: "AGX_E2EE_PASSPHRASE".into(),
        },
        ..Default::default()
    };
    save_config(&cfg_b_nokey).unwrap();

    let locked_nokey = load_remote_shared_sessions_from(&sync_dir, "host-b", &load_store());
    assert_eq!(locked_nokey.len(), 2);
    for s in &locked_nokey {
        assert_eq!(s.status, "locked");
        assert!(s.raw_title.contains("[LOCKED"));
        assert!(s.summary.is_empty());
        assert!(s.cwd.is_empty());
        assert!(decrypt_session_payload(s, None).is_err());
    }

    // Host B: WRONG passphrase -> LOCKED & decrypt error
    std::env::set_var("AGX_E2EE_PASSPHRASE", "totally-wrong-passphrase");
    let locked_wrong = load_remote_shared_sessions_from(&sync_dir, "host-b", &load_store());
    assert_eq!(locked_wrong.len(), 2);
    for s in &locked_wrong {
        assert_eq!(s.status, "locked");
        assert!(s.raw_title.contains("[LOCKED"));
        assert!(decrypt_session_payload(s, None).is_err());
    }

    // Host B: CORRECT passphrase via AGX_E2EE_PASSPHRASE -> unlocked & redacted
    std::env::set_var("AGX_E2EE_PASSPHRASE", passphrase);
    let unlocked_env = load_remote_shared_sessions_from(&sync_dir, "host-b", &load_store());
    assert_eq!(unlocked_env.len(), 2);

    let remote_cc = unlocked_env.iter().find(|s| s.id == "cc-e2ee-1").unwrap();
    assert_eq!(remote_cc.status, "remote");
    assert_eq!(remote_cc.cwd, "/srv/secret-payments-repo");
    assert_eq!(remote_cc.model, "claude-opus-4-1");
    assert_eq!(
        remote_cc.summary,
        "Sensitive checkout billing summary marker"
    );
    assert_eq!(remote_cc.tags, vec!["secret-billing-tag"]);
    assert!(remote_cc.env_fingerprint.is_some());
    assert_eq!(
        remote_cc.lineage.as_ref().unwrap().root_session_id,
        "root-secret-lineage"
    );

    let dec_cc = String::from_utf8(decrypt_session_payload(remote_cc, None).unwrap()).unwrap();
    assert!(!dec_cc.contains(gh_secret));
    assert!(!dec_cc.contains(openai_secret));
    assert!(dec_cc.contains("[REDACTED:GITHUB_TOKEN:"));
    assert!(dec_cc.contains("[REDACTED:AI_API_KEY:"));
    assert!(dec_cc.contains("Confirmed billing webhook fix"));

    // Host B: Also verify key_file resolution when env var is unset
    std::env::remove_var("AGX_E2EE_PASSPHRASE");
    let key_file_path = home_b.join(".agx/e2ee.key");
    fs::write(&key_file_path, format!("  {passphrase}\n")).unwrap();
    let cfg_b_keyfile = AgxConfig {
        sync_backend: "local".into(),
        local_sync_dir: sync_dir.to_string_lossy().into_owned(),
        host_name: "host-b".into(),
        e2ee: E2eeConfig {
            enabled: true,
            key_file: key_file_path.to_string_lossy().into_owned(),
            passphrase_env: "AGX_E2EE_PASSPHRASE".into(),
        },
        ..Default::default()
    };
    save_config(&cfg_b_keyfile).unwrap();

    let unlocked_kf = load_remote_shared_sessions_from(&sync_dir, "host-b", &load_store());
    let remote_cx = unlocked_kf
        .iter()
        .find(|s| s.id == "rollout-cx-e2ee")
        .unwrap();
    assert_eq!(remote_cx.status, "remote");
    assert_eq!(remote_cx.cwd, "/srv/cloud-infra-secret");
    let dec_cx = String::from_utf8(decrypt_session_payload(remote_cx, None).unwrap()).unwrap();
    assert!(!dec_cx.contains(aws_secret));
    assert!(dec_cx.contains("[REDACTED:AWS_ACCESS_KEY:"));

    // Assert NO decrypted plaintext transcript was written into Host B's ~/.agx/ or native dirs
    let agx_entries: Vec<String> = fs::read_dir(agx_dir())
        .unwrap()
        .flatten()
        .map(|e| e.file_name().to_string_lossy().to_string())
        .collect();
    assert!(
        agx_entries
            .iter()
            .all(|f| f == "config.json" || f == "e2ee.key" || f == "e2ee_revisions.json"),
        "unexpected files written under Host B ~/.agx/: {:?}",
        agx_entries
    );
    for d in NATIVE_AGENT_DIRS {
        assert!(!home_b.join(d).exists());
    }

    assert_native_dirs_unmodified(&home_a, &before_native_a);
}

#[test]
fn test_turn_range_trimming_plaintext_and_e2ee_and_validation() {
    let _guard = ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let sb = EnvSandbox::new("turn_range");
    let home_a = sb.subdir("home_a");
    let home_b = sb.subdir("home_b");
    let sync_dir = sb.subdir("sync_dir");

    // 1. parse_turn_range valid & invalid formats
    assert_eq!(parse_turn_range("3..7").unwrap(), (3, 7));
    assert_eq!(parse_turn_range("3-7").unwrap(), (3, 7));
    assert_eq!(parse_turn_range("3..=7").unwrap(), (3, 7));
    assert_eq!(parse_turn_range("..5").unwrap(), (1, 5));
    assert_eq!(parse_turn_range("..=5").unwrap(), (1, 5));
    assert_eq!(parse_turn_range("3..").unwrap(), (3, usize::MAX));
    assert!(parse_turn_range("0..2").is_err());
    assert!(parse_turn_range("5..3").is_err());
    assert!(parse_turn_range("").is_err());

    // 2. Seed a 6-turn Claude Code session with unique markers per turn & secret in turn 3
    let cc_dir = home_a.join(".claude/projects/trim-demo");
    fs::create_dir_all(&cc_dir).unwrap();
    let secret_in_turn3 = "sk-ant-secretkeyvalue1234567890abcdef";
    let secret_outside_turn1 = "ghp_outsideTurnOne9999999999999999999";

    let lines = [
        serde_json::json!({"type": "user", "cwd": "/proj/trim-app", "message": {"role": "user", "model": "claude-sonnet-4", "content": format!("MARKER_TURN_1_EXCLUDED {secret_outside_turn1}")}}),
        serde_json::json!({"type": "assistant", "cwd": "/proj/trim-app", "message": {"role": "assistant", "model": "claude-sonnet-4", "content": "MARKER_TURN_2_INCLUDED setup plan"}}),
        serde_json::json!({"type": "user", "cwd": "/proj/trim-app", "message": {"role": "user", "model": "claude-sonnet-4", "content": format!("MARKER_TURN_3_INCLUDED token={secret_in_turn3}")}}),
        serde_json::json!({"type": "assistant", "cwd": "/proj/trim-app", "message": {"role": "assistant", "model": "claude-sonnet-4", "content": "MARKER_TURN_4_INCLUDED applied fix"}}),
        serde_json::json!({"type": "user", "cwd": "/proj/trim-app", "message": {"role": "user", "model": "claude-sonnet-4", "content": "MARKER_TURN_5_EXCLUDED follow-up"}}),
        serde_json::json!({"type": "assistant", "cwd": "/proj/trim-app", "message": {"role": "assistant", "model": "claude-sonnet-4", "content": "MARKER_TURN_6_EXCLUDED wrap-up"}}),
    ];
    let cc_jsonl = lines
        .iter()
        .map(|v| v.to_string())
        .collect::<Vec<_>>()
        .join("\n")
        + "\n";
    fs::write(cc_dir.join("cc-trim-6.jsonl"), cc_jsonl).unwrap();

    let before_native_a = snapshot_native_dirs(&home_a);

    std::env::set_var("HOME", &home_a);
    let mut cfg_a = AgxConfig {
        sync_backend: "local".into(),
        local_sync_dir: sync_dir.to_string_lossy().into_owned(),
        host_name: "host-a".into(),
        redact_secrets: true,
        e2ee: E2eeConfig {
            enabled: false,
            key_file: String::new(),
            passphrase_env: "AGX_E2EE_PASSPHRASE".into(),
        },
        ..Default::default()
    };
    save_config(&cfg_a).unwrap();

    let sess = discover_all_sessions("host-a", false, false)
        .into_iter()
        .find(|s| s.id == "cc-trim-6")
        .unwrap();

    // Out-of-bounds range must fail cleanly
    assert!(mark_session_shared_with_range(&sess, true, "host-a", Some([1, 99])).is_err());
    assert!(mark_session_shared_with_range(&sess, true, "host-a", Some([0, 3])).is_err());
    assert!(mark_session_shared_with_range(&sess, true, "host-a", Some([5, 3])).is_err());

    // 3. Share turns 2..=4 with E2EE OFF -> messages.canonical.json
    mark_session_shared_with_range(&sess, true, "host-a", Some([2, 4])).unwrap();
    let refreshed = discover_all_sessions("host-a", false, false);
    let rep_plain = sync_push(&cfg_a, &refreshed, false).unwrap();
    assert_eq!(rep_plain.pushed_count, 1);

    let staged_dir = sync_dir.join("hosts/host-a/sessions/claude-code__cc-trim-6");
    let canonical_path = staged_dir.join("messages.canonical.json");
    assert!(canonical_path.is_file());
    assert!(!staged_dir.join("messages.jsonl").exists());
    assert!(!staged_dir.join("messages.agxenc").exists());

    let canonical_raw = fs::read_to_string(&canonical_path).unwrap();
    assert!(!canonical_raw.contains("MARKER_TURN_1_EXCLUDED"));
    assert!(!canonical_raw.contains("MARKER_TURN_5_EXCLUDED"));
    assert!(!canonical_raw.contains("MARKER_TURN_6_EXCLUDED"));
    assert!(!canonical_raw.contains(secret_outside_turn1));
    assert!(!canonical_raw.contains(secret_in_turn3));
    assert!(canonical_raw.contains("[REDACTED:AI_API_KEY:"));

    let envelope: CanonicalMessagesEnvelope = serde_json::from_str(&canonical_raw).unwrap();
    assert_eq!(envelope.messages.len(), 3);
    assert_eq!(envelope.messages[0].turn, 2);
    assert_eq!(envelope.messages[1].turn, 3);
    assert_eq!(envelope.messages[2].turn, 4);
    assert!(envelope.messages[0].text.contains("MARKER_TURN_2_INCLUDED"));
    assert!(envelope.messages[1].text.contains("MARKER_TURN_3_INCLUDED"));
    assert!(envelope.messages[2].text.contains("MARKER_TURN_4_INCLUDED"));

    let meta_plain: SharedSessionMeta =
        serde_json::from_str(&fs::read_to_string(staged_dir.join("meta.json")).unwrap()).unwrap();
    assert!(!meta_plain.encrypted);
    assert_eq!(meta_plain.turn_range, Some([2, 4]));
    assert_eq!(meta_plain.messages_file, "messages.canonical.json");

    // 4. Enable E2EE (via key_file) and re-push same [2, 4] trimmed range -> messages.agxenc
    let key_file_a = home_a.join(".agx/team.key");
    fs::write(&key_file_a, "trim-e2ee-passphrase-99\n").unwrap();
    cfg_a.e2ee.enabled = true;
    cfg_a.e2ee.key_file = key_file_a.to_string_lossy().into_owned();
    save_config(&cfg_a).unwrap();

    let rep_enc = sync_push(&cfg_a, &refreshed, false).unwrap();
    assert_eq!(rep_enc.pushed_count, 1);
    assert!(staged_dir.join("messages.agxenc").is_file());
    assert!(
        !canonical_path.exists(),
        "stale plaintext messages.canonical.json must be removed when E2EE is enabled"
    );

    // Decrypt on Host B and verify turns 1, 5, 6 are excluded
    std::env::set_var("HOME", &home_b);
    let key_file_b = home_b.join(".agx/team.key");
    fs::create_dir_all(key_file_b.parent().unwrap()).unwrap();
    fs::write(&key_file_b, "trim-e2ee-passphrase-99\n").unwrap();
    let cfg_b = AgxConfig {
        sync_backend: "local".into(),
        local_sync_dir: sync_dir.to_string_lossy().into_owned(),
        host_name: "host-b".into(),
        e2ee: E2eeConfig {
            enabled: true,
            key_file: key_file_b.to_string_lossy().into_owned(),
            passphrase_env: "AGX_E2EE_PASSPHRASE".into(),
        },
        ..Default::default()
    };
    save_config(&cfg_b).unwrap();

    let remote_b = load_remote_shared_sessions_from(&sync_dir, "host-b", &load_store());
    assert_eq!(remote_b.len(), 1);
    assert_eq!(remote_b[0].status, "remote");
    let dec_bytes = decrypt_session_payload(&remote_b[0], None).unwrap();
    let dec_str = String::from_utf8(dec_bytes).unwrap();
    assert!(!dec_str.contains("MARKER_TURN_1_EXCLUDED"));
    assert!(!dec_str.contains("MARKER_TURN_5_EXCLUDED"));
    assert!(!dec_str.contains("MARKER_TURN_6_EXCLUDED"));
    assert!(!dec_str.contains(secret_in_turn3));
    assert!(dec_str.contains("[REDACTED:AI_API_KEY:"));
    let dec_env: CanonicalMessagesEnvelope = serde_json::from_str(&dec_str).unwrap();
    assert_eq!(dec_env.messages.len(), 3);
    assert_eq!(
        dec_env.messages.iter().map(|m| m.turn).collect::<Vec<_>>(),
        vec![2, 3, 4]
    );

    // 5. mark_session_shared (no range) resets shared_turn_range = None
    std::env::set_var("HOME", &home_a);
    mark_session_shared(&sess, true, "host-a").unwrap();
    let skey = store_key("host-a", &sess.agent, &sess.id, false);
    assert_eq!(load_store()[&skey].shared_turn_range, None);

    assert_native_dirs_unmodified(&home_a, &before_native_a);
}

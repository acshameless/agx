use crate::adapters::{heuristic_summary, parse_messages_for_session};
use crate::config::{load_config, s3_cache_dir, sanitize_host_id, sync_repo_dir, AgxConfig};
use crate::crypto::{
    decrypt_bytes, decrypt_json, encrypt_bytes, encrypt_json, resolve_passphrase,
    session_messages_aad, session_meta_aad, EncryptedEnvelope,
};
use crate::distill::distill_session_offline;
use crate::env_diff::collect_env_fingerprint;
use crate::model::{
    CanonicalMessage, CanonicalMessagesEnvelope, EnvFingerprint, Lineage, NormalizedMessage,
    Session, SyncState, CANONICAL_SCHEMA_VERSION,
};
use crate::redact::{redact_text, sanitize_session_content, RedactionStats};
use crate::s3::S3Client;
use crate::store::{load_store, load_store_checked, store_key, update_store, SummaryStore};
use anyhow::{anyhow, Context, Result};
use chrono::Utc;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

fn sha256_hex(bytes: &[u8]) -> String {
    let mut h = Sha256::new();
    h.update(bytes);
    let digest = h.finalize();
    let mut out = String::with_capacity(64);
    for b in digest {
        use std::fmt::Write;
        let _ = write!(&mut out, "{b:02x}");
    }
    out
}

fn e2ee_revisions_path() -> PathBuf {
    crate::config::agx_dir().join("e2ee_revisions.json")
}

fn load_persisted_e2ee_revisions() -> BTreeMap<String, u64> {
    fs::read_to_string(e2ee_revisions_path())
        .ok()
        .and_then(|raw| serde_json::from_str::<BTreeMap<String, u64>>(&raw).ok())
        .unwrap_or_default()
}

fn check_and_record_e2ee_revision(key: &str, rev: u64, store: &SummaryStore) -> bool {
    let store_seen = store.get(key).map(|c| c.sync_revision).unwrap_or(0);
    let mut disk_map = load_persisted_e2ee_revisions();
    let disk_seen = *disk_map.get(key).unwrap_or(&0);
    let high_water = store_seen.max(disk_seen);
    if rev == 0 {
        // Legacy v0.0.5 envelopes (rev=0) are only accepted if we have never observed rev > 0.
        return high_water == 0;
    }
    if rev < high_water {
        return false;
    }
    if rev > disk_seen {
        disk_map.insert(key.to_string(), rev);
        if let Ok(payload) = serde_json::to_string_pretty(&disk_map) {
            let _ = crate::store::atomic_write_bytes(&e2ee_revisions_path(), payload.as_bytes());
        }
    }
    true
}

/// Fail-closed symlink containment check: rejects any symlink along the path from `root` to `target`.
fn assert_no_symlink_escape(root: &Path, target: &Path) -> Result<()> {
    let mut cur = PathBuf::new();
    for comp in target.components() {
        cur.push(comp);
        if cur.starts_with(root) {
            if let Ok(meta) = fs::symlink_metadata(&cur) {
                if meta.file_type().is_symlink() {
                    return Err(anyhow!(
                        "Refusing to follow symlink inside sync directory: {}",
                        cur.display()
                    ));
                }
            }
        }
    }
    if root.exists() && target.exists() {
        let root_c = fs::canonicalize(root)?;
        let target_c = fs::canonicalize(target)?;
        if target_c != root_c && !target_c.starts_with(&root_c) {
            return Err(anyhow!(
                "Sync path {} escapes sync root {}",
                target.display(),
                root.display()
            ));
        }
    }
    Ok(())
}

fn redact_env_fingerprint(fp: &mut EnvFingerprint, stats: &mut RedactionStats) {
    fp.cwd_display = redact_text(&fp.cwd_display, stats);
    fp.git.branch = redact_text(&fp.git.branch, stats);
    fp.git.repo_anchor = redact_text(&fp.git.repo_anchor, stats);
    fp.git.repo_rel_cwd = redact_text(&fp.git.repo_rel_cwd, stats);
    fp.git.dirty_files = fp
        .git
        .dirty_files
        .iter()
        .map(|f| redact_text(f, stats))
        .collect();
    fp.mcp_servers = fp
        .mcp_servers
        .iter()
        .map(|(k, v)| {
            let mut safe_v = v.clone();
            safe_v.command = redact_text(&safe_v.command, stats);
            safe_v.env_keys = safe_v
                .env_keys
                .iter()
                .map(|ek| redact_text(ek, stats))
                .collect();
            (redact_text(k, stats), safe_v)
        })
        .collect();
}

fn redact_lineage(lin: &mut Lineage, stats: &mut RedactionStats) {
    lin.root_session_id = redact_text(&lin.root_session_id, stats);
    lin.origin_host = redact_text(&lin.origin_host, stats);
    lin.origin_agent = redact_text(&lin.origin_agent, stats);
    lin.branch = redact_text(&lin.branch, stats);
    lin.parent = lin.parent.as_ref().map(|v| redact_text(v, stats));
}

fn is_safe_slug(slug: &str) -> bool {
    !slug.is_empty()
        && slug != "."
        && slug != ".."
        && !slug.contains('/')
        && !slug.contains('\\')
        && !slug.contains('\0')
}

fn default_shared_schema_version() -> u32 {
    1
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SharedSessionMeta {
    #[serde(default = "default_shared_schema_version")]
    pub schema_version: u32,
    #[serde(default)]
    pub id: String,
    #[serde(default)]
    pub agent: String,
    #[serde(default)]
    pub host: String,
    #[serde(default)]
    pub raw_title: String,
    #[serde(default)]
    pub summary: String,
    #[serde(default)]
    pub tags: Vec<String>,
    #[serde(default)]
    pub cwd: String,
    #[serde(default)]
    pub model: String,
    #[serde(default)]
    pub updated_at: String,
    #[serde(default)]
    pub mtime: f64,
    #[serde(default)]
    pub messages_file: String,
    #[serde(default)]
    pub touched_files: Vec<String>,
    #[serde(default)]
    pub used_tools: Vec<String>,
    #[serde(default)]
    pub env_fingerprint: Option<EnvFingerprint>,
    #[serde(default)]
    pub lineage: Option<Lineage>,
    #[serde(default)]
    pub redaction: RedactionStats,
    #[serde(default)]
    pub turn_range: Option<[usize; 2]>,
    #[serde(default)]
    pub decisions: Vec<String>,
    #[serde(default)]
    pub lessons: Vec<String>,
    #[serde(default)]
    pub turn_summaries: Vec<String>,
    #[serde(default)]
    pub encrypted: bool,
    #[serde(default)]
    pub encrypted_meta: Option<EncryptedEnvelope>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct EncryptedMetaPayload {
    #[serde(default)]
    pub raw_title: String,
    #[serde(default)]
    pub summary: String,
    #[serde(default)]
    pub tags: Vec<String>,
    #[serde(default)]
    pub cwd: String,
    #[serde(default)]
    pub model: String,
    #[serde(default)]
    pub touched_files: Vec<String>,
    #[serde(default)]
    pub used_tools: Vec<String>,
    #[serde(default)]
    pub env_fingerprint: Option<EnvFingerprint>,
    #[serde(default)]
    pub lineage: Option<Lineage>,
    #[serde(default)]
    pub decisions: Vec<String>,
    #[serde(default)]
    pub lessons: Vec<String>,
    #[serde(default)]
    pub turn_summaries: Vec<String>,
    #[serde(default)]
    pub turn_range: Option<[usize; 2]>,
    #[serde(default)]
    pub payload_sha256: String,
    #[serde(default)]
    pub revision: u64,
}

#[derive(Debug, Clone, Default)]
pub struct PushReport {
    pub backend: String,
    pub pushed_count: usize,
    pub unshared_removed: usize,
    pub redacted_total: usize,
    pub omitted_blobs: usize,
    pub trimmed_outputs: usize,
    pub blocked: Vec<String>,
    pub branch: String,
    pub message: String,
}

#[derive(Debug, Clone, Default)]
pub struct SyncStatusInfo {
    pub backend: String,
    pub configured: bool,
    pub target: String,
    pub host_name: String,
    pub branch: String,
    pub auto_sync: bool,
    pub ready_locally: bool,
    pub shared_local: usize,
    pub remote_sessions: usize,
}

pub fn session_dir_slug(agent: &str, sid: &str) -> String {
    let is_safe_char = |c: char| c.is_ascii_alphanumeric() || c == '-' || c == '_' || c == '.';
    let clean = |s: &str| -> String {
        s.chars()
            .map(|c| if is_safe_char(c) { c } else { '_' })
            .collect()
    };
    let clean_agent = clean(agent);
    let clean_sid = clean(sid);
    if sid.chars().all(is_safe_char) {
        format!("{clean_agent}__{clean_sid}")
    } else {
        let h = &sha256_hex(sid.as_bytes())[..8];
        format!("{clean_agent}__{clean_sid}__{h}")
    }
}

/// Parse 1-based inclusive turn range specifications such as:
/// `"3..7"`, `"3-7"`, `"3..=7"`, `"..5"`, `"..=5"`, `"3.."`.
pub fn parse_turn_range(spec: &str) -> Result<(usize, usize)> {
    let s = spec.trim();
    if s.is_empty() {
        return Err(anyhow!("Turn range cannot be empty"));
    }

    let (start, end) = if let Some((lhs, rhs)) = s.split_once("..=") {
        let st = if lhs.trim().is_empty() {
            1usize
        } else {
            lhs.trim()
                .parse::<usize>()
                .with_context(|| format!("Invalid start turn in `{spec}`"))?
        };
        let en = rhs
            .trim()
            .parse::<usize>()
            .with_context(|| format!("Invalid end turn in `{spec}`"))?;
        (st, en)
    } else if let Some((lhs, rhs)) = s.split_once("..") {
        let st = if lhs.trim().is_empty() {
            1usize
        } else {
            lhs.trim()
                .parse::<usize>()
                .with_context(|| format!("Invalid start turn in `{spec}`"))?
        };
        let en = if rhs.trim().is_empty() {
            usize::MAX
        } else {
            rhs.trim()
                .parse::<usize>()
                .with_context(|| format!("Invalid end turn in `{spec}`"))?
        };
        (st, en)
    } else if let Some((lhs, rhs)) = s.split_once('-') {
        if lhs.trim().is_empty() || rhs.trim().is_empty() {
            return Err(anyhow!("Invalid turn range `{spec}`"));
        }
        let st = lhs
            .trim()
            .parse::<usize>()
            .with_context(|| format!("Invalid start turn in `{spec}`"))?;
        let en = rhs
            .trim()
            .parse::<usize>()
            .with_context(|| format!("Invalid end turn in `{spec}`"))?;
        (st, en)
    } else {
        return Err(anyhow!(
            "Invalid turn range `{spec}` (expected e.g. `3..7`, `3..=7`, `3-7`, `..5`, or `3..`)"
        ));
    };

    if start == 0 {
        return Err(anyhow!("Turn numbers are 1-based; start turn must be >= 1"));
    }
    if start > end {
        return Err(anyhow!(
            "Invalid turn range `{spec}`: start turn ({start}) > end turn ({end})"
        ));
    }
    Ok((start, end))
}

/// Slice messages to 1-based inclusive `[start, end]`.
pub fn slice_messages_by_turn_range(
    msgs: &[NormalizedMessage],
    range: Option<[usize; 2]>,
) -> Vec<NormalizedMessage> {
    let Some([start, end]) = range else {
        return msgs.to_vec();
    };
    if start == 0 || start > end || msgs.is_empty() {
        return Vec::new();
    }
    let start_idx = start - 1;
    if start_idx >= msgs.len() {
        return Vec::new();
    }
    let end_idx = end.min(msgs.len());
    msgs[start_idx..end_idx].to_vec()
}

fn build_canonical_envelope(
    msgs: &[NormalizedMessage],
    start_turn: usize,
) -> CanonicalMessagesEnvelope {
    CanonicalMessagesEnvelope {
        schema_version: CANONICAL_SCHEMA_VERSION.to_string(),
        messages: msgs
            .iter()
            .enumerate()
            .map(|(idx, m)| CanonicalMessage {
                turn: start_turn + idx,
                role: crate::schema::normalize_canonical_role(&m.role),
                mode: m.mode.clone(),
                text: m.text.clone(),
                tools: m.tools.clone(),
            })
            .collect(),
    }
}

fn atomic_write(path: &Path, content: &str) -> Result<()> {
    crate::store::atomic_write_bytes(path, content.as_bytes())
}

fn run_git(repo_dir: &Path, args: &[&str]) -> Result<String> {
    let output = Command::new("git")
        .env("GIT_TERMINAL_PROMPT", "0")
        .args(args)
        .current_dir(repo_dir)
        .output()
        .with_context(|| format!("failed to run git {:?}", args))?;
    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr).trim().to_string();
        let stdout = String::from_utf8_lossy(&output.stdout).trim().to_string();
        let msg = if !stderr.is_empty() { stderr } else { stdout };
        return Err(anyhow!("git {} failed: {}", args.join(" "), msg));
    }
    Ok(String::from_utf8_lossy(&output.stdout).trim().to_string())
}

fn ensure_git_identity(repo_dir: &Path, host_id: &str) {
    if run_git(repo_dir, &["config", "user.name"]).is_err() {
        let _ = run_git(
            repo_dir,
            &["config", "user.name", &format!("agx-{host_id}")],
        );
    }
    if run_git(repo_dir, &["config", "user.email"]).is_err() {
        let _ = run_git(
            repo_dir,
            &["config", "user.email", &format!("agx-{host_id}@localhost")],
        );
    }
}

fn write_root_policies(repo_dir: &Path) -> Result<()> {
    let root_gitignore = "\
# agx sync-repo root policy: source code, secrets & unshared local data are NEVER synced.
*
!/.gitignore
!/.gitattributes
!/README.md
!/hosts/
!/hosts/.gitignore
!/hosts/**

# Hard security & bloat blocks
.env
.env.*
*.key
*.pem
*.p12
*.db
*.sqlite
*.wal
*.shm
*.log
*.tmp
node_modules/
target/
";
    let gitattributes = "\
* text=auto eol=lf
*.json text eol=lf
*.jsonl text eol=lf
*.agxenc text eol=lf
*.md text eol=lf
";
    let hosts_dir = repo_dir.join("hosts");
    fs::create_dir_all(&hosts_dir)?;
    let hosts_gitignore = "\
# Only per-host metadata and explicitly allowlisted shared sessions are tracked.
*
!*/
!*/host.json
!*/.gitignore
!*/sessions/
!*/sessions/**
";
    let readme = "# agx Session Sync Repository\n\n\
Managed automatically by **agx**.\n\n\
- Each host owns its permanent branch `host/<host_id>` and only writes inside `hosts/<host_id>/`.\n\
- Only opt-in shared sessions are allowlisted in `hosts/<host_id>/.gitignore`.\n\
- Every session transcript passes Pre-Push secret redaction before leaving the host.\n";

    fs::write(repo_dir.join(".gitignore"), root_gitignore)?;
    fs::write(repo_dir.join(".gitattributes"), gitattributes)?;
    fs::write(hosts_dir.join(".gitignore"), hosts_gitignore)?;
    if !repo_dir.join("README.md").exists() {
        fs::write(repo_dir.join("README.md"), readme)?;
    }
    Ok(())
}

fn validate_git_repo_url(raw: &str) -> Result<&str> {
    let url = raw.trim();
    if url.is_empty() {
        return Err(anyhow!(
            "Git sync repository not configured. Run: agx config --repo <git-url> (or use --local-dir <path>)"
        ));
    }
    if url.starts_with('-')
        || url
            .chars()
            .any(|c| c.is_control() || c == '\n' || c == '\r')
    {
        return Err(anyhow!("Invalid Git repository URL: `{url}`"));
    }
    Ok(url)
}

fn validate_git_branch_name(raw: &str) -> Result<&str> {
    let branch = raw.trim();
    let branch = if branch.is_empty() { "main" } else { branch };
    if branch.starts_with('-')
        || branch.starts_with('/')
        || branch.ends_with('/')
        || branch.ends_with(".lock")
        || branch.contains("..")
        || branch.contains("@{")
        || branch.chars().any(|c| {
            c.is_whitespace()
                || c.is_control()
                || matches!(c, '~' | '^' | ':' | '?' | '*' | '[' | '\\')
        })
    {
        return Err(anyhow!("Invalid Git branch name: `{branch}`"));
    }
    Ok(branch)
}

fn is_allowed_messages_file(name: &str) -> bool {
    matches!(
        name,
        "messages.json" | "messages.jsonl" | "messages.canonical.json" | "messages.agxenc"
    )
}

fn ensure_sync_repo(cfg: &AgxConfig) -> Result<PathBuf> {
    let repo_url = validate_git_repo_url(&cfg.repo)?;
    let repo_dir = sync_repo_dir();
    if let Some(parent) = repo_dir.parent() {
        fs::create_dir_all(parent)?;
    }
    let default_branch = validate_git_branch_name(&cfg.default_branch)?;

    if !repo_dir.join(".git").exists() {
        let clone_out = Command::new("git")
            .env("GIT_TERMINAL_PROMPT", "0")
            .args(["clone", "--", repo_url, &repo_dir.to_string_lossy()])
            .output();
        match clone_out {
            Ok(out) if out.status.success() => {}
            Ok(out) => {
                let stderr = String::from_utf8_lossy(&out.stderr);
                let lower = stderr.to_ascii_lowercase();
                let is_empty_or_uninit = lower.contains("empty repository")
                    || lower.contains("not found")
                    || lower.contains("does not appear to be a git repository")
                    || lower.contains("repository not found");
                if is_empty_or_uninit {
                    fs::create_dir_all(&repo_dir)?;
                    run_git(&repo_dir, &["init", "-b", default_branch])?;
                    let _ = run_git(&repo_dir, &["remote", "remove", "origin"]);
                    run_git(&repo_dir, &["remote", "add", "--", "origin", repo_url])?;
                } else {
                    return Err(anyhow!(
                        "git clone failed for sync repo (refusing to silently create empty local repo): {}",
                        stderr.trim()
                    ));
                }
            }
            Err(e) => {
                return Err(anyhow!("Failed to execute git clone: {e}"));
            }
        }
    } else {
        let _ = run_git(&repo_dir, &["remote", "set-url", "--", "origin", repo_url]);
    }

    let host_id = sanitize_host_id(&cfg.host_name);
    ensure_git_identity(&repo_dir, &host_id);

    let has_head = run_git(&repo_dir, &["rev-parse", "--verify", "HEAD"]).is_ok();
    if !has_head {
        let _ = run_git(&repo_dir, &["checkout", "-B", default_branch]);
        write_root_policies(&repo_dir)?;
        run_git(&repo_dir, &["add", "-A"])?;
        run_git(
            &repo_dir,
            &["commit", "-m", "chore(agx): initialize sync-repo policies"],
        )?;
        let _ = run_git(&repo_dir, &["push", "-u", "origin", default_branch]);
    }
    Ok(repo_dir)
}

fn ensure_host_branch(repo_dir: &Path, cfg: &AgxConfig) -> Result<String> {
    let host_id = sanitize_host_id(&cfg.host_name);
    let host_branch = format!("host/{host_id}");
    let default_branch = validate_git_branch_name(&cfg.default_branch)?;

    let _ = run_git(repo_dir, &["fetch", "origin"]);

    let local_exists = run_git(
        repo_dir,
        &["show-ref", "--verify", &format!("refs/heads/{host_branch}")],
    )
    .is_ok();
    let remote_exists = run_git(
        repo_dir,
        &[
            "show-ref",
            "--verify",
            &format!("refs/remotes/origin/{host_branch}"),
        ],
    )
    .is_ok();

    if local_exists {
        run_git(repo_dir, &["checkout", &host_branch])?;
        if remote_exists {
            let _ = run_git(
                repo_dir,
                &["merge", "--ff-only", &format!("origin/{host_branch}")],
            );
        }
    } else if remote_exists {
        run_git(
            repo_dir,
            &[
                "checkout",
                "-b",
                &host_branch,
                &format!("origin/{host_branch}"),
            ],
        )?;
    } else {
        let start_ref = if run_git(
            repo_dir,
            &[
                "show-ref",
                "--verify",
                &format!("refs/remotes/origin/{default_branch}"),
            ],
        )
        .is_ok()
        {
            format!("origin/{default_branch}")
        } else {
            default_branch.to_string()
        };
        run_git(repo_dir, &["checkout", "-b", &host_branch, &start_ref])?;
    }
    Ok(host_branch)
}

/// Shared staging helper used by BOTH `local`, `s3`, and `git` repo sync.
/// Writes atomically under `<sync_root>/hosts/<host_id>/sessions/<agent>__<sid>/`
/// with optional turn-range trimming, Pre-Push secret redaction, and optional E2EE.
/// NEVER mutates native agent files.
struct StagedResult {
    allowed_slugs: BTreeSet<String>,
    pushed_keys: Vec<(String, f64, u64)>,
    failed_count: usize,
}

fn cleanup_stale_message_files(target_dir: &Path, keep_filename: &str) {
    for candidate in [
        "messages.json",
        "messages.jsonl",
        "messages.canonical.json",
        "messages.agxenc",
    ] {
        if candidate != keep_filename {
            let p = target_dir.join(candidate);
            if p.exists() {
                let _ = fs::remove_file(p);
            }
        }
    }
}

fn stage_shared_sessions(
    cfg: &AgxConfig,
    host_id: &str,
    sessions_dir: &Path,
    sessions: &[Session],
    dry_run: bool,
    report: &mut PushReport,
) -> Result<StagedResult> {
    let mut allowed_slugs = BTreeSet::new();
    let mut pushed_keys = Vec::new();
    let mut failed_count = 0usize;
    let store = load_store_checked()?;

    let shared_sessions: Vec<&Session> = sessions
        .iter()
        .filter(|s| !s.is_remote && s.shared)
        .collect();

    let e2ee_passphrase = if cfg.e2ee.enabled && !shared_sessions.is_empty() && !dry_run {
        Some(resolve_passphrase(&cfg.e2ee, None)?)
    } else {
        None
    };

    // Fail-closed: if summaries.json has any local `shared == true` session that is missing
    // from `sessions` (e.g., adapter discovery failure or stale TUI snapshot), protect its slug
    // and mark `failed_count` so prune NEVER deletes valid remote copies.
    let provided_local_keys: BTreeSet<String> = shared_sessions
        .iter()
        .map(|s| store_key(host_id, &s.agent, &s.id, false))
        .collect();
    for (k, entry) in &store {
        if !entry.shared {
            continue;
        }
        // Local store keys have format "<agent>:<sid>" (2 parts); remote keys have 3 parts.
        let parts: Vec<&str> = k.splitn(3, ':').collect();
        if parts.len() == 2 && !provided_local_keys.contains(k) {
            allowed_slugs.insert(session_dir_slug(parts[0], parts[1]));
            failed_count += 1;
        }
    }

    if !dry_run {
        let sync_root = sessions_dir
            .parent()
            .and_then(|p| p.parent())
            .and_then(|p| p.parent())
            .unwrap_or(sessions_dir);
        assert_no_symlink_escape(sync_root, sessions_dir)?;
        fs::create_dir_all(sessions_dir)?;
    }

    for s in shared_sessions {
        let slug = session_dir_slug(&s.agent, &s.id);
        let skey = store_key(host_id, &s.agent, &s.id, false);
        let cached = store.get(&skey);
        let turn_range = cached.and_then(|c| c.shared_turn_range);

        let is_json_or_jsonl_path = s
            .messages_path
            .as_deref()
            .and_then(|p| p.extension())
            .and_then(|e| e.to_str())
            .map(|e| e.eq_ignore_ascii_case("json") || e.eq_ignore_ascii_case("jsonl"))
            .unwrap_or(false);

        let (raw_bytes, is_jsonl, plain_msg_filename, parsed_msgs_opt) =
            if turn_range.is_some() || !is_json_or_jsonl_path {
                let all_msgs = parse_messages_for_session(s);
                if all_msgs.is_empty() {
                    failed_count += 1;
                    report.blocked.push(format!(
                        "{}:{} — transcript empty or unreadable (preserving existing remote copy)",
                        s.agent, s.id
                    ));
                    continue;
                }
                let (sliced, start_turn) = match turn_range {
                    Some([start, end]) => {
                        let sl = slice_messages_by_turn_range(&all_msgs, Some([start, end]));
                        if sl.is_empty() {
                            failed_count += 1;
                            report.blocked.push(format!(
                                "{}:{} — turn range {}..{} out of bounds (total {} turns)",
                                s.agent,
                                s.id,
                                start,
                                end,
                                all_msgs.len()
                            ));
                            continue;
                        }
                        (sl, start)
                    }
                    None => (all_msgs.clone(), 1usize),
                };
                let env = build_canonical_envelope(&sliced, start_turn);
                let json_str = serde_json::to_string_pretty(&env)? + "\n";
                (json_str, false, "messages.canonical.json", Some(sliced))
            } else {
                let Some(msg_path) = s.messages_path.as_deref() else {
                    failed_count += 1;
                    continue;
                };
                let Ok(raw_str) = fs::read_to_string(msg_path) else {
                    failed_count += 1;
                    report.blocked.push(format!(
                        "{}:{} — failed to read transcript file (preserving existing remote copy)",
                        s.agent, s.id
                    ));
                    continue;
                };
                let is_jl = msg_path
                    .extension()
                    .and_then(|e| e.to_str())
                    .map(|e| e.eq_ignore_ascii_case("jsonl"))
                    .unwrap_or(false);
                let fname = if is_jl {
                    "messages.jsonl"
                } else {
                    "messages.json"
                };
                (raw_str, is_jl, fname, None)
            };

        // Step 2: Pre-Push secret redaction ALWAYS runs BEFORE encryption (payload + metadata)
        let (sanitized, mut stats) =
            sanitize_session_content(&raw_bytes, is_jsonl, cfg.redact_secrets);
        if !stats.blocked.is_empty() {
            failed_count += 1;
            report
                .blocked
                .push(format!("{}:{} — {}", s.agent, s.id, stats.blocked));
            continue;
        }

        // When sharing a trimmed turn range, derive metadata ONLY from sliced messages so
        // out-of-range turns never leak through cached full-session summary/decisions/lessons/turns.
        let is_sliced = turn_range.is_some();
        let raw_title_src = if is_sliced {
            parsed_msgs_opt
                .as_deref()
                .and_then(|m| m.iter().find(|msg| !msg.text.trim().is_empty()))
                .map(|msg| {
                    msg.text
                        .lines()
                        .next()
                        .unwrap_or("")
                        .trim()
                        .chars()
                        .take(120)
                        .collect::<String>()
                })
                .unwrap_or_else(|| format!("{} (trimmed)", s.id))
        } else {
            s.raw_title.clone()
        };
        let sliced_distill = if is_sliced {
            let mut sliced_sess = s.clone();
            sliced_sess.raw_title = raw_title_src.clone();
            sliced_sess.summary.clear();
            sliced_sess.touched_files.clear();
            parsed_msgs_opt
                .as_deref()
                .map(|m| distill_session_offline(&sliced_sess, m))
        } else {
            None
        };
        let summary_raw = if let Some(ref d) = sliced_distill {
            if !d.summary.is_empty() {
                d.summary.clone()
            } else {
                raw_title_src.clone()
            }
        } else if !s.summary.is_empty() {
            s.summary.clone()
        } else if let Some(c) = cached.filter(|c| !c.summary.is_empty()) {
            c.summary.clone()
        } else {
            let msgs = parsed_msgs_opt
                .clone()
                .unwrap_or_else(|| parse_messages_for_session(s));
            heuristic_summary(s, &msgs)
        };
        let decisions_raw: Vec<String> = if let Some(ref d) = sliced_distill {
            d.decisions.clone()
        } else {
            cached.map(|c| c.decisions.clone()).unwrap_or_default()
        };
        let lessons_raw: Vec<String> = if let Some(ref d) = sliced_distill {
            d.lessons.clone()
        } else {
            cached.map(|c| c.lessons.clone()).unwrap_or_default()
        };
        let turn_summaries_raw: Vec<String> = if let Some(ref d) = sliced_distill {
            d.turn_summaries.clone()
        } else {
            cached.map(|c| c.turn_summaries.clone()).unwrap_or_default()
        };
        let touched_files_raw: Vec<String> = if is_sliced {
            Vec::new()
        } else {
            s.touched_files.clone()
        };
        let used_tools_raw: Vec<String> = if is_sliced {
            let mut set = BTreeSet::new();
            if let Some(ref ms) = parsed_msgs_opt {
                for m in ms {
                    for t in &m.tools {
                        set.insert(t.clone());
                    }
                }
            }
            set.into_iter().collect()
        } else {
            s.used_tools.clone()
        };

        let redact_opt = |v: &str, st: &mut RedactionStats| -> String {
            if cfg.redact_secrets {
                redact_text(v, st)
            } else {
                v.to_string()
            }
        };

        let raw_title_out = redact_opt(&raw_title_src, &mut stats);
        let summary_text = redact_opt(&summary_raw, &mut stats);
        let decisions: Vec<String> = decisions_raw
            .iter()
            .map(|d| redact_opt(d, &mut stats))
            .collect();
        let lessons: Vec<String> = lessons_raw
            .iter()
            .map(|l| redact_opt(l, &mut stats))
            .collect();
        let turn_summaries: Vec<String> = turn_summaries_raw
            .iter()
            .map(|t| redact_opt(t, &mut stats))
            .collect();
        let tags_out: Vec<String> = s.tags.iter().map(|t| redact_opt(t, &mut stats)).collect();
        let cwd_out = redact_opt(&s.cwd, &mut stats);
        let model_out = redact_opt(&s.model, &mut stats);
        let touched_files_out: Vec<String> = touched_files_raw
            .iter()
            .map(|f| redact_opt(f, &mut stats))
            .collect();
        let used_tools_out: Vec<String> = used_tools_raw
            .iter()
            .map(|t| redact_opt(t, &mut stats))
            .collect();
        let mut lineage_out = s.lineage.clone();
        if cfg.redact_secrets {
            if let Some(ref mut lin) = lineage_out {
                redact_lineage(lin, &mut stats);
            }
        }

        report.redacted_total += stats.redacted;
        report.omitted_blobs += stats.omitted_blobs;
        report.trimmed_outputs += stats.trimmed_outputs;
        allowed_slugs.insert(slug.clone());

        if dry_run {
            report.pushed_count += 1;
            continue;
        }

        let target_dir = sessions_dir.join(&slug);
        assert_no_symlink_escape(sessions_dir, &target_dir)?;
        fs::create_dir_all(&target_dir)?;

        let mut fp = s
            .env_fingerprint
            .clone()
            .unwrap_or_else(|| collect_env_fingerprint(host_id, &s.agent, &s.cwd));
        if cfg.redact_secrets {
            redact_env_fingerprint(&mut fp, &mut stats);
        }

        let next_rev = cached
            .map(|c| c.sync_revision)
            .unwrap_or(0)
            .saturating_add(1);

        // Step 3: Write encrypted (.agxenc + encrypted_meta) or plaintext using the SAME sanitized metadata DTO
        let meta = if let Some(passphrase) = e2ee_passphrase.as_deref() {
            let msg_aad = session_messages_aad(host_id, &s.agent, &s.id);
            let meta_aad = session_meta_aad(host_id, &s.agent, &s.id);
            let payload_env = encrypt_bytes(sanitized.as_bytes(), passphrase, &msg_aad)?;
            let enc_json = serde_json::to_string_pretty(&payload_env)? + "\n";
            let payload_sha256 = sha256_hex(enc_json.as_bytes());
            atomic_write(&target_dir.join("messages.agxenc"), &enc_json)?;
            cleanup_stale_message_files(&target_dir, "messages.agxenc");

            let meta_payload = EncryptedMetaPayload {
                raw_title: raw_title_out,
                summary: summary_text,
                tags: tags_out,
                cwd: cwd_out,
                model: model_out,
                touched_files: touched_files_out,
                used_tools: used_tools_out,
                env_fingerprint: Some(fp),
                lineage: lineage_out,
                decisions,
                lessons,
                turn_summaries,
                turn_range,
                payload_sha256,
                revision: next_rev,
            };
            let encrypted_meta = encrypt_json(&meta_payload, passphrase, &meta_aad)?;

            SharedSessionMeta {
                schema_version: 1,
                id: s.id.clone(),
                agent: s.agent.clone(),
                host: host_id.to_string(),
                raw_title: String::new(),
                summary: String::new(),
                tags: Vec::new(),
                cwd: String::new(),
                model: String::new(),
                updated_at: s.updated_at.clone(),
                mtime: s.mtime,
                messages_file: "messages.agxenc".to_string(),
                touched_files: Vec::new(),
                used_tools: Vec::new(),
                env_fingerprint: None,
                lineage: None,
                redaction: stats,
                turn_range: None,
                decisions: Vec::new(),
                lessons: Vec::new(),
                turn_summaries: Vec::new(),
                encrypted: true,
                encrypted_meta: Some(encrypted_meta),
            }
        } else {
            atomic_write(&target_dir.join(plain_msg_filename), &sanitized)?;
            cleanup_stale_message_files(&target_dir, plain_msg_filename);

            SharedSessionMeta {
                schema_version: 1,
                id: s.id.clone(),
                agent: s.agent.clone(),
                host: host_id.to_string(),
                raw_title: raw_title_out,
                summary: summary_text,
                tags: tags_out,
                cwd: cwd_out,
                model: model_out,
                updated_at: s.updated_at.clone(),
                mtime: s.mtime,
                messages_file: plain_msg_filename.to_string(),
                touched_files: touched_files_out,
                used_tools: used_tools_out,
                env_fingerprint: Some(fp),
                lineage: lineage_out,
                redaction: stats,
                turn_range,
                decisions,
                lessons,
                turn_summaries,
                encrypted: false,
                encrypted_meta: None,
            }
        };

        atomic_write(
            &target_dir.join("meta.json"),
            &(serde_json::to_string_pretty(&meta)? + "\n"),
        )?;

        report.pushed_count += 1;
        pushed_keys.push((skey, s.mtime, next_rev));
    }

    Ok(StagedResult {
        allowed_slugs,
        pushed_keys,
        failed_count,
    })
}

fn record_synced_mtimes(pushed_keys: Vec<(String, f64, u64)>, encrypted: bool) {
    let _ = update_store(|store| {
        for (k, mtime, rev) in pushed_keys {
            if let Some(entry) = store.get_mut(&k) {
                entry.synced_mtime = mtime;
                entry.encrypted = encrypted;
                if rev > entry.sync_revision {
                    entry.sync_revision = rev;
                }
            }
        }
    });
}

/// Mark or unmark a local session as opt-in shared in `~/.agx/summaries.json`.
/// Resets `shared_turn_range` to `None` (use `mark_session_shared_with_range` for trimmed sharing).
pub fn mark_session_shared(session: &Session, shared: bool, host_id: &str) -> Result<()> {
    mark_session_shared_with_range(session, shared, host_id, None)
}

/// Mark or unmark a local session as opt-in shared with an optional 1-based inclusive `[start, end]` turn range.
pub fn mark_session_shared_with_range(
    session: &Session,
    shared: bool,
    host_id: &str,
    turn_range: Option<[usize; 2]>,
) -> Result<()> {
    if session.is_remote {
        return Err(anyhow!("Cannot toggle share flag on a remote session"));
    }

    let validated_range = if shared {
        match turn_range {
            Some([start, end]) => {
                let msgs = parse_messages_for_session(session);
                let total = msgs.len();
                if total == 0 {
                    return Err(anyhow!(
                        "Cannot share turn range {}..{}: session has 0 parsed messages",
                        start,
                        end
                    ));
                }
                let effective_end = if end == usize::MAX { total } else { end };
                if start == 0 || start > total || effective_end < start || effective_end > total {
                    return Err(anyhow!(
                        "Turn range {}..{} out of bounds (session has {} turns)",
                        start,
                        end,
                        total
                    ));
                }
                Some([start, effective_end])
            }
            None => None,
        }
    } else {
        None
    };

    let key = store_key(host_id, &session.agent, &session.id, false);
    update_store(|store| {
        let entry = store.entry(key).or_default();
        entry.shared = shared;
        entry.shared_turn_range = validated_range;
        entry.cwd = session.cwd.clone();
        entry.mtime = session.mtime;
        if entry.summary.is_empty() && !session.summary.is_empty() {
            entry.summary = session.summary.clone();
        }
        if entry.tags.is_empty() && !session.tags.is_empty() {
            entry.tags = session.tags.clone();
        }
        entry.updated_at = Utc::now().to_rfc3339();
    })
}

/// Read an encrypted `.agxenc` session payload and decrypt it strictly in memory.
/// Never writes decrypted plaintext to disk.
pub fn decrypt_session_payload(session: &Session, key_override: Option<&str>) -> Result<Vec<u8>> {
    let path = session
        .messages_path
        .as_deref()
        .ok_or_else(|| anyhow!("Session {} has no messages_path", session.id))?;
    let raw = fs::read(path)
        .with_context(|| format!("Failed to read encrypted payload {}", path.display()))?;
    let env: EncryptedEnvelope = serde_json::from_slice(&raw)
        .with_context(|| format!("Invalid encrypted envelope in {}", path.display()))?;
    let cfg = load_config();
    let passphrase = resolve_passphrase(&cfg.e2ee, key_override)?;
    let expected_aad = session_messages_aad(&session.host, &session.agent, &session.id);
    decrypt_bytes(&env, &passphrase, &expected_aad)
}

/// Pull latest shared sessions from the configured backend (`local`, `s3`, or `git`).
pub fn sync_pull(cfg: &AgxConfig) -> Result<String> {
    let _lock = crate::store::acquire_advisory_lock(
        &crate::config::agx_dir().join("sync.lock"),
        std::time::Duration::from_secs(120),
        std::time::Duration::from_secs(30),
    )?;
    if cfg.is_local_backend() {
        return sync_pull_local(cfg);
    }
    if cfg.is_s3_backend() {
        return sync_pull_s3(cfg);
    }
    let repo_dir = ensure_sync_repo(cfg)?;
    let default_branch = validate_git_branch_name(&cfg.default_branch)?;
    let _ = run_git(&repo_dir, &["fetch", "--all", "--prune"]);
    let remote_main = format!("origin/{default_branch}");
    if run_git(
        &repo_dir,
        &[
            "show-ref",
            "--verify",
            &format!("refs/remotes/{remote_main}"),
        ],
    )
    .is_ok()
    {
        run_git(&repo_dir, &["checkout", "-B", default_branch, &remote_main])?;
    } else {
        let _ = run_git(&repo_dir, &["checkout", default_branch]);
    }
    let host_id = sanitize_host_id(&cfg.host_name);
    let remote_count = load_remote_shared_sessions_from(&repo_dir, &host_id, &load_store()).len();
    Ok(format!(
        "[git] Pulled {default_branch} ({remote_count} remote shared session(s) available)"
    ))
}

fn sync_pull_local(cfg: &AgxConfig) -> Result<String> {
    if cfg.local_sync_dir.trim().is_empty() {
        return Err(anyhow!(
            "Local sync directory not configured. Run: agx config --local-dir <path>"
        ));
    }
    let root = cfg.active_sync_root();
    fs::create_dir_all(root.join("hosts"))?;
    let host_id = sanitize_host_id(&cfg.host_name);
    let remote_count = load_remote_shared_sessions_from(&root, &host_id, &load_store()).len();
    Ok(format!(
        "[local] Refreshed {} ({remote_count} remote shared session(s) available)",
        root.display()
    ))
}

fn sync_pull_s3(cfg: &AgxConfig) -> Result<String> {
    let client = S3Client::from_config(cfg)?;
    let cache_root = s3_cache_dir();
    let hosts_root = cache_root.join("hosts");
    fs::create_dir_all(&hosts_root)?;

    let cur_host = sanitize_host_id(&cfg.host_name);
    let keys = client.list_objects("hosts/")?;
    let mut remote_keys_set: BTreeSet<String> = BTreeSet::new();

    for full_key in &keys {
        let Some(rel) = client.strip_prefix(full_key) else {
            continue;
        };
        let Some(after_hosts) = rel.strip_prefix("hosts/") else {
            continue;
        };
        if after_hosts.contains('\\') || after_hosts.contains('\0') {
            continue;
        }
        let parts: Vec<&str> = after_hosts.split('/').collect();
        if parts.is_empty() || parts[0].is_empty() {
            continue;
        }
        if sanitize_host_id(parts[0]) == cur_host {
            continue;
        }
        if parts
            .iter()
            .any(|p| *p == ".." || *p == "." || p.is_empty())
        {
            continue;
        }
        remote_keys_set.insert(rel.to_string());
        let bytes = client.get_object(full_key)?;
        let local_path = cache_root.join(rel);
        crate::store::atomic_write_bytes(&local_path, &bytes)?;
    }

    // Prune stale cached remote session directories and obsolete message files (e.g. plaintext after E2EE switch)
    if let Ok(host_entries) = fs::read_dir(&hosts_root) {
        for h_entry in host_entries.flatten() {
            let h_name = h_entry.file_name().to_string_lossy().to_string();
            if sanitize_host_id(&h_name) == cur_host {
                continue;
            }
            let s_dir = h_entry.path().join("sessions");
            if let Ok(s_entries) = fs::read_dir(&s_dir) {
                for s_entry in s_entries.flatten() {
                    let slug = s_entry.file_name().to_string_lossy().to_string();
                    let meta_rel = format!("hosts/{h_name}/sessions/{slug}/meta.json");
                    if !remote_keys_set.contains(&meta_rel) {
                        let _ = fs::remove_dir_all(s_entry.path());
                    } else if let Ok(f_entries) = fs::read_dir(s_entry.path()) {
                        for fe in f_entries.flatten() {
                            let fname = fe.file_name().to_string_lossy().to_string();
                            let file_rel = format!("hosts/{h_name}/sessions/{slug}/{fname}");
                            if !remote_keys_set.contains(&file_rel) {
                                let _ = fs::remove_file(fe.path());
                            }
                        }
                    }
                }
            }
        }
    }

    let remote_count =
        load_remote_shared_sessions_from(&cache_root, &cur_host, &load_store()).len();
    Ok(format!(
        "[s3] Pulled s3://{}/{} ({remote_count} remote shared session(s) available)",
        client.bucket, client.prefix
    ))
}

/// Push opt-in shared sessions with Pre-Push secret redaction (and optional turn-trim / E2EE) to the active backend.
pub fn sync_push(cfg: &AgxConfig, sessions: &[Session], dry_run: bool) -> Result<PushReport> {
    let _lock = crate::store::acquire_advisory_lock(
        &crate::config::agx_dir().join("sync.lock"),
        std::time::Duration::from_secs(120),
        std::time::Duration::from_secs(30),
    )?;
    if cfg.is_local_backend() {
        return sync_push_local(cfg, sessions, dry_run);
    }
    if cfg.is_s3_backend() {
        return sync_push_s3(cfg, sessions, dry_run);
    }
    sync_push_git(cfg, sessions, dry_run)
}

fn sync_push_s3(cfg: &AgxConfig, sessions: &[Session], dry_run: bool) -> Result<PushReport> {
    let client = S3Client::from_config(cfg)?;
    let host_id = sanitize_host_id(&cfg.host_name);
    let cache_root = s3_cache_dir();
    let host_dir = cache_root.join("hosts").join(&host_id);
    let sessions_dir = host_dir.join("sessions");

    let mut report = PushReport {
        backend: "s3".into(),
        branch: format!("s3://{}/{}hosts/{host_id}", client.bucket, client.prefix),
        ..Default::default()
    };

    let staged =
        stage_shared_sessions(cfg, &host_id, &sessions_dir, sessions, dry_run, &mut report)?;

    if dry_run {
        report.message = format!(
            "[s3 dry-run] Would upload {} shared session(s) to {} (redacted {} secret(s), omitted {} blob(s))",
            report.pushed_count, report.branch, report.redacted_total, report.omitted_blobs
        );
        return Ok(report);
    }

    // Upload every staged shared session file (`messages.*` BEFORE `meta.json` so readers never see dangling metadata)
    let mut uploaded_keys: BTreeSet<String> = BTreeSet::new();
    for slug in &staged.allowed_slugs {
        let local_slug_dir = sessions_dir.join(slug);
        let entries = fs::read_dir(&local_slug_dir).with_context(|| {
            format!(
                "Failed to read staged session directory {}",
                local_slug_dir.display()
            )
        })?;
        let mut files: Vec<(String, PathBuf)> = entries
            .flatten()
            .filter_map(|entry| {
                let p = entry.path();
                if !p.is_file() {
                    return None;
                }
                let fname = entry.file_name().to_string_lossy().to_string();
                if fname != "meta.json" && !is_allowed_messages_file(&fname) {
                    return None;
                }
                Some((fname, p))
            })
            .collect();
        files.sort_by_key(|(fname, _)| if fname == "meta.json" { 1u8 } else { 0u8 });
        for (fname, p) in files {
            let rel_key = format!("hosts/{host_id}/sessions/{slug}/{fname}");
            let full_key = client.full_key(&rel_key);
            let ct = if fname.ends_with(".jsonl") {
                "application/x-ndjson"
            } else {
                "application/json"
            };
            let data = fs::read(&p)?;
            client.put_object(&full_key, &data, ct)?;
            uploaded_keys.insert(full_key);
        }
    }

    // Fail-closed: only prune remote objects when ALL shared sessions staged cleanly
    if staged.failed_count == 0 {
        let existing_keys = client.list_objects(&format!("hosts/{host_id}/sessions/"))?;
        let mut removed_slugs: BTreeSet<String> = BTreeSet::new();
        let prefix_rel = format!("hosts/{host_id}/sessions/");
        for full_key in existing_keys {
            if uploaded_keys.contains(&full_key) {
                continue;
            }
            if let Some(rel) = client.strip_prefix(&full_key) {
                if let Some(rest) = rel.strip_prefix(&prefix_rel) {
                    let parts: Vec<&str> = rest.split('/').collect();
                    if parts.is_empty()
                        || parts
                            .iter()
                            .any(|p| *p == ".." || *p == "." || p.is_empty())
                    {
                        continue;
                    }
                    let slug = parts[0];
                    if is_safe_slug(slug) {
                        client.delete_object(&full_key)?;
                        if !staged.allowed_slugs.contains(slug) {
                            removed_slugs.insert(slug.to_string());
                        }
                    }
                }
            }
        }
        for slug in &removed_slugs {
            if is_safe_slug(slug) {
                let _ = fs::remove_dir_all(sessions_dir.join(slug));
            }
        }
        report.unshared_removed = removed_slugs.len();
    }

    // Upload host.json manifest
    let host_meta = serde_json::json!({
        "host_id": host_id,
        "backend": "s3",
        "os": std::env::consts::OS,
        "arch": std::env::consts::ARCH,
        "shared_count": staged.allowed_slugs.len(),
        "updated_at": Utc::now().to_rfc3339(),
    });
    let host_json_str = serde_json::to_string_pretty(&host_meta)? + "\n";
    atomic_write(&host_dir.join("host.json"), &host_json_str)?;
    let host_key = client.full_key(&format!("hosts/{host_id}/host.json"));
    client.put_object(&host_key, host_json_str.as_bytes(), "application/json")?;

    record_synced_mtimes(staged.pushed_keys, cfg.e2ee.enabled);

    report.message = format!(
        "[s3] Uploaded {} session(s) to {} ({} removed, redacted {} secret(s), omitted {} blob(s))",
        report.pushed_count,
        report.branch,
        report.unshared_removed,
        report.redacted_total,
        report.omitted_blobs
    );
    Ok(report)
}

fn sync_push_local(cfg: &AgxConfig, sessions: &[Session], dry_run: bool) -> Result<PushReport> {
    if cfg.local_sync_dir.trim().is_empty() {
        return Err(anyhow!(
            "Local sync directory not configured. Run: agx config --local-dir <path>"
        ));
    }
    let root = cfg.active_sync_root();
    let host_id = sanitize_host_id(&cfg.host_name);
    let host_dir = root.join("hosts").join(&host_id);
    let sessions_dir = host_dir.join("sessions");

    let mut report = PushReport {
        backend: "local".into(),
        branch: format!("local:hosts/{host_id}"),
        ..Default::default()
    };

    let staged =
        stage_shared_sessions(cfg, &host_id, &sessions_dir, sessions, dry_run, &mut report)?;

    if dry_run {
        report.message = format!(
            "[local dry-run] Would sync {} shared session(s) to {} (redacted {} secret(s), omitted {} blob(s))",
            report.pushed_count,
            host_dir.display(),
            report.redacted_total,
            report.omitted_blobs
        );
        return Ok(report);
    }

    // Fail-closed: only prune previously synced sessions when ALL shared sessions staged cleanly
    if staged.failed_count == 0 {
        if let Ok(entries) = fs::read_dir(&sessions_dir) {
            for entry in entries.flatten() {
                let p = entry.path();
                if !p.is_dir() {
                    continue;
                }
                let slug = entry.file_name().to_string_lossy().to_string();
                if !staged.allowed_slugs.contains(&slug) {
                    let _ = fs::remove_dir_all(&p);
                    report.unshared_removed += 1;
                }
            }
        }
    }

    let host_meta = serde_json::json!({
        "host_id": host_id,
        "backend": "local",
        "os": std::env::consts::OS,
        "arch": std::env::consts::ARCH,
        "shared_count": staged.allowed_slugs.len(),
        "updated_at": Utc::now().to_rfc3339(),
    });
    atomic_write(
        &host_dir.join("host.json"),
        &(serde_json::to_string_pretty(&host_meta)? + "\n"),
    )?;

    record_synced_mtimes(staged.pushed_keys, cfg.e2ee.enabled);

    report.message = format!(
        "[local] Synced {} session(s) to {} ({} removed, redacted {} secret(s), omitted {} blob(s))",
        report.pushed_count,
        host_dir.display(),
        report.unshared_removed,
        report.redacted_total,
        report.omitted_blobs
    );
    Ok(report)
}

fn sync_push_git(cfg: &AgxConfig, sessions: &[Session], dry_run: bool) -> Result<PushReport> {
    let repo_dir = ensure_sync_repo(cfg)?;
    let host_id = sanitize_host_id(&cfg.host_name);
    let default_branch = validate_git_branch_name(&cfg.default_branch)?;
    let host_branch = ensure_host_branch(&repo_dir, cfg)?;

    let host_dir = repo_dir.join("hosts").join(&host_id);
    let sessions_dir = host_dir.join("sessions");

    let mut report = PushReport {
        backend: "git".into(),
        branch: host_branch.clone(),
        ..Default::default()
    };

    let staged =
        stage_shared_sessions(cfg, &host_id, &sessions_dir, sessions, dry_run, &mut report)?;

    if dry_run {
        report.message = format!(
            "[git dry-run] Would push {} shared session(s) on {} (redacted {} secret(s), omitted {} blob(s))",
            report.pushed_count, host_branch, report.redacted_total, report.omitted_blobs
        );
        return Ok(report);
    }

    // Fail-closed: only prune previously staged sessions when ALL shared sessions staged cleanly
    if staged.failed_count == 0 {
        if let Ok(entries) = fs::read_dir(&sessions_dir) {
            for entry in entries.flatten() {
                let p = entry.path();
                if !p.is_dir() {
                    continue;
                }
                let slug = entry.file_name().to_string_lossy().to_string();
                if !staged.allowed_slugs.contains(&slug) {
                    let rel = format!("hosts/{host_id}/sessions/{slug}");
                    let _ = run_git(
                        &repo_dir,
                        &["rm", "-r", "--cached", "--ignore-unmatch", &rel],
                    );
                    let _ = fs::remove_dir_all(&p);
                    report.unshared_removed += 1;
                }
            }
        }
    }

    let mut host_gi = String::from(
        "# Auto-generated by agx. Only explicitly shared sessions are allowlisted.\n\
         sessions/*\n",
    );
    for slug in &staged.allowed_slugs {
        host_gi.push_str(&format!("!sessions/{slug}/\n!sessions/{slug}/**\n"));
    }
    atomic_write(&host_dir.join(".gitignore"), &host_gi)?;

    let host_meta = serde_json::json!({
        "host_id": host_id,
        "backend": "git",
        "os": std::env::consts::OS,
        "arch": std::env::consts::ARCH,
        "branch": host_branch,
        "shared_count": staged.allowed_slugs.len(),
        "updated_at": Utc::now().to_rfc3339(),
    });
    atomic_write(
        &host_dir.join("host.json"),
        &(serde_json::to_string_pretty(&host_meta)? + "\n"),
    )?;

    let host_rel = format!("hosts/{host_id}");
    run_git(&repo_dir, &["add", "-A", &host_rel])?;

    let status_out = run_git(&repo_dir, &["status", "--porcelain", &host_rel])?;
    if !status_out.is_empty() {
        let commit_msg = format!(
            "sync({host_id}): {} shared session(s), {} removed",
            report.pushed_count, report.unshared_removed
        );
        run_git(&repo_dir, &["commit", "-m", &commit_msg])?;
    }

    // 1) Always push permanent host branch `host/<host_id>` (NEVER deleted!)
    run_git(&repo_dir, &["push", "-u", "origin", &host_branch])?;

    // 2) Merge `--no-ff` into `main` with 3x retry on concurrent remote push
    let mut merged = false;
    let mut last_err = String::new();
    for _attempt in 0..3 {
        let _ = run_git(&repo_dir, &["fetch", "origin", default_branch]);
        let remote_main = format!("origin/{default_branch}");
        if run_git(
            &repo_dir,
            &[
                "show-ref",
                "--verify",
                &format!("refs/remotes/{remote_main}"),
            ],
        )
        .is_ok()
        {
            run_git(&repo_dir, &["checkout", "-B", default_branch, &remote_main])?;
        } else {
            run_git(&repo_dir, &["checkout", "-B", default_branch])?;
        }
        let merge_msg = format!("merge({host_id}): sync from {host_branch}");
        if let Err(e) = run_git(
            &repo_dir,
            &["merge", "--no-ff", "-m", &merge_msg, &host_branch],
        ) {
            let _ = run_git(&repo_dir, &["merge", "--abort"]);
            last_err = e.to_string();
            continue;
        }
        match run_git(&repo_dir, &["push", "origin", default_branch]) {
            Ok(_) => {
                merged = true;
                break;
            }
            Err(e) => {
                last_err = e.to_string();
            }
        }
    }

    if !merged {
        let _ = run_git(&repo_dir, &["checkout", &host_branch]);
        return Err(anyhow!(
            "Pushed permanent branch {host_branch}, but failed to merge into {default_branch}: {last_err}"
        ));
    }

    record_synced_mtimes(staged.pushed_keys, cfg.e2ee.enabled);

    report.message = format!(
        "[git] Pushed {} session(s) via {} -> {} (redacted {} secret(s), omitted {} blob(s))",
        report.pushed_count,
        host_branch,
        default_branch,
        report.redacted_total,
        report.omitted_blobs
    );
    Ok(report)
}

/// Discover shared sessions from OTHER hosts in the active sync root (`local` folder or `git` repo).
pub fn load_remote_shared_sessions(current_host: &str, store: &SummaryStore) -> Vec<Session> {
    let cfg = load_config();
    load_remote_shared_sessions_from(&cfg.active_sync_root(), current_host, store)
}

pub fn load_remote_shared_sessions_from(
    sync_root: &Path,
    current_host: &str,
    store: &SummaryStore,
) -> Vec<Session> {
    let mut out = Vec::new();
    let hosts_root = sync_root.join("hosts");
    if !hosts_root.is_dir() {
        return out;
    }
    let cur_clean = sanitize_host_id(current_host);
    let cfg = load_config();
    let mut cached_passphrase: Option<Option<String>> = None;

    let Ok(host_entries) = fs::read_dir(&hosts_root) else {
        return out;
    };
    for h_entry in host_entries.flatten() {
        let h_path = h_entry.path();
        if !h_path.is_dir() {
            continue;
        }
        let host_name = h_entry.file_name().to_string_lossy().to_string();
        if sanitize_host_id(&host_name) == cur_clean {
            continue;
        }
        let s_root = h_path.join("sessions");
        let Ok(s_entries) = fs::read_dir(&s_root) else {
            continue;
        };
        for s_entry in s_entries.flatten() {
            let s_dir = s_entry.path();
            let meta_path = s_dir.join("meta.json");
            let Ok(raw_meta) = fs::read_to_string(&meta_path) else {
                continue;
            };
            let Ok(meta) = serde_json::from_str::<SharedSessionMeta>(&raw_meta) else {
                continue;
            };
            // Enforce E2EE routing invariant: encrypted meta MUST ONLY pair with messages.agxenc
            let expects_agxenc = meta.messages_file == "messages.agxenc";
            if meta.encrypted != expects_agxenc {
                continue;
            }
            let msg_path_opt = if is_allowed_messages_file(&meta.messages_file) {
                let candidate = s_dir.join(&meta.messages_file);
                if candidate.is_file() {
                    match (fs::canonicalize(&s_dir), fs::canonicalize(&candidate)) {
                        (Ok(dir_canon), Ok(file_canon)) if file_canon.starts_with(&dir_canon) => {
                            Some(candidate)
                        }
                        _ => None,
                    }
                } else {
                    None
                }
            } else {
                None
            };

            let (mut session, remote_decisions, remote_lessons, remote_turns) = if meta.encrypted {
                let pass_opt = cached_passphrase
                    .get_or_insert_with(|| resolve_passphrase(&cfg.e2ee, None).ok())
                    .as_deref();
                let expected_meta_aad = session_meta_aad(&meta.host, &meta.agent, &meta.id);
                let rkey_for_rev = store_key(&meta.host, &meta.agent, &meta.id, true);
                let decrypted_payload = match (pass_opt, meta.encrypted_meta.as_ref()) {
                    (Some(pass), Some(env))
                        if sanitize_host_id(&meta.host) == sanitize_host_id(&host_name) =>
                    {
                        decrypt_json::<EncryptedMetaPayload>(env, pass, &expected_meta_aad)
                            .ok()
                            .filter(|p| {
                                // Verify meta <-> messages.agxenc payload hash binding when present
                                if !p.payload_sha256.is_empty() {
                                    let Some(ref mp) = msg_path_opt else {
                                        return false;
                                    };
                                    let Ok(raw_enc) = fs::read(mp) else {
                                        return false;
                                    };
                                    if sha256_hex(&raw_enc) != p.payload_sha256 {
                                        return false;
                                    }
                                }
                                // Reject rollback to an older revision than already observed
                                check_and_record_e2ee_revision(&rkey_for_rev, p.revision, store)
                            })
                    }
                    _ => None,
                };

                if let Some(p) = decrypted_payload {
                    let s = Session {
                        id: meta.id.clone(),
                        agent: meta.agent.clone(),
                        host: meta.host.clone(),
                        is_remote: true,
                        shared: true,
                        sync_state: SyncState::Remote,
                        raw_title: p.raw_title,
                        summary: p.summary,
                        tags: p.tags,
                        favorite: false,
                        cwd: p.cwd,
                        status: "remote".into(),
                        model: p.model,
                        updated_at: meta.updated_at,
                        mtime: meta.mtime,
                        messages_path: msg_path_opt,
                        touched_files: p.touched_files,
                        used_tools: p.used_tools,
                        env_fingerprint: p.env_fingerprint,
                        lineage: p.lineage,
                    };
                    (s, p.decisions, p.lessons, p.turn_summaries)
                } else {
                    let s = Session {
                        id: meta.id.clone(),
                        agent: meta.agent.clone(),
                        host: meta.host.clone(),
                        is_remote: true,
                        shared: true,
                        sync_state: SyncState::Remote,
                        raw_title: "[LOCKED: E2EE key required or invalid]".into(),
                        summary: String::new(),
                        tags: Vec::new(),
                        favorite: false,
                        cwd: String::new(),
                        status: "locked".into(),
                        model: String::new(),
                        updated_at: meta.updated_at,
                        mtime: meta.mtime,
                        messages_path: msg_path_opt,
                        touched_files: Vec::new(),
                        used_tools: Vec::new(),
                        env_fingerprint: None,
                        lineage: None,
                    };
                    (s, Vec::new(), Vec::new(), Vec::new())
                }
            } else {
                let s = Session {
                    id: meta.id.clone(),
                    agent: meta.agent.clone(),
                    host: meta.host.clone(),
                    is_remote: true,
                    shared: true,
                    sync_state: SyncState::Remote,
                    raw_title: meta.raw_title,
                    summary: meta.summary,
                    tags: meta.tags,
                    favorite: false,
                    cwd: meta.cwd,
                    status: "remote".into(),
                    model: meta.model,
                    updated_at: meta.updated_at,
                    mtime: meta.mtime,
                    messages_path: msg_path_opt,
                    touched_files: meta.touched_files,
                    used_tools: meta.used_tools,
                    env_fingerprint: meta.env_fingerprint,
                    lineage: meta.lineage,
                };
                (s, meta.decisions, meta.lessons, meta.turn_summaries)
            };

            let k = store_key(&session.host, &session.agent, &session.id, true);
            if !meta.encrypted && session.status != "locked" {
                let needs_cache = store
                    .get(&k)
                    .map(|c| {
                        c.decisions != remote_decisions
                            || c.lessons != remote_lessons
                            || c.turn_summaries != remote_turns
                    })
                    .unwrap_or(
                        !remote_decisions.is_empty()
                            || !remote_lessons.is_empty()
                            || !remote_turns.is_empty(),
                    );
                if needs_cache {
                    let k_clone = k.clone();
                    let _ = update_store(|st| {
                        let e = st.entry(k_clone).or_default();
                        e.decisions = remote_decisions;
                        e.lessons = remote_lessons;
                        e.turn_summaries = remote_turns;
                    });
                }
            }
            if let Some(c) = store.get(&k) {
                if session.status != "locked" {
                    if !c.summary.is_empty() {
                        session.summary = c.summary.clone();
                    }
                    if !c.tags.is_empty() {
                        session.tags = c.tags.clone();
                    }
                }
                session.favorite = c.favorite;
            }
            out.push(session);
        }
    }
    out
}

pub fn sync_status(cfg: &AgxConfig, sessions: &[Session]) -> SyncStatusInfo {
    let host_id = sanitize_host_id(&cfg.host_name);
    let backend = cfg.active_backend();
    let root = cfg.active_sync_root();
    let (target, branch, ready_locally) = match backend {
        "local" => (
            cfg.local_sync_dir.clone(),
            format!("hosts/{host_id}"),
            root.is_dir(),
        ),
        "s3" => {
            let ep = if cfg.s3_endpoint.trim().is_empty() {
                format!("aws:{}", cfg.s3_region)
            } else {
                cfg.s3_endpoint.trim().to_string()
            };
            let pref = cfg.s3_prefix.trim().trim_matches('/');
            let s3_uri = if pref.is_empty() {
                format!("s3://{} ({ep})", cfg.s3_bucket)
            } else {
                format!("s3://{}/{pref} ({ep})", cfg.s3_bucket)
            };
            (s3_uri, format!("hosts/{host_id}"), root.is_dir())
        }
        _ => (
            crate::config::redact_url_userinfo(&cfg.repo),
            format!("host/{host_id}"),
            root.join(".git").exists(),
        ),
    };
    SyncStatusInfo {
        backend: backend.to_string(),
        configured: cfg.is_sync_configured(),
        target,
        host_name: host_id,
        branch,
        auto_sync: cfg.auto_sync,
        ready_locally,
        shared_local: sessions.iter().filter(|s| !s.is_remote && s.shared).count(),
        remote_sessions: sessions.iter().filter(|s| s.is_remote).count(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::{save_config, E2eeConfig};

    fn make_temp_dir(name: &str) -> PathBuf {
        let p = std::env::temp_dir().join(format!(
            "agx_sync_unit_{}_{}_{}",
            name,
            std::process::id(),
            Utc::now().timestamp_nanos_opt().unwrap_or(0)
        ));
        let _ = fs::remove_dir_all(&p);
        fs::create_dir_all(&p).unwrap();
        p
    }

    #[test]
    fn test_parse_and_slice_turn_range() {
        assert_eq!(parse_turn_range("3..7").unwrap(), (3, 7));
        assert_eq!(parse_turn_range("3-7").unwrap(), (3, 7));
        assert_eq!(parse_turn_range("3..=7").unwrap(), (3, 7));
        assert_eq!(parse_turn_range("..5").unwrap(), (1, 5));
        assert_eq!(parse_turn_range("..=5").unwrap(), (1, 5));
        assert_eq!(parse_turn_range("3..").unwrap(), (3, usize::MAX));
        assert!(parse_turn_range("0..5").is_err());
        assert!(parse_turn_range("7..3").is_err());
        assert!(parse_turn_range("").is_err());

        let msgs: Vec<NormalizedMessage> = (1..=5)
            .map(|i| NormalizedMessage {
                role: if i % 2 == 1 {
                    "user".into()
                } else {
                    "assistant".into()
                },
                mode: None,
                text: format!("turn {i}"),
                tools: Vec::new(),
            })
            .collect();
        let sliced = slice_messages_by_turn_range(&msgs, Some([2, 4]));
        assert_eq!(sliced.len(), 3);
        assert_eq!(sliced[0].text, "turn 2");
        assert_eq!(sliced[2].text, "turn 4");
    }

    #[test]
    fn test_legacy_shared_meta_deserialization() {
        let legacy = r#"{
            "schema_version": 1,
            "id": "cc-1",
            "agent": "claude-code",
            "host": "mac-a",
            "raw_title": "Legacy",
            "summary": "Sum",
            "tags": [],
            "cwd": "/tmp",
            "model": "sonnet",
            "updated_at": "2026-01-01T00:00:00Z",
            "mtime": 1.0,
            "messages_file": "messages.jsonl",
            "touched_files": [],
            "used_tools": [],
            "env_fingerprint": {
                "host": "mac-a",
                "agent": "claude-code",
                "os": "macos",
                "arch": "aarch64",
                "shell": "zsh",
                "cwd_display": "/tmp",
                "git": {
                    "repo_anchor": "",
                    "repo_rel_cwd": "",
                    "branch": "",
                    "commit": "",
                    "dirty": false,
                    "dirty_files": []
                },
                "skills": {},
                "rules": {},
                "workflows": {},
                "mcp_servers": {},
                "collected_at": ""
            },
            "lineage": null,
            "redaction": { "redacted": 0, "omitted_blobs": 0, "trimmed_outputs": 0, "bytes": 10, "blocked": "" }
        }"#;
        let parsed: SharedSessionMeta = serde_json::from_str(legacy).unwrap();
        assert!(!parsed.encrypted);
        assert!(parsed.encrypted_meta.is_none());
        assert!(parsed.env_fingerprint.is_some());
        assert!(parsed.turn_range.is_none());
    }

    #[test]
    fn test_e2ee_and_turn_range_local_sync_roundtrip() {
        let _guard = crate::ENV_TEST_LOCK.lock().unwrap();
        let old_home = std::env::var("HOME").ok();
        let home_a = make_temp_dir("home_a");
        let home_b = make_temp_dir("home_b");
        let sync_dir = make_temp_dir("sync_dir");

        // Seed Claude session on host A with 4 turns and a secret in turn 2
        let cc_dir = home_a.join(".claude/projects/demo");
        fs::create_dir_all(&cc_dir).unwrap();
        let msg_path = cc_dir.join("cc-e2ee.jsonl");
        let cc_jsonl = format!(
            "{}\n{}\n{}\n{}\n",
            serde_json::json!({"type": "user", "cwd": "/proj/secret-app", "message": {"role": "user", "model": "claude-sonnet-4", "content": "Turn 1 secret outside range"}}),
            serde_json::json!({"type": "assistant", "cwd": "/proj/secret-app", "message": {"role": "assistant", "model": "claude-sonnet-4", "content": "Turn 2 uses token ghp_1234567890abcdefghij1234567890"}}),
            serde_json::json!({"type": "user", "cwd": "/proj/secret-app", "message": {"role": "user", "model": "claude-sonnet-4", "content": "Turn 3 decide approach"}}),
            serde_json::json!({"type": "assistant", "cwd": "/proj/secret-app", "message": {"role": "assistant", "model": "claude-sonnet-4", "content": "Turn 4 final outside range"}}),
        );
        fs::write(&msg_path, cc_jsonl).unwrap();

        std::env::set_var("HOME", &home_a);
        std::env::set_var("AGX_E2EE_PASSPHRASE", "super-strong-passphrase");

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

        let sessions_a = crate::adapters::discover_all_sessions("host-a", false, false);
        let s = sessions_a
            .iter()
            .find(|s| s.id == "cc-e2ee")
            .unwrap()
            .clone();
        mark_session_shared_with_range(&s, true, "host-a", Some([2, 3])).unwrap();

        let refreshed_a = crate::adapters::discover_all_sessions("host-a", false, false);
        let rep = sync_push(&cfg_a, &refreshed_a, false).unwrap();
        assert_eq!(rep.pushed_count, 1);
        assert!(rep.redacted_total >= 1);

        let staged_dir = sync_dir.join("hosts/host-a/sessions/claude-code__cc-e2ee");
        assert!(staged_dir.join("messages.agxenc").is_file());
        assert!(!staged_dir.join("messages.jsonl").exists());
        assert!(!staged_dir.join("messages.canonical.json").exists());

        let agxenc_text = fs::read_to_string(staged_dir.join("messages.agxenc")).unwrap();
        assert!(!agxenc_text.contains("Turn 2"));
        assert!(!agxenc_text.contains("Turn 3"));
        assert!(!agxenc_text.contains("ghp_1234567890"));

        let meta_text = fs::read_to_string(staged_dir.join("meta.json")).unwrap();
        assert!(!meta_text.contains("secret-app"));
        assert!(!meta_text.contains("claude-sonnet-4"));
        let meta: SharedSessionMeta = serde_json::from_str(&meta_text).unwrap();
        assert!(meta.encrypted);
        assert!(meta.raw_title.is_empty());
        assert!(meta.summary.is_empty());
        assert!(meta.cwd.is_empty());
        assert!(meta.model.is_empty());
        assert!(meta.env_fingerprint.is_none());
        assert!(meta.lineage.is_none());
        assert!(meta.encrypted_meta.is_some());

        // Host B with WRONG passphrase sees LOCKED session and decrypt_session_payload fails
        std::env::set_var("HOME", &home_b);
        std::env::set_var("AGX_E2EE_PASSPHRASE", "wrong-passphrase");
        let cfg_b = AgxConfig {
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
        save_config(&cfg_b).unwrap();

        let locked = load_remote_shared_sessions_from(&sync_dir, "host-b", &load_store());
        assert_eq!(locked.len(), 1);
        assert_eq!(locked[0].status, "locked");
        assert!(locked[0].raw_title.contains("[LOCKED"));
        assert!(decrypt_session_payload(&locked[0], None).is_err());

        // Host B with CORRECT passphrase unlocks metadata & trimmed redacted payload in memory
        std::env::set_var("AGX_E2EE_PASSPHRASE", "super-strong-passphrase");
        let unlocked = load_remote_shared_sessions_from(&sync_dir, "host-b", &load_store());
        assert_eq!(unlocked.len(), 1);
        assert_eq!(unlocked[0].status, "remote");
        assert_eq!(unlocked[0].cwd, "/proj/secret-app");
        assert_eq!(unlocked[0].model, "claude-sonnet-4");

        let dec_bytes = decrypt_session_payload(&unlocked[0], None).unwrap();
        let dec_env: CanonicalMessagesEnvelope = serde_json::from_slice(&dec_bytes).unwrap();
        assert_eq!(dec_env.messages.len(), 2);
        assert_eq!(dec_env.messages[0].turn, 2);
        assert!(dec_env.messages[0].text.contains("[REDACTED:GITHUB_TOKEN:"));
        assert!(!dec_env.messages[0].text.contains("ghp_1234567890"));
        assert_eq!(dec_env.messages[1].turn, 3);
        assert_eq!(dec_env.messages[1].text, "Turn 3 decide approach");

        std::env::remove_var("AGX_E2EE_PASSPHRASE");
        if let Some(h) = old_home {
            std::env::set_var("HOME", h);
        }
        let _ = fs::remove_dir_all(&home_a);
        let _ = fs::remove_dir_all(&home_b);
        let _ = fs::remove_dir_all(&sync_dir);
    }
}

use crate::adapters::heuristic_summary;
use crate::config::{load_config, s3_cache_dir, sanitize_host_id, sync_repo_dir, AgxConfig};
use crate::env_diff::collect_env_fingerprint;
use crate::model::{EnvFingerprint, Lineage, Session, SyncState};
use crate::redact::{sanitize_session_content, RedactionStats};
use crate::s3::S3Client;
use crate::store::{load_store, save_store, store_key, CachedSessionMeta, SummaryStore};
use anyhow::{anyhow, Context, Result};
use chrono::Utc;
use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SharedSessionMeta {
    pub schema_version: u32,
    pub id: String,
    pub agent: String,
    pub host: String,
    pub raw_title: String,
    pub summary: String,
    pub tags: Vec<String>,
    pub cwd: String,
    pub model: String,
    pub updated_at: String,
    pub mtime: f64,
    pub messages_file: String,
    pub touched_files: Vec<String>,
    pub used_tools: Vec<String>,
    pub env_fingerprint: EnvFingerprint,
    pub lineage: Option<Lineage>,
    pub redaction: RedactionStats,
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
    let clean = |s: &str| -> String {
        s.chars()
            .map(|c| {
                if c.is_ascii_alphanumeric() || c == '-' || c == '_' || c == '.' {
                    c
                } else {
                    '_'
                }
            })
            .collect()
    };
    format!("{}__{}", clean(agent), clean(sid))
}

fn atomic_write(path: &Path, content: &str) -> Result<()> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }
    let tmp = path.with_extension(format!(
        "{}.tmp",
        path.extension().and_then(|e| e.to_str()).unwrap_or("agx")
    ));
    fs::write(&tmp, content)?;
    fs::rename(&tmp, path)?;
    Ok(())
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
        let _ = run_git(repo_dir, &["config", "user.name", &format!("agx-{host_id}")]);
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
Managed automatically by **agx (Agent Session eXchange)**.\n\n\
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

fn ensure_sync_repo(cfg: &AgxConfig) -> Result<PathBuf> {
    if cfg.repo.trim().is_empty() {
        return Err(anyhow!(
            "Git sync repository not configured. Run: agx config --repo <git-url> (or use --local-dir <path>)"
        ));
    }
    let repo_dir = sync_repo_dir();
    if let Some(parent) = repo_dir.parent() {
        fs::create_dir_all(parent)?;
    }
    let default_branch = if cfg.default_branch.trim().is_empty() {
        "main"
    } else {
        cfg.default_branch.trim()
    };

    if !repo_dir.join(".git").exists() {
        let clone_out = Command::new("git")
            .env("GIT_TERMINAL_PROMPT", "0")
            .args(["clone", cfg.repo.trim(), &repo_dir.to_string_lossy()])
            .output();
        match clone_out {
            Ok(out) if out.status.success() => {}
            _ => {
                fs::create_dir_all(&repo_dir)?;
                run_git(&repo_dir, &["init", "-b", default_branch])?;
                let _ = run_git(&repo_dir, &["remote", "remove", "origin"]);
                run_git(&repo_dir, &["remote", "add", "origin", cfg.repo.trim()])?;
            }
        }
    } else {
        let _ = run_git(&repo_dir, &["remote", "set-url", "origin", cfg.repo.trim()]);
    }

    let host_id = sanitize_host_id(&cfg.host_name);
    ensure_git_identity(&repo_dir, &host_id);

    let has_head = run_git(&repo_dir, &["rev-parse", "--verify", "HEAD"]).is_ok();
    if !has_head {
        let _ = run_git(&repo_dir, &["checkout", "-B", default_branch]);
        write_root_policies(&repo_dir)?;
        run_git(&repo_dir, &["add", "-A"])?;
        run_git(&repo_dir, &["commit", "-m", "chore(agx): initialize sync-repo policies"])?;
        let _ = run_git(&repo_dir, &["push", "-u", "origin", default_branch]);
    }
    Ok(repo_dir)
}

fn ensure_host_branch(repo_dir: &Path, cfg: &AgxConfig) -> Result<String> {
    let host_id = sanitize_host_id(&cfg.host_name);
    let host_branch = format!("host/{host_id}");
    let default_branch = if cfg.default_branch.trim().is_empty() {
        "main"
    } else {
        cfg.default_branch.trim()
    };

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
            let _ = run_git(repo_dir, &["merge", "--ff-only", &format!("origin/{host_branch}")]);
        }
    } else if remote_exists {
        run_git(
            repo_dir,
            &["checkout", "-b", &host_branch, &format!("origin/{host_branch}")],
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

/// Shared staging helper used by BOTH `local` folder sync and `git` repo sync.
/// Writes atomically under `<sync_root>/hosts/<host_id>/sessions/<agent>__<sid>/`
/// with Pre-Push secret redaction; NEVER mutates native agent files.
struct StagedResult {
    allowed_slugs: BTreeSet<String>,
    pushed_keys: Vec<(String, f64)>,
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

    if !dry_run {
        fs::create_dir_all(sessions_dir)?;
    }

    for s in sessions.iter().filter(|s| !s.is_remote && s.shared) {
        let slug = session_dir_slug(&s.agent, &s.id);
        let Some(msg_path) = s.messages_path.as_deref() else {
            continue;
        };
        let Ok(raw_bytes) = fs::read_to_string(msg_path) else {
            continue;
        };
        let is_jsonl = msg_path
            .extension()
            .and_then(|e| e.to_str())
            .map(|e| e.eq_ignore_ascii_case("jsonl"))
            .unwrap_or(false);
        let msg_filename = if is_jsonl {
            "messages.jsonl"
        } else {
            "messages.json"
        };

        let (sanitized, stats) = sanitize_session_content(&raw_bytes, is_jsonl, cfg.redact_secrets);
        if !stats.blocked.is_empty() {
            report
                .blocked
                .push(format!("{}:{} — {}", s.agent, s.id, stats.blocked));
            continue;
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
        fs::create_dir_all(&target_dir)?;
        atomic_write(&target_dir.join(msg_filename), &sanitized)?;

        let fp = s
            .env_fingerprint
            .clone()
            .unwrap_or_else(|| collect_env_fingerprint(host_id, &s.agent, &s.cwd));
        let summary_text = if !s.summary.is_empty() {
            s.summary.clone()
        } else {
            let msgs = crate::adapters::parse_messages_for_session(s);
            heuristic_summary(s, &msgs)
        };
        let meta = SharedSessionMeta {
            schema_version: 1,
            id: s.id.clone(),
            agent: s.agent.clone(),
            host: host_id.to_string(),
            raw_title: s.raw_title.clone(),
            summary: summary_text,
            tags: s.tags.clone(),
            cwd: s.cwd.clone(),
            model: s.model.clone(),
            updated_at: s.updated_at.clone(),
            mtime: s.mtime,
            messages_file: msg_filename.to_string(),
            touched_files: s.touched_files.clone(),
            used_tools: s.used_tools.clone(),
            env_fingerprint: fp,
            lineage: s.lineage.clone(),
            redaction: stats,
        };
        atomic_write(
            &target_dir.join("meta.json"),
            &(serde_json::to_string_pretty(&meta)? + "\n"),
        )?;

        report.pushed_count += 1;
        pushed_keys.push((store_key(host_id, &s.agent, &s.id, false), s.mtime));
    }

    Ok(StagedResult {
        allowed_slugs,
        pushed_keys,
    })
}

fn record_synced_mtimes(pushed_keys: Vec<(String, f64)>) {
    let mut store = load_store();
    for (k, mtime) in pushed_keys {
        if let Some(entry) = store.get_mut(&k) {
            entry.synced_mtime = mtime;
        }
    }
    let _ = save_store(&store);
}

/// Mark or unmark a local session as opt-in shared in `~/.agx/summaries.json`.
pub fn mark_session_shared(session: &Session, shared: bool, host_id: &str) -> Result<()> {
    if session.is_remote {
        return Err(anyhow!("Cannot toggle share flag on a remote session"));
    }
    let mut store = load_store();
    let key = store_key(host_id, &session.agent, &session.id, false);
    let entry = store.entry(key).or_insert_with(CachedSessionMeta::default);
    entry.shared = shared;
    entry.cwd = session.cwd.clone();
    entry.mtime = session.mtime;
    if entry.summary.is_empty() && !session.summary.is_empty() {
        entry.summary = session.summary.clone();
    }
    if entry.tags.is_empty() && !session.tags.is_empty() {
        entry.tags = session.tags.clone();
    }
    entry.updated_at = Utc::now().to_rfc3339();
    save_store(&store)
}

/// Pull latest shared sessions from the configured backend (`local`, `s3`, or `git`).
pub fn sync_pull(cfg: &AgxConfig) -> Result<String> {
    if cfg.is_local_backend() {
        return sync_pull_local(cfg);
    }
    if cfg.is_s3_backend() {
        return sync_pull_s3(cfg);
    }
    let repo_dir = ensure_sync_repo(cfg)?;
    let default_branch = if cfg.default_branch.trim().is_empty() {
        "main"
    } else {
        cfg.default_branch.trim()
    };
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
        let parts: Vec<&str> = after_hosts.split('/').collect();
        if parts.is_empty() || parts[0].is_empty() {
            continue;
        }
        if sanitize_host_id(parts[0]) == cur_host {
            continue;
        }
        // Only sync expected files (`host.json`, `sessions/<slug>/meta.json`, `sessions/<slug>/messages.json(l)`)
        if parts.iter().any(|p| *p == ".." || p.is_empty()) {
            continue;
        }
        remote_keys_set.insert(rel.to_string());
        let bytes = client.get_object(full_key)?;
        let local_path = cache_root.join(rel);
        if let Some(parent) = local_path.parent() {
            fs::create_dir_all(parent)?;
        }
        let tmp = local_path.with_extension("s3tmp");
        fs::write(&tmp, &bytes)?;
        fs::rename(&tmp, &local_path)?;
    }

    // Prune stale cached remote session directories that no longer exist in S3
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
                    }
                }
            }
        }
    }

    let remote_count = load_remote_shared_sessions_from(&cache_root, &cur_host, &load_store()).len();
    Ok(format!(
        "[s3] Pulled s3://{}/{} ({remote_count} remote shared session(s) available)",
        client.bucket, client.prefix
    ))
}

/// Push opt-in shared sessions with Pre-Push secret redaction to the active backend (`local`, `s3`, or `git`).
pub fn sync_push(cfg: &AgxConfig, sessions: &[Session], dry_run: bool) -> Result<PushReport> {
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

    let staged = stage_shared_sessions(cfg, &host_id, &sessions_dir, sessions, dry_run, &mut report)?;

    if dry_run {
        report.message = format!(
            "[s3 dry-run] Would upload {} shared session(s) to {} (redacted {} secret(s), omitted {} blob(s))",
            report.pushed_count, report.branch, report.redacted_total, report.omitted_blobs
        );
        return Ok(report);
    }

    // Upload every staged shared session file (`meta.json`, `messages.json(l)`)
    for slug in &staged.allowed_slugs {
        let local_slug_dir = sessions_dir.join(slug);
        if let Ok(entries) = fs::read_dir(&local_slug_dir) {
            for entry in entries.flatten() {
                let p = entry.path();
                if !p.is_file() {
                    continue;
                }
                let fname = entry.file_name().to_string_lossy().to_string();
                let rel_key = format!("hosts/{host_id}/sessions/{slug}/{fname}");
                let full_key = client.full_key(&rel_key);
                let ct = if fname.ends_with(".jsonl") {
                    "application/x-ndjson"
                } else {
                    "application/json"
                };
                let data = fs::read(&p)?;
                client.put_object(&full_key, &data, ct)?;
            }
        }
    }

    // Delete any previously uploaded S3 objects under hosts/<host_id>/sessions/ that were unshared
    let existing_keys = client.list_objects(&format!("hosts/{host_id}/sessions/"))?;
    let mut removed_slugs: BTreeSet<String> = BTreeSet::new();
    let prefix_rel = format!("hosts/{host_id}/sessions/");
    for full_key in existing_keys {
        if let Some(rel) = client.strip_prefix(&full_key) {
            if let Some(rest) = rel.strip_prefix(&prefix_rel) {
                if let Some(slug) = rest.split('/').next() {
                    if !slug.is_empty() && !staged.allowed_slugs.contains(slug) {
                        client.delete_object(&full_key)?;
                        removed_slugs.insert(slug.to_string());
                    }
                }
            }
        }
    }
    for slug in &removed_slugs {
        let _ = fs::remove_dir_all(sessions_dir.join(slug));
    }
    report.unshared_removed = removed_slugs.len();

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

    record_synced_mtimes(staged.pushed_keys);

    report.message = format!(
        "[s3] Uploaded {} session(s) to {} ({} removed, redacted {} secret(s), omitted {} blob(s))",
        report.pushed_count, report.branch, report.unshared_removed, report.redacted_total, report.omitted_blobs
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

    let staged = stage_shared_sessions(cfg, &host_id, &sessions_dir, sessions, dry_run, &mut report)?;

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

    // Remove previously synced sessions that were unshared (native files untouched)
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

    record_synced_mtimes(staged.pushed_keys);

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
    let default_branch = if cfg.default_branch.trim().is_empty() {
        "main"
    } else {
        cfg.default_branch.trim()
    };
    let host_branch = ensure_host_branch(&repo_dir, cfg)?;

    let host_dir = repo_dir.join("hosts").join(&host_id);
    let sessions_dir = host_dir.join("sessions");

    let mut report = PushReport {
        backend: "git".into(),
        branch: host_branch.clone(),
        ..Default::default()
    };

    let staged = stage_shared_sessions(cfg, &host_id, &sessions_dir, sessions, dry_run, &mut report)?;

    if dry_run {
        report.message = format!(
            "[git dry-run] Would push {} shared session(s) on {} (redacted {} secret(s), omitted {} blob(s))",
            report.pushed_count, host_branch, report.redacted_total, report.omitted_blobs
        );
        return Ok(report);
    }

    // Remove any previously staged session directories that were unshared (originals untouched!)
    if let Ok(entries) = fs::read_dir(&sessions_dir) {
        for entry in entries.flatten() {
            let p = entry.path();
            if !p.is_dir() {
                continue;
            }
            let slug = entry.file_name().to_string_lossy().to_string();
            if !staged.allowed_slugs.contains(&slug) {
                let rel = format!("hosts/{host_id}/sessions/{slug}");
                let _ = run_git(&repo_dir, &["rm", "-r", "--cached", "--ignore-unmatch", &rel]);
                let _ = fs::remove_dir_all(&p);
                report.unshared_removed += 1;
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
        if let Err(e) = run_git(&repo_dir, &["merge", "--no-ff", "-m", &merge_msg, &host_branch]) {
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

    record_synced_mtimes(staged.pushed_keys);

    report.message = format!(
        "[git] Pushed {} session(s) via {} -> {} (redacted {} secret(s), omitted {} blob(s))",
        report.pushed_count, host_branch, default_branch, report.redacted_total, report.omitted_blobs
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
            let msg_path = s_dir.join(&meta.messages_file);
            let mut session = Session {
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
                messages_path: if msg_path.is_file() {
                    Some(msg_path)
                } else {
                    None
                },
                touched_files: meta.touched_files,
                used_tools: meta.used_tools,
                env_fingerprint: Some(meta.env_fingerprint),
                lineage: meta.lineage,
            };

            let k = store_key(&session.host, &session.agent, &session.id, true);
            if let Some(c) = store.get(&k) {
                if !c.summary.is_empty() {
                    session.summary = c.summary.clone();
                }
                if !c.tags.is_empty() {
                    session.tags = c.tags.clone();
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
            cfg.repo.clone(),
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

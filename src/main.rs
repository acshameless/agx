use agx::adapters::{discover_all_sessions, find_adapter, parse_messages_for_session};
use agx::config::{load_config, sanitize_host_id, save_config};
use agx::env_diff::shorten_path;
use agx::handoff::{
    auto_match_local_cwd, copy_to_clipboard, generate_handoff_pack, init_pre_handoff_hook,
    launch_handoff_interactive,
};
use agx::model::Session;
use agx::store::{load_store, save_store, store_key, CachedSessionMeta};
use agx::sync::{mark_session_shared, sync_pull, sync_push, sync_status};
use agx::tui::{agent_badge_label, run_tui};
use anyhow::{anyhow, Result};
use chrono::Utc;
use clap::{Parser, Subcommand};
use std::collections::BTreeMap;

#[derive(Parser, Debug)]
#[command(
    name = "agx",
    version,
    about = "Agent Session eXchange (agx) — k9s-style TUI & CLI for discovering, sharing, and handing off AI coding agent sessions across machines and agents"
)]
struct Cli {
    /// Optional shorthand: `.` for current workspace, or a keyword to open TUI pre-filtered
    query: Option<String>,

    #[command(subcommand)]
    command: Option<Commands>,
}

#[derive(Subcommand, Debug)]
enum Commands {
    /// Search sessions non-interactively (table or --json)
    Find {
        query: Option<String>,
        #[arg(long)]
        agent: Option<String>,
        #[arg(long)]
        cwd: Option<String>,
        #[arg(long)]
        shared: bool,
        #[arg(long)]
        remote: bool,
        #[arg(long)]
        json: bool,
    },
    /// Group sessions by workspace directory
    Dirs {
        #[arg(long)]
        json: bool,
    },
    /// Set custom summary and/or tags for a session
    Rename {
        session_id: String,
        summary: String,
        #[arg(long = "tag")]
        tags: Vec<String>,
    },
    /// Print normalized conversation preview for a session
    Preview {
        session_id: String,
        #[arg(long, default_value_t = 12)]
        limit: usize,
    },
    /// View or update ~/.agx/config.json (supports Git, local/mounted folders, and AWS S3 / Cloudflare R2)
    Config {
        /// Sync backend: git | local | s3
        #[arg(long)]
        backend: Option<String>,
        /// Git remote URL (GitHub/GitLab/Gitea) — switches backend to `git`
        #[arg(long)]
        repo: Option<String>,
        /// Local or cloud-mounted sync directory (iCloud/Dropbox/OneDrive/Syncthing/NAS) — switches backend to `local`
        #[arg(long)]
        local_dir: Option<String>,
        /// S3/R2 endpoint URL (e.g. https://<acct>.r2.cloudflarestorage.com; omit for standard AWS S3)
        #[arg(long)]
        s3_endpoint: Option<String>,
        /// S3/R2 bucket name — switches backend to `s3`
        #[arg(long)]
        s3_bucket: Option<String>,
        /// S3/R2 region (default: "auto" for R2, or e.g. "us-east-1" for AWS S3)
        #[arg(long)]
        s3_region: Option<String>,
        /// Optional S3/R2 key prefix (e.g. "agx-sessions")
        #[arg(long)]
        s3_prefix: Option<String>,
        /// S3/R2 access key ID (prefer AWS_ACCESS_KEY_ID / AGX_S3_ACCESS_KEY_ID env vars)
        #[arg(long)]
        s3_access_key: Option<String>,
        /// S3/R2 secret access key (prefer AWS_SECRET_ACCESS_KEY / AGX_S3_SECRET_ACCESS_KEY env vars)
        #[arg(long)]
        s3_secret_key: Option<String>,
        #[arg(long)]
        host_name: Option<String>,
        #[arg(long)]
        branch: Option<String>,
        #[arg(long)]
        redact: Option<bool>,
    },
    /// Mark a local session as opt-in shared (and push if --push or auto_sync)
    Share {
        session_id: String,
        #[arg(long)]
        push: bool,
    },
    /// Remove a local session from shared opt-in set (originals untouched)
    Unshare {
        session_id: String,
        #[arg(long)]
        push: bool,
    },
    /// Pull latest shared sessions from the configured Git sync repository
    Pull,
    /// Push shared sessions (with Pre-Push secret redaction) to permanent host/<id> branch & main
    Push {
        #[arg(long)]
        dry_run: bool,
    },
    /// Toggle auto_sync or inspect sync status
    Sync {
        /// on | off | status
        #[arg(default_value = "status")]
        action: String,
    },
    /// Generate a Cross-Machine / Cross-Agent Handoff Pack (handoff.md + transcript.md)
    Handoff {
        session_id: String,
        /// Target agent: claude-code | codex | cline | kiro | gemini
        #[arg(long)]
        to: Option<String>,
        /// Target working directory (auto-matched by git repo_anchor if omitted)
        #[arg(long)]
        cwd: Option<String>,
        /// Launch target agent interactively after copying 2-line pointer prompt
        #[arg(long)]
        launch: bool,
        /// Copy 2-line pointer prompt to clipboard
        #[arg(long)]
        copy: bool,
        /// Print handoff.md path & diff summary only
        #[arg(long)]
        export: bool,
    },
    /// Manage agx compatibility hooks
    Hook {
        /// pre-handoff
        kind: String,
        /// init
        #[arg(default_value = "init")]
        action: String,
    },
}

fn find_session<'a>(sessions: &'a [Session], query: &str) -> Result<&'a Session> {
    if let Some(exact) = sessions.iter().find(|s| s.id == query) {
        return Ok(exact);
    }
    let matches: Vec<&Session> = sessions
        .iter()
        .filter(|s| s.id.starts_with(query) || format!("{}:{}", s.agent, s.id) == query)
        .collect();
    match matches.len() {
        1 => Ok(matches[0]),
        0 => Err(anyhow!("Session not found: {query}")),
        n => Err(anyhow!(
            "Ambiguous session prefix `{query}` ({n} matches); specify full id or <agent>:<id>"
        )),
    }
}

fn main() -> Result<()> {
    let cli = Cli::parse();
    let mut cfg = load_config();
    let host_id = sanitize_host_id(&cfg.host_name);

    let Some(cmd) = cli.command else {
        let (initial_filter, initial_cwd) = match cli.query.as_deref() {
            Some(".") => (
                String::new(),
                std::env::current_dir()
                    .ok()
                    .map(|p| p.to_string_lossy().into_owned()),
            ),
            Some(q) => (q.to_string(), None),
            None => (String::new(), None),
        };
        return run_tui(initial_filter, initial_cwd);
    };

    match cmd {
        Commands::Find {
            query,
            agent,
            cwd,
            shared,
            remote,
            json,
        } => {
            let mut sessions = discover_all_sessions(&host_id, false, true);
            if let Some(a) = agent {
                let al = a.to_lowercase();
                sessions.retain(|s| s.agent.to_lowercase() == al || s.agent.starts_with(&al));
            }
            if let Some(c) = cwd {
                let cl = c.replace('\\', "/").to_lowercase();
                sessions.retain(|s| s.cwd.replace('\\', "/").to_lowercase().contains(&cl));
            }
            if shared {
                sessions.retain(|s| s.shared);
            }
            if remote {
                sessions.retain(|s| s.is_remote);
            }
            if let Some(q) = query {
                let ql = q.to_lowercase();
                sessions.retain(|s| {
                    format!(
                        "{} {} {} {} {} {}",
                        s.id,
                        s.agent,
                        s.host,
                        s.raw_title,
                        s.summary,
                        s.tags.join(" ")
                    )
                    .to_lowercase()
                    .contains(&ql)
                });
            }
            if json {
                println!("{}", serde_json::to_string_pretty(&sessions)?);
            } else {
                println!(
                    "{:<2} {:<7} {:<14} {:<40} {:<24} {}",
                    "SH", "AGENT", "HOST", "SUMMARY", "WORKSPACE", "ID"
                );
                for s in sessions {
                    let sh = if s.is_remote {
                        "↓"
                    } else if s.shared {
                        "●"
                    } else {
                        " "
                    };
                    let title = if !s.summary.is_empty() {
                        &s.summary
                    } else {
                        &s.raw_title
                    };
                    let title_short: String = title.chars().take(38).collect();
                    let ws_short: String = shorten_path(&s.cwd).chars().take(22).collect();
                    println!(
                        "{:<2} {:<7} {:<14} {:<40} {:<24} {}",
                        sh,
                        agent_badge_label(&s.agent),
                        s.host,
                        title_short,
                        ws_short,
                        s.id
                    );
                }
            }
        }
        Commands::Dirs { json } => {
            let sessions = discover_all_sessions(&host_id, false, true);
            let mut map: BTreeMap<String, usize> = BTreeMap::new();
            for s in sessions {
                let k = if s.cwd.is_empty() {
                    "(no cwd)".into()
                } else {
                    s.cwd
                };
                *map.entry(k).or_insert(0) += 1;
            }
            if json {
                println!("{}", serde_json::to_string_pretty(&map)?);
            } else {
                for (dir, count) in map {
                    println!("{count:>4}  {}", shorten_path(&dir));
                }
            }
        }
        Commands::Rename {
            session_id,
            summary,
            tags,
        } => {
            let sessions = discover_all_sessions(&host_id, false, true);
            let s = find_session(&sessions, &session_id)?;
            let mut store = load_store();
            let k = store_key(&s.host, &s.agent, &s.id, s.is_remote);
            let entry = store.entry(k).or_insert_with(CachedSessionMeta::default);
            entry.summary = summary.clone();
            if !tags.is_empty() {
                entry.tags = tags;
            }
            entry.source = "manual".into();
            entry.cwd = s.cwd.clone();
            entry.mtime = s.mtime;
            entry.updated_at = Utc::now().to_rfc3339();
            save_store(&store)?;
            println!("Updated {}:{} -> {}", s.agent, s.id, summary);
        }
        Commands::Preview { session_id, limit } => {
            let sessions = discover_all_sessions(&host_id, false, true);
            let s = find_session(&sessions, &session_id)?;
            let msgs = parse_messages_for_session(s);
            println!(
                "=== {} ({}) on {} | {} ===",
                s.id,
                agent_badge_label(&s.agent),
                s.host,
                shorten_path(&s.cwd)
            );
            let start = msgs.len().saturating_sub(limit);
            for (idx, m) in msgs.iter().enumerate().skip(start) {
                println!("\n[Turn {} · {}]", idx + 1, m.role.to_uppercase());
                println!("{}", m.text.trim());
            }
        }
        Commands::Config {
            backend,
            repo,
            local_dir,
            s3_endpoint,
            s3_bucket,
            s3_region,
            s3_prefix,
            s3_access_key,
            s3_secret_key,
            host_name,
            branch,
            redact,
        } => {
            let mut changed = false;
            if let Some(r) = repo {
                cfg.repo = r;
                if backend.is_none() {
                    cfg.sync_backend = "git".into();
                }
                changed = true;
            }
            if let Some(ld) = local_dir {
                cfg.local_sync_dir = ld;
                if backend.is_none() {
                    cfg.sync_backend = "local".into();
                }
                changed = true;
            }
            if let Some(ep) = s3_endpoint {
                cfg.s3_endpoint = ep;
                if backend.is_none() {
                    cfg.sync_backend = "s3".into();
                }
                changed = true;
            }
            if let Some(bkt) = s3_bucket {
                cfg.s3_bucket = bkt;
                if backend.is_none() {
                    cfg.sync_backend = "s3".into();
                }
                changed = true;
            }
            if let Some(reg) = s3_region {
                cfg.s3_region = reg;
                changed = true;
            }
            if let Some(pref) = s3_prefix {
                cfg.s3_prefix = pref;
                changed = true;
            }
            if let Some(ak) = s3_access_key {
                cfg.s3_access_key_id = ak;
                changed = true;
            }
            if let Some(sk) = s3_secret_key {
                cfg.s3_secret_access_key = sk;
                changed = true;
            }
            if let Some(b) = backend {
                let bl = b.to_lowercase();
                if bl != "git" && bl != "local" && bl != "s3" {
                    return Err(anyhow!("Invalid backend `{b}` (choose `git`, `local`, or `s3`)"));
                }
                cfg.sync_backend = bl;
                changed = true;
            }
            if let Some(h) = host_name {
                cfg.host_name = sanitize_host_id(&h);
                changed = true;
            }
            if let Some(b) = branch {
                cfg.default_branch = b;
                changed = true;
            }
            if let Some(rd) = redact {
                cfg.redact_secrets = rd;
                changed = true;
            }
            if changed {
                save_config(&cfg)?;
            }
            // Redact secret key when displaying config to stdout
            let mut safe_view = cfg.clone();
            if !safe_view.s3_secret_access_key.is_empty() {
                safe_view.s3_secret_access_key = "[REDACTED]".into();
            }
            println!("{}", serde_json::to_string_pretty(&safe_view)?);
        }
        Commands::Share { session_id, push } => {
            let sessions = discover_all_sessions(&host_id, false, true);
            let s = find_session(&sessions, &session_id)?.clone();
            mark_session_shared(&s, true, &host_id)?;
            println!("Marked {}:{} as SHARED.", s.agent, s.id);
            if push || cfg.auto_sync {
                let refreshed = discover_all_sessions(&host_id, false, true);
                let rep = sync_push(&cfg, &refreshed, false)?;
                println!("{}", rep.message);
            }
        }
        Commands::Unshare { session_id, push } => {
            let sessions = discover_all_sessions(&host_id, false, true);
            let s = find_session(&sessions, &session_id)?.clone();
            mark_session_shared(&s, false, &host_id)?;
            println!("Unmarked {}:{} from shared set (original file preserved).", s.agent, s.id);
            if push || cfg.auto_sync {
                let refreshed = discover_all_sessions(&host_id, false, true);
                let rep = sync_push(&cfg, &refreshed, false)?;
                println!("{}", rep.message);
            }
        }
        Commands::Pull => {
            let msg = sync_pull(&cfg)?;
            println!("{msg}");
        }
        Commands::Push { dry_run } => {
            let sessions = discover_all_sessions(&host_id, false, true);
            let rep = sync_push(&cfg, &sessions, dry_run)?;
            println!("{}", rep.message);
            for b in rep.blocked {
                eprintln!("BLOCKED: {b}");
            }
        }
        Commands::Sync { action } => match action.to_lowercase().as_str() {
            "on" => {
                cfg.auto_sync = true;
                save_config(&cfg)?;
                println!("auto_sync enabled.");
            }
            "off" => {
                cfg.auto_sync = false;
                save_config(&cfg)?;
                println!("auto_sync disabled.");
            }
            _ => {
                let sessions = discover_all_sessions(&host_id, false, true);
                let st = sync_status(&cfg, &sessions);
                println!("Backend:         {}", st.backend);
                println!("Configured:      {}", st.configured);
                println!("Target:          {}", if st.target.is_empty() { "(none)" } else { &st.target });
                println!("Host / Scope:    {} ({})", st.host_name, st.branch);
                println!("Auto-Sync:       {}", st.auto_sync);
                println!("Ready Locally:   {}", st.ready_locally);
                println!("Shared Local:    {}", st.shared_local);
                println!("Remote Shared:   {}", st.remote_sessions);
            }
        },
        Commands::Handoff {
            session_id,
            to,
            cwd,
            launch,
            copy,
            export: _,
        } => {
            let sessions = discover_all_sessions(&host_id, false, true);
            let s = find_session(&sessions, &session_id)?.clone();
            let target_agent = to.unwrap_or_else(|| s.agent.clone());
            if find_adapter(&target_agent).is_none() {
                return Err(anyhow!(
                    "Unsupported target agent `{target_agent}` (choose: claude-code, codex, cline, kiro, gemini)"
                ));
            }
            let fallback_cwd = std::env::current_dir()
                .map(|p| p.to_string_lossy().into_owned())
                .unwrap_or_default();
            let target_cwd = cwd.unwrap_or_else(|| auto_match_local_cwd(&s, &fallback_cwd));
            let pack = generate_handoff_pack(&s, &host_id, &target_agent, &target_cwd)?;
            println!("Handoff Pack: {}", pack.handoff_md_path.display());
            println!("Transcript:   {}", pack.transcript_md_path.display());
            println!("Target Agent: {}", pack.target_agent);
            println!("Target CWD:   {}", pack.target_cwd);
            println!(
                "Env Diff:     {} critical, {} warn, {} info",
                pack.diff.critical.len(),
                pack.diff.warn.len(),
                pack.diff.info.len()
            );
            if copy {
                let how = copy_to_clipboard(&pack.pointer_prompt)?;
                println!("Clipboard:    {how}");
            }
            if launch {
                launch_handoff_interactive(&pack)?;
            }
        }
        Commands::Hook { kind, action } => {
            if kind == "pre-handoff" && action == "init" {
                let path = init_pre_handoff_hook()?;
                println!("Created PreHandoff hook template at: {}", path.display());
            } else {
                return Err(anyhow!("Usage: agx hook pre-handoff init"));
            }
        }
    }
    Ok(())
}

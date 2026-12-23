use agx::adapters::{discover_all_sessions, find_adapter, parse_messages_for_session};
use agx::config::{load_config, sanitize_host_id, save_config};
use agx::distill::{distill_multi_session, write_distilled_output};
use agx::doctor::run_doctor;
use agx::env_diff::shorten_path;
use agx::fork::{
    checkout_branch, diff_refs, fork_session, link_child_session_to_branch, list_branches,
    load_branch, ForkBranchMeta,
};
use agx::handoff::{
    auto_match_local_cwd, copy_to_clipboard, generate_handoff_pack, init_pre_handoff_hook,
    launch_handoff_interactive, render_indexed_transcript, HandoffPack,
};
use agx::hooks::{handle_hook_invocation, hook_snippet, hook_status, run_hook_worker};
use agx::index::{SearchFilter, SearchIndex, SearchMode};
use agx::mcp::{serve_stdio, sync_full_search_index, McpServerConfig};
use agx::model::{NormalizedMessage, Session, SyncState};
use agx::pr::generate_pr_attachment;
use agx::schema::{
    schema_value, session_to_canonical, validate_canonical_session, AGENT_SESSION_SCHEMA_V1,
};
use agx::setup::{run_init, InitOptions};
use agx::skills::{get_skill, install_skill_to_agents, list_skills, save_skill};
use agx::store::{store_key, update_store, CachedSessionMeta};
use agx::sync::{
    mark_session_shared, mark_session_shared_with_range, parse_turn_range,
    slice_messages_by_turn_range, sync_pull, sync_push, sync_status,
};
use agx::tui::{agent_badge_label, run_tui};
use anyhow::{anyhow, Result};
use chrono::Utc;
use clap::{Parser, Subcommand};
use std::collections::BTreeMap;
use std::fs;
use std::io::{IsTerminal, Read};
use std::path::PathBuf;

#[derive(Parser, Debug)]
#[command(
    name = "agx",
    version,
    about = "agx — local-first TUI, MCP memory server, and cross-agent context engine for AI coding agents"
)]
struct Cli {
    /// Optional shorthand: `.` for current workspace, or a keyword to open TUI pre-filtered
    query: Option<String>,

    #[command(subcommand)]
    command: Option<Commands>,
}

#[allow(clippy::large_enum_variant)]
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
    /// View or update ~/.agx/config.json (sync backends, E2EE, offline/HTTP distiller, auto-sync rules)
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
        /// Enable/disable client-side E2EE (XChaCha20-Poly1305 + Argon2id)
        #[arg(long)]
        e2ee: Option<bool>,
        /// Optional path to E2EE key/passphrase file
        #[arg(long)]
        key_file: Option<String>,
        /// Environment variable name holding E2EE passphrase
        #[arg(long)]
        passphrase_env: Option<String>,
        /// Quick model preset for high-quality distillation: deepseek | ollama | openai
        #[arg(long)]
        distiller_preset: Option<String>,
        /// Distiller mode: offline | ollama | openai | http
        #[arg(long)]
        distiller_mode: Option<String>,
        /// Optional HTTP/Ollama distiller endpoint URL
        #[arg(long)]
        distiller_endpoint: Option<String>,
        /// Model name for distiller (e.g. qwen2.5:7b or gpt-4o-mini)
        #[arg(long)]
        distiller_model: Option<String>,
        /// Environment variable name holding distiller API key (e.g. OPENAI_API_KEY)
        #[arg(long)]
        distiller_api_key_env: Option<String>,
        /// Embedding mode: offline | ollama | openai
        #[arg(long)]
        embed_mode: Option<String>,
        /// Optional embedding endpoint URL (defaults to Ollama /api/embed or OpenAI /v1/embeddings)
        #[arg(long)]
        embed_endpoint: Option<String>,
        /// Embedding model name (e.g. nomic-embed-text, bge-m3, text-embedding-3-small)
        #[arg(long)]
        embed_model: Option<String>,
        /// Environment variable name holding embedding API key
        #[arg(long)]
        embed_api_key_env: Option<String>,
        /// Enable/disable rule-based hook auto-sync
        #[arg(long)]
        auto_sync_rules: Option<bool>,
        /// Minimum turns required for rule-based auto-sync
        #[arg(long)]
        auto_sync_min_turns: Option<usize>,
        /// Agent allowlist for rule-based auto-sync (repeatable; replaces list when passed)
        #[arg(long = "auto-sync-agent")]
        auto_sync_agents: Vec<String>,
        /// Automatically mark matching sessions as shared on hook completion
        #[arg(long)]
        auto_share_on_match: Option<bool>,
    },
    /// Mark a local session as opt-in shared (optionally trimmed to --turns S..E, and push if --push or auto_sync)
    Share {
        session_id: String,
        #[arg(long)]
        turns: Option<String>,
        #[arg(long)]
        push: bool,
    },
    /// Remove a local session from shared opt-in set (originals untouched)
    Unshare {
        session_id: String,
        #[arg(long)]
        push: bool,
    },
    /// Pull latest shared sessions from the configured sync repository
    Pull,
    /// Push shared sessions (with Pre-Push secret redaction & optional E2EE) to active backend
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
        /// Target agent: claude-code | codex | cline | kiro | gemini | custom
        #[arg(long)]
        to: Option<String>,
        /// Target working directory (auto-matched by git repo_anchor if omitted)
        #[arg(long)]
        cwd: Option<String>,
        /// Optional 1-based inclusive turn range (e.g. 2..6)
        #[arg(long)]
        turns: Option<String>,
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
    /// Manage compatibility and lifecycle hooks (pre-handoff, claude-code, cline, codex, worker, snippet, status)
    Hook {
        /// pre-handoff | claude-code | cline | codex | worker | snippet | status
        kind: String,
        /// Hook action or agent name (e.g. init, stop, task-complete, notify, run, claude-code)
        action: Option<String>,
        /// Optional trailing argument (e.g. Codex notify JSON arg)
        arg3: Option<String>,
        /// Explicit JSON payload string
        #[arg(long)]
        payload: Option<String>,
        /// Process hook synchronously instead of spawning background worker
        #[arg(long)]
        sync: bool,
        /// Optional session ID hint
        #[arg(long)]
        session: Option<String>,
        /// Optional workspace CWD hint
        #[arg(long)]
        cwd: Option<String>,
    },
    /// Run agx as a local MCP (Model Context Protocol) JSON-RPC 2.0 server over stdio
    Mcp {
        /// Default workspace directory for search_sessions and get_handoff
        #[arg(long)]
        workspace: Option<PathBuf>,
    },
    /// Fork a session or branch from turn N into an isolated branch under ~/.agx/forks/
    Fork {
        session_or_branch: String,
        #[arg(long = "from-turn")]
        from_turn: usize,
        #[arg(long)]
        name: String,
        #[arg(long)]
        to: Option<String>,
        #[arg(long)]
        cwd: Option<String>,
        #[arg(long)]
        handoff: bool,
    },
    /// List forked branches stored under ~/.agx/forks/
    Branches {
        session_id: Option<String>,
        #[arg(long)]
        json: bool,
    },
    /// Compare reasoning, decisions, lessons, files, tools, and environment across two sessions/branches/@turn refs
    Diff {
        left_ref: String,
        right_ref: String,
        #[arg(long)]
        json: bool,
    },
    /// Generate/refresh a Handoff Pack for a forked branch (with optional --copy and --launch)
    Checkout {
        branch_name: String,
        #[arg(long)]
        to: Option<String>,
        #[arg(long)]
        cwd: Option<String>,
        #[arg(long)]
        copy: bool,
        #[arg(long)]
        launch: bool,
    },
    /// Build or refresh the offline SQLite FTS5 + semantic search index (~/.agx/index.db)
    Index {
        #[arg(long)]
        force: bool,
    },
    /// Search sessions & branches completely offline (BM25 + local semantic hybrid fusion)
    Search {
        query: String,
        /// hybrid | bm25 | semantic
        #[arg(long, default_value = "hybrid")]
        mode: String,
        #[arg(long)]
        agent: Option<String>,
        #[arg(long)]
        cwd: Option<String>,
        #[arg(long, default_value_t = 10)]
        limit: usize,
        #[arg(long)]
        json: bool,
    },
    /// Distill one or more sessions into a reusable SKILL.md or operational RUNBOOK.md offline
    Distill {
        query: Option<String>,
        /// Comma-separated session IDs or prefixes
        #[arg(long)]
        sessions: Option<String>,
        #[arg(long, default_value_t = 5)]
        top: usize,
        /// skill | runbook
        #[arg(long, default_value = "skill")]
        format: String,
        #[arg(long)]
        name: Option<String>,
        #[arg(long, short = 'o')]
        output: Option<PathBuf>,
    },
    /// Export a session (or --turns range) as schema-validated canonical JSON or Markdown
    Export {
        session_id: String,
        #[arg(long)]
        turns: Option<String>,
        /// canonical | markdown
        #[arg(long, default_value = "canonical")]
        format: String,
        #[arg(long, short = 'o')]
        output: Option<PathBuf>,
    },
    /// Print the Open Agent Session JSON Schema v1 (Draft 2020-12)
    Schema,
    /// Auto-detect installed agents and register agx MCP Server + lifecycle hooks (backup-first, non-destructive)
    Init {
        /// Restrict setup to a single agent (e.g. claude-code, codex, opencode, cline, gemini, kiro, cursor, windsurf)
        #[arg(long)]
        agent: Option<String>,
        /// Preview planned configuration changes without modifying any files
        #[arg(long)]
        dry_run: bool,
        /// Only configure MCP Server entries
        #[arg(long)]
        mcp_only: bool,
        /// Only configure lifecycle hooks
        #[arg(long)]
        hooks_only: bool,
        #[arg(long)]
        json: bool,
    },
    /// Generate a redacted, GitHub-ready PR Reasoning Attachment (Summary, Decisions, Lessons, Excerpt)
    Pr {
        session_id: String,
        /// Optional 1-based inclusive turn range (e.g. 5..12)
        #[arg(long)]
        turns: Option<String>,
        /// Write Markdown to a file instead of stdout
        #[arg(long, short = 'o')]
        output: Option<PathBuf>,
        /// Copy generated PR attachment to clipboard
        #[arg(long)]
        copy: bool,
    },
    /// Link a child session back to a forked branch so lineage stays connected across agents
    Link {
        branch_name: String,
        child_session_id: String,
    },
    /// Diagnose agx hub health (config, E2EE, adapters, MCP wiring, hooks, index, distiller, skills)
    Doctor {
        /// Optional workspace path to include in skill/rule discovery
        #[arg(long)]
        workspace: Option<PathBuf>,
        /// Output machine-readable JSON
        #[arg(long)]
        json: bool,
    },
    /// Manage shared skills, rules, and roles across ~/.agx/skills/ and all installed agents
    Skills {
        #[command(subcommand)]
        action: SkillsAction,
    },
}

#[derive(Subcommand, Debug)]
enum SkillsAction {
    /// List discovered skills, rules, and roles across hub, agents, and workspace
    List {
        #[arg(long)]
        kind: Option<String>,
        #[arg(long)]
        workspace: Option<PathBuf>,
        #[arg(long)]
        json: bool,
    },
    /// Print the redacted content of a skill, rule, or role
    Show {
        name: String,
        #[arg(long)]
        workspace: Option<PathBuf>,
    },
    /// Save a file into ~/.agx/skills/<kind>s/ with automatic secret redaction
    Add {
        name: String,
        /// Path to Markdown/text file to import into the shared hub
        file: PathBuf,
        /// Kind: skill | rule | role
        #[arg(long, default_value = "skill")]
        kind: String,
    },
    /// Install a shared hub skill into target agent directories (shared-agents, claude-code, codex, cline)
    Install {
        name: String,
        #[arg(long = "to")]
        targets: Vec<String>,
        #[arg(long)]
        dry_run: bool,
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

fn branch_to_session(meta: &ForkBranchMeta) -> Session {
    Session {
        id: meta.branch_id.clone(),
        agent: meta.target_agent.clone(),
        host: meta.env_fingerprint.host.clone(),
        is_remote: false,
        shared: false,
        sync_state: SyncState::Local,
        raw_title: format!("[fork:{}] {}", meta.name, meta.root_session_id),
        summary: meta.summary.clone(),
        tags: vec![format!("branch:{}", meta.name)],
        favorite: false,
        cwd: meta.target_cwd.clone(),
        status: "fork".into(),
        model: meta.parent_agent.clone(),
        updated_at: meta.updated_at.clone(),
        mtime: 0.0,
        messages_path: None,
        touched_files: meta.touched_files.clone(),
        used_tools: meta.used_tools.clone(),
        env_fingerprint: Some(meta.env_fingerprint.clone()),
        lineage: Some(meta.lineage.clone()),
    }
}

fn resolve_session_or_branch(
    sessions: &[Session],
    query: &str,
) -> Result<(Session, Vec<NormalizedMessage>)> {
    if let Ok(s) = find_session(sessions, query) {
        let msgs = parse_messages_for_session(s);
        return Ok((s.clone(), msgs));
    }
    if let Ok((meta, msgs)) = load_branch(query) {
        return Ok((branch_to_session(&meta), msgs));
    }
    Err(anyhow!("Session or branch not found: {query}"))
}

fn validate_and_slice_turns(
    msgs: &[NormalizedMessage],
    turns_spec: &str,
) -> Result<(Vec<NormalizedMessage>, [usize; 2])> {
    let (start, raw_end) = parse_turn_range(turns_spec)?;
    let total = msgs.len();
    if total == 0 {
        return Err(anyhow!(
            "Cannot select turn range `{turns_spec}`: session has 0 parsed messages"
        ));
    }
    let eff_end = if raw_end == usize::MAX {
        total
    } else {
        raw_end
    };
    if start > total || eff_end < start || eff_end > total {
        return Err(anyhow!(
            "Turn range {start}..{eff_end} out of bounds (session has {total} turns)"
        ));
    }
    let sliced = slice_messages_by_turn_range(msgs, Some([start, eff_end]));
    Ok((sliced, [start, eff_end]))
}

fn generate_sliced_handoff_pack(
    session: &Session,
    msgs: &[NormalizedMessage],
    turn_range: [usize; 2],
    target_host: &str,
    target_agent: &str,
    target_cwd: &str,
) -> Result<HandoffPack> {
    agx::handoff::generate_handoff_pack_with_messages(
        session,
        msgs,
        Some(turn_range),
        target_host,
        target_agent,
        target_cwd,
    )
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
                    "{:<2} {:<7} {:<14} {:<40} {:<24} ID",
                    "SH", "AGENT", "HOST", "SUMMARY", "WORKSPACE"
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
            let k = store_key(&s.host, &s.agent, &s.id, s.is_remote);
            let s_cwd = s.cwd.clone();
            let s_mtime = s.mtime;
            update_store(|store| {
                let entry = store.entry(k).or_insert_with(CachedSessionMeta::default);
                entry.summary = summary.clone();
                if !tags.is_empty() {
                    entry.tags = tags;
                }
                entry.source = "manual".into();
                entry.cwd = s_cwd;
                entry.mtime = s_mtime;
                entry.updated_at = Utc::now().to_rfc3339();
            })?;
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
            e2ee,
            key_file,
            passphrase_env,
            distiller_preset,
            distiller_mode,
            distiller_endpoint,
            distiller_model,
            distiller_api_key_env,
            embed_mode,
            embed_endpoint,
            embed_model,
            embed_api_key_env,
            auto_sync_rules,
            auto_sync_min_turns,
            auto_sync_agents,
            auto_share_on_match,
        } => {
            cfg = agx::config::load_config_checked()?;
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
                    return Err(anyhow!(
                        "Invalid backend `{b}` (choose `git`, `local`, or `s3`)"
                    ));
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
            if let Some(en) = e2ee {
                cfg.e2ee.enabled = en;
                changed = true;
            }
            if let Some(kf) = key_file {
                cfg.e2ee.key_file = kf;
                changed = true;
            }
            if let Some(pe) = passphrase_env {
                cfg.e2ee.passphrase_env = pe;
                changed = true;
            }
            if let Some(preset) = distiller_preset {
                match preset.trim().to_ascii_lowercase().as_str() {
                    "deepseek" => {
                        cfg.distiller.mode = "openai".into();
                        cfg.distiller.endpoint =
                            "https://api.deepseek.com/v1/chat/completions".into();
                        cfg.distiller.model = "deepseek-chat".into();
                        cfg.distiller.api_key_env = "DEEPSEEK_API_KEY".into();
                        changed = true;
                    }
                    "ollama" => {
                        cfg.distiller.mode = "ollama".into();
                        cfg.distiller.endpoint = "http://127.0.0.1:11434/api/chat".into();
                        cfg.distiller.model = "qwen2.5:7b".into();
                        cfg.distiller.api_key_env.clear();
                        changed = true;
                    }
                    "openai" => {
                        cfg.distiller.mode = "openai".into();
                        cfg.distiller.endpoint =
                            "https://api.openai.com/v1/chat/completions".into();
                        cfg.distiller.model = "gpt-4o-mini".into();
                        cfg.distiller.api_key_env = "OPENAI_API_KEY".into();
                        changed = true;
                    }
                    other => {
                        return Err(anyhow!(
                            "Invalid distiller preset `{other}` (choose `deepseek`, `ollama`, or `openai`)"
                        ));
                    }
                }
            }
            if let Some(dm) = distiller_mode {
                let dml = dm.trim().to_ascii_lowercase();
                if dml != "offline" && dml != "ollama" && dml != "openai" && dml != "http" {
                    return Err(anyhow!(
                        "Invalid distiller mode `{dm}` (choose `offline`, `ollama`, `openai`, or `http`)"
                    ));
                }
                cfg.distiller.mode = dml;
                changed = true;
            }
            if let Some(de) = distiller_endpoint {
                cfg.distiller.endpoint = de;
                changed = true;
            }
            if let Some(dmod) = distiller_model {
                cfg.distiller.model = dmod;
                changed = true;
            }
            if let Some(dkey) = distiller_api_key_env {
                cfg.distiller.api_key_env = dkey;
                changed = true;
            }
            if let Some(em) = embed_mode {
                let eml = em.trim().to_ascii_lowercase();
                if eml != "offline" && eml != "ollama" && eml != "openai" {
                    return Err(anyhow!(
                        "Invalid embed mode `{em}` (choose `offline`, `ollama`, or `openai`)"
                    ));
                }
                cfg.embedding.mode = eml;
                changed = true;
            }
            if let Some(eep) = embed_endpoint {
                cfg.embedding.endpoint = eep;
                changed = true;
            }
            if let Some(emod) = embed_model {
                cfg.embedding.model = emod;
                changed = true;
            }
            if let Some(ekey) = embed_api_key_env {
                cfg.embedding.api_key_env = ekey;
                changed = true;
            }
            if let Some(asr) = auto_sync_rules {
                cfg.auto_sync_rules.enabled = asr;
                changed = true;
            }
            if let Some(mt) = auto_sync_min_turns {
                cfg.auto_sync_rules.min_turns = mt;
                changed = true;
            }
            if !auto_sync_agents.is_empty() {
                cfg.auto_sync_rules.agents = auto_sync_agents;
                changed = true;
            }
            if let Some(asm) = auto_share_on_match {
                cfg.auto_sync_rules.auto_share_on_match = asm;
                changed = true;
            }
            if changed {
                save_config(&cfg)?;
            }
            let safe_view = cfg.redacted_view();
            println!("{}", serde_json::to_string_pretty(&safe_view)?);
        }
        Commands::Share {
            session_id,
            turns,
            push,
        } => {
            let sessions = discover_all_sessions(&host_id, false, true);
            let s = find_session(&sessions, &session_id)?.clone();
            if let Some(t) = turns {
                let (start, end) = parse_turn_range(&t)?;
                mark_session_shared_with_range(&s, true, &host_id, Some([start, end]))?;
                println!(
                    "Marked {}:{} as SHARED (turns {}..={}).",
                    s.agent,
                    s.id,
                    start,
                    if end == usize::MAX {
                        "end".to_string()
                    } else {
                        end.to_string()
                    }
                );
            } else {
                mark_session_shared(&s, true, &host_id)?;
                println!("Marked {}:{} as SHARED.", s.agent, s.id);
            }
            if push || cfg.auto_sync {
                let refreshed = discover_all_sessions(&host_id, false, true);
                let rep = sync_push(&cfg, &refreshed, false)?;
                println!("{}", rep.message);
                for b in rep.blocked {
                    eprintln!("BLOCKED: {b}");
                }
            }
        }
        Commands::Unshare { session_id, push } => {
            let sessions = discover_all_sessions(&host_id, false, true);
            let s = find_session(&sessions, &session_id)?.clone();
            mark_session_shared(&s, false, &host_id)?;
            println!(
                "Unmarked {}:{} from shared set (original file preserved).",
                s.agent, s.id
            );
            if push || cfg.auto_sync {
                let refreshed = discover_all_sessions(&host_id, false, true);
                let rep = sync_push(&cfg, &refreshed, false)?;
                println!("{}", rep.message);
                for b in rep.blocked {
                    eprintln!("BLOCKED: {b}");
                }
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
            "status" => {
                let sessions = discover_all_sessions(&host_id, false, true);
                let st = sync_status(&cfg, &sessions);
                println!("Backend:         {}", st.backend);
                println!("Configured:      {}", st.configured);
                println!(
                    "Target:          {}",
                    if st.target.is_empty() {
                        "(none)"
                    } else {
                        &st.target
                    }
                );
                println!("Host / Scope:    {} ({})", st.host_name, st.branch);
                println!("Auto-Sync:       {}", st.auto_sync);
                println!("Ready Locally:   {}", st.ready_locally);
                println!("Shared Local:    {}", st.shared_local);
                println!("Remote Shared:   {}", st.remote_sessions);
            }
            other => {
                return Err(anyhow!(
                    "Unknown sync action `{other}` (choose `on`, `off`, or `status`)"
                ));
            }
        },
        Commands::Handoff {
            session_id,
            to,
            cwd,
            turns,
            launch,
            copy,
            export: _,
        } => {
            let sessions = discover_all_sessions(&host_id, false, true);
            let s = find_session(&sessions, &session_id)?.clone();
            let target_agent = to.unwrap_or_else(|| s.agent.clone());
            if find_adapter(&target_agent).is_none() {
                return Err(anyhow!(
                    "Unsupported target agent `{target_agent}` (choose: claude-code, codex, cline, kiro, gemini, or configured custom adapter)"
                ));
            }
            let fallback_cwd = std::env::current_dir()
                .map(|p| p.to_string_lossy().into_owned())
                .unwrap_or_default();
            let target_cwd = cwd.unwrap_or_else(|| auto_match_local_cwd(&s, &fallback_cwd));
            let pack = if let Some(t) = turns {
                let all_msgs = parse_messages_for_session(&s);
                let (sliced, range) = validate_and_slice_turns(&all_msgs, &t)?;
                generate_sliced_handoff_pack(
                    &s,
                    &sliced,
                    range,
                    &host_id,
                    &target_agent,
                    &target_cwd,
                )?
            } else {
                generate_handoff_pack(&s, &host_id, &target_agent, &target_cwd)?
            };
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
        Commands::Hook {
            kind,
            action,
            arg3,
            payload,
            sync,
            session,
            cwd,
        } => {
            let kind_low = kind.trim().to_ascii_lowercase();
            match kind_low.as_str() {
                "pre-handoff" => {
                    let act = action.as_deref().unwrap_or("init");
                    if act == "init" {
                        let path = init_pre_handoff_hook()?;
                        println!("Created PreHandoff hook template at: {}", path.display());
                    } else {
                        return Err(anyhow!("Usage: agx hook pre-handoff init"));
                    }
                }
                "worker" => {
                    let act = action.as_deref().unwrap_or("run");
                    if act.eq_ignore_ascii_case("run") {
                        let count = run_hook_worker(&cfg)?;
                        println!("Processed {count} queued hook event(s).");
                    } else {
                        return Err(anyhow!("Usage: agx hook worker run"));
                    }
                }
                "snippet" => {
                    let agent = action.or(arg3).ok_or_else(|| {
                        anyhow!("Usage: agx hook snippet <claude-code|cline|codex>")
                    })?;
                    println!("{}", hook_snippet(&agent)?);
                }
                "status" => {
                    print!("{}", hook_status(&cfg)?);
                }
                "claude-code" | "claude" | "cline" | "codex" => {
                    let raw_payload = if let Some(p) = payload {
                        Some(p)
                    } else if let Some(a3) = arg3 {
                        Some(a3)
                    } else if !std::io::stdin().is_terminal() {
                        const MAX_HOOK_STDIN_BYTES: u64 = 2 * 1024 * 1024;
                        let mut buf = String::new();
                        std::io::stdin()
                            .take(MAX_HOOK_STDIN_BYTES)
                            .read_to_string(&mut buf)?;
                        if buf.trim().is_empty() {
                            None
                        } else {
                            Some(buf)
                        }
                    } else {
                        None
                    };
                    let res = handle_hook_invocation(
                        &cfg,
                        &kind,
                        action.as_deref(),
                        raw_payload.as_deref(),
                        sync,
                        session.as_deref(),
                        cwd.as_deref(),
                    )?;
                    println!("{}", serde_json::to_string_pretty(&res)?);
                }
                _ => {
                    return Err(anyhow!(
                        "Unsupported hook kind `{kind}` (expected: pre-handoff, claude-code, cline, codex, worker, snippet, status)"
                    ));
                }
            }
        }
        Commands::Mcp { workspace } => {
            serve_stdio(McpServerConfig { workspace })?;
        }
        Commands::Fork {
            session_or_branch,
            from_turn,
            name,
            to,
            cwd,
            handoff,
        } => {
            if let Some(ref target_agent) = to {
                if find_adapter(target_agent).is_none() {
                    return Err(anyhow!("Unsupported target agent `{target_agent}`"));
                }
            }
            let meta = fork_session(
                &session_or_branch,
                from_turn,
                &name,
                to.as_deref(),
                cwd.as_deref(),
                handoff,
            )?;
            println!("Forked Branch: {}", meta.branch_id);
            println!("Name:          {}", meta.name);
            println!("Root Session:  {}", meta.root_session_id);
            println!("Fork Turn:     {}", meta.fork_turn);
            println!("Target Agent:  {}", meta.target_agent);
            println!("Target CWD:    {}", meta.target_cwd);
            println!("Turns:         {}", meta.turn_count);
        }
        Commands::Branches { session_id, json } => {
            let branches = list_branches(session_id.as_deref())?;
            if json {
                println!("{}", serde_json::to_string_pretty(&branches)?);
            } else if branches.is_empty() {
                println!("No forked branches found under ~/.agx/forks/.");
            } else {
                println!(
                    "{:<28} {:<16} {:<18} {:<5} {:<12} {:<6} UPDATED",
                    "BRANCH_ID", "NAME", "PARENT", "TURN", "TARGET", "TURNS"
                );
                for b in branches {
                    let bid: String = b.branch_id.chars().take(26).collect();
                    let name: String = b.name.chars().take(14).collect();
                    let parent: String = b.parent_id.chars().take(16).collect();
                    println!(
                        "{:<28} {:<16} {:<18} {:<5} {:<12} {:<6} {}",
                        bid, name, parent, b.fork_turn, b.target_agent, b.turn_count, b.updated_at
                    );
                }
            }
        }
        Commands::Diff {
            left_ref,
            right_ref,
            json,
        } => {
            let diff = diff_refs(&left_ref, &right_ref)?;
            if json {
                println!("{}", serde_json::to_string_pretty(&diff)?);
            } else {
                println!("Diff: {} vs {}", diff.left_label, diff.right_label);
                println!(
                    "Turns: left={}, right={}, common_prefix={}",
                    diff.left_total_turns, diff.right_total_turns, diff.common_prefix_turns
                );
                if !diff.left_divergent_turns.is_empty() {
                    println!(
                        "\n--- Left Divergent Turns ({}) ---",
                        diff.left_divergent_turns.len()
                    );
                    for (t, m) in &diff.left_divergent_turns {
                        let snippet: String =
                            m.text.trim().replace('\n', " ").chars().take(120).collect();
                        println!("  [Turn {t} · {}] {snippet}", m.role);
                    }
                }
                if !diff.right_divergent_turns.is_empty() {
                    println!(
                        "\n+++ Right Divergent Turns ({}) +++",
                        diff.right_divergent_turns.len()
                    );
                    for (t, m) in &diff.right_divergent_turns {
                        let snippet: String =
                            m.text.trim().replace('\n', " ").chars().take(120).collect();
                        println!("  [Turn {t} · {}] {snippet}", m.role);
                    }
                }
                if !diff.decisions_added_left.is_empty() || !diff.decisions_added_right.is_empty() {
                    println!("\nDecisions Diff:");
                    for d in &diff.decisions_added_left {
                        println!("  - {d}");
                    }
                    for d in &diff.decisions_added_right {
                        println!("  + {d}");
                    }
                }
                if !diff.lessons_added_left.is_empty() || !diff.lessons_added_right.is_empty() {
                    println!("\nLessons Diff:");
                    for l in &diff.lessons_added_left {
                        println!("  - {l}");
                    }
                    for l in &diff.lessons_added_right {
                        println!("  + {l}");
                    }
                }
                if !diff.files_only_left.is_empty() || !diff.files_only_right.is_empty() {
                    println!("\nTouched Files Diff:");
                    for f in &diff.files_only_left {
                        println!("  - {f}");
                    }
                    for f in &diff.files_only_right {
                        println!("  + {f}");
                    }
                }
                if !diff.tools_only_left.is_empty() || !diff.tools_only_right.is_empty() {
                    println!("\nUsed Tools Diff:");
                    for t in &diff.tools_only_left {
                        println!("  - {t}");
                    }
                    for t in &diff.tools_only_right {
                        println!("  + {t}");
                    }
                }
                println!(
                    "\nEnv Diff: {} critical, {} warn, {} info",
                    diff.env_diff.critical.len(),
                    diff.env_diff.warn.len(),
                    diff.env_diff.info.len()
                );
            }
        }
        Commands::Checkout {
            branch_name,
            to,
            cwd,
            copy,
            launch,
        } => {
            if let Some(ref target_agent) = to {
                if find_adapter(target_agent).is_none() {
                    return Err(anyhow!("Unsupported target agent `{target_agent}`"));
                }
            }
            let pack = checkout_branch(&branch_name, to.as_deref(), cwd.as_deref())?;
            println!("Handoff Pack: {}", pack.handoff_md_path.display());
            println!("Transcript:   {}", pack.transcript_md_path.display());
            println!("Target Agent: {}", pack.target_agent);
            println!("Target CWD:   {}", pack.target_cwd);
            if copy {
                let how = copy_to_clipboard(&pack.pointer_prompt)?;
                println!("Clipboard:    {how}");
            }
            if launch {
                launch_handoff_interactive(&pack)?;
            }
        }
        Commands::Index { force } => {
            let idx = SearchIndex::open_default()?;
            let updated = sync_full_search_index(&idx, &host_id, true, force)?;
            let total = idx.doc_count()?;
            println!("Indexed {updated} updated document(s) ({total} total in index).");
        }
        Commands::Search {
            query,
            mode,
            agent,
            cwd,
            limit,
            json,
        } => {
            let parsed_mode: SearchMode = mode.parse()?;
            let idx = SearchIndex::open_default()?;
            let _ = sync_full_search_index(&idx, &host_id, true, false)?;
            let filter = SearchFilter {
                agent,
                cwd,
                include_remote: true,
                include_forks: true,
            };
            let hits = idx.search(&query, parsed_mode, &filter, limit)?;
            if json {
                println!("{}", serde_json::to_string_pretty(&hits)?);
            } else if hits.is_empty() {
                println!("No matching sessions found.");
            } else {
                println!(
                    "{:<6} {:<11} {:<14} {:<38} {:<22} ID",
                    "SCORE", "AGENT", "HOST", "SUMMARY", "WORKSPACE"
                );
                for h in hits {
                    let title = if !h.summary.is_empty() {
                        &h.summary
                    } else {
                        &h.raw_title
                    };
                    let title_short: String = title.chars().take(36).collect();
                    let ws_short: String = shorten_path(&h.cwd).chars().take(20).collect();
                    println!(
                        "{:<6.3} {:<11} {:<14} {:<38} {:<22} {}",
                        h.score,
                        agent_badge_label(&h.agent),
                        h.host,
                        title_short,
                        ws_short,
                        h.id
                    );
                }
            }
        }
        Commands::Distill {
            query,
            sessions,
            top,
            format,
            name,
            output,
        } => {
            let fmt_low = format.trim().to_ascii_lowercase();
            if fmt_low != "skill" && fmt_low != "runbook" {
                return Err(anyhow!(
                    "Invalid distill format `{format}` (choose `skill` or `runbook`)"
                ));
            }
            let discovered = discover_all_sessions(&host_id, false, true);
            let mut selected: Vec<(Session, Vec<NormalizedMessage>)> = Vec::new();

            if let Some(sess_arg) = sessions {
                for raw_id in sess_arg.split(',').map(str::trim).filter(|s| !s.is_empty()) {
                    selected.push(resolve_session_or_branch(&discovered, raw_id)?);
                }
            } else if let Some(ref q) = query {
                let idx = SearchIndex::open_default()?;
                let _ = sync_full_search_index(&idx, &host_id, true, false)?;
                let hits =
                    idx.search(q, SearchMode::Hybrid, &SearchFilter::default(), top.max(1))?;
                for h in hits {
                    if h.is_fork {
                        if let Ok((meta, msgs)) = load_branch(&h.id) {
                            selected.push((branch_to_session(&meta), msgs));
                        }
                    } else if let Ok(pair) = resolve_session_or_branch(&discovered, &h.id) {
                        selected.push(pair);
                    }
                }
            } else {
                return Err(anyhow!(
                    "Provide a search <query> or --sessions <id1,id2,...> to distill"
                ));
            }

            if selected.is_empty() {
                return Err(anyhow!("No matching sessions found to distill"));
            }

            let knowledge = distill_multi_session(
                &cfg,
                query.as_deref().unwrap_or(""),
                name.as_deref(),
                &selected,
            );
            let out_path = write_distilled_output(&knowledge, &fmt_low, output.as_deref())?;
            println!(
                "Distilled {} session(s) -> {}",
                selected.len(),
                out_path.display()
            );
        }
        Commands::Export {
            session_id,
            turns,
            format,
            output,
        } => {
            let fmt_low = format.trim().to_ascii_lowercase();
            if fmt_low != "canonical" && fmt_low != "markdown" {
                return Err(anyhow!(
                    "Invalid export format `{format}` (choose `canonical` or `markdown`)"
                ));
            }
            let discovered = discover_all_sessions(&host_id, true, true);
            let (s, all_msgs) = resolve_session_or_branch(&discovered, &session_id)?;
            if s.status == "locked" {
                return Err(anyhow!(
                    "Session {}:{} is E2EE-locked; configure AGX_E2EE_PASSPHRASE or key_file first",
                    s.agent,
                    s.id
                ));
            }
            let (sliced_msgs, range_opt) = if let Some(t) = turns {
                let (sl, rng) = validate_and_slice_turns(&all_msgs, &t)?;
                (sl, Some(rng))
            } else {
                (all_msgs, None)
            };

            let rendered = if fmt_low == "canonical" {
                let canonical = session_to_canonical(&s, &sliced_msgs, range_opt);
                let val = serde_json::to_value(&canonical)?;
                validate_canonical_session(&schema_value(), &val)?;
                serde_json::to_string_pretty(&canonical)? + "\n"
            } else {
                render_indexed_transcript(&s, &sliced_msgs)
            };

            if let Some(out_path) = output {
                agx::config::assert_safe_output_path(&out_path)?;
                agx::store::atomic_write_bytes(&out_path, rendered.as_bytes())?;
                println!("Exported ({fmt_low}) -> {}", out_path.display());
            } else {
                print!("{rendered}");
            }
        }
        Commands::Schema => {
            print!("{AGENT_SESSION_SCHEMA_V1}");
        }
        Commands::Init {
            agent,
            dry_run,
            mcp_only,
            hooks_only,
            json,
        } => {
            let report = run_init(&InitOptions {
                agent_filter: agent,
                dry_run,
                mcp_only,
                hooks_only,
                agx_bin_override: None,
            })?;
            if json {
                println!("{}", serde_json::to_string_pretty(&report)?);
            } else {
                println!(
                    "agx init ({}) · detected: {}",
                    if report.dry_run { "dry-run" } else { "applied" },
                    if report.detected_agents.is_empty() {
                        "none".to_string()
                    } else {
                        report.detected_agents.join(", ")
                    }
                );
                for a in &report.actions {
                    let glyph = match a.status.as_str() {
                        "configured" => "✓",
                        "already_configured" => "·",
                        "dry_run" => "~",
                        _ => "○",
                    };
                    println!(
                        "  {glyph} [{:<11} {:<11}] {} ({})",
                        a.agent, a.component, a.detail, a.target_path
                    );
                }
                if cfg.distiller.mode.eq_ignore_ascii_case("offline") {
                    println!(
                        "\nTip: Enable high-quality auto-distillation (per-turn summaries, Decisions & Lessons):"
                    );
                    println!("  agx config --distiller-preset deepseek   # uses $DEEPSEEK_API_KEY + deepseek-chat");
                    println!("  agx config --distiller-preset ollama     # uses local Ollama (qwen2.5:7b)");
                }
            }
        }
        Commands::Pr {
            session_id,
            turns,
            output,
            copy,
        } => {
            let discovered = discover_all_sessions(&host_id, true, true);
            let s = find_session(&discovered, &session_id)?.clone();
            let att = generate_pr_attachment(&s, turns.as_deref())?;
            if copy {
                let how = copy_to_clipboard(&att.markdown)?;
                eprintln!(
                    "[agx] {how} ({}/{} turns, {} secret(s) redacted)",
                    att.included_turns, att.total_turns, att.redacted_secrets
                );
            }
            if let Some(out_path) = output {
                agx::config::assert_safe_output_path(&out_path)?;
                agx::store::atomic_write_bytes(&out_path, att.markdown.as_bytes())?;
                println!(
                    "Wrote PR reasoning attachment ({}/{} turns, {} secret(s) redacted) -> {}",
                    att.included_turns,
                    att.total_turns,
                    att.redacted_secrets,
                    out_path.display()
                );
            } else {
                print!("{}", att.markdown);
            }
        }
        Commands::Link {
            branch_name,
            child_session_id,
        } => {
            let discovered = discover_all_sessions(&host_id, true, true);
            let child = find_session(&discovered, &child_session_id)?.clone();
            let meta = link_child_session_to_branch(&branch_name, &child, &host_id)?;
            println!(
                "Linked {}:{} -> branch {} (root: {}, {} linked child(ren))",
                child.agent,
                child.id,
                meta.branch_id,
                meta.root_session_id,
                meta.linked_child_sessions.len()
            );
        }
        Commands::Doctor { workspace, json } => {
            let cwd_fallback = std::env::current_dir().ok();
            let ws = workspace.as_deref().or(cwd_fallback.as_deref());
            let report = run_doctor(ws)?;
            if json {
                println!("{}", serde_json::to_string_pretty(&report)?);
            } else {
                println!(
                    "agx doctor — hub: {} (host: {})",
                    report.agx_home, report.host_name
                );
                for c in &report.checks {
                    let badge = match c.status.as_str() {
                        "ok" => "[OK]  ",
                        "warn" => "[WARN]",
                        _ => "[INFO]",
                    };
                    println!("  {badge} {:<10} {}", c.category, c.detail);
                }
            }
        }
        Commands::Skills { action } => match action {
            SkillsAction::List {
                kind,
                workspace,
                json,
            } => {
                let cwd_fallback = std::env::current_dir().ok();
                let ws = workspace.as_deref().or(cwd_fallback.as_deref());
                let items: Vec<_> = list_skills(ws)
                    .into_iter()
                    .filter(|s| {
                        kind.as_deref()
                            .map(|k| s.kind.eq_ignore_ascii_case(k))
                            .unwrap_or(true)
                    })
                    .collect();
                if json {
                    println!("{}", serde_json::to_string_pretty(&items)?);
                } else if items.is_empty() {
                    println!("No skills, rules, or roles discovered yet. Add one with `agx skills add <name> <file>`.");
                } else {
                    for s in items {
                        println!(
                            "{:<14} {:<6} {:<24} {}",
                            s.source, s.kind, s.name, s.summary
                        );
                    }
                }
            }
            SkillsAction::Show { name, workspace } => {
                let cwd_fallback = std::env::current_dir().ok();
                let ws = workspace.as_deref().or(cwd_fallback.as_deref());
                let (_rec, content) = get_skill(&name, ws)?;
                print!("{content}");
            }
            SkillsAction::Add { name, file, kind } => {
                let raw = fs::read_to_string(&file)?;
                let saved = save_skill(&name, &kind, &raw)?;
                println!("Saved shared {kind} `{name}` -> {}", saved.display());
            }
            SkillsAction::Install {
                name,
                targets,
                dry_run,
            } => {
                let cwd_fallback = std::env::current_dir().ok();
                let results =
                    install_skill_to_agents(&name, &targets, cwd_fallback.as_deref(), dry_run)?;
                for r in results {
                    println!("{r}");
                }
            }
        },
    }
    Ok(())
}

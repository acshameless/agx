mod adapters;
mod config;
mod env_diff;
mod handoff;
mod model;
mod redact;
mod sync;
mod tui;

use anyhow::Result;
use clap::{Parser, Subcommand};

#[derive(Parser)]
#[command(
    name = "agx",
    version,
    about = "Agent Session eXchange (agx) - k9s-style TUI for Claude Code, Codex, Cline, Kiro & Gemini CLI"
)]
struct Cli {
    #[command(subcommand)]
    command: Option<Commands>,
}

#[derive(Subcommand)]
enum Commands {
    /// Launch k9s-style TUI or list sessions across all coding agents
    Find {
        /// Optional keyword filter
        keyword: Option<String>,
        /// Plain-text list output without TUI
        #[arg(short, long)]
        list: bool,
        /// Include non-interactive / temporary noise sessions
        #[arg(short, long)]
        all: bool,
    },
    /// Configure GitHub sync repository and host identity
    Config {
        #[command(subcommand)]
        action: ConfigAction,
    },
    /// Pull shared sessions from the configured GitHub sync repo
    Pull,
    /// Push shared sessions to permanent branch host/<host_id> and merge into main
    Push,
    /// Generate a Cross-Machine / Cross-Agent Handoff Pack (handoff.md + transcript.md)
    Handoff {
        /// Session ID to hand off
        session_id: String,
        /// Target agent (e.g. claude-code, codex, cline, kiro, gemini)
        #[arg(long, default_value = "claude-code")]
        to: String,
        /// Target working directory (defaults to current directory)
        #[arg(long)]
        cwd: Option<String>,
    },
}

#[derive(Subcommand)]
enum ConfigAction {
    /// Set a config value (repo | host-name | auto-sync | redact-secrets)
    Set { key: String, value: String },
    /// Show current configuration
    Show,
}

fn main() -> Result<()> {
    let cli = Cli::parse();
    let mut cfg = config::load_config();

    match cli.command {
        Some(Commands::Config { action }) => match action {
            ConfigAction::Set { key, value } => {
                match key.to_lowercase().replace('-', "_").as_str() {
                    "repo" => cfg.repo = value,
                    "host_name" => cfg.host_name = config::sanitize_host_id(&value),
                    "auto_sync" => cfg.auto_sync = matches!(value.as_str(), "1" | "true" | "on" | "yes"),
                    "redact_secrets" => cfg.redact_secrets = matches!(value.as_str(), "1" | "true" | "on" | "yes"),
                    other => anyhow::bail!("Unsupported config key: {other}"),
                }
                config::save_config(&cfg)?;
                println!("[OK] Updated ~/.agx/config.json");
            }
            ConfigAction::Show => {
                println!("{}", serde_json::to_string_pretty(&cfg)?);
            }
        },
        Some(Commands::Pull) => {
            println!("[OK] {}", sync::pull()?);
        }
        Some(Commands::Push) => {
            println!("[OK] {}", sync::push()?);
        }
        Some(Commands::Handoff { session_id, to, cwd }) => {
            let sessions = adapters::discover_all_local(&cfg.host_name, true);
            let Some(target) = sessions.into_iter().find(|s| s.id == session_id) else {
                anyhow::bail!("Session not found: {session_id}");
            };
            let target_cwd = cwd.unwrap_or_else(|| {
                std::env::current_dir()
                    .map(|p| p.to_string_lossy().into_owned())
                    .unwrap_or_default()
            });
            let pack = handoff::generate_handoff_pack(&target, &cfg.host_name, &to, &target_cwd)?;
            println!("[OK] Handoff Pack ready: {}", pack.handoff_path.display());
            println!("[OK] Archive ready     : {}", pack.transcript_path.display());
            println!("[OK] Pointer prompt    : {}", pack.pointer_prompt);
        }
        Some(Commands::Find { keyword, list, all }) => {
            let mut sessions = adapters::discover_all_local(&cfg.host_name, all);
            if let Some(kw) = keyword {
                let k = kw.to_lowercase();
                sessions.retain(|s| {
                    s.id.to_lowercase().contains(&k)
                        || s.raw_title.to_lowercase().contains(&k)
                        || s.summary.to_lowercase().contains(&k)
                        || s.cwd.to_lowercase().contains(&k)
                        || s.agent.to_lowercase().contains(&k)
                });
            }
            if list {
                for s in &sessions {
                    println!("{} | {} | {} | {}", s.agent, s.id, s.cwd, s.raw_title);
                }
            } else if let Some(sel) = tui::run_tui(sessions, &cfg.host_name)? {
                println!("Selected [{}] {} ({})", sel.agent, sel.id, sel.cwd);
            }
        }
        None => {
            let sessions = adapters::discover_all_local(&cfg.host_name, false);
            if let Some(sel) = tui::run_tui(sessions, &cfg.host_name)? {
                println!("Selected [{}] {} ({})", sel.agent, sel.id, sel.cwd);
            }
        }
    }
    Ok(())
}

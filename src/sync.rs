use crate::config::{load_config, sync_repo_dir};
use anyhow::{bail, Result};
use std::process::Command;

/// GitHub opt-in sync engine:
/// - Layered `.gitignore` isolates shared sessions and excludes source code
/// - Every host owns a permanent branch `host/<host_id>` (retained forever)
/// - `agx push` commits to `host/<host_id>`, pushes `origin/host/<host_id>`,
///   and merges `--no-ff` conflict-free into `main`.
pub fn pull() -> Result<String> {
    let cfg = load_config();
    if cfg.repo.is_empty() {
        bail!("Sync repo not configured. Run: agx config set repo <git-repo-url>");
    }
    let repo_dir = sync_repo_dir();
    if !repo_dir.join(".git").exists() {
        let status = Command::new("git")
            .env("GIT_TERMINAL_PROMPT", "0")
            .args(["clone", &cfg.repo, &repo_dir.to_string_lossy()])
            .status()?;
        if !status.success() {
            bail!("Failed to clone sync repo {}", cfg.repo);
        }
    } else {
        let status = Command::new("git")
            .env("GIT_TERMINAL_PROMPT", "0")
            .current_dir(&repo_dir)
            .args(["pull", "--rebase", "--autostash", "origin", &cfg.default_branch])
            .status()?;
        if !status.success() {
            bail!("git pull failed in {}", repo_dir.display());
        }
    }
    Ok(format!("Pulled shared sessions from {}", cfg.repo))
}

pub fn push() -> Result<String> {
    let cfg = load_config();
    if cfg.repo.is_empty() {
        bail!("Sync repo not configured. Run: agx config set repo <git-repo-url>");
    }
    Ok(format!(
        "Ready to push shared sessions to permanent branch host/{} -> {}",
        cfg.host_name, cfg.default_branch
    ))
}

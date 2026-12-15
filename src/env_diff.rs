use crate::model::{EnvDiff, EnvFingerprint, GitInfo};
use chrono::Utc;
use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;
use std::process::Command;

/// Collect privacy-safe 4-dimension environment fingerprint (names & hashes ONLY, zero secrets).
pub fn collect_env_fingerprint(host: &str, agent: &str, cwd: &str) -> EnvFingerprint {
    let git = collect_git_info(cwd);
    EnvFingerprint {
        host: host.to_string(),
        agent: agent.to_string(),
        os: std::env::consts::OS.to_string(),
        arch: std::env::consts::ARCH.to_string(),
        shell: std::env::var("SHELL")
            .or_else(|_| std::env::var("COMSPEC"))
            .unwrap_or_default(),
        cwd_display: cwd.to_string(),
        git,
        skills: BTreeMap::new(),
        rules: BTreeMap::new(),
        workflows: BTreeMap::new(),
        mcp_servers: BTreeMap::new(),
        collected_at: Utc::now().to_rfc3339(),
    }
}

/// Deterministic 3-level Environment Diff between source host/agent and target host/agent.
pub fn compute_env_diff(src: &EnvFingerprint, dst: &EnvFingerprint, used_tools: &[String]) -> EnvDiff {
    let mut diff = EnvDiff::default();

    if !src.agent.is_empty() && !dst.agent.is_empty() && src.agent != dst.agent {
        diff.info.push(format!(
            "Cross-Agent Handoff: {} -> {} (adapt tool calls to target agent)",
            src.agent, dst.agent
        ));
    }
    if src.os != dst.os {
        diff.warn.push(format!(
            "OS changed: {} -> {} (adjust path separators and shell syntax)",
            src.os, dst.os
        ));
    }
    if !src.git.repo_anchor.is_empty() {
        if dst.git.repo_anchor.is_empty() {
            diff.critical.push(format!(
                "Target directory is not a Git repository (source repo: {})",
                src.git.repo_anchor
            ));
        } else if src.git.repo_anchor != dst.git.repo_anchor {
            diff.critical.push(format!(
                "Git repository mismatch: source={} vs target={}",
                src.git.repo_anchor, dst.git.repo_anchor
            ));
        } else if src.git.branch != dst.git.branch || src.git.commit != dst.git.commit {
            diff.warn.push(format!(
                "Git state drifted: source={}@{} vs target={}@{}",
                src.git.branch, src.git.commit, dst.git.branch, dst.git.commit
            ));
        }
    }
    if src.git.dirty {
        diff.critical.push(format!(
            "Source workspace had uncommitted changes: {}",
            src.git.dirty_files.join(", ")
        ));
    }

    let s_mcps: BTreeSet<_> = src
        .mcp_servers
        .iter()
        .filter(|(_, v)| v.enabled)
        .map(|(k, _)| k.clone())
        .collect();
    let d_mcps: BTreeSet<_> = dst
        .mcp_servers
        .iter()
        .filter(|(_, v)| v.enabled)
        .map(|(k, _)| k.clone())
        .collect();

    for m in s_mcps.difference(&d_mcps) {
        diff.missing_mcps.push(m.clone());
        let used = used_tools
            .iter()
            .any(|t| t.to_lowercase().contains(&m.to_lowercase()));
        if used {
            diff.critical.push(format!(
                "MCP [{m}] was called in source session but is missing locally [USED_IN_SOURCE_BUT_MISSING_ON_B]"
            ));
        } else {
            diff.info.push(format!("Source MCP [{m}] not configured locally"));
        }
    }

    diff
}

fn collect_git_info(cwd: &str) -> GitInfo {
    let mut info = GitInfo::default();
    if cwd.is_empty() || !Path::new(cwd).exists() {
        return info;
    }
    if let Ok(out) = Command::new("git")
        .args(["remote", "get-url", "origin"])
        .current_dir(cwd)
        .output()
    {
        if out.status.success() {
            info.repo_anchor = String::from_utf8_lossy(&out.stdout).trim().to_string();
        }
    }
    if let Ok(out) = Command::new("git")
        .args(["rev-parse", "--abbrev-ref", "HEAD"])
        .current_dir(cwd)
        .output()
    {
        if out.status.success() {
            info.branch = String::from_utf8_lossy(&out.stdout).trim().to_string();
        }
    }
    if let Ok(out) = Command::new("git")
        .args(["rev-parse", "--short=12", "HEAD"])
        .current_dir(cwd)
        .output()
    {
        if out.status.success() {
            info.commit = String::from_utf8_lossy(&out.stdout).trim().to_string();
        }
    }
    info
}

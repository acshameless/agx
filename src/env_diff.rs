use crate::model::{EnvDiff, EnvFingerprint, GitInfo, McpSafeInfo, NamedHash};
use chrono::Utc;
use serde_json::Value;
use sha2::{Digest, Sha256};
use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::Path;
use std::process::Command;

pub fn shorten_path(path: &str) -> String {
    if path.is_empty() {
        return "(no cwd)".into();
    }
    if let Some(home) = dirs::home_dir() {
        if let Ok(rel) = Path::new(path).strip_prefix(&home) {
            let rel_s = rel.to_string_lossy().replace('\\', "/");
            return if rel_s.is_empty() {
                "~".into()
            } else {
                format!("~/{rel_s}")
            };
        }
    }
    path.replace('\\', "/")
}

pub fn normalize_git_remote(url: &str) -> String {
    let u = url.trim();
    if u.is_empty() {
        return String::new();
    }
    let (host, path) = if !u.contains("://") && u.contains(':') {
        let mut parts = u.splitn(2, ':');
        let auth = parts.next().unwrap_or("");
        let rest = parts.next().unwrap_or("");
        let host = auth.split('@').next_back().unwrap_or(auth);
        (host, rest)
    } else {
        let after_scheme = u.split("://").nth(1).unwrap_or(u);
        let mut parts = after_scheme.splitn(2, '/');
        let auth = parts.next().unwrap_or("");
        let rest = parts.next().unwrap_or("");
        let host = auth.split('@').next_back().unwrap_or(auth);
        (host, rest)
    };
    let clean_path = path.trim_matches('/').trim_end_matches(".git");
    if host.is_empty() {
        u.to_lowercase()
    } else {
        format!("{}/{}", host.to_lowercase(), clean_path.to_lowercase())
    }
}

fn sha256_file_short(path: &Path) -> String {
    let Ok(bytes) = fs::read(path) else {
        return String::new();
    };
    let mut h = Sha256::new();
    h.update(&bytes);
    format!("{:x}", h.finalize()).chars().take(12).collect()
}

fn scan_named_items(
    dir: &Path,
    scope: &str,
    is_skill_dir: bool,
    out: &mut BTreeMap<String, NamedHash>,
) {
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let p = entry.path();
        let name = entry.file_name().to_string_lossy().to_string();
        if name.starts_with('.') {
            continue;
        }
        if is_skill_dir {
            let skill_md = p.join("SKILL.md");
            if p.is_dir() && skill_md.is_file() {
                out.insert(
                    name,
                    NamedHash {
                        scope: scope.into(),
                        sha: sha256_file_short(&skill_md),
                    },
                );
            }
        } else if p.is_file() {
            let ext = p
                .extension()
                .and_then(|e| e.to_str())
                .unwrap_or("")
                .to_lowercase();
            if ext == "md" || ext == "txt" {
                out.insert(
                    name,
                    NamedHash {
                        scope: scope.into(),
                        sha: sha256_file_short(&p),
                    },
                );
            }
        }
    }
}

/// Strictly allowlisted MCP server scanner: ONLY collects server names, enabled flag,
/// command basename, and env KEY names. NEVER reads secret values, tokens, or headers.
fn scan_mcp_servers_safe() -> BTreeMap<String, McpSafeInfo> {
    let mut out = BTreeMap::new();
    let Some(home) = dirs::home_dir() else {
        return out;
    };
    let candidates = [
        home.join(".claude.json"),
        home.join(".cline/data/settings/cline_mcp_settings.json"),
        home.join(".gemini/settings.json"),
        home.join(".gemini/antigravity/mcp_config.json"),
        home.join(".kiro/settings/mcp.json"),
        home.join(".cursor/mcp.json"),
        home.join(".codeium/windsurf/mcp_config.json"),
    ];
    for cfg_path in candidates {
        let Ok(raw) = fs::read_to_string(&cfg_path) else {
            continue;
        };
        let Ok(val) = serde_json::from_str::<Value>(&raw) else {
            continue;
        };
        let Some(map) = val.get("mcpServers").and_then(|v| v.as_object()) else {
            continue;
        };
        for (name, spec) in map {
            let Some(obj) = spec.as_object() else {
                continue;
            };
            let cmd_base = obj
                .get("command")
                .and_then(|v| v.as_str())
                .and_then(|s| Path::new(s).file_name())
                .and_then(|f| f.to_str())
                .unwrap_or("")
                .to_string();
            let env_keys: Vec<String> = obj
                .get("env")
                .and_then(|v| v.as_object())
                .map(|m| m.keys().cloned().collect())
                .unwrap_or_default();
            let disabled = obj
                .get("disabled")
                .and_then(|v| v.as_bool())
                .unwrap_or(false);
            out.insert(
                name.clone(),
                McpSafeInfo {
                    enabled: !disabled,
                    command: cmd_base,
                    env_keys,
                },
            );
        }
    }
    out
}

/// Collect privacy-safe 4-dimension environment fingerprint (names & hashes ONLY, zero secrets).
pub fn collect_env_fingerprint(host: &str, agent: &str, cwd: &str) -> EnvFingerprint {
    let target_cwd = if !cwd.trim().is_empty() {
        cwd.trim().to_string()
    } else {
        std::env::current_dir()
            .map(|p| p.to_string_lossy().into_owned())
            .unwrap_or_default()
    };

    let git = collect_git_info(&target_cwd);
    let mut skills = BTreeMap::new();
    let mut rules = BTreeMap::new();
    let mut workflows = BTreeMap::new();

    if let Some(home) = dirs::home_dir() {
        scan_named_items(&home.join(".agents/skills"), "global", true, &mut skills);
        scan_named_items(&home.join(".cline/skills"), "global", true, &mut skills);
        scan_named_items(&home.join(".claude/skills"), "global", true, &mut skills);
        scan_named_items(
            &home.join("Documents/Cline/Rules"),
            "global",
            false,
            &mut rules,
        );
        scan_named_items(
            &home.join("Documents/Cline/Workflows"),
            "global",
            false,
            &mut workflows,
        );
    }
    if !target_cwd.is_empty() && Path::new(&target_cwd).exists() {
        let tw = Path::new(&target_cwd);
        scan_named_items(&tw.join(".agents/skills"), "workspace", true, &mut skills);
        scan_named_items(&tw.join(".cline/skills"), "workspace", true, &mut skills);
        scan_named_items(&tw.join(".clinerules"), "workspace", false, &mut rules);
        scan_named_items(
            &tw.join(".clinerules/workflows"),
            "workspace",
            false,
            &mut workflows,
        );
        for single_rule in ["CLAUDE.md", "AGENTS.md", ".clinerules"] {
            let rp = tw.join(single_rule);
            if rp.is_file() {
                rules.insert(
                    single_rule.into(),
                    NamedHash {
                        scope: "workspace".into(),
                        sha: sha256_file_short(&rp),
                    },
                );
            }
        }
    }

    let shell = std::env::var("SHELL")
        .or_else(|_| std::env::var("COMSPEC"))
        .ok()
        .and_then(|s| {
            Path::new(&s)
                .file_name()
                .map(|f| f.to_string_lossy().into_owned())
        })
        .unwrap_or_default();

    EnvFingerprint {
        host: host.to_string(),
        agent: agent.to_string(),
        os: std::env::consts::OS.to_string(),
        arch: std::env::consts::ARCH.to_string(),
        shell,
        cwd_display: shorten_path(&target_cwd),
        git,
        skills,
        rules,
        workflows,
        mcp_servers: scan_mcp_servers_safe(),
        collected_at: Utc::now().to_rfc3339(),
    }
}

/// Deterministic 3-level Environment Diff between source host/agent and target host/agent.
pub fn compute_env_diff(
    src: &EnvFingerprint,
    dst: &EnvFingerprint,
    used_tools: &[String],
) -> EnvDiff {
    let mut diff = EnvDiff::default();

    if !src.agent.is_empty() && !dst.agent.is_empty() && src.agent != dst.agent {
        diff.info.push(format!(
            "Cross-Agent Handoff: {} -> {} (adapt tool calls to target agent)",
            src.agent, dst.agent
        ));
    }
    if !src.os.is_empty() && !dst.os.is_empty() && src.os != dst.os {
        diff.warn.push(format!(
            "OS changed: {} ({}) -> {} ({}) (adjust path separators & shell commands)",
            src.os, src.shell, dst.os, dst.shell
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
        } else {
            if !src.git.branch.is_empty()
                && !dst.git.branch.is_empty()
                && src.git.branch != dst.git.branch
            {
                diff.warn.push(format!(
                    "Git branch differs: source={} vs target={}",
                    src.git.branch, dst.git.branch
                ));
            }
            if !src.git.commit.is_empty()
                && !dst.git.commit.is_empty()
                && src.git.commit != dst.git.commit
            {
                diff.warn.push(format!(
                    "Git commit drifted: source={} vs target={} (re-read files before editing)",
                    src.git.commit, dst.git.commit
                ));
            }
        }
    }
    if src.git.dirty {
        diff.critical.push(format!(
            "Source host had uncommitted changes: {}",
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
            diff.info
                .push(format!("Source MCP [{m}] not configured locally"));
        }
    }

    for (label, s_map, d_map, store_missing) in [
        ("Skills", &src.skills, &dst.skills, true),
        ("Rules", &src.rules, &dst.rules, false),
        ("Workflows", &src.workflows, &dst.workflows, false),
    ] {
        let missing: Vec<String> = s_map
            .keys()
            .filter(|k| !d_map.contains_key(*k))
            .cloned()
            .collect();
        let changed: Vec<String> = s_map
            .iter()
            .filter_map(|(k, sv)| {
                d_map
                    .get(k)
                    .filter(|dv| dv.sha != sv.sha)
                    .map(|_| k.clone())
            })
            .collect();
        if !missing.is_empty() {
            diff.warn
                .push(format!("Missing {label} locally: {}", missing.join(", ")));
            if store_missing {
                diff.missing_skills = missing;
            } else if label == "Rules" {
                diff.missing_rules = missing;
            }
        }
        if !changed.is_empty() {
            diff.warn.push(format!(
                "{label} content hash differs (target version is authoritative): {}",
                changed.join(", ")
            ));
        }
    }

    if src.cwd_display != dst.cwd_display {
        diff.info.push(format!(
            "Path mapping: {} -> {}",
            src.cwd_display, dst.cwd_display
        ));
    }

    diff
}

fn collect_git_info(cwd: &str) -> GitInfo {
    let mut info = GitInfo::default();
    if cwd.is_empty() || !Path::new(cwd).exists() {
        return info;
    }
    let git_out_raw = |args: &[&str]| -> Option<String> {
        Command::new("git")
            .env("GIT_TERMINAL_PROMPT", "0")
            .env("GIT_OPTIONAL_LOCKS", "0")
            .args([
                "-c",
                "core.fsmonitor=false",
                "-c",
                "core.untrackedCache=false",
                "--no-optional-locks",
            ])
            .args(args)
            .current_dir(cwd)
            .output()
            .ok()
            .filter(|o| o.status.success())
            .map(|o| String::from_utf8_lossy(&o.stdout).into_owned())
    };
    let git_out =
        |args: &[&str]| -> Option<String> { git_out_raw(args).map(|s| s.trim().to_string()) };
    if let Some(top) = git_out(&["rev-parse", "--show-toplevel"]) {
        if let (Ok(top_p), Ok(cur_p)) = (
            Path::new(&top).canonicalize(),
            Path::new(cwd).canonicalize(),
        ) {
            if let Ok(rel) = cur_p.strip_prefix(&top_p) {
                let s = rel.to_string_lossy().replace('\\', "/");
                info.repo_rel_cwd = if s == "." { String::new() } else { s };
            }
        }
        if let Some(rem) = git_out(&["remote", "get-url", "origin"]) {
            info.repo_anchor = normalize_git_remote(&rem);
        }
        if let Some(br) = git_out(&["rev-parse", "--abbrev-ref", "HEAD"]) {
            info.branch = br;
        }
        if let Some(sha) = git_out(&["rev-parse", "--short=12", "HEAD"]) {
            info.commit = sha;
        }
        if let Some(st) = git_out_raw(&["status", "--porcelain"]) {
            let files: Vec<String> = st
                .lines()
                .filter_map(|l| {
                    // Porcelain v1 lines are `XY <path>` (2 ASCII status chars + space).
                    // Use char-safe slicing so non-ASCII filenames never panic.
                    let mut chars = l.chars();
                    let _x = chars.next()?;
                    let _y = chars.next()?;
                    let _sp = chars.next()?;
                    let rest = chars.as_str().trim();
                    if rest.is_empty() {
                        None
                    } else {
                        Some(rest.to_string())
                    }
                })
                .take(15)
                .collect();
            info.dirty = !files.is_empty();
            info.dirty_files = files;
        }
    }
    info
}

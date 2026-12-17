use crate::handoff::init_pre_handoff_hook;
use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::fs;
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, Default)]
pub struct InitOptions {
    pub agent_filter: Option<String>,
    pub dry_run: bool,
    pub mcp_only: bool,
    pub hooks_only: bool,
    pub agx_bin_override: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct InitActionReport {
    pub agent: String,
    pub component: String, // "mcp" | "hook" | "pre-handoff"
    pub target_path: String,
    pub status: String, // "configured" | "already_configured" | "dry_run" | "skipped_not_installed"
    pub detail: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct InitReport {
    pub agx_bin: String,
    pub dry_run: bool,
    pub detected_agents: Vec<String>,
    pub actions: Vec<InitActionReport>,
}

fn resolve_agx_bin(override_bin: Option<&str>) -> String {
    if let Some(b) = override_bin.filter(|s| !s.trim().is_empty()) {
        return b.trim().to_string();
    }
    if let Ok(exe) = std::env::current_exe() {
        if let Some(name) = exe.file_name().and_then(|n| n.to_str()) {
            if name == "agx" || name == "agx.exe" {
                return exe.to_string_lossy().into_owned();
            }
        }
    }
    "agx".to_string()
}

fn backup_once(path: &Path) -> Result<()> {
    if !path.is_file() {
        return Ok(());
    }
    let bak = PathBuf::from(format!("{}.agx.bak", path.display()));
    if !bak.exists() {
        fs::copy(path, &bak)
            .with_context(|| format!("failed to backup {} to {}", path.display(), bak.display()))?;
    }
    Ok(())
}

fn atomic_write_str(path: &Path, content: &str) -> Result<()> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }
    let tmp = PathBuf::from(format!("{}.agx.tmp", path.display()));
    fs::write(&tmp, content)?;
    fs::rename(&tmp, path)?;
    Ok(())
}

fn merge_json_mcp_server(
    agent: &str,
    path: &Path,
    agx_bin: &str,
    dry_run: bool,
) -> Result<InitActionReport> {
    let mut root: Value = if path.is_file() {
        let raw = fs::read_to_string(path).unwrap_or_default();
        if raw.trim().is_empty() {
            json!({})
        } else {
            serde_json::from_str(&raw)
                .with_context(|| format!("invalid JSON in {}", path.display()))?
        }
    } else {
        json!({})
    };

    let obj = root
        .as_object_mut()
        .ok_or_else(|| anyhow::anyhow!("{} root must be a JSON object", path.display()))?;
    let servers = obj
        .entry("mcpServers")
        .or_insert_with(|| json!({}))
        .as_object_mut()
        .ok_or_else(|| anyhow::anyhow!("mcpServers in {} is not an object", path.display()))?;

    let desired = json!({
        "command": agx_bin,
        "args": ["mcp"]
    });

    if servers.get("agx") == Some(&desired) {
        return Ok(InitActionReport {
            agent: agent.into(),
            component: "mcp".into(),
            target_path: path.display().to_string(),
            status: "already_configured".into(),
            detail: "mcpServers.agx already registered".into(),
        });
    }

    if dry_run {
        return Ok(InitActionReport {
            agent: agent.into(),
            component: "mcp".into(),
            target_path: path.display().to_string(),
            status: "dry_run".into(),
            detail: format!("would register mcpServers.agx ({agx_bin} mcp)"),
        });
    }

    backup_once(path)?;
    servers.insert("agx".into(), desired);
    let rendered = serde_json::to_string_pretty(&root)? + "\n";
    atomic_write_str(path, &rendered)?;

    Ok(InitActionReport {
        agent: agent.into(),
        component: "mcp".into(),
        target_path: path.display().to_string(),
        status: "configured".into(),
        detail: format!("registered mcpServers.agx ({agx_bin} mcp)"),
    })
}

fn configure_claude_stop_hook(
    path: &Path,
    agx_bin: &str,
    dry_run: bool,
) -> Result<InitActionReport> {
    let hook_cmd = format!("{agx_bin} hook claude-code stop");
    let mut root: Value = if path.is_file() {
        let raw = fs::read_to_string(path).unwrap_or_default();
        if raw.trim().is_empty() {
            json!({})
        } else {
            serde_json::from_str(&raw)
                .with_context(|| format!("invalid JSON in {}", path.display()))?
        }
    } else {
        json!({})
    };

    let already = root
        .pointer("/hooks/Stop")
        .and_then(|v| v.as_array())
        .map(|arr| {
            arr.iter()
                .any(|entry| entry.to_string().contains("hook claude-code stop"))
        })
        .unwrap_or(false);

    if already {
        return Ok(InitActionReport {
            agent: "claude-code".into(),
            component: "hook".into(),
            target_path: path.display().to_string(),
            status: "already_configured".into(),
            detail: "Claude Code Stop hook already registered".into(),
        });
    }

    if dry_run {
        return Ok(InitActionReport {
            agent: "claude-code".into(),
            component: "hook".into(),
            target_path: path.display().to_string(),
            status: "dry_run".into(),
            detail: format!("would add Stop hook `{hook_cmd}`"),
        });
    }

    backup_once(path)?;
    let obj = root
        .as_object_mut()
        .ok_or_else(|| anyhow::anyhow!("{} root must be a JSON object", path.display()))?;
    let hooks = obj
        .entry("hooks")
        .or_insert_with(|| json!({}))
        .as_object_mut()
        .ok_or_else(|| anyhow::anyhow!("hooks in {} is not an object", path.display()))?;
    let stop_arr = hooks
        .entry("Stop")
        .or_insert_with(|| json!([]))
        .as_array_mut()
        .ok_or_else(|| anyhow::anyhow!("hooks.Stop in {} is not an array", path.display()))?;

    stop_arr.push(json!({
        "hooks": [
            {
                "type": "command",
                "command": hook_cmd
            }
        ]
    }));

    atomic_write_str(path, &(serde_json::to_string_pretty(&root)? + "\n"))?;
    Ok(InitActionReport {
        agent: "claude-code".into(),
        component: "hook".into(),
        target_path: path.display().to_string(),
        status: "configured".into(),
        detail: "registered Claude Code Stop lifecycle hook".into(),
    })
}

fn configure_codex_toml(
    path: &Path,
    agx_bin: &str,
    want_mcp: bool,
    want_hook: bool,
    dry_run: bool,
) -> Result<Vec<InitActionReport>> {
    let mut reports = Vec::new();
    let existing = if path.is_file() {
        fs::read_to_string(path).unwrap_or_default()
    } else {
        String::new()
    };

    let mut updated = existing.clone();
    let mut changed = false;

    if want_mcp {
        if existing.contains("[mcp_servers.agx]") {
            reports.push(InitActionReport {
                agent: "codex".into(),
                component: "mcp".into(),
                target_path: path.display().to_string(),
                status: "already_configured".into(),
                detail: "[mcp_servers.agx] already present".into(),
            });
        } else {
            let block = format!(
                "\n[mcp_servers.agx]\ncommand = {:?}\nargs = [\"mcp\"]\n",
                agx_bin
            );
            updated.push_str(&block);
            changed = true;
            reports.push(InitActionReport {
                agent: "codex".into(),
                component: "mcp".into(),
                target_path: path.display().to_string(),
                status: if dry_run { "dry_run" } else { "configured" }.into(),
                detail: "added [mcp_servers.agx] to Codex config.toml".into(),
            });
        }
    }

    if want_hook {
        if existing.contains("hook\", \"codex\", \"notify") || existing.contains("hook codex notify") {
            reports.push(InitActionReport {
                agent: "codex".into(),
                component: "hook".into(),
                target_path: path.display().to_string(),
                status: "already_configured".into(),
                detail: "Codex notify hook already present".into(),
            });
        } else {
            let line = format!(
                "notify = [{:?}, \"hook\", \"codex\", \"notify\"]\n",
                agx_bin
            );
            // Place top-level `notify` before any `[table]` header so TOML stays valid
            if let Some(pos) = updated.find("\n[") {
                updated.insert_str(pos + 1, &format!("{line}\n"));
            } else if updated.starts_with('[') {
                updated = format!("{line}\n{updated}");
            } else {
                if !updated.is_empty() && !updated.ends_with('\n') {
                    updated.push('\n');
                }
                updated.push_str(&line);
            }
            changed = true;
            reports.push(InitActionReport {
                agent: "codex".into(),
                component: "hook".into(),
                target_path: path.display().to_string(),
                status: if dry_run { "dry_run" } else { "configured" }.into(),
                detail: "added Codex notify lifecycle hook".into(),
            });
        }
    }

    if changed && !dry_run {
        backup_once(path)?;
        atomic_write_str(path, &updated)?;
    }

    Ok(reports)
}

fn configure_cline_hook(path: &Path, agx_bin: &str, dry_run: bool) -> Result<InitActionReport> {
    if path.is_file() {
        let existing = fs::read_to_string(path).unwrap_or_default();
        if existing.contains("hook cline task-complete") {
            return Ok(InitActionReport {
                agent: "cline".into(),
                component: "hook".into(),
                target_path: path.display().to_string(),
                status: "already_configured".into(),
                detail: "Cline TaskComplete hook already configured".into(),
            });
        }
    }
    if dry_run {
        return Ok(InitActionReport {
            agent: "cline".into(),
            component: "hook".into(),
            target_path: path.display().to_string(),
            status: "dry_run".into(),
            detail: format!("would write Cline TaskComplete hook invoking `{agx_bin} hook cline task-complete`"),
        });
    }

    backup_once(path)?;
    let script = format!(
        "#!/usr/bin/env sh\n# Managed by agx init\n{:?} hook cline task-complete\n",
        agx_bin
    );
    atomic_write_str(path, &script)?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = fs::set_permissions(path, fs::Permissions::from_mode(0o755));
    }

    Ok(InitActionReport {
        agent: "cline".into(),
        component: "hook".into(),
        target_path: path.display().to_string(),
        status: "configured".into(),
        detail: "installed executable Cline TaskComplete hook".into(),
    })
}

/// Auto-detect installed coding agents and configure agx MCP Server + lifecycle hooks non-destructively.
/// Never touches native session/chat history files.
pub fn run_init(opts: &InitOptions) -> Result<InitReport> {
    let home = dirs::home_dir().ok_or_else(|| anyhow::anyhow!("Unable to resolve HOME directory"))?;
    let agx_bin = resolve_agx_bin(opts.agx_bin_override.as_deref());
    let want_mcp = !opts.hooks_only;
    let want_hooks = !opts.mcp_only;

    let filter = opts
        .agent_filter
        .as_deref()
        .map(|s| s.trim().to_ascii_lowercase());
    let allow = |id: &str| -> bool {
        filter
            .as_deref()
            .map(|f| f == id || id.starts_with(f))
            .unwrap_or(true)
    };

    let mut detected_agents = Vec::new();
    let mut actions = Vec::new();

    // 1. Claude Code
    if allow("claude-code") {
        let installed = home.join(".claude").is_dir()
            || home.join(".claude.json").is_file()
            || filter.as_deref() == Some("claude-code");
        if installed {
            detected_agents.push("claude-code".into());
            if want_mcp {
                actions.push(merge_json_mcp_server(
                    "claude-code",
                    &home.join(".claude.json"),
                    &agx_bin,
                    opts.dry_run,
                )?);
            }
            if want_hooks {
                actions.push(configure_claude_stop_hook(
                    &home.join(".claude/settings.json"),
                    &agx_bin,
                    opts.dry_run,
                )?);
            }
        }
    }

    // 2. OpenAI Codex
    if allow("codex") {
        let installed = home.join(".codex").is_dir() || filter.as_deref() == Some("codex");
        if installed {
            detected_agents.push("codex".into());
            actions.extend(configure_codex_toml(
                &home.join(".codex/config.toml"),
                &agx_bin,
                want_mcp,
                want_hooks,
                opts.dry_run,
            )?);
        }
    }

    // 3. Cline CLI
    if allow("cline") {
        let installed = home.join(".cline").is_dir() || filter.as_deref() == Some("cline");
        if installed {
            detected_agents.push("cline".into());
            if want_mcp {
                actions.push(merge_json_mcp_server(
                    "cline",
                    &home.join(".cline/data/settings/cline_mcp_settings.json"),
                    &agx_bin,
                    opts.dry_run,
                )?);
            }
            if want_hooks {
                actions.push(configure_cline_hook(
                    &home.join(".cline/hooks/TaskComplete"),
                    &agx_bin,
                    opts.dry_run,
                )?);
            }
        }
    }

    // 4. Kiro
    if allow("kiro") {
        let installed = home.join(".kiro").is_dir() || filter.as_deref() == Some("kiro");
        if installed {
            detected_agents.push("kiro".into());
            if want_mcp {
                actions.push(merge_json_mcp_server(
                    "kiro",
                    &home.join(".kiro/settings/mcp.json"),
                    &agx_bin,
                    opts.dry_run,
                )?);
            }
        }
    }

    // 5. Gemini CLI
    if allow("gemini") {
        let installed = home.join(".gemini").is_dir() || filter.as_deref() == Some("gemini");
        if installed {
            detected_agents.push("gemini".into());
            if want_mcp {
                actions.push(merge_json_mcp_server(
                    "gemini",
                    &home.join(".gemini/config/mcp_config.json"),
                    &agx_bin,
                    opts.dry_run,
                )?);
            }
        }
    }

    // 6. Ensure ~/.agx/hooks/PreHandoff template exists
    if want_hooks && filter.is_none() {
        let pre_path = if cfg!(windows) {
            home.join(".agx/hooks/PreHandoff.ps1")
        } else {
            home.join(".agx/hooks/PreHandoff")
        };
        if pre_path.is_file() {
            actions.push(InitActionReport {
                agent: "agx".into(),
                component: "pre-handoff".into(),
                target_path: pre_path.display().to_string(),
                status: "already_configured".into(),
                detail: "PreHandoff hook already exists".into(),
            });
        } else if opts.dry_run {
            actions.push(InitActionReport {
                agent: "agx".into(),
                component: "pre-handoff".into(),
                target_path: pre_path.display().to_string(),
                status: "dry_run".into(),
                detail: "would initialize PreHandoff hook template".into(),
            });
        } else {
            let created = init_pre_handoff_hook()?;
            actions.push(InitActionReport {
                agent: "agx".into(),
                component: "pre-handoff".into(),
                target_path: created.display().to_string(),
                status: "configured".into(),
                detail: "initialized PreHandoff hook template".into(),
            });
        }
    }

    Ok(InitReport {
        agx_bin,
        dry_run: opts.dry_run,
        detected_agents,
        actions,
    })
}

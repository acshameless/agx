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
        let bytes = fs::read(path)
            .with_context(|| format!("failed to read {} for backup", path.display()))?;
        crate::store::atomic_write_bytes(&bak, &bytes)
            .with_context(|| format!("failed to backup {} to {}", path.display(), bak.display()))?;
    }
    Ok(())
}

fn shell_single_quote(s: &str) -> String {
    #[cfg(windows)]
    {
        format!("\"{}\"", s.replace('"', "\\\""))
    }
    #[cfg(not(windows))]
    {
        format!("'{}'", s.replace('\'', "'\\''"))
    }
}

fn atomic_write_str(path: &Path, content: &str) -> Result<()> {
    use std::io::Write;
    use std::time::{SystemTime, UNIX_EPOCH};

    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }

    #[cfg(unix)]
    let target_mode: u32 = {
        use std::os::unix::fs::PermissionsExt;
        fs::metadata(path)
            .map(|m| m.permissions().mode() & 0o777)
            .unwrap_or(0o600)
    };

    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    let tmp = PathBuf::from(format!(
        "{}.agx.{}.{}.tmp",
        path.display(),
        std::process::id(),
        nanos
    ));
    {
        let mut opts = fs::OpenOptions::new();
        opts.write(true).create_new(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            opts.mode(target_mode);
        }
        let mut f = opts.open(&tmp)?;
        f.write_all(content.as_bytes())?;
        f.sync_all()?;
    }
    if let Err(e) = fs::rename(&tmp, path) {
        let _ = fs::remove_file(&tmp);
        return Err(e.into());
    }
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
    let hook_cmd = format!("{} hook claude-code stop", shell_single_quote(agx_bin));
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
        let has_agx_table = existing.lines().any(|l| l.trim() == "[mcp_servers.agx]");
        if has_agx_table {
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
            let candidate = format!("{updated}{block}");
            toml::from_str::<toml::Value>(&candidate).with_context(|| {
                format!(
                    "Refusing to write invalid TOML to {} after adding [mcp_servers.agx]",
                    path.display()
                )
            })?;
            updated = candidate;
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
        let parsed_toml = if existing.trim().is_empty() {
            Ok(toml::Value::Table(toml::map::Map::new()))
        } else {
            toml::from_str::<toml::Value>(&existing)
        };
        let has_agx_notify = existing.contains("hook\", \"codex\", \"notify")
            || existing.contains("hook codex notify");
        let has_other_notify = parsed_toml
            .as_ref()
            .ok()
            .and_then(|v| v.as_table())
            .map(|t| t.contains_key("notify"))
            .unwrap_or(false)
            && !has_agx_notify;

        if has_agx_notify {
            reports.push(InitActionReport {
                agent: "codex".into(),
                component: "hook".into(),
                target_path: path.display().to_string(),
                status: "already_configured".into(),
                detail: "Codex notify hook already present".into(),
            });
        } else if has_other_notify {
            reports.push(InitActionReport {
                agent: "codex".into(),
                component: "hook".into(),
                target_path: path.display().to_string(),
                status: "skipped".into(),
                detail: "Codex config.toml already defines a custom `notify` key; skipped to avoid duplicate TOML key".into(),
            });
        } else {
            let line = format!(
                "notify = [{:?}, \"hook\", \"codex\", \"notify\"]\n",
                agx_bin
            );
            // Prepending top-level `notify` before any `[table]` header keeps TOML valid even
            // when comments, arrays, or multiline strings contain `[`.
            let candidate = if updated.trim().is_empty() {
                line
            } else {
                format!("{line}\n{updated}")
            };
            toml::from_str::<toml::Value>(&candidate).with_context(|| {
                format!(
                    "Refusing to write invalid TOML to {} after adding notify hook",
                    path.display()
                )
            })?;
            updated = candidate;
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
    let existing_opt = if path.is_file() {
        Some(fs::read_to_string(path).unwrap_or_default())
    } else {
        None
    };

    if let Some(ref existing) = existing_opt {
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

    let quoted_cmd = format!("{} hook cline task-complete", shell_single_quote(agx_bin));

    // Preserve any existing custom hook rather than overwriting it destructively.
    let (new_script, detail_msg) = if let Some(existing) = existing_opt {
        let first_line = existing.lines().next().unwrap_or("").trim();
        let is_posix_shell = first_line.is_empty()
            || !first_line.starts_with("#!")
            || first_line.contains("sh")
            || first_line.contains("bash")
            || first_line.contains("zsh");
        if !is_posix_shell {
            return Ok(InitActionReport {
                agent: "cline".into(),
                component: "hook".into(),
                target_path: path.display().to_string(),
                status: "skipped".into(),
                detail: format!(
                    "existing non-shell TaskComplete hook ({first_line}); skipped to avoid overwriting custom logic"
                ),
            });
        }
        let mut merged = existing;
        if !merged.is_empty() && !merged.ends_with('\n') {
            merged.push('\n');
        }
        merged.push_str(&format!("# Added by agx init\n{quoted_cmd}\n"));
        (
            merged,
            "appended agx hook to existing Cline TaskComplete script".to_string(),
        )
    } else {
        (
            format!("#!/usr/bin/env sh\n# Managed by agx init\n{quoted_cmd}\n"),
            "installed executable Cline TaskComplete hook".to_string(),
        )
    };

    if dry_run {
        return Ok(InitActionReport {
            agent: "cline".into(),
            component: "hook".into(),
            target_path: path.display().to_string(),
            status: "dry_run".into(),
            detail: format!("would configure Cline TaskComplete hook invoking `{quoted_cmd}`"),
        });
    }

    backup_once(path)?;
    atomic_write_str(path, &new_script)?;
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
        detail: detail_msg,
    })
}

fn merge_opencode_mcp(path: &Path, agx_bin: &str, dry_run: bool) -> Result<InitActionReport> {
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
    let mcp = obj
        .entry("mcp")
        .or_insert_with(|| json!({}))
        .as_object_mut()
        .ok_or_else(|| anyhow::anyhow!("mcp in {} is not an object", path.display()))?;

    let desired = json!({
        "type": "local",
        "command": [agx_bin, "mcp"],
        "enabled": true
    });

    if mcp.get("agx") == Some(&desired) {
        return Ok(InitActionReport {
            agent: "opencode".into(),
            component: "mcp".into(),
            target_path: path.display().to_string(),
            status: "already_configured".into(),
            detail: "mcp.agx already registered".into(),
        });
    }
    if dry_run {
        return Ok(InitActionReport {
            agent: "opencode".into(),
            component: "mcp".into(),
            target_path: path.display().to_string(),
            status: "dry_run".into(),
            detail: format!("would register mcp.agx ({agx_bin} mcp)"),
        });
    }

    backup_once(path)?;
    mcp.insert("agx".into(), desired);
    let rendered = serde_json::to_string_pretty(&root)? + "\n";
    atomic_write_str(path, &rendered)?;

    Ok(InitActionReport {
        agent: "opencode".into(),
        component: "mcp".into(),
        target_path: path.display().to_string(),
        status: "configured".into(),
        detail: format!("registered mcp.agx ({agx_bin} mcp)"),
    })
}

fn configure_toml_mcp_server(
    agent: &str,
    path: &Path,
    agx_bin: &str,
    dry_run: bool,
) -> Result<InitActionReport> {
    let existing = if path.is_file() {
        fs::read_to_string(path).unwrap_or_default()
    } else {
        String::new()
    };
    if existing.contains("[mcp_servers.agx]") {
        return Ok(InitActionReport {
            agent: agent.into(),
            component: "mcp".into(),
            target_path: path.display().to_string(),
            status: "already_configured".into(),
            detail: "[mcp_servers.agx] already present".into(),
        });
    }
    if dry_run {
        return Ok(InitActionReport {
            agent: agent.into(),
            component: "mcp".into(),
            target_path: path.display().to_string(),
            status: "dry_run".into(),
            detail: format!("would append [mcp_servers.agx] to {}", path.display()),
        });
    }

    let mut updated = existing;
    if !updated.is_empty() && !updated.ends_with('\n') {
        updated.push('\n');
    }
    updated.push_str(&format!(
        "\n[mcp_servers.agx]\ncommand = {:?}\nargs = [\"mcp\"]\n",
        agx_bin
    ));
    toml::from_str::<toml::Value>(&updated)
        .with_context(|| format!("refusing to write invalid TOML to {}", path.display()))?;
    backup_once(path)?;
    atomic_write_str(path, &updated)?;
    Ok(InitActionReport {
        agent: agent.into(),
        component: "mcp".into(),
        target_path: path.display().to_string(),
        status: "configured".into(),
        detail: "added [mcp_servers.agx]".into(),
    })
}

fn configure_hermes_yaml_mcp(
    path: &Path,
    agx_bin: &str,
    dry_run: bool,
) -> Result<InitActionReport> {
    let existing = if path.is_file() {
        fs::read_to_string(path).unwrap_or_default()
    } else {
        String::new()
    };
    let active_lines: Vec<&str> = existing
        .lines()
        .filter(|l| !l.trim_start().starts_with('#'))
        .collect();
    let has_mcp_servers = active_lines
        .iter()
        .any(|l| l.trim_start().starts_with("mcp_servers:"));
    let has_agx = active_lines
        .iter()
        .any(|l| l.trim_start().starts_with("agx:"));
    if has_agx && has_mcp_servers {
        return Ok(InitActionReport {
            agent: "hermes".into(),
            component: "mcp".into(),
            target_path: path.display().to_string(),
            status: "already_configured".into(),
            detail: "mcp_servers.agx already present".into(),
        });
    }
    if has_mcp_servers {
        return Ok(InitActionReport {
            agent: "hermes".into(),
            component: "mcp".into(),
            target_path: path.display().to_string(),
            status: "skipped".into(),
            detail: "mcp_servers already defined in config.yaml; add agx entry manually to preserve YAML layout".into(),
        });
    }
    if dry_run {
        return Ok(InitActionReport {
            agent: "hermes".into(),
            component: "mcp".into(),
            target_path: path.display().to_string(),
            status: "dry_run".into(),
            detail: format!("would register mcp_servers.agx ({agx_bin} mcp)"),
        });
    }
    let mut updated = existing;
    if !updated.is_empty() && !updated.ends_with('\n') {
        updated.push('\n');
    }
    let quoted_bin = serde_json::to_string(agx_bin).unwrap_or_else(|_| "\"agx\"".into());
    updated.push_str(&format!(
        "\nmcp_servers:\n  agx:\n    command: {quoted_bin}\n    args: [\"mcp\"]\n"
    ));
    backup_once(path)?;
    atomic_write_str(path, &updated)?;
    Ok(InitActionReport {
        agent: "hermes".into(),
        component: "mcp".into(),
        target_path: path.display().to_string(),
        status: "configured".into(),
        detail: "added mcp_servers.agx to Hermes config.yaml".into(),
    })
}

/// Auto-detect installed coding agents and configure agx MCP Server + lifecycle hooks non-destructively.
/// Never touches native session/chat history files.
pub fn run_init(opts: &InitOptions) -> Result<InitReport> {
    let home =
        dirs::home_dir().ok_or_else(|| anyhow::anyhow!("Unable to resolve HOME directory"))?;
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
            .map(|f| {
                f == id
                    || (f == "claude" && id == "claude-code")
                    || (f == "gemini-cli" && id == "gemini")
            })
            .unwrap_or(true)
    };

    let mut detected_agents = Vec::new();
    let mut actions = Vec::new();

    // 1. Claude Code
    if allow("claude-code") {
        let installed = home.join(".claude").is_dir()
            || home.join(".claude.json").is_file()
            || filter.is_some();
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
        let installed = home.join(".gemini").is_dir() || filter.is_some();
        if installed {
            detected_agents.push("gemini".into());
            if want_mcp {
                actions.push(merge_json_mcp_server(
                    "gemini",
                    &home.join(".gemini/settings.json"),
                    &agx_bin,
                    opts.dry_run,
                )?);
            }
        }
    }

    // 6. Google Antigravity
    if allow("antigravity") {
        let installed =
            home.join(".gemini/antigravity").is_dir() || filter.as_deref() == Some("antigravity");
        if installed {
            detected_agents.push("antigravity".into());
            if want_mcp {
                actions.push(merge_json_mcp_server(
                    "antigravity",
                    &home.join(".gemini/antigravity/mcp_config.json"),
                    &agx_bin,
                    opts.dry_run,
                )?);
            }
        }
    }

    // 7. OpenCode
    if allow("opencode") {
        let installed = home.join(".config/opencode").is_dir()
            || home.join(".local/share/opencode").is_dir()
            || filter.as_deref() == Some("opencode");
        if installed {
            detected_agents.push("opencode".into());
            if want_mcp {
                actions.push(merge_opencode_mcp(
                    &home.join(".config/opencode/opencode.json"),
                    &agx_bin,
                    opts.dry_run,
                )?);
            }
        }
    }

    // 8. Reasonix
    if allow("reasonix") {
        let installed = home.join(".reasonix").is_dir() || filter.as_deref() == Some("reasonix");
        if installed {
            detected_agents.push("reasonix".into());
            if want_mcp {
                actions.push(configure_toml_mcp_server(
                    "reasonix",
                    &home.join(".reasonix/config.toml"),
                    &agx_bin,
                    opts.dry_run,
                )?);
            }
        }
    }

    // 9. Hermes Agent
    if allow("hermes") {
        let installed = home.join(".hermes").is_dir() || filter.as_deref() == Some("hermes");
        if installed {
            detected_agents.push("hermes".into());
            if want_mcp {
                actions.push(configure_hermes_yaml_mcp(
                    &home.join(".hermes/config.yaml"),
                    &agx_bin,
                    opts.dry_run,
                )?);
            }
        }
    }

    // 10. Cursor
    if allow("cursor") {
        let installed = home.join(".cursor").is_dir() || filter.as_deref() == Some("cursor");
        if installed {
            detected_agents.push("cursor".into());
            if want_mcp {
                actions.push(merge_json_mcp_server(
                    "cursor",
                    &home.join(".cursor/mcp.json"),
                    &agx_bin,
                    opts.dry_run,
                )?);
            }
        }
    }

    // 11. Windsurf
    if allow("windsurf") {
        let installed =
            home.join(".codeium/windsurf").is_dir() || filter.as_deref() == Some("windsurf");
        if installed {
            detected_agents.push("windsurf".into());
            if want_mcp {
                actions.push(merge_json_mcp_server(
                    "windsurf",
                    &home.join(".codeium/windsurf/mcp_config.json"),
                    &agx_bin,
                    opts.dry_run,
                )?);
            }
        }
    }

    // Ensure ~/.agx/hooks/PreHandoff template exists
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

use crate::adapters::all_adapters;
use crate::config::{agx_dir, config_path, index_db_path};
use crate::crypto::resolve_passphrase;
use crate::hooks::hook_status;
use crate::skills::list_skills;
use crate::store::summaries_path;
use anyhow::Result;
use serde::Serialize;
use std::fs;
use std::path::Path;

#[derive(Debug, Clone, Serialize)]
pub struct DoctorCheck {
    pub category: String,
    pub status: String, // "ok" | "warn" | "info"
    pub detail: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct DoctorReport {
    pub agx_home: String,
    pub host_name: String,
    pub backend: String,
    pub checks: Vec<DoctorCheck>,
}

fn check_mcp_file(path: &Path, needle: &str) -> bool {
    fs::read_to_string(path)
        .map(|s| s.contains(needle))
        .unwrap_or(false)
}

fn parse_deadletter_count(hook_status_text: &str) -> usize {
    for line in hook_status_text.lines() {
        let low = line.trim().to_ascii_lowercase();
        if let Some(rest) = low.strip_prefix("deadletter:") {
            if let Ok(n) = rest.trim().parse::<usize>() {
                return n;
            }
        }
    }
    0
}

fn compact_hook_summary(hook_status_text: &str) -> String {
    let mut parts = Vec::new();
    for line in hook_status_text.lines() {
        let t = line.trim();
        let low = t.to_ascii_lowercase();
        if low.starts_with("queued events:")
            || low.starts_with("deadletter:")
            || low.starts_with("worker active:")
        {
            if let Some((k, v)) = t.split_once(':') {
                parts.push(format!("{}: {}", k.trim(), v.trim()));
            }
        }
    }
    if parts.is_empty() {
        "hooks ready".to_string()
    } else {
        parts.join(" | ")
    }
}

pub fn run_doctor(workspace: Option<&Path>) -> Result<DoctorReport> {
    let cfg_res = crate::config::load_config_checked();
    let cfg_err = cfg_res.as_ref().err().map(|e| e.to_string());
    let cfg = cfg_res.unwrap_or_default();
    let home_dir = agx_dir();
    let mut checks = Vec::new();

    // 1. Config & Storage Backend
    let cfg_exists = config_path().is_file();
    let backend = if cfg.is_s3_backend() {
        format!("s3 (bucket={})", cfg.s3_bucket)
    } else if cfg.is_local_backend() {
        format!("local ({})", cfg.local_sync_dir)
    } else if !cfg.repo.is_empty() {
        format!("git ({})", crate::config::redact_url_userinfo(&cfg.repo))
    } else {
        "local-only (no remote sync configured)".into()
    };
    checks.push(DoctorCheck {
        category: "config".into(),
        status: if cfg_err.is_some() {
            "warn"
        } else if cfg_exists {
            "ok"
        } else {
            "info"
        }
        .into(),
        detail: if let Some(err) = cfg_err {
            format!("corrupted config.json: {err}")
        } else {
            format!(
                "backend: {backend} | redact_secrets: {}",
                cfg.redact_secrets
            )
        },
    });

    // 2. E2EE Key status
    if cfg.e2ee.enabled {
        let key_ok = resolve_passphrase(&cfg.e2ee, None).is_ok();
        checks.push(DoctorCheck {
            category: "e2ee".into(),
            status: if key_ok { "ok" } else { "warn" }.into(),
            detail: if key_ok {
                format!(
                    "enabled (passphrase resolved via {})",
                    cfg.e2ee.passphrase_env
                )
            } else {
                format!(
                    "enabled but passphrase not found in env {} or ~/.agx/e2ee.key",
                    cfg.e2ee.passphrase_env
                )
            },
        });
    } else {
        checks.push(DoctorCheck {
            category: "e2ee".into(),
            status: "info".into(),
            detail: "disabled (enable via `agx config --e2ee true`)".into(),
        });
    }

    // 3. Adapters & discovered sessions
    let adapters = all_adapters();
    let mut total_sessions = 0usize;
    let mut active_agents = Vec::new();
    for adapter in &adapters {
        let count = adapter
            .discover_sessions(&cfg.host_name, false)
            .map(|v| v.len())
            .unwrap_or(0);
        if count > 0 {
            total_sessions += count;
            active_agents.push(format!("{}({})", adapter.id(), count));
        }
    }
    checks.push(DoctorCheck {
        category: "adapters".into(),
        status: if total_sessions > 0 { "ok" } else { "info" }.into(),
        detail: format!(
            "{} adapters loaded | {} sessions across: {}",
            adapters.len(),
            total_sessions,
            if active_agents.is_empty() {
                "none yet".to_string()
            } else {
                active_agents.join(", ")
            }
        ),
    });

    // 4. MCP registration check across all 11 mainstream agents wired by `agx init`
    if let Some(user_home) = dirs::home_dir() {
        let mcp_targets = [
            ("claude-code", user_home.join(".claude.json"), "\"agx\""),
            (
                "codex",
                user_home.join(".codex/config.toml"),
                "[mcp_servers.agx]",
            ),
            (
                "cline",
                user_home.join(".cline/data/settings/cline_mcp_settings.json"),
                "\"agx\"",
            ),
            ("gemini", user_home.join(".gemini/settings.json"), "\"agx\""),
            (
                "antigravity",
                user_home.join(".gemini/antigravity/mcp_config.json"),
                "\"agx\"",
            ),
            (
                "opencode",
                user_home.join(".config/opencode/opencode.json"),
                "\"agx\"",
            ),
            (
                "reasonix",
                user_home.join(".reasonix/config.toml"),
                "[mcp_servers.agx]",
            ),
            ("hermes", user_home.join(".hermes/config.yaml"), "agx:"),
            ("kiro", user_home.join(".kiro/settings/mcp.json"), "\"agx\""),
            ("cursor", user_home.join(".cursor/mcp.json"), "\"agx\""),
            (
                "windsurf",
                user_home.join(".codeium/windsurf/mcp_config.json"),
                "\"agx\"",
            ),
        ];
        let wired: Vec<&str> = mcp_targets
            .iter()
            .filter(|(_, p, needle)| check_mcp_file(p, needle))
            .map(|(name, _, _)| *name)
            .collect();
        checks.push(DoctorCheck {
            category: "mcp".into(),
            status: if wired.is_empty() { "warn" } else { "ok" }.into(),
            detail: if wired.is_empty() {
                "no agent MCP configs wired yet (run `agx init`)".into()
            } else {
                format!("wired agents ({}): {}", wired.len(), wired.join(", "))
            },
        });
    }

    // 5. Hook queue & deadletter health
    if let Ok(hs) = hook_status(&cfg) {
        let deadletter = parse_deadletter_count(&hs);
        checks.push(DoctorCheck {
            category: "hooks".into(),
            status: if deadletter > 0 { "warn" } else { "ok" }.into(),
            detail: compact_hook_summary(&hs),
        });
    }

    // 6. Search Index & Store
    let idx_path = index_db_path();
    let idx_bytes = fs::metadata(&idx_path).map(|m| m.len()).unwrap_or(0);
    let store_bytes = fs::metadata(summaries_path()).map(|m| m.len()).unwrap_or(0);
    checks.push(DoctorCheck {
        category: "index".into(),
        status: if idx_bytes > 0 { "ok" } else { "info" }.into(),
        detail: format!(
            "index.db: {} KB | summaries.json: {} KB",
            idx_bytes / 1024,
            store_bytes / 1024
        ),
    });

    // 7. Distiller model status (recognizes openai / ollama / http presets)
    let mode = cfg.distiller.mode.trim().to_ascii_lowercase();
    let distiller_active =
        !mode.is_empty() && mode != "offline" && !cfg.distiller.endpoint.trim().is_empty();
    let distill_status = if distiller_active {
        (
            "ok",
            format!(
                "{} / {} ({})",
                mode, cfg.distiller.model, cfg.distiller.endpoint
            ),
        )
    } else {
        (
            "info",
            "offline heuristic mode (run `agx config --distiller-preset deepseek|ollama` for LLM distillation)".into(),
        )
    };
    checks.push(DoctorCheck {
        category: "distiller".into(),
        status: distill_status.0.into(),
        detail: distill_status.1,
    });

    // 8. Shared Skills / Rules / Roles Hub
    let skills = list_skills(workspace);
    checks.push(DoctorCheck {
        category: "skills".into(),
        status: "ok".into(),
        detail: format!("{} shared skill/rule/role file(s) indexed", skills.len()),
    });

    Ok(DoctorReport {
        agx_home: home_dir.display().to_string(),
        host_name: cfg.host_name,
        backend,
        checks,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_deadletter_count_case_insensitively() {
        let sample =
            "Queue Dir: /tmp/q\nQueued Events:   2\nDeadletter:      3\nWorker Active:   false\n";
        assert_eq!(parse_deadletter_count(sample), 3);
        assert_eq!(
            compact_hook_summary(sample),
            "Queued Events: 2 | Deadletter: 3 | Worker Active: false"
        );
        let zero = "Queued Events: 0\nDeadletter:      0\nWorker Active: false\n";
        assert_eq!(parse_deadletter_count(zero), 0);
    }
}

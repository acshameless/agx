use crate::adapters::all_adapters;
use crate::config::{agx_dir, config_path, index_db_path, load_config};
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

pub fn run_doctor(workspace: Option<&Path>) -> Result<DoctorReport> {
    let cfg = load_config();
    let home_dir = agx_dir();
    let mut checks = Vec::new();

    // 1. Config & Storage Backend
    let cfg_exists = config_path().is_file();
    let backend = if cfg.is_s3_backend() {
        format!("s3 (bucket={})", cfg.s3_bucket)
    } else if cfg.is_local_backend() {
        format!("local ({})", cfg.local_sync_dir)
    } else if !cfg.repo.is_empty() {
        format!("git ({})", cfg.repo)
    } else {
        "local-only (no remote sync configured)".into()
    };
    checks.push(DoctorCheck {
        category: "config".into(),
        status: if cfg_exists { "ok" } else { "info" }.into(),
        detail: format!("backend: {backend} | redact_secrets: {}", cfg.redact_secrets),
    });

    // 2. E2EE Key status
    if cfg.e2ee.enabled {
        let key_ok = resolve_passphrase(&cfg.e2ee, None).is_ok();
        checks.push(DoctorCheck {
            category: "e2ee".into(),
            status: if key_ok { "ok" } else { "warn" }.into(),
            detail: if key_ok {
                format!("enabled (passphrase resolved via {})", cfg.e2ee.passphrase_env)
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

    // 4. MCP registration check across mainstream agents
    if let Some(user_home) = dirs::home_dir() {
        let mcp_targets = [
            ("claude-code", user_home.join(".claude.json"), "\"agx\""),
            ("codex", user_home.join(".codex/config.toml"), "[mcp_servers.agx]"),
            ("gemini", user_home.join(".gemini/settings.json"), "\"agx\""),
            ("antigravity", user_home.join(".gemini/antigravity/mcp_config.json"), "\"agx\""),
            ("opencode", user_home.join(".config/opencode/opencode.json"), "\"agx\""),
            ("kiro", user_home.join(".kiro/settings/mcp.json"), "\"agx\""),
            ("cursor", user_home.join(".cursor/mcp.json"), "\"agx\""),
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
                format!("wired agents: {}", wired.join(", "))
            },
        });
    }

    // 5. Hook queue & deadletter health
    if let Ok(hs) = hook_status(&cfg) {
        let summary = hs
            .lines()
            .map(str::trim)
            .filter(|l| !l.is_empty())
            .collect::<Vec<_>>()
            .join(" | ");
        checks.push(DoctorCheck {
            category: "hooks".into(),
            status: if summary.contains("deadletter: 0") || !summary.contains("deadletter") {
                "ok"
            } else {
                "warn"
            }
            .into(),
            detail: summary,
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

    // 7. Distiller model status
    let distill_status = if cfg.distiller.mode.eq_ignore_ascii_case("http")
        && !cfg.distiller.endpoint.is_empty()
    {
        ("ok", format!("{} ({})", cfg.distiller.model, cfg.distiller.endpoint))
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

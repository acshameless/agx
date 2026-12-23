use crate::config::agx_dir;
use crate::redact::{redact_text, RedactionStats};
use crate::store::atomic_write_bytes;
use anyhow::{anyhow, Result};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::collections::BTreeSet;
use std::fs;
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SkillRecord {
    pub name: String,
    pub kind: String,   // "skill" | "rule" | "role"
    pub source: String, // "agx-hub" | "agx-distilled" | "claude-code" | "codex" | "cline" | "workspace" | "shared-agents"
    pub path: String,
    pub summary: String,
    pub sha256: String,
    pub bytes: usize,
}

pub fn hub_skills_dir() -> PathBuf {
    agx_dir().join("skills")
}

fn short_sha(bytes: &[u8]) -> String {
    let mut h = Sha256::new();
    h.update(bytes);
    format!("{:x}", h.finalize()).chars().take(12).collect()
}

fn sanitize_slug(raw: &str) -> String {
    let s: String = raw
        .trim()
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '-' || c == '_' {
                c.to_ascii_lowercase()
            } else {
                '-'
            }
        })
        .collect();
    let trimmed = s.trim_matches('-').to_string();
    if trimmed.is_empty() {
        "untitled".to_string()
    } else {
        trimmed
    }
}

fn extract_summary(content: &str) -> String {
    let mut in_frontmatter = false;
    for (idx, raw) in content.lines().enumerate() {
        let l = raw.trim();
        if idx == 0 && l == "---" {
            in_frontmatter = true;
            continue;
        }
        if in_frontmatter {
            if l == "---" {
                in_frontmatter = false;
                continue;
            }
            if let Some(rest) = l.strip_prefix("description:") {
                let d = rest.trim().trim_matches('"').trim_matches('\'').trim();
                if !d.is_empty() {
                    return d.chars().take(120).collect();
                }
            }
            continue;
        }
        if l.is_empty() || l.starts_with("```") {
            continue;
        }
        let cleaned = l.trim_start_matches('#').trim();
        if !cleaned.is_empty() {
            return cleaned.chars().take(120).collect();
        }
    }
    String::new()
}

fn is_safe_regular_file(path: &Path) -> bool {
    match fs::symlink_metadata(path) {
        Ok(meta) => !meta.file_type().is_symlink() && meta.file_type().is_file(),
        Err(_) => false,
    }
}

fn scan_markdown_dir(
    dir: &Path,
    kind: &str,
    source: &str,
    out: &mut Vec<SkillRecord>,
    seen: &mut BTreeSet<String>,
) {
    if let Ok(meta) = fs::symlink_metadata(dir) {
        if meta.file_type().is_symlink() {
            return;
        }
    }
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let Ok(ft) = entry.file_type() else {
            continue;
        };
        if ft.is_symlink() {
            continue;
        }
        let p = entry.path();
        if ft.is_dir() {
            let skill_md = p.join("SKILL.md");
            if is_safe_regular_file(&skill_md) {
                let name = entry.file_name().to_string_lossy().to_string();
                push_skill_file(&skill_md, &name, kind, source, out, seen);
            }
        } else if ft.is_file() {
            let ext = p.extension().and_then(|e| e.to_str()).unwrap_or("");
            if ext.eq_ignore_ascii_case("md") || ext.eq_ignore_ascii_case("txt") {
                let name = p
                    .file_stem()
                    .and_then(|s| s.to_str())
                    .unwrap_or("skill")
                    .to_string();
                push_skill_file(&p, &name, kind, source, out, seen);
            }
        }
    }
}

fn push_skill_file(
    path: &Path,
    name: &str,
    kind: &str,
    source: &str,
    out: &mut Vec<SkillRecord>,
    seen: &mut BTreeSet<String>,
) {
    if !is_safe_regular_file(path) {
        return;
    }
    let key = path.to_string_lossy().to_string();
    if !seen.insert(key.clone()) {
        return;
    }
    let Ok(raw) = fs::read_to_string(path) else {
        return;
    };
    let mut rstats = RedactionStats::default();
    let summary = redact_text(&extract_summary(&raw), &mut rstats);
    out.push(SkillRecord {
        name: name.to_string(),
        kind: kind.to_string(),
        source: source.to_string(),
        path: key,
        summary,
        sha256: short_sha(raw.as_bytes()),
        bytes: raw.len(),
    });
}

/// Discover all shared Skills, Rules, and Roles across `~/.agx/skills/`, `~/.agx/distilled/`,
/// agent-native skill directories (read-only), and the optional active workspace.
pub fn list_skills(workspace: Option<&Path>) -> Vec<SkillRecord> {
    let mut out = Vec::new();
    let mut seen = BTreeSet::new();

    // 1. Canonical agx Hub vault (`~/.agx/skills/`)
    let hub = hub_skills_dir();
    scan_markdown_dir(&hub, "skill", "agx-hub", &mut out, &mut seen);
    scan_markdown_dir(&hub.join("skills"), "skill", "agx-hub", &mut out, &mut seen);
    scan_markdown_dir(&hub.join("rules"), "rule", "agx-hub", &mut out, &mut seen);
    scan_markdown_dir(&hub.join("roles"), "role", "agx-hub", &mut out, &mut seen);

    // 2. Distilled playbooks (`~/.agx/distilled/`)
    scan_markdown_dir(
        &agx_dir().join("distilled"),
        "skill",
        "agx-distilled",
        &mut out,
        &mut seen,
    );

    // 3. Agent-native directories (strictly read-only, symlinks rejected)
    if let Some(home) = dirs::home_dir() {
        scan_markdown_dir(
            &home.join(".agents/skills"),
            "skill",
            "shared-agents",
            &mut out,
            &mut seen,
        );
        scan_markdown_dir(
            &home.join(".claude/skills"),
            "skill",
            "claude-code",
            &mut out,
            &mut seen,
        );
        scan_markdown_dir(
            &home.join(".codex/skills"),
            "skill",
            "codex",
            &mut out,
            &mut seen,
        );
        scan_markdown_dir(
            &home.join(".cline/rules"),
            "rule",
            "cline",
            &mut out,
            &mut seen,
        );
        scan_markdown_dir(
            &home.join(".gemini/skills"),
            "skill",
            "gemini",
            &mut out,
            &mut seen,
        );
        scan_markdown_dir(
            &home.join(".kiro/steering"),
            "rule",
            "kiro",
            &mut out,
            &mut seen,
        );
        scan_markdown_dir(
            &home.join(".config/opencode/skills"),
            "skill",
            "opencode",
            &mut out,
            &mut seen,
        );
        scan_markdown_dir(
            &home.join(".cursor/rules"),
            "rule",
            "cursor",
            &mut out,
            &mut seen,
        );
        let claude_md = home.join(".claude/CLAUDE.md");
        if is_safe_regular_file(&claude_md) {
            push_skill_file(
                &claude_md,
                "global-claude-md",
                "rule",
                "claude-code",
                &mut out,
                &mut seen,
            );
        }
    }

    // 4. Optional workspace-level rules & skills (symlinks rejected)
    if let Some(ws) = workspace {
        scan_markdown_dir(
            &ws.join(".agents/skills"),
            "skill",
            "workspace",
            &mut out,
            &mut seen,
        );
        scan_markdown_dir(
            &ws.join(".claude/skills"),
            "skill",
            "workspace",
            &mut out,
            &mut seen,
        );
        for fname in ["AGENTS.md", "CLAUDE.md", ".cursorrules"] {
            let fp = ws.join(fname);
            if is_safe_regular_file(&fp) {
                push_skill_file(&fp, fname, "rule", "workspace", &mut out, &mut seen);
            }
        }
    }

    out.sort_by(|a, b| a.source.cmp(&b.source).then(a.name.cmp(&b.name)));
    out
}

/// Resolve a skill/rule/role by exact name, case-insensitive prefix, or path, returning redacted content.
pub fn get_skill(name_or_path: &str, workspace: Option<&Path>) -> Result<(SkillRecord, String)> {
    let q = name_or_path.trim().to_ascii_lowercase();
    if q.is_empty() {
        return Err(anyhow!("Skill name cannot be empty"));
    }
    let all = list_skills(workspace);
    let matched = all
        .iter()
        .find(|s| s.name.to_ascii_lowercase() == q || s.path.to_ascii_lowercase() == q)
        .or_else(|| {
            all.iter()
                .find(|s| s.name.to_ascii_lowercase().starts_with(&q))
        })
        .or_else(|| {
            all.iter()
                .find(|s| s.name.to_ascii_lowercase().contains(&q))
        })
        .ok_or_else(|| anyhow!("No skill/rule/role matching '{name_or_path}'"))?
        .clone();

    if !is_safe_regular_file(Path::new(&matched.path)) {
        return Err(anyhow!(
            "Refusing to read non-regular or symlinked skill file: {}",
            matched.path
        ));
    }
    let raw = fs::read_to_string(&matched.path)?;
    let mut stats = RedactionStats::default();
    let clean = redact_text(&raw, &mut stats);
    Ok((matched, clean))
}

/// Save a shared skill, rule, or role into `~/.agx/skills/<kind>s/<slug>.md` with automatic redaction.
pub fn save_skill(name: &str, kind: &str, content: &str) -> Result<PathBuf> {
    let norm_kind = match kind.trim().to_ascii_lowercase().as_str() {
        "rule" | "rules" => "rules",
        "role" | "roles" => "roles",
        _ => "skills",
    };
    let slug = sanitize_slug(name);
    let target = hub_skills_dir().join(norm_kind).join(format!("{slug}.md"));
    let mut stats = RedactionStats::default();
    let clean = redact_text(content, &mut stats);
    atomic_write_bytes(&target, clean.as_bytes())?;
    Ok(target)
}

/// Install a skill from the agx Hub into target agent skill directories.
/// Validates all targets upfront (no partial installs) and refuses to overwrite existing files
/// unless `force` is true (in which case a `.agx.bak` backup is created first).
pub fn install_skill_to_agents(
    name: &str,
    targets: &[String],
    workspace: Option<&Path>,
    dry_run: bool,
) -> Result<Vec<String>> {
    install_skill_to_agents_with_force(name, targets, workspace, dry_run, false)
}

pub fn install_skill_to_agents_with_force(
    name: &str,
    targets: &[String],
    workspace: Option<&Path>,
    dry_run: bool,
    force: bool,
) -> Result<Vec<String>> {
    let (rec, content) = get_skill(name, workspace)?;
    let slug = sanitize_slug(&rec.name);
    let home = dirs::home_dir().ok_or_else(|| anyhow!("Unable to resolve HOME directory"))?;
    let effective_targets: Vec<String> = if targets.is_empty() {
        vec!["shared-agents".into(), "claude-code".into(), "codex".into()]
    } else {
        targets.to_vec()
    };

    // Phase 1: Validate ALL targets and check overwrite guards BEFORE writing anything.
    let src_canon = fs::canonicalize(&rec.path).ok();
    let mut resolved_dests: Vec<(PathBuf, bool)> = Vec::with_capacity(effective_targets.len());
    for target in effective_targets {
        let dest = match target.trim().to_ascii_lowercase().as_str() {
            "shared-agents" | "agents" => home.join(".agents/skills").join(&slug).join("SKILL.md"),
            "claude" | "claude-code" => home.join(".claude/skills").join(&slug).join("SKILL.md"),
            "codex" => home.join(".codex/skills").join(&slug).join("SKILL.md"),
            "cline" => home.join(".cline/rules").join(format!("{slug}.md")),
            "gemini" => home.join(".gemini/skills").join(&slug).join("SKILL.md"),
            "kiro" => home.join(".kiro/steering").join(format!("{slug}.md")),
            "opencode" => home
                .join(".config/opencode/skills")
                .join(&slug)
                .join("SKILL.md"),
            "cursor" => home.join(".cursor/rules").join(format!("{slug}.md")),
            "windsurf" => home
                .join(".codeium/windsurf/memories")
                .join(format!("{slug}.md")),
            other => {
                return Err(anyhow!(
                    "Unsupported skill install target '{other}' (use: shared-agents, claude-code, codex, cline, gemini, kiro, opencode, cursor, windsurf)"
                ));
            }
        };
        let is_same_file = src_canon
            .as_ref()
            .zip(fs::canonicalize(&dest).ok().as_ref())
            .map(|(a, b)| a == b)
            .unwrap_or(false);
        if !is_same_file && dest.exists() && !force {
            return Err(anyhow!(
                "Refusing to overwrite existing skill file {} (pass --force to backup .agx.bak and overwrite)",
                dest.display()
            ));
        }
        resolved_dests.push((dest, is_same_file));
    }

    // Phase 2: All targets validated — apply writes cleanly.
    let mut installed = Vec::new();
    for (dest, is_same_file) in resolved_dests {
        if is_same_file {
            installed.push(format!("[skipped-same] -> {}", dest.display()));
            continue;
        }
        if !dry_run {
            if dest.exists() && force {
                let bak = PathBuf::from(format!("{}.agx.bak", dest.display()));
                if !bak.exists() {
                    if let Ok(existing) = fs::read(&dest) {
                        atomic_write_bytes(&bak, &existing)?;
                    }
                }
            }
            atomic_write_bytes(&dest, content.as_bytes())?;
        }
        installed.push(format!(
            "{} -> {}",
            if dry_run { "[dry-run]" } else { "[installed]" },
            dest.display()
        ));
    }
    Ok(installed)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sanitize_and_summary_extraction() {
        assert_eq!(sanitize_slug("OAuth Retry / Guard!"), "oauth-retry---guard");
        let md = "---\nname: oauth-guard\ndescription: Single-flight OAuth refresh pattern\n---\n# Heading\nBody";
        assert_eq!(extract_summary(md), "Single-flight OAuth refresh pattern");
        let md2 = "# SQLite WAL Best Practices\nNever hold write locks across HTTP I/O.";
        assert_eq!(extract_summary(md2), "SQLite WAL Best Practices");
    }
}

use crate::config::handoffs_dir;
use crate::env_diff::{collect_env_fingerprint, compute_env_diff};
use crate::model::{EnvDiff, Session};
use anyhow::Result;
use std::fs;
use std::path::PathBuf;

pub struct HandoffPack {
    pub handoff_path: PathBuf,
    pub transcript_path: PathBuf,
    pub target_agent: String,
    pub target_cwd: String,
    pub env_diff: EnvDiff,
    pub pointer_prompt: String,
}

/// Generate Cross-Machine / Cross-Agent Handoff Pack (`handoff.md` + indexed `transcript.md`).
pub fn generate_handoff_pack(
    session: &Session,
    target_host: &str,
    target_agent: &str,
    target_cwd: &str,
) -> Result<HandoffPack> {
    let dir = handoffs_dir().join(&session.id);
    fs::create_dir_all(&dir)?;

    let src_env = session.env_fingerprint.clone().unwrap_or_else(|| {
        collect_env_fingerprint(&session.host, &session.agent, &session.cwd)
    });
    let dst_env = collect_env_fingerprint(target_host, target_agent, target_cwd);
    let env_diff = compute_env_diff(&src_env, &dst_env, &session.used_tools);

    let transcript_path = dir.join("transcript.md");
    fs::write(
        &transcript_path,
        format!(
            "# Verbatim Transcript Archive (Read-Only)\n- Source: {}:{} ({})\n",
            session.host, session.id, session.agent
        ),
    )?;

    let mut md = vec![
        "# agx Cross-Agent / Cross-Machine Handoff".to_string(),
        format!(
            "- **Source**: `agent={}` | `host={}` | `session={}`",
            session.agent, session.host, session.id
        ),
        format!(
            "- **Target**: `agent={}` | `host={}` | `cwd={}`",
            target_agent, target_host, target_cwd
        ),
        format!("- **Archive**: `{}`", transcript_path.display()),
        String::new(),
        "## 1. Task Goal".to_string(),
        if session.summary.is_empty() {
            session.raw_title.clone()
        } else {
            session.summary.clone()
        },
        String::new(),
        "## 2. Environment Diff".to_string(),
    ];

    for c in &env_diff.critical {
        md.push(format!("- **[CRITICAL]** {c}"));
    }
    for w in &env_diff.warn {
        md.push(format!("- **[WARN]** {w}"));
    }
    for i in &env_diff.info {
        md.push(format!("- **[INFO]** {i}"));
    }

    md.push(String::new());
    md.push("## 3. Grounding Protocol".to_string());
    md.push("1. Verify local files and git state before editing.".to_string());
    md.push("2. Never call tools marked `[USED_IN_SOURCE_BUT_MISSING_ON_B]`.".to_string());
    md.push("3. Lazily read `transcript.md` only when exact historical details are needed.".to_string());

    let handoff_path = dir.join("handoff.md");
    let body = md.join("\n") + "\n";
    fs::write(&handoff_path, &body)?;
    fs::write(handoffs_dir().join("latest.md"), &body)?;

    let pointer_prompt = format!(
        "Read {} for the cross-agent handoff context and Environment Diff, verify the current workspace state, then confirm next steps.",
        handoff_path.display()
    );

    Ok(HandoffPack {
        handoff_path,
        transcript_path,
        target_agent: target_agent.to_string(),
        target_cwd: target_cwd.to_string(),
        env_diff,
        pointer_prompt,
    })
}

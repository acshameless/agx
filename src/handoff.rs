use crate::adapters::{find_adapter, heuristic_summary, parse_messages_for_session};
use crate::config::{agx_dir, handoffs_dir, sanitize_host_id};
use crate::env_diff::{collect_env_fingerprint, compute_env_diff, normalize_git_remote};
use crate::model::{EnvDiff, EnvFingerprint, NormalizedMessage, Session};
use anyhow::{anyhow, Result};
use base64::engine::general_purpose::STANDARD as B64;
use base64::Engine;
use chrono::Utc;
use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

#[derive(Debug, Clone)]
pub struct HookResult {
    pub ran: bool,
    pub exit_code: i32,
    pub stdout: String,
    pub stderr: String,
    pub script_path: Option<PathBuf>,
}

#[derive(Debug, Clone)]
pub struct HandoffPack {
    pub handoff_md_path: PathBuf,
    pub transcript_md_path: PathBuf,
    pub latest_md_path: PathBuf,
    pub target_agent: String,
    pub target_cwd: String,
    pub diff: EnvDiff,
    pub hook_result: HookResult,
    pub pointer_prompt: String,
}

/// Render a Turn/Line-indexed Markdown transcript so the receiving agent can grep/read ranges
/// on demand without flooding its context window.
pub fn render_indexed_transcript(session: &Session, msgs: &[NormalizedMessage]) -> String {
    render_indexed_transcript_from(session, msgs, 1)
}

pub fn render_indexed_transcript_from(
    session: &Session,
    msgs: &[NormalizedMessage],
    base_turn: usize,
) -> String {
    let base = base_turn.max(1);
    let mut body_sections: Vec<(usize, String, String, String)> = Vec::new();
    for (idx, m) in msgs.iter().enumerate() {
        let turn = base + idx;
        let role_label = if m.role == "user" {
            "USER"
        } else if m.role == "assistant" {
            "ASSISTANT"
        } else {
            "SYSTEM"
        };
        let first_line = m
            .text
            .lines()
            .find(|l| !l.trim().is_empty())
            .map(|l| l.trim().chars().take(72).collect::<String>())
            .unwrap_or_else(|| {
                if !m.tools.is_empty() {
                    format!("[tools: {}]", m.tools.join(", "))
                } else {
                    "(empty)".into()
                }
            });
        let mut content = String::new();
        if !m.tools.is_empty() {
            content.push_str(&format!("_Tools_: `{}`\n\n", m.tools.join("`, `")));
        }
        content.push_str(m.text.trim());
        body_sections.push((turn, role_label.to_string(), first_line, content));
    }

    // Two-pass line number calculation for accurate Turn -> Line index
    let header = format!(
        "# agx Session Transcript\n\n\
         - **Session ID**: `{}`\n\
         - **Source Agent**: `{}`\n\
         - **Source Host**: `{}`\n\
         - **Model**: `{}`\n\
         - **Updated**: `{}`\n\n\
         ## Turn Index\n\n\
         | Turn | Role | Line | Preview |\n\
         |------|------|------|---------|\n",
        session.id, session.agent, session.host, session.model, session.updated_at
    );

    let toc_lines_count = body_sections.len();
    let header_lines = header.matches('\n').count();
    let mut cur_line = header_lines + toc_lines_count + 4; // blank + ## Conversation + blank + 1-based line

    let mut toc = String::new();
    let mut body = String::from("\n## Conversation\n\n");
    for (turn, role, preview, content) in &body_sections {
        let safe_preview = preview.replace('|', "\\|");
        toc.push_str(&format!(
            "| {turn} | {role} | L{cur_line} | {safe_preview} |\n"
        ));
        let section = format!("### Turn {turn} — {role}\n\n{content}\n\n");
        cur_line += section.matches('\n').count();
        body.push_str(&section);
    }

    format!("{header}{toc}{body}")
}

/// Try to locate a matching local Git repository for a remote session's `repo_anchor`.
pub fn auto_match_local_cwd(session: &Session, fallback_cwd: &str) -> String {
    if !session.is_remote && !session.cwd.is_empty() && Path::new(&session.cwd).is_dir() {
        return session.cwd.clone();
    }
    let anchor = session
        .env_fingerprint
        .as_ref()
        .map(|f| f.git.repo_anchor.as_str())
        .unwrap_or("");
    if anchor.is_empty() {
        return fallback_cwd.to_string();
    }

    // Check current directory first
    if matches_repo_anchor(Path::new(fallback_cwd), anchor) {
        return fallback_cwd.to_string();
    }

    // Shallow scan common workspace roots under $HOME
    if let Some(home) = dirs::home_dir() {
        let roots = [
            home.join("Documents"),
            home.join("Projects"),
            home.join("Workspace"),
            home.join("workspace"),
            home.join("code"),
            home.join("src"),
            home.join("dev"),
            home.join("repos"),
        ];
        for r in roots {
            if !r.is_dir() {
                continue;
            }
            if let Some(found) = scan_for_anchor(&r, anchor, 2) {
                return found.to_string_lossy().into_owned();
            }
        }
    }
    fallback_cwd.to_string()
}

fn scan_for_anchor(dir: &Path, anchor: &str, depth: usize) -> Option<PathBuf> {
    if matches_repo_anchor(dir, anchor) {
        return Some(dir.to_path_buf());
    }
    if depth == 0 {
        return None;
    }
    let entries = fs::read_dir(dir).ok()?;
    for entry in entries.flatten() {
        let p = entry.path();
        if !p.is_dir() {
            continue;
        }
        let name = entry.file_name().to_string_lossy().to_string();
        if name.starts_with('.') || name == "node_modules" || name == "target" {
            continue;
        }
        if let Some(hit) = scan_for_anchor(&p, anchor, depth - 1) {
            return Some(hit);
        }
    }
    None
}

fn matches_repo_anchor(dir: &Path, anchor: &str) -> bool {
    if !dir.join(".git").exists() {
        return false;
    }
    Command::new("git")
        .env("GIT_TERMINAL_PROMPT", "0")
        .args(["remote", "get-url", "origin"])
        .current_dir(dir)
        .output()
        .ok()
        .filter(|o| o.status.success())
        .map(|o| normalize_git_remote(&String::from_utf8_lossy(&o.stdout)) == anchor)
        .unwrap_or(false)
}

/// Scaffold `~/.agx/hooks/PreHandoff` (or `.ps1` on Windows) for custom environment compatibility checks.
pub fn init_pre_handoff_hook() -> Result<PathBuf> {
    let hooks_dir = agx_dir().join("hooks");
    fs::create_dir_all(&hooks_dir)?;
    let (path, content) = if cfg!(windows) {
        (
            hooks_dir.join("PreHandoff.ps1"),
            "# agx PreHandoff Compatibility Hook (PowerShell)\r\n\
             # Reads JSON context from stdin; stdout is embedded in handoff.md.\r\n\
             [Console]::InputEncoding = [System.Text.Encoding]::UTF8\r\n\
             $payload = [Console]::In.ReadToEnd() | ConvertFrom-Json\r\n\
             Write-Output \"PreHandoff checked target_cwd=$($payload.target_cwd) target_agent=$($payload.target_agent)\"\r\n",
        )
    } else {
        (
            hooks_dir.join("PreHandoff"),
            "#!/usr/bin/env sh\n\
             # agx PreHandoff Compatibility Hook\n\
             # Reads JSON context from stdin; stdout is embedded in handoff.md.\n\
             # Non-zero exit code records a warning in the handoff pack.\n\
             cat >/dev/null\n\
             echo \"PreHandoff check OK on $(hostname) at $(pwd)\"\n",
        )
    };
    fs::write(&path, content)?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let mut perms = fs::metadata(&path)?.permissions();
        perms.set_mode(0o755);
        fs::set_permissions(&path, perms)?;
    }
    Ok(path)
}

pub fn run_pre_handoff_hook(
    session: &Session,
    target_agent: &str,
    target_cwd: &str,
    diff: &EnvDiff,
) -> HookResult {
    let hooks_dir = agx_dir().join("hooks");
    let candidates = if cfg!(windows) {
        vec![
            hooks_dir.join("PreHandoff.ps1"),
            hooks_dir.join("PreHandoff.cmd"),
        ]
    } else {
        vec![
            hooks_dir.join("PreHandoff"),
            hooks_dir.join("PreHandoff.sh"),
        ]
    };
    let Some(script) = candidates.into_iter().find(|p| p.is_file()) else {
        return HookResult {
            ran: false,
            exit_code: 0,
            stdout: String::new(),
            stderr: String::new(),
            script_path: None,
        };
    };

    let payload = serde_json::json!({
        "session_id": session.id,
        "source_agent": session.agent,
        "source_host": session.host,
        "target_agent": target_agent,
        "target_cwd": target_cwd,
        "env_diff": diff,
    });

    let mut cmd = if cfg!(windows) && script.extension().and_then(|e| e.to_str()) == Some("ps1") {
        let mut c = Command::new("powershell");
        c.args(["-NoProfile", "-ExecutionPolicy", "Bypass", "-File"])
            .arg(&script);
        c
    } else {
        Command::new(&script)
    };

    if Path::new(target_cwd).is_dir() {
        cmd.current_dir(target_cwd);
    }
    cmd.stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());

    match cmd.spawn() {
        Ok(mut child) => {
            if let Some(mut stdin) = child.stdin.take() {
                let _ = stdin.write_all(payload.to_string().as_bytes());
            }
            match child.wait_with_output() {
                Ok(out) => HookResult {
                    ran: true,
                    exit_code: out.status.code().unwrap_or(-1),
                    stdout: String::from_utf8_lossy(&out.stdout).trim().to_string(),
                    stderr: String::from_utf8_lossy(&out.stderr).trim().to_string(),
                    script_path: Some(script),
                },
                Err(e) => HookResult {
                    ran: true,
                    exit_code: -1,
                    stdout: String::new(),
                    stderr: e.to_string(),
                    script_path: Some(script),
                },
            }
        }
        Err(e) => HookResult {
            ran: true,
            exit_code: -1,
            stdout: String::new(),
            stderr: e.to_string(),
            script_path: Some(script),
        },
    }
}

/// Generate a complete cross-machine / cross-agent Handoff Pack (`handoff.md` + `transcript.md` + `latest.md`).
pub fn safe_handoff_dir_slug(prefix: &str, id: &str) -> String {
    let clean = |s: &str| -> String {
        let mut out: String = s
            .chars()
            .map(|c| {
                if c.is_ascii_alphanumeric() || c == '-' || c == '_' {
                    c
                } else {
                    '_'
                }
            })
            .collect();
        while out.contains("..") {
            out = out.replace("..", "_");
        }
        let trimmed = out.trim_matches('_');
        if trimmed.is_empty() {
            "session".to_string()
        } else {
            trimmed.chars().take(96).collect()
        }
    };
    format!("{}__{}", clean(prefix), clean(id))
}

pub fn generate_handoff_pack(
    session: &Session,
    target_host: &str,
    target_agent: &str,
    target_cwd: &str,
) -> Result<HandoffPack> {
    let msgs = parse_messages_for_session(session);
    generate_handoff_pack_with_messages(session, &msgs, None, target_host, target_agent, target_cwd)
}

pub fn generate_handoff_pack_with_messages(
    session: &Session,
    msgs: &[NormalizedMessage],
    turn_range: Option<[usize; 2]>,
    target_host: &str,
    target_agent: &str,
    target_cwd: &str,
) -> Result<HandoffPack> {
    let src_fp: EnvFingerprint =
        session
            .env_fingerprint
            .clone()
            .unwrap_or_else(|| EnvFingerprint {
                host: session.host.clone(),
                agent: session.agent.clone(),
                cwd_display: session.cwd.clone(),
                ..Default::default()
            });
    let dst_fp = collect_env_fingerprint(&sanitize_host_id(target_host), target_agent, target_cwd);
    let diff = compute_env_diff(&src_fp, &dst_fp, &session.used_tools);
    let hook_result = run_pre_handoff_hook(session, target_agent, target_cwd, &diff);

    let out_dir = handoffs_dir().join(safe_handoff_dir_slug(&session.agent, &session.id));
    fs::create_dir_all(&out_dir)?;
    let transcript_md_path = out_dir.join("transcript.md");
    let handoff_md_path = out_dir.join("handoff.md");
    let latest_md_path = handoffs_dir().join("latest.md");

    let mut rstats = crate::redact::RedactionStats::default();
    let transcript_md =
        crate::redact::redact_text(&render_indexed_transcript(session, msgs), &mut rstats);
    crate::store::atomic_write_bytes(&transcript_md_path, transcript_md.as_bytes())?;

    let summary = if !session.summary.is_empty() {
        session.summary.clone()
    } else {
        heuristic_summary(session, msgs)
    };

    let mut md = String::new();
    md.push_str("# agx Session Handoff Pack\n\n");
    md.push_str(&format!(
        "- **Source**: `{}` on `{}` (`{}`)\n",
        session.agent, session.host, session.id
    ));
    md.push_str(&format!(
        "- **Target**: `{target_agent}` on `{}` (`{target_cwd}`)\n",
        dst_fp.host
    ));
    if let Some([s_turn, e_turn]) = turn_range {
        md.push_str(&format!("- **Turn Range**: `{s_turn}..{e_turn}`\n"));
    }
    md.push_str(&format!("- **Generated**: `{}`\n", Utc::now().to_rfc3339()));
    md.push_str(&format!(
        "- **Full Indexed Transcript**: `{}`\n\n",
        transcript_md_path.display()
    ));

    md.push_str("## 1. Summary & Context\n\n");
    md.push_str(&format!("{summary}\n\n"));
    if !session.touched_files.is_empty() {
        md.push_str(&format!(
            "- **Touched Files**: `{}`\n",
            session.touched_files.join("`, `")
        ));
    }
    if !session.used_tools.is_empty() {
        md.push_str(&format!(
            "- **Tools Used in Source**: `{}`\n",
            session.used_tools.join("`, `")
        ));
    }
    md.push('\n');

    md.push_str("## 2. Environment Compatibility Diff\n\n");
    if diff.critical.is_empty() && diff.warn.is_empty() && diff.info.is_empty() {
        md.push_str("- Environments match closely (no critical/warn differences detected).\n\n");
    } else {
        for c in &diff.critical {
            md.push_str(&format!("- **[CRITICAL]** {c}\n"));
        }
        for w in &diff.warn {
            md.push_str(&format!("- **[WARN]** {w}\n"));
        }
        for i in &diff.info {
            md.push_str(&format!("- **[INFO]** {i}\n"));
        }
        md.push('\n');
    }

    if hook_result.ran {
        md.push_str("## 3. PreHandoff Hook Output\n\n");
        md.push_str(&format!("- **Exit Code**: `{}`\n", hook_result.exit_code));
        if !hook_result.stdout.is_empty() {
            md.push_str(&format!("```\n{}\n```\n", hook_result.stdout));
        }
        if !hook_result.stderr.is_empty() {
            md.push_str(&format!("Stderr:\n```\n{}\n```\n", hook_result.stderr));
        }
        md.push('\n');
    }

    md.push_str("## 4. Recent Conversation Tail\n\n");
    let base_turn = turn_range.map(|[s, _]| s).unwrap_or(1);
    let tail_start = msgs.len().saturating_sub(6);
    for (idx, m) in msgs.iter().enumerate().skip(tail_start) {
        let preview: String = m.text.trim().chars().take(420).collect();
        md.push_str(&format!(
            "- **Turn {} ({})**: {}\n",
            base_turn + idx,
            m.role,
            preview.replace('\n', " ")
        ));
    }
    md.push_str("\n## 5. Instructions for Target Agent\n\n");
    md.push_str(
        "1. Review the `[CRITICAL]` and `[WARN]` items in Section 2 before modifying files.\n",
    );
    md.push_str("2. Verify current local files on disk (git commit or uncommitted edits may have drifted).\n");
    md.push_str(&format!(
        "3. Read `{}` only for specific turns you need (use the Turn Index table at the top).\n",
        transcript_md_path.display()
    ));

    let safe_md = crate::redact::redact_text(&md, &mut rstats);
    crate::store::atomic_write_bytes(&handoff_md_path, safe_md.as_bytes())?;
    crate::store::atomic_write_bytes(&latest_md_path, safe_md.as_bytes())?;

    // Safe 2-line clipboard pointer (avoids headless YOLO mode & Windows 8191-char limit)
    let pointer_prompt = format!(
        "Please read `{}` to continue the handed-off {} session ({}).\n\
         Check the Environment Compatibility Diff first, then ask or proceed with next steps.",
        handoff_md_path.display(),
        session.agent,
        session.id
    );

    Ok(HandoffPack {
        handoff_md_path,
        transcript_md_path,
        latest_md_path,
        target_agent: target_agent.to_string(),
        target_cwd: target_cwd.to_string(),
        diff,
        hook_result,
        pointer_prompt,
    })
}

/// Copy text to system clipboard (native utility + OSC-52 fallback for SSH/tmux).
pub fn copy_to_clipboard(text: &str) -> Result<String> {
    let candidates: &[(&str, &[&str])] = if cfg!(target_os = "macos") {
        &[("pbcopy", &[])]
    } else if cfg!(windows) {
        &[
            (
                "powershell",
                &[
                    "-NoProfile",
                    "-Command",
                    "[Console]::InputEncoding=[System.Text.Encoding]::UTF8; Set-Clipboard -Value ([Console]::In.ReadToEnd())",
                ],
            ),
            ("clip", &[]),
        ]
    } else {
        &[
            ("wl-copy", &[]),
            ("xclip", &["-selection", "clipboard"]),
            ("xsel", &["--clipboard", "--input"]),
        ]
    };

    for (bin, args) in candidates {
        if let Ok(mut child) = Command::new(bin)
            .args(*args)
            .stdin(Stdio::piped())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
        {
            if let Some(mut stdin) = child.stdin.take() {
                let _ = stdin.write_all(text.as_bytes());
            }
            if let Ok(status) = child.wait() {
                if status.success() {
                    return Ok(format!("Copied via {bin}"));
                }
            }
        }
    }

    // OSC-52 terminal clipboard fallback (works over SSH/mosh/tmux)
    let b64 = B64.encode(text.as_bytes());
    let mut stdout = std::io::stdout();
    let _ = write!(stdout, "\x1b]52;c;{b64}\x07");
    let _ = stdout.flush();
    Ok("Sent via OSC-52 clipboard".into())
}

#[cfg(windows)]
fn resolve_windows_executable(bin: &str) -> Option<PathBuf> {
    let direct = Path::new(bin);
    if direct.components().count() > 1 && direct.is_file() {
        return Some(direct.to_path_buf());
    }
    let path_var = std::env::var_os("PATH")?;
    let exts = [".exe", ".cmd", ".bat"];
    for dir in std::env::split_paths(&path_var) {
        let candidate = dir.join(bin);
        if candidate.is_file() {
            return Some(candidate);
        }
        if direct.extension().is_none() {
            for ext in exts {
                let with_ext = dir.join(format!("{bin}{ext}"));
                if with_ext.is_file() {
                    return Some(with_ext);
                }
            }
        }
    }
    None
}

fn build_cli_command(bin: &str, args: &[String]) -> Result<Command> {
    #[cfg(windows)]
    {
        if bin.chars().any(|c| matches!(c, '\r' | '\n' | '\0')) {
            return Err(anyhow!("Invalid executable name"));
        }
        let resolved = resolve_windows_executable(bin).unwrap_or_else(|| PathBuf::from(bin));
        let is_batch = resolved
            .extension()
            .and_then(|e| e.to_str())
            .map(|e| e.eq_ignore_ascii_case("cmd") || e.eq_ignore_ascii_case("bat"))
            .unwrap_or(false);
        if is_batch {
            for arg in args {
                if arg
                    .chars()
                    .any(|c| matches!(c, '&' | '|' | '<' | '>' | '^' | '%' | '\r' | '\n' | '\0'))
                {
                    return Err(anyhow!(
                        "Refusing to pass shell metacharacter to Windows batch shim: {arg}"
                    ));
                }
            }
        }
        let mut cmd = Command::new(resolved);
        cmd.args(args);
        Ok(cmd)
    }
    #[cfg(not(windows))]
    {
        let mut cmd = Command::new(bin);
        cmd.args(args);
        Ok(cmd)
    }
}

/// Launch the target agent interactively in `target_cwd` (NEVER passing a positional prompt).
pub fn launch_handoff_interactive(pack: &HandoffPack) -> Result<()> {
    let adapter = find_adapter(&pack.target_agent)
        .ok_or_else(|| anyhow!("Unsupported target agent: {}", pack.target_agent))?;
    let cmd_parts = adapter.interactive_launch_command();
    let (bin, args) = cmd_parts
        .split_first()
        .ok_or_else(|| anyhow!("Empty launch command"))?;

    let _ = copy_to_clipboard(&pack.pointer_prompt);
    println!(
        "\n[agx] Handoff pack written to: {}",
        pack.handoff_md_path.display()
    );
    println!(
        "[agx] Pointer prompt copied to clipboard — paste (Cmd+V / Ctrl+Shift+V) once {} opens:\n",
        adapter.display_name()
    );
    println!("  {}\n", pack.pointer_prompt.replace('\n', "\n  "));

    let mut cmd = build_cli_command(bin, args)?;
    if !pack.target_cwd.is_empty() {
        if !Path::new(&pack.target_cwd).is_dir() {
            return Err(anyhow!(
                "Refusing to launch agent: target workspace directory does not exist: {}",
                pack.target_cwd
            ));
        }
        cmd.current_dir(&pack.target_cwd);
    }
    let status = cmd.status()?;
    if !status.success() {
        return Err(anyhow!("Target agent `{bin}` exited with {status}"));
    }
    Ok(())
}

/// Resume a local session natively using its adapter's `resume_command`.
pub fn resume_local_session(session: &Session) -> Result<()> {
    if session.status == "locked" {
        return Err(anyhow!(
            "Session {}:{} is E2EE-locked; configure AGX_E2EE_PASSPHRASE or key_file first",
            session.agent,
            session.id
        ));
    }
    let adapter = find_adapter(&session.agent)
        .ok_or_else(|| anyhow!("No adapter for agent {}", session.agent))?;
    let parts = adapter.resume_command(&session.id, &session.cwd);
    let (bin, args) = parts
        .split_first()
        .ok_or_else(|| anyhow!("Empty resume command"))?;
    let mut cmd = build_cli_command(bin, args)?;
    if !session.cwd.is_empty() {
        if !Path::new(&session.cwd).is_dir() {
            return Err(anyhow!(
                "Refusing to resume session: workspace directory does not exist: {}",
                session.cwd
            ));
        }
        cmd.current_dir(&session.cwd);
    }
    let status = cmd.status()?;
    if !status.success() {
        return Err(anyhow!("`{bin}` exited with {status}"));
    }
    Ok(())
}

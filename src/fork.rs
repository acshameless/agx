use crate::adapters::{discover_all_sessions, parse_messages_for_session};
use crate::config::{forks_dir, handoffs_dir, load_config, sanitize_host_id};
use crate::distill::distill_session_offline;
use crate::env_diff::{collect_env_fingerprint, compute_env_diff};
use crate::handoff::{
    auto_match_local_cwd, render_indexed_transcript, run_pre_handoff_hook, HandoffPack,
};
use crate::model::{EnvDiff, EnvFingerprint, Lineage, NormalizedMessage, Session, SyncState};
use crate::store::{load_store, store_key, update_store, CachedSessionMeta};
use anyhow::{anyhow, Context, Result};
use chrono::Utc;
use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;
use std::fs;
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ForkBranchMeta {
    pub branch_id: String,
    pub name: String,
    pub root_session_id: String,
    pub parent_id: String,
    pub parent_agent: String,
    pub parent_branch: Option<String>,
    pub fork_turn: usize, // 1-based
    pub target_agent: String,
    pub target_cwd: String,
    pub created_at: String,
    pub updated_at: String,
    pub lineage: Lineage,
    pub env_fingerprint: EnvFingerprint,
    #[serde(default)]
    pub summary: String,
    #[serde(default)]
    pub decisions: Vec<String>,
    #[serde(default)]
    pub lessons: Vec<String>,
    #[serde(default)]
    pub touched_files: Vec<String>,
    #[serde(default)]
    pub used_tools: Vec<String>,
    #[serde(default)]
    pub turn_count: usize,
    #[serde(default)]
    pub linked_child_sessions: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SessionDiff {
    pub left_ref: String,
    pub right_ref: String,
    pub left_label: String,
    pub right_label: String,
    pub left_total_turns: usize,
    pub right_total_turns: usize,
    pub common_prefix_turns: usize,
    pub left_divergent_turns: Vec<(usize, NormalizedMessage)>,
    pub right_divergent_turns: Vec<(usize, NormalizedMessage)>,
    pub decisions_added_left: Vec<String>,
    pub decisions_added_right: Vec<String>,
    pub lessons_added_left: Vec<String>,
    pub lessons_added_right: Vec<String>,
    pub files_only_left: Vec<String>,
    pub files_only_right: Vec<String>,
    pub tools_only_left: Vec<String>,
    pub tools_only_right: Vec<String>,
    pub env_diff: EnvDiff,
}

pub fn sanitize_branch_segment(raw: &str) -> String {
    let cleaned: String = raw
        .trim()
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '-' || c == '_' || c == '.' {
                c
            } else {
                '_'
            }
        })
        .collect();
    let trimmed = cleaned.trim_matches(|c| c == '_' || c == '.' || c == '-');
    if trimmed.is_empty() {
        "branch".into()
    } else {
        trimmed.chars().take(64).collect()
    }
}

pub fn make_branch_id(root_session_id: &str, name: &str) -> String {
    format!(
        "{}__{}",
        sanitize_branch_segment(root_session_id),
        sanitize_branch_segment(name)
    )
}

fn branch_dir(branch_id: &str) -> PathBuf {
    forks_dir().join(branch_id)
}

fn atomic_write_json<T: Serialize>(path: &Path, val: &T) -> Result<()> {
    let payload = serde_json::to_string_pretty(val)?;
    crate::store::atomic_write_bytes(path, payload.as_bytes())
}

fn atomic_write_text(path: &Path, content: &str) -> Result<()> {
    crate::store::atomic_write_bytes(path, content.as_bytes())
}

pub fn list_branches(session_filter: Option<&str>) -> Result<Vec<ForkBranchMeta>> {
    let root = forks_dir();
    if !root.is_dir() {
        return Ok(Vec::new());
    }
    let mut branches = Vec::new();
    for entry in fs::read_dir(&root)?.flatten() {
        let p = entry.path();
        if !p.is_dir() {
            continue;
        }
        let meta_path = p.join("branch.json");
        if !meta_path.is_file() {
            continue;
        }
        let Ok(raw) = fs::read_to_string(&meta_path) else {
            continue;
        };
        let Ok(meta) = serde_json::from_str::<ForkBranchMeta>(&raw) else {
            continue;
        };
        if let Some(filter) = session_filter.map(str::trim).filter(|s| !s.is_empty()) {
            let matches = meta.root_session_id == filter
                || meta.parent_id == filter
                || meta.branch_id == filter
                || meta.name == filter
                || meta.root_session_id.starts_with(filter)
                || meta.branch_id.starts_with(filter);
            if !matches {
                continue;
            }
        }
        branches.push(meta);
    }
    branches.sort_by(|a, b| {
        b.updated_at
            .cmp(&a.updated_at)
            .then_with(|| a.branch_id.cmp(&b.branch_id))
    });
    Ok(branches)
}

#[derive(Debug)]
enum BranchLookupError {
    NotFound(String),
    Ambiguous(String),
    Other(anyhow::Error),
}

impl From<BranchLookupError> for anyhow::Error {
    fn from(e: BranchLookupError) -> Self {
        match e {
            BranchLookupError::NotFound(m) | BranchLookupError::Ambiguous(m) => anyhow!(m),
            BranchLookupError::Other(err) => err,
        }
    }
}

fn resolve_branch_inner(
    branch_ref: &str,
) -> std::result::Result<ForkBranchMeta, BranchLookupError> {
    let target = branch_ref.trim();
    if target.is_empty() {
        return Err(BranchLookupError::NotFound(
            "Branch reference cannot be empty".into(),
        ));
    }
    let all = list_branches(None).map_err(BranchLookupError::Other)?;
    if let Some(exact) = all.iter().find(|b| b.branch_id == target) {
        return Ok(exact.clone());
    }
    let by_name: Vec<&ForkBranchMeta> = all.iter().filter(|b| b.name == target).collect();
    match by_name.len() {
        1 => Ok(by_name[0].clone()),
        0 => Err(BranchLookupError::NotFound(format!(
            "Fork branch not found: {target}"
        ))),
        n => {
            let ids = by_name
                .iter()
                .map(|b| b.branch_id.as_str())
                .collect::<Vec<_>>()
                .join(", ");
            Err(BranchLookupError::Ambiguous(format!(
                "Ambiguous branch name `{target}` ({n} branches match: {ids}); specify full branch_id"
            )))
        }
    }
}

pub fn resolve_branch(branch_ref: &str) -> Result<ForkBranchMeta> {
    resolve_branch_inner(branch_ref).map_err(Into::into)
}

pub fn load_branch(branch_ref: &str) -> Result<(ForkBranchMeta, Vec<NormalizedMessage>)> {
    let meta = resolve_branch(branch_ref)?;
    let msg_path = branch_dir(&meta.branch_id).join("messages.json");
    let raw = fs::read_to_string(&msg_path)
        .with_context(|| format!("failed to read branch messages {}", msg_path.display()))?;
    let msgs: Vec<NormalizedMessage> = serde_json::from_str(&raw)
        .with_context(|| format!("invalid JSON in {}", msg_path.display()))?;
    Ok((meta, msgs))
}

fn find_discovered_session<'a>(sessions: &'a [Session], query: &str) -> Result<&'a Session> {
    if let Some(exact) = sessions
        .iter()
        .find(|s| s.id == query || format!("{}:{}", s.agent, s.id) == query)
    {
        return Ok(exact);
    }
    let matches: Vec<&Session> = sessions
        .iter()
        .filter(|s| s.id.starts_with(query))
        .collect();
    match matches.len() {
        1 => Ok(matches[0]),
        0 => Err(anyhow!("Session or branch not found: {query}")),
        n => Err(anyhow!(
            "Ambiguous session prefix `{query}` ({n} matches); specify full id or <agent>:<id>"
        )),
    }
}

fn merge_unique(existing: &mut Vec<String>, extra: &[String]) {
    let mut seen: BTreeSet<String> = existing.iter().cloned().collect();
    for item in extra {
        let t = item.trim();
        if !t.is_empty() && seen.insert(t.to_string()) {
            existing.push(t.to_string());
        }
    }
}

fn branch_to_session(meta: &ForkBranchMeta, msgs_path: Option<PathBuf>) -> Session {
    Session {
        id: meta.branch_id.clone(),
        agent: meta.target_agent.clone(),
        host: meta.env_fingerprint.host.clone(),
        is_remote: false,
        shared: false,
        sync_state: SyncState::Local,
        raw_title: format!("[fork:{}] {}", meta.name, meta.root_session_id),
        summary: meta.summary.clone(),
        tags: vec![format!("branch:{}", meta.name)],
        favorite: false,
        cwd: meta.target_cwd.clone(),
        status: "fork".into(),
        model: meta.parent_agent.clone(),
        updated_at: meta.updated_at.clone(),
        mtime: Utc::now().timestamp() as f64,
        messages_path: msgs_path,
        touched_files: meta.touched_files.clone(),
        used_tools: meta.used_tools.clone(),
        env_fingerprint: Some(meta.env_fingerprint.clone()),
        lineage: Some(meta.lineage.clone()),
    }
}

fn write_fork_handoff_pack(
    meta: &ForkBranchMeta,
    msgs: &[NormalizedMessage],
    target_agent: &str,
    target_cwd: &str,
) -> Result<HandoffPack> {
    let cfg = load_config();
    let host_id = sanitize_host_id(&cfg.host_name);
    let sess = branch_to_session(
        meta,
        Some(branch_dir(&meta.branch_id).join("messages.json")),
    );

    let eff_cwd = if !target_cwd.trim().is_empty() {
        target_cwd.to_string()
    } else {
        auto_match_local_cwd(&sess, &meta.target_cwd)
    };
    let eff_agent = if !target_agent.trim().is_empty() {
        target_agent.to_string()
    } else {
        meta.target_agent.clone()
    };

    let dst_fp = collect_env_fingerprint(&host_id, &eff_agent, &eff_cwd);
    let diff = compute_env_diff(&meta.env_fingerprint, &dst_fp, &meta.used_tools);
    let hook_result = run_pre_handoff_hook(&sess, &eff_agent, &eff_cwd, &diff);

    let out_dir = handoffs_dir().join(crate::handoff::safe_handoff_dir_slug(
        "fork",
        &meta.branch_id,
    ));
    fs::create_dir_all(&out_dir)?;
    let transcript_md_path = out_dir.join("transcript.md");
    let handoff_md_path = out_dir.join("handoff.md");
    let latest_md_path = handoffs_dir().join("latest.md");

    let mut redact_stats = crate::redact::RedactionStats::default();
    let transcript_md =
        crate::redact::redact_text(&render_indexed_transcript(&sess, msgs), &mut redact_stats);
    atomic_write_text(&transcript_md_path, &transcript_md)?;

    let mut md = String::new();
    md.push_str("# agx Forked Branch Handoff Pack\n\n");
    md.push_str(&format!("- **Branch ID**: `{}`\n", meta.branch_id));
    md.push_str(&format!("- **Branch Name**: `{}`\n", meta.name));
    md.push_str(&format!(
        "- **Root Session**: `{}` (`{}` on `{}`)\n",
        meta.root_session_id, meta.lineage.origin_agent, meta.lineage.origin_host
    ));
    md.push_str(&format!(
        "- **Forked From**: `{}` at turn `{}`\n",
        meta.parent_id, meta.fork_turn
    ));
    md.push_str(&format!(
        "- **Target**: `{eff_agent}` on `{}` (`{eff_cwd}`)\n",
        dst_fp.host
    ));
    md.push_str(&format!("- **Generated**: `{}`\n", Utc::now().to_rfc3339()));
    md.push_str(&format!(
        "- **Full Indexed Transcript**: `{}`\n\n",
        transcript_md_path.display()
    ));

    md.push_str("## 1. Branch Summary & Distilled Context\n\n");
    if !meta.summary.is_empty() {
        md.push_str(&format!("{}\n\n", meta.summary));
    }
    if !meta.decisions.is_empty() {
        md.push_str("### Decisions\n");
        for d in &meta.decisions {
            md.push_str(&format!("- {d}\n"));
        }
        md.push('\n');
    }
    if !meta.lessons.is_empty() {
        md.push_str("### Lessons\n");
        for l in &meta.lessons {
            md.push_str(&format!("- {l}\n"));
        }
        md.push('\n');
    }
    if !meta.touched_files.is_empty() {
        md.push_str(&format!(
            "- **Touched Files**: `{}`\n",
            meta.touched_files.join("`, `")
        ));
    }
    if !meta.used_tools.is_empty() {
        md.push_str(&format!(
            "- **Tools Used**: `{}`\n",
            meta.used_tools.join("`, `")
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
    let tail_start = msgs.len().saturating_sub(6);
    for (idx, m) in msgs.iter().enumerate().skip(tail_start) {
        let preview: String = m.text.trim().chars().take(420).collect();
        md.push_str(&format!(
            "- **Turn {} ({})**: {}\n",
            idx + 1,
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

    let safe_md = crate::redact::redact_text(&md, &mut redact_stats);
    atomic_write_text(&handoff_md_path, &safe_md)?;
    atomic_write_text(&latest_md_path, &safe_md)?;

    let pointer_prompt = format!(
        "Please read `{}` to continue the forked {} branch `{}` (from {} turn {}).\n\
         Check the Environment Compatibility Diff first, then ask or proceed with next steps.",
        handoff_md_path.display(),
        eff_agent,
        meta.name,
        meta.root_session_id,
        meta.fork_turn
    );

    Ok(HandoffPack {
        handoff_md_path,
        transcript_md_path,
        latest_md_path,
        target_agent: eff_agent,
        target_cwd: eff_cwd,
        diff,
        hook_result,
        pointer_prompt,
    })
}

pub fn fork_session(
    session_ref: &str,
    from_turn: usize,
    name: &str,
    target_agent: Option<&str>,
    target_cwd: Option<&str>,
    write_handoff: bool,
) -> Result<ForkBranchMeta> {
    let branch_name = name.trim();
    if branch_name.is_empty() {
        return Err(anyhow!("Fork branch name cannot be empty"));
    }

    let cfg = load_config();
    let host_id = sanitize_host_id(&cfg.host_name);

    let (
        root_session_id,
        parent_id,
        parent_agent,
        parent_branch,
        origin_host,
        origin_agent,
        source_cwd,
        source_touched_files,
        all_msgs,
    ) = match resolve_branch_inner(session_ref) {
        Ok(parent_meta) => {
            let msg_path = branch_dir(&parent_meta.branch_id).join("messages.json");
            let raw = fs::read_to_string(&msg_path)?;
            let msgs: Vec<NormalizedMessage> = serde_json::from_str(&raw)?;
            (
                parent_meta.root_session_id.clone(),
                parent_meta.branch_id.clone(),
                parent_meta.target_agent.clone(),
                Some(parent_meta.name.clone()),
                parent_meta.lineage.origin_host.clone(),
                parent_meta.lineage.origin_agent.clone(),
                parent_meta.target_cwd.clone(),
                parent_meta.touched_files.clone(),
                msgs,
            )
        }
        Err(BranchLookupError::Ambiguous(msg)) => return Err(anyhow!(msg)),
        Err(BranchLookupError::Other(err)) => return Err(err),
        Err(BranchLookupError::NotFound(_)) => {
            let sessions = discover_all_sessions(&host_id, true, true);
            let sess = find_discovered_session(&sessions, session_ref)?;
            let msgs = parse_messages_for_session(sess);
            let root_id = sess
                .lineage
                .as_ref()
                .map(|l| l.root_session_id.clone())
                .filter(|s| !s.is_empty())
                .unwrap_or_else(|| sess.id.clone());
            let orig_host = sess
                .lineage
                .as_ref()
                .map(|l| l.origin_host.clone())
                .filter(|s| !s.is_empty())
                .unwrap_or_else(|| sess.host.clone());
            let orig_agent = sess
                .lineage
                .as_ref()
                .map(|l| l.origin_agent.clone())
                .filter(|s| !s.is_empty())
                .unwrap_or_else(|| sess.agent.clone());
            let p_branch = sess
                .lineage
                .as_ref()
                .map(|l| l.branch.clone())
                .filter(|s| !s.is_empty());
            (
                root_id,
                sess.id.clone(),
                sess.agent.clone(),
                p_branch,
                orig_host,
                orig_agent,
                sess.cwd.clone(),
                sess.touched_files.clone(),
                msgs,
            )
        }
    };

    if all_msgs.is_empty() {
        return Err(anyhow!(
            "Cannot fork `{session_ref}`: session has 0 parsed messages"
        ));
    }
    if from_turn == 0 || from_turn > all_msgs.len() {
        return Err(anyhow!(
            "Invalid --from-turn {from_turn}: `{session_ref}` has {} turns (must be 1..={})",
            all_msgs.len(),
            all_msgs.len()
        ));
    }

    let branch_id = make_branch_id(&root_session_id, branch_name);
    let bdir = branch_dir(&branch_id);
    if bdir.exists() {
        return Err(anyhow!(
            "Fork branch `{branch_id}` already exists under {}",
            bdir.display()
        ));
    }

    let sliced_msgs = all_msgs[..from_turn].to_vec();
    let eff_target_agent = target_agent
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or(&parent_agent)
        .to_string();
    let eff_target_cwd = target_cwd
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or(&source_cwd)
        .to_string();

    let mut used_tools = Vec::new();
    for m in &sliced_msgs {
        merge_unique(&mut used_tools, &m.tools);
    }

    let env_fp = collect_env_fingerprint(&host_id, &eff_target_agent, &eff_target_cwd);
    let lineage = Lineage {
        root_session_id: root_session_id.clone(),
        origin_host,
        origin_agent,
        branch: branch_name.to_string(),
        parent: Some(parent_id.clone()),
        fork_turn: Some(from_turn),
    };

    let synth_session = Session {
        id: branch_id.clone(),
        agent: eff_target_agent.clone(),
        host: host_id.clone(),
        is_remote: false,
        shared: false,
        sync_state: SyncState::Local,
        raw_title: format!("Fork {branch_name} from {parent_id}@{from_turn}"),
        summary: String::new(),
        tags: Vec::new(),
        favorite: false,
        cwd: eff_target_cwd.clone(),
        status: "fork".into(),
        model: parent_agent.clone(),
        updated_at: Utc::now().to_rfc3339(),
        mtime: Utc::now().timestamp() as f64,
        messages_path: None,
        touched_files: source_touched_files.clone(),
        used_tools: used_tools.clone(),
        env_fingerprint: Some(env_fp.clone()),
        lineage: Some(lineage.clone()),
    };
    let distilled = distill_session_offline(&synth_session, &sliced_msgs);
    let now = Utc::now().to_rfc3339();

    let meta = ForkBranchMeta {
        branch_id: branch_id.clone(),
        name: branch_name.to_string(),
        root_session_id,
        parent_id,
        parent_agent,
        parent_branch,
        fork_turn: from_turn,
        target_agent: eff_target_agent.clone(),
        target_cwd: eff_target_cwd.clone(),
        created_at: now.clone(),
        updated_at: now,
        lineage,
        env_fingerprint: env_fp,
        summary: distilled.summary,
        decisions: distilled.decisions,
        lessons: distilled.lessons,
        touched_files: source_touched_files,
        used_tools,
        turn_count: sliced_msgs.len(),
        linked_child_sessions: Vec::new(),
    };

    fs::create_dir_all(&bdir)?;
    atomic_write_json(&bdir.join("messages.json"), &sliced_msgs)?;
    atomic_write_json(&bdir.join("branch.json"), &meta)?;

    if write_handoff || target_agent.is_some() {
        write_fork_handoff_pack(&meta, &sliced_msgs, &eff_target_agent, &eff_target_cwd)?;
    }

    Ok(meta)
}

pub fn append_branch_turns(
    branch_ref: &str,
    msgs: Vec<NormalizedMessage>,
    touched_files: &[String],
    used_tools: &[String],
) -> Result<ForkBranchMeta> {
    let (mut meta, mut all_msgs) = load_branch(branch_ref)?;
    for m in &msgs {
        merge_unique(&mut meta.used_tools, &m.tools);
    }
    all_msgs.extend(msgs);
    merge_unique(&mut meta.touched_files, touched_files);
    merge_unique(&mut meta.used_tools, used_tools);

    meta.turn_count = all_msgs.len();
    meta.updated_at = Utc::now().to_rfc3339();

    let synth = branch_to_session(&meta, None);
    let distilled = distill_session_offline(&synth, &all_msgs);
    meta.summary = distilled.summary;
    meta.decisions = distilled.decisions;
    meta.lessons = distilled.lessons;

    let bdir = branch_dir(&meta.branch_id);
    atomic_write_json(&bdir.join("messages.json"), &all_msgs)?;
    atomic_write_json(&bdir.join("branch.json"), &meta)?;
    Ok(meta)
}

pub fn checkout_branch(
    branch_ref: &str,
    target_agent: Option<&str>,
    target_cwd: Option<&str>,
) -> Result<HandoffPack> {
    let (meta, msgs) = load_branch(branch_ref)?;
    let eff_agent = target_agent
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or(&meta.target_agent);
    let eff_cwd = target_cwd
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or(&meta.target_cwd);
    write_fork_handoff_pack(&meta, &msgs, eff_agent, eff_cwd)
}

struct ResolvedRef {
    label: String,
    msgs: Vec<NormalizedMessage>,
    decisions: Vec<String>,
    lessons: Vec<String>,
    touched_files: Vec<String>,
    used_tools: Vec<String>,
    env_fingerprint: EnvFingerprint,
}

fn parse_ref_and_turn(raw: &str) -> Result<(&str, Option<usize>)> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Err(anyhow!("Diff reference cannot be empty"));
    }
    if let Some((base, suffix)) = trimmed.rsplit_once('@') {
        if !base.is_empty() && !suffix.is_empty() && suffix.chars().all(|c| c.is_ascii_digit()) {
            let turn: usize = suffix
                .parse()
                .map_err(|_| anyhow!("Invalid turn number in `{trimmed}`"))?;
            if turn == 0 {
                return Err(anyhow!(
                    "Invalid time-travel turn `@0` in `{trimmed}` (turns are 1-based)"
                ));
            }
            return Ok((base, Some(turn)));
        }
    }
    Ok((trimmed, None))
}

fn resolve_diff_side(ref_str: &str, host_id: &str) -> Result<ResolvedRef> {
    let (base_ref, at_turn) = parse_ref_and_turn(ref_str)?;

    let (
        base_label,
        mut msgs,
        mut decisions,
        mut lessons,
        touched_files,
        mut used_tools,
        env_fp,
        synth_session,
    ) = match resolve_branch_inner(base_ref) {
        Ok(meta) => {
            let msg_path = branch_dir(&meta.branch_id).join("messages.json");
            let raw = fs::read_to_string(&msg_path)?;
            let msgs: Vec<NormalizedMessage> = serde_json::from_str(&raw)?;
            let synth = branch_to_session(&meta, None);
            (
                meta.branch_id.clone(),
                msgs,
                meta.decisions.clone(),
                meta.lessons.clone(),
                meta.touched_files.clone(),
                meta.used_tools.clone(),
                meta.env_fingerprint.clone(),
                synth,
            )
        }
        Err(BranchLookupError::Ambiguous(msg)) => return Err(anyhow!(msg)),
        Err(BranchLookupError::Other(err)) => return Err(err),
        Err(BranchLookupError::NotFound(_)) => {
            let sessions = discover_all_sessions(host_id, true, true);
            let sess = find_discovered_session(&sessions, base_ref)?;
            let msgs = parse_messages_for_session(sess);
            let store = load_store();
            let k = store_key(&sess.host, &sess.agent, &sess.id, sess.is_remote);
            let cached = store.get(&k);
            let decisions = cached.map(|c| c.decisions.clone()).unwrap_or_default();
            let lessons = cached.map(|c| c.lessons.clone()).unwrap_or_default();
            let env_fp = sess
                .env_fingerprint
                .clone()
                .unwrap_or_else(|| EnvFingerprint {
                    host: sess.host.clone(),
                    agent: sess.agent.clone(),
                    cwd_display: sess.cwd.clone(),
                    ..Default::default()
                });
            (
                format!("{}:{}", sess.agent, sess.id),
                msgs,
                decisions,
                lessons,
                sess.touched_files.clone(),
                sess.used_tools.clone(),
                env_fp,
                sess.clone(),
            )
        }
    };

    let label = if let Some(turn) = at_turn {
        if turn > msgs.len() {
            return Err(anyhow!(
                "Time-travel slice `{ref_str}` exceeds total turns ({})",
                msgs.len()
            ));
        }
        msgs.truncate(turn);
        let mut sliced_tools = Vec::new();
        for m in &msgs {
            merge_unique(&mut sliced_tools, &m.tools);
        }
        used_tools = sliced_tools;
        let distilled = distill_session_offline(&synth_session, &msgs);
        decisions = distilled.decisions;
        lessons = distilled.lessons;
        format!("{base_label}@{turn}")
    } else {
        if decisions.is_empty() && lessons.is_empty() && !msgs.is_empty() {
            let distilled = distill_session_offline(&synth_session, &msgs);
            decisions = distilled.decisions;
            lessons = distilled.lessons;
        }
        base_label
    };

    Ok(ResolvedRef {
        label,
        msgs,
        decisions,
        lessons,
        touched_files,
        used_tools,
        env_fingerprint: env_fp,
    })
}

fn diff_ordered(a: &[String], b: &[String]) -> Vec<String> {
    let b_set: BTreeSet<&str> = b.iter().map(String::as_str).collect();
    let mut seen = BTreeSet::new();
    let mut out = Vec::new();
    for item in a {
        if !b_set.contains(item.as_str()) && seen.insert(item.clone()) {
            out.push(item.clone());
        }
    }
    out
}

/// Link a newly created child session (from any agent) back to its forked branch under `~/.agx/forks/`
/// and persist its full `Lineage` into `~/.agx/summaries.json` (never modifying native agent files).
pub fn link_child_session_to_branch(
    branch_ref: &str,
    child: &Session,
    host_id: &str,
) -> Result<ForkBranchMeta> {
    let mut meta = resolve_branch(branch_ref)?;
    let child_ref = format!("{}:{}", child.agent, child.id);
    if !meta.linked_child_sessions.contains(&child_ref) {
        meta.linked_child_sessions.push(child_ref);
    }
    let now = Utc::now().to_rfc3339();
    meta.updated_at = now.clone();
    let bdir = branch_dir(&meta.branch_id);
    atomic_write_json(&bdir.join("branch.json"), &meta)?;

    let lineage = Lineage {
        root_session_id: meta.root_session_id.clone(),
        origin_host: meta.lineage.origin_host.clone(),
        origin_agent: meta.lineage.origin_agent.clone(),
        branch: meta.name.clone(),
        parent: Some(meta.branch_id.clone()),
        fork_turn: Some(meta.fork_turn),
    };
    let child_key = store_key(host_id, &child.agent, &child.id, child.is_remote);
    update_store(|store| {
        let entry = store
            .entry(child_key)
            .or_insert_with(CachedSessionMeta::default);
        entry.lineage = Some(lineage);
        entry.cwd = child.cwd.clone();
        entry.mtime = child.mtime;
        entry.updated_at = now;
    })?;

    Ok(meta)
}

pub fn diff_refs(left_ref: &str, right_ref: &str) -> Result<SessionDiff> {
    let cfg = load_config();
    let host_id = sanitize_host_id(&cfg.host_name);

    let left = resolve_diff_side(left_ref, &host_id)?;
    let right = resolve_diff_side(right_ref, &host_id)?;

    let min_len = left.msgs.len().min(right.msgs.len());
    let mut common_prefix_turns = 0usize;
    while common_prefix_turns < min_len {
        let l = &left.msgs[common_prefix_turns];
        let r = &right.msgs[common_prefix_turns];
        if l.role == r.role && l.mode == r.mode && l.text == r.text && l.tools == r.tools {
            common_prefix_turns += 1;
        } else {
            break;
        }
    }

    let left_divergent_turns: Vec<(usize, NormalizedMessage)> = left
        .msgs
        .iter()
        .enumerate()
        .skip(common_prefix_turns)
        .map(|(i, m)| (i + 1, m.clone()))
        .collect();
    let right_divergent_turns: Vec<(usize, NormalizedMessage)> = right
        .msgs
        .iter()
        .enumerate()
        .skip(common_prefix_turns)
        .map(|(i, m)| (i + 1, m.clone()))
        .collect();

    let env_diff = compute_env_diff(
        &left.env_fingerprint,
        &right.env_fingerprint,
        &left.used_tools,
    );

    Ok(SessionDiff {
        left_ref: left_ref.to_string(),
        right_ref: right_ref.to_string(),
        left_label: left.label,
        right_label: right.label,
        left_total_turns: left.msgs.len(),
        right_total_turns: right.msgs.len(),
        common_prefix_turns,
        left_divergent_turns,
        right_divergent_turns,
        decisions_added_left: diff_ordered(&left.decisions, &right.decisions),
        decisions_added_right: diff_ordered(&right.decisions, &left.decisions),
        lessons_added_left: diff_ordered(&left.lessons, &right.lessons),
        lessons_added_right: diff_ordered(&right.lessons, &left.lessons),
        files_only_left: diff_ordered(&left.touched_files, &right.touched_files),
        files_only_right: diff_ordered(&right.touched_files, &left.touched_files),
        tools_only_left: diff_ordered(&left.used_tools, &right.used_tools),
        tools_only_right: diff_ordered(&right.used_tools, &left.used_tools),
        env_diff,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::BTreeMap;

    fn snapshot_tree(root: &Path) -> BTreeMap<PathBuf, Vec<u8>> {
        let mut map = BTreeMap::new();
        if !root.exists() {
            return map;
        }
        fn walk(dir: &Path, out: &mut BTreeMap<PathBuf, Vec<u8>>) {
            if let Ok(entries) = fs::read_dir(dir) {
                for e in entries.flatten() {
                    let p = e.path();
                    if p.is_dir() {
                        walk(&p, out);
                    } else if let Ok(bytes) = fs::read(&p) {
                        out.insert(p, bytes);
                    }
                }
            }
        }
        walk(root, &mut map);
        map
    }

    #[test]
    fn test_fork_append_diff_checkout_and_readonly_native_dirs() {
        let _guard = crate::ENV_TEST_LOCK.lock().unwrap();
        let old_home = std::env::var("HOME").ok();
        let tmp_home = std::env::temp_dir().join(format!(
            "agx_fork_unit_{}_{}",
            std::process::id(),
            Utc::now().timestamp_nanos_opt().unwrap_or(0)
        ));
        let _ = fs::remove_dir_all(&tmp_home);
        let cc_dir = tmp_home.join(".claude/projects/demo");
        fs::create_dir_all(&cc_dir).unwrap();
        let ws_dir = tmp_home.join("repo");
        fs::create_dir_all(&ws_dir).unwrap();

        let jsonl = format!(
            "{}\n{}\n{}\n{}\n",
            serde_json::json!({"type": "user", "cwd": ws_dir, "message": {"role": "user", "content": "Investigate cache miss"}}),
            serde_json::json!({"type": "assistant", "cwd": ws_dir, "message": {"role": "assistant", "content": "Decided to inspect Redis key TTL."}}),
            serde_json::json!({"type": "user", "cwd": ws_dir, "message": {"role": "user", "content": "Try in-memory LRU?"}}),
            serde_json::json!({"type": "assistant", "cwd": ws_dir, "message": {"role": "assistant", "content": "Switched to local LRU cache."}}),
        );
        fs::write(cc_dir.join("sess-101.jsonl"), jsonl).unwrap();

        let native_before = snapshot_tree(&tmp_home.join(".claude"));
        std::env::set_var("HOME", &tmp_home);

        // Invalid turn fails
        assert!(fork_session("sess-101", 0, "bad", None, None, false).is_err());
        assert!(fork_session("sess-101", 9, "bad", None, None, false).is_err());

        // Fork at turn 2 into two branches
        let b1 = fork_session("sess-101", 2, "redis-fix", Some("codex"), None, true).unwrap();
        assert_eq!(b1.branch_id, "sess-101__redis-fix");
        assert_eq!(b1.fork_turn, 2);
        assert_eq!(b1.turn_count, 2);
        assert!(forks_dir()
            .join(&b1.branch_id)
            .join("branch.json")
            .is_file());
        assert!(handoffs_dir()
            .join(format!("fork__{}", b1.branch_id))
            .join("handoff.md")
            .is_file());

        let _b2 = fork_session("sess-101", 2, "lru-fix", Some("claude-code"), None, false).unwrap();
        append_branch_turns(
            "lru-fix",
            vec![NormalizedMessage {
                role: "assistant".into(),
                mode: None,
                text: "Decided to use bounded DashMap LRU. Root cause was missing TTL.".into(),
                tools: vec!["edit_file".into()],
            }],
            &["src/cache.rs".into()],
            &["cargo_test".into()],
        )
        .unwrap();

        let branches = list_branches(Some("sess-101")).unwrap();
        assert_eq!(branches.len(), 2);

        let diff = diff_refs("redis-fix", "lru-fix").unwrap();
        assert_eq!(diff.common_prefix_turns, 2);
        assert!(diff.left_divergent_turns.is_empty());
        assert_eq!(diff.right_divergent_turns.len(), 1);
        assert_eq!(diff.files_only_right, vec!["src/cache.rs"]);
        assert!(diff.tools_only_right.contains(&"edit_file".to_string()));

        // Time-travel diff at @2
        let tt_diff = diff_refs("sess-101@2", "redis-fix").unwrap();
        assert_eq!(tt_diff.common_prefix_turns, 2);
        assert!(tt_diff.left_divergent_turns.is_empty());
        assert!(tt_diff.right_divergent_turns.is_empty());

        // Checkout branch
        let pack = checkout_branch("lru-fix", Some("gemini"), None).unwrap();
        assert!(pack.handoff_md_path.is_file());
        assert!(pack.transcript_md_path.is_file());
        assert_eq!(pack.target_agent, "gemini");

        // Native dir strictly unmodified
        let native_after = snapshot_tree(&tmp_home.join(".claude"));
        assert_eq!(native_before, native_after);

        if let Some(h) = old_home {
            std::env::set_var("HOME", h);
        }
        let _ = fs::remove_dir_all(&tmp_home);
    }

    #[test]
    fn test_ambiguous_branch_name_rejected() {
        let _guard = crate::ENV_TEST_LOCK.lock().unwrap();
        let old_home = std::env::var("HOME").ok();
        let tmp_home = std::env::temp_dir().join(format!(
            "agx_fork_ambig_{}_{}",
            std::process::id(),
            Utc::now().timestamp_nanos_opt().unwrap_or(0)
        ));
        let _ = fs::remove_dir_all(&tmp_home);
        let cc_dir = tmp_home.join(".claude/projects/demo");
        fs::create_dir_all(&cc_dir).unwrap();
        for sid in ["s1", "s2"] {
            let line = serde_json::json!({"type": "user", "cwd": tmp_home, "message": {"role": "user", "content": format!("Task {sid}")}});
            fs::write(cc_dir.join(format!("{sid}.jsonl")), format!("{line}\n")).unwrap();
        }
        std::env::set_var("HOME", &tmp_home);

        let b1 = fork_session("s1", 1, "exp", None, None, false).unwrap();
        let b2 = fork_session("s2", 1, "exp", None, None, false).unwrap();
        assert_ne!(b1.branch_id, b2.branch_id);

        let err = resolve_branch("exp").unwrap_err();
        assert!(err.to_string().contains("Ambiguous"));
        assert_eq!(
            resolve_branch(&b1.branch_id).unwrap().branch_id,
            b1.branch_id
        );

        if let Some(h) = old_home {
            std::env::set_var("HOME", h);
        }
        let _ = fs::remove_dir_all(&tmp_home);
    }
}

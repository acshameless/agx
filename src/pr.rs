use crate::adapters::parse_messages_for_session;
use crate::distill::distill_session_offline;
use crate::env_diff::shorten_path;
use crate::model::Session;
use crate::redact::{redact_text, RedactionStats};
use crate::store::{load_store, store_key};
use crate::sync::{parse_turn_range, slice_messages_by_turn_range};
use anyhow::Result;

#[derive(Debug, Clone)]
pub struct PrAttachment {
    pub markdown: String,
    pub included_turns: usize,
    pub total_turns: usize,
    pub redacted_secrets: usize,
}

/// Generate a privacy-redacted, GitHub-ready PR Reasoning Attachment Markdown block.
/// Reviewers see the Summary, Key Decisions, Lessons/Edge Cases, Touched Files, and a
/// collapsible redacted excerpt of the selected turn range.
pub fn generate_pr_attachment(session: &Session, turns_spec: Option<&str>) -> Result<PrAttachment> {
    if session.status == "locked" {
        return Err(anyhow::anyhow!(
            "Session {}:{} is E2EE-locked; configure AGX_E2EE_PASSPHRASE or key_file first",
            session.agent,
            session.id
        ));
    }
    let all_msgs = parse_messages_for_session(session);
    let total_turns = all_msgs.len();

    let (selected_msgs, start_turn, range_label) = if let Some(spec) = turns_spec {
        let (start, raw_end) = parse_turn_range(spec)?;
        if total_turns == 0 || start > total_turns {
            return Err(anyhow::anyhow!(
                "Turn range '{spec}' is out of bounds for session with {total_turns} turn(s)"
            ));
        }
        let eff_end = raw_end.min(total_turns);
        let sliced = slice_messages_by_turn_range(&all_msgs, Some([start, eff_end]));
        (
            sliced,
            start,
            format!("turns {start}..{eff_end} of {total_turns}"),
        )
    } else {
        (all_msgs.clone(), 1usize, format!("all {total_turns} turns"))
    };

    let is_sliced = turns_spec.is_some();
    let store = load_store();
    let k = store_key(
        &session.host,
        &session.agent,
        &session.id,
        session.is_remote,
    );
    let cached_full = store.get(&k);
    let cached = if is_sliced { None } else { cached_full };

    let offline = distill_session_offline(session, &selected_msgs);

    let mut stats = RedactionStats::default();
    let raw_summary = cached
        .map(|c| c.summary.as_str())
        .filter(|s| !s.trim().is_empty())
        .or_else(|| {
            (!is_sliced && !session.summary.trim().is_empty()).then_some(session.summary.as_str())
        })
        .unwrap_or({
            if !offline.summary.is_empty() {
                offline.summary.as_str()
            } else {
                session.raw_title.as_str()
            }
        });
    let summary = redact_text(raw_summary, &mut stats);

    let decisions_raw: Vec<String> = cached
        .map(|c| c.decisions.clone())
        .filter(|v| !v.is_empty())
        .unwrap_or(offline.decisions);
    let lessons_raw: Vec<String> = cached
        .map(|c| c.lessons.clone())
        .filter(|v| !v.is_empty())
        .unwrap_or(offline.lessons);

    let decisions: Vec<String> = decisions_raw
        .iter()
        .map(|d| redact_text(d, &mut stats))
        .collect();
    let lessons: Vec<String> = lessons_raw
        .iter()
        .map(|l| redact_text(l, &mut stats))
        .collect();

    let safe_cwd = redact_text(&shorten_path(&session.cwd), &mut stats);
    let safe_touched: Vec<String> = session
        .touched_files
        .iter()
        .map(|f| redact_text(f, &mut stats))
        .collect();

    let mut md = String::new();
    md.push_str("## Reasoning Context (`agx`)\n\n");
    md.push_str(&format!(
        "> **Context**: `{}` · **Agent**: `{}` · **Host**: `{}` · **Scope**: {} · **Workspace**: `{}`\n\n",
        session.id,
        session.agent,
        session.host,
        range_label,
        safe_cwd
    ));

    md.push_str("### Summary\n\n");
    md.push_str(&format!("{summary}\n\n"));

    let turn_summaries_raw: Vec<String> = cached
        .map(|c| c.turn_summaries.clone())
        .filter(|v| !v.is_empty())
        .unwrap_or(offline.turn_summaries);
    if !turn_summaries_raw.is_empty() {
        md.push_str("### Turn-by-Turn Summary\n\n");
        for ts in turn_summaries_raw.iter().take(20) {
            let clean = redact_text(ts, &mut stats);
            md.push_str(&format!("- {clean}\n"));
        }
        md.push('\n');
    }

    if !decisions.is_empty() {
        md.push_str("### Key Decisions\n\n");
        for d in &decisions {
            md.push_str(&format!("- {d}\n"));
        }
        md.push('\n');
    }

    if !lessons.is_empty() {
        md.push_str("### Lessons & Edge Cases Verified\n\n");
        for l in &lessons {
            md.push_str(&format!("- {l}\n"));
        }
        md.push('\n');
    }

    if !session.touched_files.is_empty() || !session.used_tools.is_empty() {
        md.push_str("### Artifacts & Tools\n\n");
        if !safe_touched.is_empty() {
            md.push_str(&format!(
                "- **Touched Files**: `{}`\n",
                safe_touched.join("`, `")
            ));
        }
        if !session.used_tools.is_empty() {
            md.push_str(&format!(
                "- **Tools Used**: `{}`\n",
                session.used_tools.join("`, `")
            ));
        }
        md.push('\n');
    }

    if !selected_msgs.is_empty() {
        md.push_str(&format!(
            "<details>\n<summary>Reasoning Excerpt ({} turns, redacted)</summary>\n\n",
            selected_msgs.len()
        ));
        for (idx, m) in selected_msgs.iter().enumerate() {
            let role = m.role.to_uppercase();
            let clean = redact_text(m.text.trim(), &mut stats);
            let excerpt: String = clean.chars().take(480).collect();
            let ellipsis = if clean.chars().count() > 480 {
                "…"
            } else {
                ""
            };
            md.push_str(&format!(
                "**Turn {} ({role})**: {}{ellipsis}\n\n",
                start_turn + idx,
                excerpt.replace('\n', " ")
            ));
        }
        md.push_str("</details>\n");
    }

    Ok(PrAttachment {
        markdown: md,
        included_turns: selected_msgs.len(),
        total_turns,
        redacted_secrets: stats.redacted,
    })
}

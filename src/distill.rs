use crate::adapters::heuristic_summary;
use crate::config::{distilled_dir, AgxConfig};
use crate::index::{session_to_indexable_doc, SearchIndex};
use crate::model::{DistillationOutput, NormalizedMessage, Session};
use crate::redact::{redact_text, RedactionStats};
use crate::store::{store_key, update_store, CachedSessionMeta};
use anyhow::{anyhow, Result};
use chrono::Utc;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use std::time::Duration;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DistilledSourceRef {
    pub id: String,
    pub agent: String,
    pub host: String,
    pub updated_at: String,
    pub summary: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DistilledKnowledge {
    pub title: String,
    pub slug: String,
    pub description: String,
    pub query: String,
    pub decisions: Vec<String>,
    pub lessons: Vec<String>,
    pub root_causes: Vec<String>,
    pub steps: Vec<String>,
    pub touched_files: Vec<String>,
    pub used_tools: Vec<String>,
    pub tags: Vec<String>,
    pub sources: Vec<DistilledSourceRef>,
}

pub fn distill_session(
    cfg: &AgxConfig,
    session: &Session,
    msgs: &[NormalizedMessage],
) -> DistillationOutput {
    let mode = cfg.distiller.mode.trim().to_ascii_lowercase();
    if mode == "http" || mode == "ollama" || mode == "openai" {
        match distill_with_http(cfg, session, msgs) {
            Ok(out) => return out,
            Err(e) => {
                eprintln!("[agx distill] HTTP distiller ({mode}) failed, falling back to offline heuristic: {e}");
            }
        }
    }
    distill_session_offline(session, msgs)
}

fn is_filler_line(line: &str) -> bool {
    let l = line.trim();
    if l.is_empty() || l.starts_with("```") || (l.starts_with('<') && l.ends_with('>')) {
        return true;
    }
    let low = l.to_ascii_lowercase();
    low.starts_with("let me ")
        || low.starts_with("i'll ")
        || low.starts_with("i will ")
        || low.starts_with("sure,")
        || low.starts_with("sure!")
        || low.starts_with("of course")
        || l.starts_with("好的")
        || l.starts_with("让我")
}

/// Extract a redacted per-exchange summary list (one concise line per user↔assistant turn).
pub fn extract_turn_summaries(msgs: &[NormalizedMessage]) -> Vec<String> {
    let mut out = Vec::new();
    let mut rstats = RedactionStats::default();
    let mut i = 0usize;
    let mut exchange = 0usize;

    while i < msgs.len() && out.len() < 40 {
        let m = &msgs[i];
        let clean_text = |raw: &str, max_chars: usize, st: &mut RedactionStats| -> String {
            let red = redact_text(raw, st);
            let chosen = red
                .lines()
                .map(|l| l.trim())
                .find(|l| !is_filler_line(l))
                .or_else(|| red.lines().map(|l| l.trim()).find(|l| !l.is_empty()))
                .unwrap_or("");
            truncate_chars(&collapse_whitespace(chosen), max_chars)
        };

        if m.role.eq_ignore_ascii_case("user") {
            let user_line = clean_text(&m.text, 72, &mut rstats);
            let mut asst_line = String::new();
            let mut tools = BTreeSet::new();
            let mut j = i + 1;
            while j < msgs.len() && !msgs[j].role.eq_ignore_ascii_case("user") {
                for t in &msgs[j].tools {
                    tools.insert(t.clone());
                }
                if !msgs[j].text.trim().is_empty() {
                    let candidate = clean_text(&msgs[j].text, 84, &mut rstats);
                    if !candidate.is_empty() {
                        asst_line = candidate;
                    }
                }
                j += 1;
            }
            if !user_line.is_empty() || !asst_line.is_empty() {
                exchange += 1;
                let line = if !user_line.is_empty() && !asst_line.is_empty() {
                    format!("{exchange}. {user_line} → {asst_line}")
                } else if !user_line.is_empty() && !tools.is_empty() {
                    let tlist = tools.into_iter().take(3).collect::<Vec<_>>().join(", ");
                    format!("{exchange}. {user_line} → [{tlist}]")
                } else if !user_line.is_empty() {
                    format!("{exchange}. {user_line}")
                } else {
                    format!("{exchange}. {asst_line}")
                };
                out.push(line);
            }
            i = j;
        } else {
            let asst_line = clean_text(&m.text, 96, &mut rstats);
            if !asst_line.is_empty() {
                exchange += 1;
                out.push(format!("{exchange}. {asst_line}"));
            }
            i += 1;
        }
    }
    out
}

pub fn distill_session_offline(
    session: &Session,
    msgs: &[NormalizedMessage],
) -> DistillationOutput {
    let mut decisions: Vec<String> = Vec::new();
    let mut lessons: Vec<String> = Vec::new();
    let mut root_causes: Vec<String> = Vec::new();
    let mut actions: Vec<String> = Vec::new();

    let mut seen_decisions = BTreeSet::new();
    let mut seen_lessons = BTreeSet::new();
    let mut seen_root_causes = BTreeSet::new();
    let mut seen_actions = BTreeSet::new();

    let mut last_error_snippet: Option<String> = None;

    for m in msgs {
        let mut in_fence = false;
        for raw_line in m.text.lines() {
            let trimmed = raw_line.trim();
            if trimmed.starts_with("```") {
                in_fence = !in_fence;
                continue;
            }
            if trimmed.is_empty() {
                continue;
            }

            // Always inspect commands inside or outside fences
            extract_commands_from_line(trimmed, &mut actions, &mut seen_actions);

            if in_fence {
                continue;
            }

            for sent in split_sentences(trimmed) {
                let clean = clean_bullet(&sent);
                if clean.len() < 8 {
                    continue;
                }
                let low = clean.to_ascii_lowercase();

                if has_decision_cue(&low) {
                    push_unique(&mut decisions, &mut seen_decisions, &clean, 8);
                }
                if has_lesson_cue(&low) {
                    push_unique(&mut lessons, &mut seen_lessons, &clean, 8);
                }
                if has_root_cause_cue(&low) {
                    push_unique(&mut root_causes, &mut seen_root_causes, &clean, 6);
                }

                if has_error_cue(&low) {
                    last_error_snippet = Some(truncate_chars(&clean, 100));
                } else if m.role == "assistant" && has_resolution_cue(&low) {
                    if let Some(ref err) = last_error_snippet {
                        let pair = format!(
                            "Error ({err}) -> Resolution: {}",
                            truncate_chars(&clean, 120)
                        );
                        push_unique(&mut lessons, &mut seen_lessons, &pair, 8);
                        last_error_snippet = None;
                    }
                }
            }
        }
    }

    // Supplement decisions with key file/tool mutation actions when explicit cues are sparse
    if decisions.len() < 2 && !session.touched_files.is_empty() {
        let tools_hint = if session.used_tools.is_empty() {
            "session edits".to_string()
        } else {
            session
                .used_tools
                .iter()
                .take(2)
                .cloned()
                .collect::<Vec<_>>()
                .join(", ")
        };
        let files_hint = session
            .touched_files
            .iter()
            .take(3)
            .cloned()
            .collect::<Vec<_>>()
            .join(", ");
        let fallback_decision = format!("Modified {files_hint} using {tools_hint}");
        push_unique(&mut decisions, &mut seen_decisions, &fallback_decision, 8);
    }

    if actions.is_empty() && !session.touched_files.is_empty() {
        for f in session.touched_files.iter().take(4) {
            push_unique(
                &mut actions,
                &mut seen_actions,
                &format!("Updated `{f}`"),
                8,
            );
        }
    }

    let tags = infer_tags(session, msgs);
    let mut rstats = RedactionStats::default();
    let summary = redact_text(&build_concise_summary(session, msgs), &mut rstats);
    let decisions = decisions
        .into_iter()
        .map(|d| redact_text(&d, &mut rstats))
        .collect();
    let lessons = lessons
        .into_iter()
        .map(|l| redact_text(&l, &mut rstats))
        .collect();
    let root_causes = root_causes
        .into_iter()
        .map(|r| redact_text(&r, &mut rstats))
        .collect();
    let actions = actions
        .into_iter()
        .map(|a| redact_text(&a, &mut rstats))
        .collect();

    let turn_summaries = extract_turn_summaries(msgs);

    DistillationOutput {
        summary,
        decisions,
        lessons,
        tags,
        root_causes,
        actions,
        turn_summaries,
    }
}

pub fn distill_and_save(
    cfg: &AgxConfig,
    session: &Session,
    msgs: &[NormalizedMessage],
    host_id: &str,
) -> Result<DistillationOutput> {
    let mode_low = cfg.distiller.mode.trim().to_ascii_lowercase();
    let (out, used_llm) = if mode_low == "http" || mode_low == "ollama" || mode_low == "openai" {
        match distill_with_http(cfg, session, msgs) {
            Ok(llm_out) => (llm_out, true),
            Err(_) => (distill_session_offline(session, msgs), false),
        }
    } else {
        (distill_session_offline(session, msgs), false)
    };
    let key = store_key(host_id, &session.agent, &session.id, session.is_remote);
    let now = Utc::now().to_rfc3339();
    let mode_source = if used_llm {
        "llm".to_string()
    } else {
        "heuristic".to_string()
    };

    let mut final_summary = out.summary.clone();
    let mut final_tags = out.tags.clone();

    update_store(|store| {
        let entry = store
            .entry(key.clone())
            .or_insert_with(CachedSessionMeta::default);
        if entry.source == "manual" && !entry.summary.is_empty() {
            final_summary = entry.summary.clone();
        } else {
            entry.summary = out.summary.clone();
            entry.source = mode_source.clone();
        }

        let mut merged_tags: BTreeSet<String> = entry.tags.iter().cloned().collect();
        for t in &out.tags {
            merged_tags.insert(t.clone());
        }
        entry.tags = merged_tags.into_iter().collect();
        final_tags = entry.tags.clone();

        entry.decisions = out.decisions.clone();
        entry.lessons = out.lessons.clone();
        entry.turn_summaries = if out.turn_summaries.is_empty() {
            extract_turn_summaries(msgs)
        } else {
            out.turn_summaries.clone()
        };
        entry.distilled_at = now.clone();
        entry.cwd = session.cwd.clone();
        entry.mtime = session.mtime;
        entry.touched_files = session.touched_files.clone();
        entry.used_tools = session.used_tools.clone();
        entry.updated_at = now.clone();
    })?;

    let mut updated_session = session.clone();
    updated_session.summary = final_summary;
    updated_session.tags = final_tags;
    let meta = CachedSessionMeta {
        summary: updated_session.summary.clone(),
        tags: updated_session.tags.clone(),
        decisions: out.decisions.clone(),
        lessons: out.lessons.clone(),
        distilled_at: now,
        ..Default::default()
    };
    if let Ok(idx) = SearchIndex::open_default() {
        let doc = session_to_indexable_doc(&updated_session, msgs, Some(&meta));
        let _ = idx.upsert_doc(&doc);
    }

    Ok(out)
}

fn distill_with_http(
    cfg: &AgxConfig,
    session: &Session,
    msgs: &[NormalizedMessage],
) -> Result<DistillationOutput> {
    let mode = cfg.distiller.mode.trim().to_ascii_lowercase();
    let endpoint_owned = if !cfg.distiller.endpoint.trim().is_empty() {
        cfg.distiller.endpoint.trim().to_string()
    } else if mode == "ollama" {
        "http://127.0.0.1:11434/api/chat".to_string()
    } else if mode == "openai" {
        "https://api.openai.com/v1/chat/completions".to_string()
    } else {
        return Err(anyhow!("Empty distiller endpoint"));
    };
    let endpoint = endpoint_owned.as_str();

    let mut stats = RedactionStats::default();
    let excerpt = msgs
        .iter()
        .enumerate()
        .take(30)
        .map(|(i, m)| {
            let safe_text = redact_text(&m.text, &mut stats);
            format!(
                "[Turn {} | {}]: {}",
                i + 1,
                m.role,
                truncate_chars(&safe_text, 600)
            )
        })
        .collect::<Vec<_>>()
        .join("\n");

    let prompt = format!(
        "Distill this coding agent session into JSON with keys \
         `summary` (string), `turn_summaries` (string[] — one concise 1-line summary per user-assistant exchange), \
         `decisions` (string[]), `lessons` (string[]), \
         `tags` (string[]), `root_causes` (string[]), `actions` (string[]).\n\
         Session: {} ({})\n\n{}",
        session.id, session.agent, excerpt
    );

    let model = if cfg.distiller.model.trim().is_empty() {
        "default"
    } else {
        cfg.distiller.model.trim()
    };

    let body = if endpoint.contains("/chat/completions") || mode == "openai" {
        serde_json::json!({
            "model": model,
            "messages": [
                {"role": "system", "content": "Return strictly valid JSON matching the requested schema."},
                {"role": "user", "content": prompt}
            ],
            "temperature": 0.1
        })
    } else {
        serde_json::json!({
            "model": model,
            "stream": false,
            "format": "json",
            "messages": [
                {"role": "system", "content": "Return strictly valid JSON matching the requested schema."},
                {"role": "user", "content": prompt}
            ]
        })
    };

    let timeout = Duration::from_secs(cfg.distiller.timeout_secs.max(1));
    let agent = ureq::AgentBuilder::new()
        .redirects(0)
        .timeout_read(timeout)
        .timeout_write(timeout)
        .timeout_connect(timeout)
        .build();

    let mut req = agent.post(endpoint).set("Content-Type", "application/json");

    let key_env = if !cfg.distiller.api_key_env.trim().is_empty() {
        Some(cfg.distiller.api_key_env.trim())
    } else if mode == "openai" {
        Some("OPENAI_API_KEY")
    } else {
        None
    };
    if let Some(env_name) = key_env {
        if let Ok(key) = std::env::var(env_name) {
            if !key.trim().is_empty() {
                req = req.set("Authorization", &format!("Bearer {}", key.trim()));
            }
        }
    }

    let body_str = serde_json::to_string(&body)?;
    let resp = req
        .send_string(&body_str)
        .map_err(|e| anyhow!("HTTP distiller request failed: {e}"))?;
    let resp_text = resp
        .into_string()
        .map_err(|e| anyhow!("HTTP distiller read failed: {e}"))?;
    let val: Value = serde_json::from_str(&resp_text)
        .map_err(|e| anyhow!("HTTP distiller JSON parse failed: {e}"))?;

    let redact_out = |mut d: DistillationOutput| -> DistillationOutput {
        let mut st = RedactionStats::default();
        d.summary = redact_text(&d.summary, &mut st);
        d.decisions = d
            .decisions
            .into_iter()
            .map(|x| redact_text(&x, &mut st))
            .collect();
        d.lessons = d
            .lessons
            .into_iter()
            .map(|x| redact_text(&x, &mut st))
            .collect();
        d.actions = d
            .actions
            .into_iter()
            .map(|x| redact_text(&x, &mut st))
            .collect();
        d.tags = d
            .tags
            .into_iter()
            .map(|x| redact_text(&x, &mut st))
            .collect();
        d.turn_summaries = d
            .turn_summaries
            .into_iter()
            .map(|x| redact_text(&x, &mut st))
            .collect();
        if d.turn_summaries.is_empty() {
            d.turn_summaries = extract_turn_summaries(msgs);
        }
        d
    };

    if let Ok(direct) = serde_json::from_value::<DistillationOutput>(val.clone()) {
        if !direct.summary.is_empty() || !direct.decisions.is_empty() || !direct.lessons.is_empty()
        {
            return Ok(redact_out(direct));
        }
    }

    let raw_content = val
        .pointer("/choices/0/message/content")
        .or_else(|| val.pointer("/message/content"))
        .or_else(|| val.pointer("/response"))
        .and_then(|v| v.as_str())
        .ok_or_else(|| anyhow!("Unrecognized HTTP distiller response shape"))?;

    let stripped = strip_json_code_fence(raw_content);
    let parsed: DistillationOutput = serde_json::from_str(stripped)?;
    Ok(redact_out(parsed))
}

fn strip_json_code_fence(raw: &str) -> &str {
    let trimmed = raw.trim();
    if let Some(rest) = trimmed.strip_prefix("```json") {
        if let Some(inner) = rest.strip_suffix("```") {
            return inner.trim();
        }
    }
    if let Some(rest) = trimmed.strip_prefix("```") {
        if let Some(inner) = rest.strip_suffix("```") {
            return inner.trim();
        }
    }
    trimmed
}

pub fn distill_multi_session(
    cfg: &AgxConfig,
    query: &str,
    name: Option<&str>,
    sessions: &[(Session, Vec<NormalizedMessage>)],
) -> DistilledKnowledge {
    let mut decisions = Vec::new();
    let mut seen_decisions = BTreeSet::new();
    let mut lessons = Vec::new();
    let mut seen_lessons = BTreeSet::new();
    let mut root_causes = Vec::new();
    let mut seen_root_causes = BTreeSet::new();
    let mut steps = Vec::new();
    let mut seen_steps = BTreeSet::new();
    let mut touched_files = BTreeSet::new();
    let mut used_tools = BTreeSet::new();
    let mut tags = BTreeSet::new();
    let mut sources = Vec::new();

    for (session, msgs) in sessions {
        let out = distill_session(cfg, session, msgs);
        for d in out.decisions {
            push_unique(&mut decisions, &mut seen_decisions, &d, 20);
        }
        for l in out.lessons {
            push_unique(&mut lessons, &mut seen_lessons, &l, 20);
        }
        for r in out.root_causes {
            push_unique(&mut root_causes, &mut seen_root_causes, &r, 15);
        }
        for a in out.actions {
            push_unique(&mut steps, &mut seen_steps, &a, 20);
        }
        for f in &session.touched_files {
            touched_files.insert(f.clone());
        }
        for t in &session.used_tools {
            used_tools.insert(t.clone());
        }
        for tag in out.tags {
            tags.insert(tag);
        }
        sources.push(DistilledSourceRef {
            id: session.id.clone(),
            agent: session.agent.clone(),
            host: session.host.clone(),
            updated_at: session.updated_at.clone(),
            summary: if !session.summary.is_empty() {
                session.summary.clone()
            } else {
                out.summary
            },
        });
    }

    let raw_title = name
        .filter(|n| !n.trim().is_empty())
        .map(|n| n.trim().to_string())
        .or_else(|| {
            if !query.trim().is_empty() {
                Some(query.trim().to_string())
            } else {
                sources.first().map(|s| s.summary.clone())
            }
        })
        .unwrap_or_else(|| "distilled-knowledge".to_string());

    let slug = slugify(&raw_title);
    let title = if name.is_some() {
        raw_title.clone()
    } else if !query.trim().is_empty() {
        format!("Workflow: {}", collapse_whitespace(query))
    } else {
        "Distilled Engineering Workflow".to_string()
    };

    let raw_desc = if !query.trim().is_empty() {
        format!(
            "Reusable engineering workflow and troubleshooting guide for {} distilled from {} session(s).",
            collapse_whitespace(query),
            sources.len()
        )
    } else {
        format!(
            "Reusable engineering workflow distilled from {} agx session(s).",
            sources.len()
        )
    };
    let description = truncate_chars(&collapse_whitespace(&raw_desc), 200);

    DistilledKnowledge {
        title,
        slug,
        description,
        query: query.to_string(),
        decisions,
        lessons,
        root_causes,
        steps,
        touched_files: touched_files.into_iter().collect(),
        used_tools: used_tools.into_iter().collect(),
        tags: tags.into_iter().collect(),
        sources,
    }
}

pub fn slugify(raw: &str) -> String {
    let mut out = String::new();
    let mut prev_dash = false;
    for ch in raw.trim().chars() {
        if ch.is_ascii_alphanumeric() {
            out.push(ch.to_ascii_lowercase());
            prev_dash = false;
        } else if !prev_dash && !out.is_empty() {
            out.push('-');
            prev_dash = true;
        }
    }
    let trimmed = out.trim_matches('-').chars().take(64).collect::<String>();
    let trimmed = trimmed.trim_matches('-').to_string();
    if trimmed.is_empty() {
        "distilled-knowledge".to_string()
    } else {
        trimmed
    }
}

pub fn format_skill_md(knowledge: &DistilledKnowledge) -> String {
    let safe_name = slugify(&knowledge.slug);
    let safe_desc = collapse_whitespace(&knowledge.description);
    let yaml_name =
        serde_json::to_string(&safe_name).unwrap_or_else(|_| "\"distilled-skill\"".into());
    let yaml_desc =
        serde_json::to_string(&safe_desc).unwrap_or_else(|_| "\"Distilled skill\"".into());

    let mut md = String::new();
    md.push_str("---\n");
    md.push_str(&format!("name: {yaml_name}\n"));
    md.push_str(&format!("description: {yaml_desc}\n"));
    md.push_str("---\n\n");

    md.push_str(&format!("# {}\n\n", knowledge.title));

    md.push_str("## When to Use\n\n");
    md.push_str(&format!("{}\n", knowledge.description));
    if !knowledge.tags.is_empty() {
        md.push_str(&format!("- **Tags**: `{}`\n", knowledge.tags.join("`, `")));
    }
    if !knowledge.touched_files.is_empty() {
        md.push_str(&format!(
            "- **Related Files**: `{}`\n",
            knowledge.touched_files.join("`, `")
        ));
    }
    md.push('\n');

    md.push_str("## Key Architectural Decisions\n\n");
    if knowledge.decisions.is_empty() {
        md.push_str("- No explicit architectural decisions recorded.\n");
    } else {
        for d in &knowledge.decisions {
            md.push_str(&format!("- {d}\n"));
        }
    }
    md.push('\n');

    md.push_str("## Troubleshooting & Execution Steps\n\n");
    if knowledge.steps.is_empty() {
        md.push_str("1. Inspect the relevant workspace files and run the project test suite.\n");
    } else {
        for (idx, step) in knowledge.steps.iter().enumerate() {
            md.push_str(&format!("{}. {step}\n", idx + 1));
        }
    }
    md.push('\n');

    md.push_str("## Common Pitfalls & Lessons Learned\n\n");
    if knowledge.lessons.is_empty() && knowledge.root_causes.is_empty() {
        md.push_str("- Verify environment assumptions before applying changes.\n");
    } else {
        for r in &knowledge.root_causes {
            md.push_str(&format!("- **Root Cause**: {r}\n"));
        }
        for l in &knowledge.lessons {
            md.push_str(&format!("- {l}\n"));
        }
    }
    md.push('\n');

    md.push_str("## Source Sessions\n\n");
    for s in &knowledge.sources {
        md.push_str(&format!(
            "- `{}:{}` (host `{}`, updated `{}`): {}\n",
            s.agent, s.id, s.host, s.updated_at, s.summary
        ));
    }
    let mut rstats = RedactionStats::default();
    redact_text(&md, &mut rstats)
}

pub fn format_runbook_md(knowledge: &DistilledKnowledge) -> String {
    let mut md = String::new();
    md.push_str(&format!("# Runbook: {}\n\n", knowledge.title));

    md.push_str("## Scope & Symptoms\n\n");
    md.push_str(&format!("{}\n", knowledge.description));
    if !knowledge.root_causes.is_empty() {
        md.push('\n');
        for r in &knowledge.root_causes {
            md.push_str(&format!("- **Observed Cause**: {r}\n"));
        }
    }
    md.push('\n');

    md.push_str("## Environment & Tools\n\n");
    if !knowledge.used_tools.is_empty() {
        md.push_str(&format!(
            "- **Tools**: `{}`\n",
            knowledge.used_tools.join("`, `")
        ));
    }
    if !knowledge.touched_files.is_empty() {
        md.push_str(&format!(
            "- **Files**: `{}`\n",
            knowledge.touched_files.join("`, `")
        ));
    }
    if !knowledge.tags.is_empty() {
        md.push_str(&format!("- **Tags**: `{}`\n", knowledge.tags.join("`, `")));
    }
    if knowledge.used_tools.is_empty()
        && knowledge.touched_files.is_empty()
        && knowledge.tags.is_empty()
    {
        md.push_str("- Standard workspace environment.\n");
    }
    md.push('\n');

    md.push_str("## Diagnostic & Remediation Steps\n\n");
    if knowledge.steps.is_empty() {
        md.push_str("1. Reproduce the failure locally and run verification tests.\n");
    } else {
        for (idx, step) in knowledge.steps.iter().enumerate() {
            md.push_str(&format!("{}. {step}\n", idx + 1));
        }
    }
    md.push('\n');

    md.push_str("## Decisions & Tradeoffs\n\n");
    if knowledge.decisions.is_empty() {
        md.push_str("- None recorded.\n");
    } else {
        for d in &knowledge.decisions {
            md.push_str(&format!("- {d}\n"));
        }
    }
    md.push('\n');

    md.push_str("## Lessons Learned\n\n");
    if knowledge.lessons.is_empty() {
        md.push_str("- Validate fix against regression tests.\n");
    } else {
        for l in &knowledge.lessons {
            md.push_str(&format!("- {l}\n"));
        }
    }
    md.push('\n');

    md.push_str("## Source Sessions\n\n");
    for s in &knowledge.sources {
        md.push_str(&format!(
            "- `{}:{}` (host `{}`, updated `{}`): {}\n",
            s.agent, s.id, s.host, s.updated_at, s.summary
        ));
    }
    let mut rstats = RedactionStats::default();
    redact_text(&md, &mut rstats)
}

pub fn write_distilled_output(
    knowledge: &DistilledKnowledge,
    format: &str,
    output_path: Option<&Path>,
) -> Result<PathBuf> {
    let is_runbook = format.trim().eq_ignore_ascii_case("runbook");
    let content = if is_runbook {
        format_runbook_md(knowledge)
    } else {
        format_skill_md(knowledge)
    };

    let target = match output_path {
        Some(p) => {
            crate::config::assert_safe_output_path(p)?;
            p.to_path_buf()
        }
        None => {
            let filename = if is_runbook { "RUNBOOK.md" } else { "SKILL.md" };
            distilled_dir().join(&knowledge.slug).join(filename)
        }
    };
    crate::store::atomic_write_bytes(&target, content.as_bytes())?;
    Ok(target)
}

fn build_concise_summary(session: &Session, msgs: &[NormalizedMessage]) -> String {
    let user_task = msgs
        .iter()
        .find(|m| m.role == "user" && !m.text.trim().is_empty())
        .and_then(|m| m.text.lines().find(|l| !l.trim().is_empty()))
        .map(|l| truncate_chars(l.trim(), 90))
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| {
            if !session.summary.is_empty() {
                session.summary.clone()
            } else {
                heuristic_summary(session, msgs)
            }
        });

    let outcome = msgs
        .iter()
        .rev()
        .find(|m| m.role == "assistant" && !m.text.trim().is_empty())
        .and_then(|m| {
            m.text
                .lines()
                .rev()
                .find(|l| !l.trim().is_empty() && !l.trim().starts_with("```"))
        })
        .map(|l| truncate_chars(&clean_bullet(l.trim()), 90));

    let files_part = if session.touched_files.is_empty() {
        String::new()
    } else {
        let top = session
            .touched_files
            .iter()
            .take(3)
            .cloned()
            .collect::<Vec<_>>()
            .join(", ");
        format!(" [{top}]")
    };

    match outcome {
        Some(out) if !out.is_empty() && !user_task.contains(&out) => {
            truncate_chars(&format!("{user_task}{files_part} — {out}"), 220)
        }
        _ => truncate_chars(&format!("{user_task}{files_part}"), 220),
    }
}

fn infer_tags(session: &Session, msgs: &[NormalizedMessage]) -> Vec<String> {
    let mut tags: BTreeSet<String> = session.tags.iter().cloned().collect();

    for f in &session.touched_files {
        let low = f.to_ascii_lowercase();
        if low.ends_with(".rs") {
            tags.insert("rust".into());
        } else if low.ends_with(".ts") || low.ends_with(".tsx") {
            tags.insert("typescript".into());
        } else if low.ends_with(".py") {
            tags.insert("python".into());
        } else if low.ends_with(".go") {
            tags.insert("go".into());
        } else if low.contains("dockerfile") {
            tags.insert("docker".into());
        } else if low.ends_with(".sql") {
            tags.insert("sql".into());
        } else if low.ends_with(".toml") {
            tags.insert("config".into());
        }
    }

    let mut blob = format!("{} {} ", session.raw_title, session.summary);
    for m in msgs.iter().take(30) {
        blob.push_str(&m.text);
        blob.push(' ');
    }
    let low = blob.to_ascii_lowercase();
    let keyword_tags = [
        ("oauth", "auth"),
        ("jwt", "auth"),
        ("sqlite", "sqlite"),
        ("postgres", "postgres"),
        ("docker", "docker"),
        ("kubernetes", "kubernetes"),
        ("xchacha20", "e2ee"),
        ("encrypt", "security"),
        ("redact", "security"),
        ("benchmark", "perf"),
        ("latency", "perf"),
        ("mcp", "mcp"),
        ("hook", "hooks"),
    ];
    for (kw, tag) in keyword_tags {
        if low.contains(kw) {
            tags.insert(tag.into());
        }
    }

    tags.into_iter().take(12).collect()
}

fn has_decision_cue(low: &str) -> bool {
    [
        "decided to",
        "decision:",
        "chose ",
        "choose ",
        "switched to",
        "will use ",
        "instead of",
        "approach:",
        "adopted ",
        "migrated to",
        "opted to",
        "opting for",
    ]
    .iter()
    .any(|c| low.contains(c))
}

fn has_lesson_cue(low: &str) -> bool {
    [
        "root cause",
        "fixed by",
        "because ",
        "lesson",
        "caveat",
        "workaround",
        "avoid ",
        "warning",
        "pitfall",
        "gotcha",
        "must not",
        "never ",
    ]
    .iter()
    .any(|c| low.contains(c))
}

fn has_root_cause_cue(low: &str) -> bool {
    [
        "root cause",
        "caused by",
        "due to ",
        "failed because",
        "bug was",
    ]
    .iter()
    .any(|c| low.contains(c))
}

fn has_error_cue(low: &str) -> bool {
    [
        "error:",
        "failed",
        "panic",
        "exception",
        "timed out",
        "timeout",
        "broken",
        "crash",
        "401",
        "403",
        "500",
    ]
    .iter()
    .any(|c| low.contains(c))
}

fn has_resolution_cue(low: &str) -> bool {
    [
        "fixed",
        "resolved",
        "solution",
        "passes",
        "passing",
        "repaired",
        "mitigated",
        "now works",
    ]
    .iter()
    .any(|c| low.contains(c))
}

fn extract_commands_from_line(line: &str, actions: &mut Vec<String>, seen: &mut BTreeSet<String>) {
    let prefixes = [
        "cargo ", "npm ", "pnpm ", "yarn ", "pytest", "go test", "docker ", "kubectl ", "git ",
        "agx ", "sqlite3 ",
    ];
    // Extract backticked snippets first
    let mut rest = line;
    while let Some(start) = rest.find('`') {
        let after = &rest[start + 1..];
        if let Some(end) = after.find('`') {
            let cmd = after[..end].trim();
            let low = cmd.to_ascii_lowercase();
            if prefixes.iter().any(|p| low.starts_with(p)) {
                push_unique(actions, seen, &format!("Run `{cmd}`"), 12);
            }
            rest = &after[end + 1..];
        } else {
            break;
        }
    }
    let clean = clean_bullet(line);
    let low = clean.to_ascii_lowercase();
    if prefixes.iter().any(|p| low.starts_with(p)) {
        push_unique(actions, seen, &format!("Run `{clean}`"), 12);
    }
}

fn split_sentences(line: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut cur = String::new();
    let chars: Vec<char> = line.chars().collect();
    for (i, &ch) in chars.iter().enumerate() {
        cur.push(ch);
        if (ch == '.' || ch == '!' || ch == '?') && i + 1 < chars.len() && chars[i + 1] == ' ' {
            let s = cur.trim().to_string();
            if !s.is_empty() {
                out.push(s);
            }
            cur.clear();
        }
    }
    let tail = cur.trim().to_string();
    if !tail.is_empty() {
        out.push(tail);
    }
    out
}

fn clean_bullet(s: &str) -> String {
    let mut t = s.trim();
    for prefix in ["- ", "* ", "+ ", "> "] {
        if let Some(rest) = t.strip_prefix(prefix) {
            t = rest.trim();
        }
    }
    t.trim_start_matches('#').trim().to_string()
}

fn collapse_whitespace(s: &str) -> String {
    s.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn truncate_chars(s: &str, max: usize) -> String {
    if s.chars().count() <= max {
        s.to_string()
    } else {
        let prefix: String = s.chars().take(max.saturating_sub(1)).collect();
        format!("{prefix}…")
    }
}

fn push_unique(vec: &mut Vec<String>, seen: &mut BTreeSet<String>, item: &str, max: usize) {
    if vec.len() >= max {
        return;
    }
    let norm = item.trim().to_ascii_lowercase();
    if norm.is_empty() || seen.contains(&norm) {
        return;
    }
    seen.insert(norm);
    vec.push(item.trim().to_string());
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::SyncState;

    fn sample_session(id: &str) -> Session {
        Session {
            id: id.into(),
            agent: "claude-code".into(),
            host: "mac-a".into(),
            is_remote: false,
            shared: false,
            sync_state: SyncState::Local,
            raw_title: "Fix OAuth refresh race".into(),
            summary: String::new(),
            tags: vec!["auth".into()],
            favorite: false,
            cwd: "/repo/api".into(),
            status: "completed".into(),
            model: "claude-sonnet-4".into(),
            updated_at: "2026-12-16T01:00:00Z".into(),
            mtime: 1797382800.0,
            messages_path: None,
            touched_files: vec!["src/auth.rs".into()],
            used_tools: vec!["edit_file".into()],
            env_fingerprint: None,
            lineage: None,
        }
    }

    #[test]
    fn test_offline_single_session_distillation() {
        let cfg = AgxConfig::default();
        let sess = sample_session("cc-distill-1");
        let msgs = vec![
            NormalizedMessage {
                role: "user".into(),
                mode: None,
                text: "Fix intermittent 401 errors during concurrent OAuth token refresh.".into(),
                tools: vec![],
            },
            NormalizedMessage {
                role: "assistant".into(),
                mode: None,
                text: "Error: concurrent requests rotated the refresh token simultaneously. \
                       We decided to use a single-flight Mutex guard instead of blind retries. \
                       Root cause was unsynchronized token rotation. Fixed by serializing refresh calls. \
                       Run `cargo test auth` to verify."
                    .into(),
                tools: vec!["edit_file".into()],
            },
        ];

        let out = distill_session(&cfg, &sess, &msgs);
        assert!(!out.summary.is_empty());
        assert!(out
            .decisions
            .iter()
            .any(|d| d.contains("single-flight Mutex")));
        assert!(out
            .lessons
            .iter()
            .any(|l| l.contains("Root cause") || l.contains("Fixed by")));
        assert!(out.actions.iter().any(|a| a.contains("cargo test auth")));
        assert!(out.tags.contains(&"rust".to_string()));
        assert!(out.tags.contains(&"auth".to_string()));
    }

    #[test]
    fn test_multi_session_skill_yaml_frontmatter_safety() {
        let cfg = AgxConfig::default();
        let s1 = sample_session("s1");
        let m1 = vec![
            NormalizedMessage {
                role: "user".into(),
                mode: None,
                text: "Debug postgres connection pool timeout".into(),
                tools: vec![],
            },
            NormalizedMessage {
                role: "assistant".into(),
                mode: None,
                text: "Chose bounded pool size=16 instead of unbounded connections. Avoid long transactions holding connections.".into(),
                tools: vec![],
            },
        ];

        // Adversarial query containing colons, quotes, hashes, brackets, and newlines
        let nasty_query = "fix: \"db\" #pool [v2]\nnewline injection";
        let knowledge = distill_multi_session(&cfg, nasty_query, None, &[(s1, m1)]);
        let skill_md = format_skill_md(&knowledge);

        // Frontmatter lines must be single-line valid YAML scalars
        let lines: Vec<&str> = skill_md.lines().collect();
        assert_eq!(lines[0], "---");
        assert!(lines[1].starts_with("name: \""));
        assert!(lines[2].starts_with("description: \""));
        assert_eq!(lines[3], "---");
        assert!(!lines[2].contains('\n'));
        assert!(skill_md.contains("## When to Use"));
        assert!(skill_md.contains("## Key Architectural Decisions"));
        assert!(skill_md.contains("## Common Pitfalls & Lessons Learned"));

        let runbook = format_runbook_md(&knowledge);
        assert!(runbook.contains("# Runbook:"));
        assert!(runbook.contains("## Diagnostic & Remediation Steps"));
    }

    #[test]
    fn test_http_distiller_with_redaction_and_offline_fallback() {
        use std::io::{Read, Write};
        use std::net::TcpListener;

        // 1. Offline fallback when HTTP endpoint is unreachable
        let mut bad_cfg = AgxConfig::default();
        bad_cfg.distiller.mode = "http".into();
        bad_cfg.distiller.endpoint = "http://127.0.0.1:1/unreachable".into();
        bad_cfg.distiller.timeout_secs = 1;

        let sess = sample_session("http-1");
        let msgs = vec![
            NormalizedMessage {
                role: "user".into(),
                mode: None,
                text: "Fix auth using secret ghp_1234567890abcdefghij1234567890".into(),
                tools: vec![],
            },
            NormalizedMessage {
                role: "assistant".into(),
                mode: None,
                text: "Decided to use PKCE flow. Fixed by validating state param.".into(),
                tools: vec![],
            },
        ];
        let fallback_out = distill_session(&bad_cfg, &sess, &msgs);
        assert!(fallback_out.decisions.iter().any(|d| d.contains("PKCE")));

        // 2. Working mock HTTP LLM endpoint receives redacted text (never raw ghp_ token)
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = listener.local_addr().unwrap();
        let handle = std::thread::spawn(move || {
            let (mut stream, _) = listener.accept().unwrap();
            let _ = stream.set_read_timeout(Some(Duration::from_secs(5)));
            let mut raw = Vec::new();
            let mut buf = [0u8; 4096];
            let header_end = loop {
                match stream.read(&mut buf) {
                    Ok(0) | Err(_) => break None,
                    Ok(n) => {
                        raw.extend_from_slice(&buf[..n]);
                        if let Some(pos) = raw.windows(4).position(|w| w == b"\r\n\r\n") {
                            break Some(pos + 4);
                        }
                    }
                }
            };
            let h_end = header_end.expect("expected complete HTTP headers");
            let header_str = String::from_utf8_lossy(&raw[..h_end]).to_string();
            let content_len = header_str
                .lines()
                .find_map(|line| {
                    line.to_ascii_lowercase()
                        .strip_prefix("content-length:")
                        .and_then(|v| v.trim().parse::<usize>().ok())
                })
                .unwrap_or(0);
            let mut body = raw[h_end..].to_vec();
            while body.len() < content_len {
                match stream.read(&mut buf) {
                    Ok(0) | Err(_) => break,
                    Ok(n) => body.extend_from_slice(&buf[..n]),
                }
            }
            body.truncate(content_len);
            let req_text = String::from_utf8_lossy(&body).to_string();
            assert!(
                !req_text.contains("ghp_1234567890"),
                "raw secret leaked to HTTP distiller!"
            );
            assert!(
                req_text.contains("[REDACTED:GITHUB_TOKEN:"),
                "expected redacted token in body, got: {req_text}"
            );

            let payload = serde_json::json!({
                "choices": [{
                    "message": {
                        "content": serde_json::json!({
                            "summary": "HTTP distilled PKCE fix",
                            "decisions": ["Adopted PKCE for OAuth"],
                            "lessons": ["Always validate OAuth state"],
                            "tags": ["oauth", "security"],
                            "root_causes": ["Missing state validation"],
                            "actions": ["Run cargo test"]
                        }).to_string()
                    }
                }]
            })
            .to_string();
            let resp = format!(
                "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                payload.len(),
                payload
            );
            let _ = stream.write_all(resp.as_bytes());
        });

        let mut ok_cfg = AgxConfig::default();
        ok_cfg.distiller.mode = "http".into();
        ok_cfg.distiller.endpoint = format!("http://{addr}/v1/chat/completions");
        ok_cfg.distiller.model = "test-model".into();
        ok_cfg.distiller.timeout_secs = 5;

        let http_out = distill_session(&ok_cfg, &sess, &msgs);
        handle.join().unwrap();
        assert_eq!(http_out.summary, "HTTP distilled PKCE fix");
        assert_eq!(http_out.decisions, vec!["Adopted PKCE for OAuth"]);
        assert_eq!(http_out.lessons, vec!["Always validate OAuth state"]);
    }
}

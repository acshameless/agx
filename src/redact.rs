use regex::Regex;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use sha2::{Digest, Sha256};

pub const MAX_SYNC_FILE_BYTES: usize = 25 * 1024 * 1024;

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct RedactionStats {
    pub redacted: usize,
    pub omitted_blobs: usize,
    pub trimmed_outputs: usize,
    pub bytes: usize,
    pub blocked: String,
}

fn short_sha(input: &str) -> String {
    let mut hasher = Sha256::new();
    hasher.update(input.as_bytes());
    let hex = format!("{:x}", hasher.finalize());
    hex.chars().take(6).collect()
}

/// Pre-Push secret redaction & large base64 trimming on copies written to `~/.agx/sync-repo`.
/// Native agent session files are NEVER modified.
pub fn redact_text(input: &str, stats: &mut RedactionStats) -> String {
    if input.is_empty() {
        return String::new();
    }
    let mut out = input.to_string();

    if let Ok(b64_re) = Regex::new(r"data:([a-zA-Z0-9/+.-]+);base64,([A-Za-z0-9+/=\s]{4096,})") {
        out = b64_re
            .replace_all(&out, |caps: &regex::Captures| {
                stats.omitted_blobs += 1;
                format!(
                    "[OMITTED_BLOB: {}, {} chars, sha256:{}]",
                    &caps[1],
                    caps[2].len(),
                    short_sha(&caps[2])
                )
            })
            .into_owned();
    }

    let plain_patterns: &[(&str, &str)] = &[
        (
            "PRIVATE_KEY",
            r"-----BEGIN [A-Z0-9 ]*PRIVATE KEY-----[\s\S]*?-----END [A-Z0-9 ]*PRIVATE KEY-----",
        ),
        (
            "GITHUB_TOKEN",
            r"\b(?:gh[pousr]_[A-Za-z0-9]{20,}|github_pat_[A-Za-z0-9_]{20,})\b",
        ),
        ("AI_API_KEY", r"\bsk-(?:proj-|ant-)?[A-Za-z0-9_-]{20,}\b"),
        ("AWS_ACCESS_KEY", r"\bAKIA[0-9A-Z]{16}\b"),
        ("GCP_API_KEY", r"\bAIza[0-9A-Za-z_-]{35}\b"),
        ("SLACK_TOKEN", r"\bxox[baprs]-[0-9A-Za-z-]{10,}\b"),
        ("PVE_TOKEN", r#"PVEAPIToken=[^\s"'<>]+"#),
    ];

    for (label, pat) in plain_patterns {
        if let Ok(re) = Regex::new(pat) {
            out = re
                .replace_all(&out, |caps: &regex::Captures| {
                    stats.redacted += 1;
                    format!("[REDACTED:{label}:{}]", short_sha(&caps[0]))
                })
                .into_owned();
        }
    }

    if let Ok(auth_re) = Regex::new(r"\b(Bearer|Basic)(\s+)([A-Za-z0-9._~+/=-]{16,})") {
        out = auth_re
            .replace_all(&out, |caps: &regex::Captures| {
                stats.redacted += 1;
                format!("{}{}[REDACTED:AUTH_HEADER:{}]", &caps[1], &caps[2], short_sha(&caps[3]))
            })
            .into_owned();
    }

    if let Ok(uri_re) =
        Regex::new(r"((?:https?|postgres(?:ql)?|mysql|redis|mongodb(?:\+srv)?|amqp)://[^/\s:@]+:)([^/\s@]+)(@)")
    {
        out = uri_re
            .replace_all(&out, |caps: &regex::Captures| {
                stats.redacted += 1;
                format!("{}[REDACTED:URI_CRED:{}]{}", &caps[1], short_sha(&caps[2]), &caps[3])
            })
            .into_owned();
    }

    if let Ok(env_re) = Regex::new(
        r#"(\b[A-Z0-9_]*(?:API_KEY|SECRET_KEY|SECRET|ACCESS_TOKEN|AUTH_TOKEN|TOKEN|PASSWORD|PASSWD)\s*[:=]\s*["']?)([^\s"'\\,;]{12,})(["']?)"#,
    ) {
        out = env_re
            .replace_all(&out, |caps: &regex::Captures| {
                if caps[2].starts_with("[REDACTED:") {
                    return caps[0].to_string();
                }
                stats.redacted += 1;
                format!("{}[REDACTED:ENV_SECRET:{}]{}", &caps[1], short_sha(&caps[2]), &caps[3])
            })
            .into_owned();
    }

    out
}

fn sanitize_json_value(val: &Value, stats: &mut RedactionStats, in_tool_result: bool) -> Value {
    match val {
        Value::String(s) => {
            let mut cleaned = redact_text(s, stats);
            if in_tool_result && cleaned.len() > 32768 {
                let head: String = cleaned.chars().take(8192).collect();
                let tail: String = cleaned
                    .chars()
                    .rev()
                    .take(4096)
                    .collect::<String>()
                    .chars()
                    .rev()
                    .collect();
                let omitted = cleaned.len().saturating_sub(head.len() + tail.len());
                stats.trimmed_outputs += 1;
                cleaned = format!("{head}\n... [TRUNCATED {omitted} bytes for git sync] ...\n{tail}");
            }
            Value::String(cleaned)
        }
        Value::Array(arr) => Value::Array(
            arr.iter()
                .map(|x| sanitize_json_value(x, stats, in_tool_result))
                .collect(),
        ),
        Value::Object(map) => {
            let btype = map
                .get("type")
                .and_then(|v| v.as_str())
                .unwrap_or("")
                .to_lowercase();
            let role = map
                .get("role")
                .and_then(|v| v.as_str())
                .unwrap_or("")
                .to_lowercase();
            let is_tr = in_tool_result || btype == "tool_result" || btype == "function_response" || role == "tool";

            if btype == "image" {
                if let Some(src) = map.get("source").and_then(|v| v.as_object()) {
                    if src.get("type").and_then(|v| v.as_str()) == Some("base64") {
                        if let Some(d) = src.get("data").and_then(|v| v.as_str()) {
                            if d.len() > 4096 {
                                stats.omitted_blobs += 1;
                                let mut next = map.clone();
                                next.insert(
                                    "source".into(),
                                    serde_json::json!({
                                        "type": "omitted_base64",
                                        "media_type": src.get("media_type").and_then(|v| v.as_str()).unwrap_or("image"),
                                        "bytes": d.len(),
                                        "sha256": short_sha(d)
                                    }),
                                );
                                return Value::Object(next);
                            }
                        }
                    }
                }
            }

            let mut out = serde_json::Map::new();
            for (k, v) in map {
                out.insert(k.clone(), sanitize_json_value(v, stats, is_tr));
            }
            Value::Object(out)
        }
        other => other.clone(),
    }
}

/// Sanitize raw `.json` or `.jsonl` session file content for safe GitHub sync.
pub fn sanitize_session_content(raw: &str, is_jsonl: bool, redact: bool) -> (String, RedactionStats) {
    let mut stats = RedactionStats::default();
    let out = if !redact {
        raw.to_string()
    } else if is_jsonl {
        let mut lines_out = Vec::new();
        for line in raw.lines() {
            if line.trim().is_empty() {
                continue;
            }
            if let Ok(v) = serde_json::from_str::<Value>(line) {
                let cleaned = sanitize_json_value(&v, &mut stats, false);
                lines_out.push(serde_json::to_string(&cleaned).unwrap_or_else(|_| redact_text(line, &mut stats)));
            } else {
                lines_out.push(redact_text(line, &mut stats));
            }
        }
        lines_out.join("\n") + "\n"
    } else if let Ok(v) = serde_json::from_str::<Value>(raw) {
        let cleaned = sanitize_json_value(&v, &mut stats, false);
        serde_json::to_string_pretty(&cleaned).unwrap_or_else(|_| redact_text(raw, &mut stats)) + "\n"
    } else {
        redact_text(raw, &mut stats)
    };

    stats.bytes = out.len();
    if stats.bytes > MAX_SYNC_FILE_BYTES {
        stats.blocked = format!(
            "Sanitized archive is {}MB, exceeding the 25MB safe sync limit",
            stats.bytes / (1024 * 1024)
        );
    }
    (out, stats)
}

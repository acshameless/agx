use regex::Regex;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use sha2::{Digest, Sha256};
use std::sync::OnceLock;

pub const MAX_SYNC_FILE_BYTES: usize = 25 * 1024 * 1024;

struct CompiledRedactors {
    b64: Regex,
    plain: Vec<(&'static str, Regex)>,
    auth: Regex,
    uri: Regex,
    env_quoted: Regex,
    env: Regex,
}

fn redactors() -> &'static CompiledRedactors {
    static CACHE: OnceLock<CompiledRedactors> = OnceLock::new();
    CACHE.get_or_init(|| {
        let plain_specs: &[(&str, &str)] = &[
            (
                "PRIVATE_KEY",
                r"-----BEGIN [A-Z0-9 ]*PRIVATE KEY-----[\s\S]*?-----END [A-Z0-9 ]*PRIVATE KEY-----",
            ),
            (
                "GITHUB_TOKEN",
                r"\b(?:gh[pousr]_[A-Za-z0-9]{20,}|github_pat_[A-Za-z0-9_]{20,})\b",
            ),
            ("AI_API_KEY", r"\bsk-(?:proj-|ant-|live-|test-)?[A-Za-z0-9_-]{20,}\b"),
            ("STRIPE_KEY", r"\b(?:rk_live_|rk_test_|whsec_)[A-Za-z0-9_-]{16,}\b"),
            (
                "AWS_ACCESS_KEY",
                r"\b(?:AKIA|ASIA|AGPA|AIDA|AROA|AIPA|ANPA|ANVA)[0-9A-Z]{16}\b",
            ),
            ("GCP_API_KEY", r"\bAIza[0-9A-Za-z_-]{35}\b"),
            ("GOOGLE_SECRET", r"\b(?:GOCSPX-[A-Za-z0-9_-]{20,}|ya29\.[A-Za-z0-9._-]{20,}|1//[0-9A-Za-z_-]{20,})\b"),
            ("SLACK_TOKEN", r"\b(?:xox[baprs]-[0-9A-Za-z-]{10,}|xapp-[0-9A-Za-z-]{10,})\b"),
            ("GITLAB_TOKEN", r"\bglpat-[A-Za-z0-9_-]{20,}\b"),
            ("HF_TOKEN", r"\bhf_[A-Za-z0-9]{20,}\b"),
            ("NPM_TOKEN", r"\bnpm_[A-Za-z0-9]{20,}\b"),
            ("JWT", r"\beyJ[A-Za-z0-9_-]{10,}\.eyJ[A-Za-z0-9_-]{10,}\.[A-Za-z0-9_-]{10,}\b"),
            ("PVE_TOKEN", r#"PVEAPIToken=[^\s"'<>]+"#),
        ];
        CompiledRedactors {
            b64: Regex::new(r"data:([a-zA-Z0-9/+.-]+);base64,([A-Za-z0-9+/=\s]{256,})")
                .expect("b64 regex"),
            plain: plain_specs
                .iter()
                .map(|(label, pat)| (*label, Regex::new(pat).expect(label)))
                .collect(),
            auth: Regex::new(r"(?i)\b(Bearer|Basic|Token|ApiKey)(\s+)([A-Za-z0-9._~+/=-]{16,})")
                .expect("auth regex"),
            uri: Regex::new(
                r"((?:https?|ftps?|sftp|ssh|smtps?|postgres(?:ql)?|mysql|rediss?|mongodb(?:\+srv)?|amqps?)://(?:[^/\s:@]*:)?)([^/\s:@]+)(@)",
            )
            .expect("uri regex"),
            env_quoted: Regex::new(
                r#"(?i)(\b[A-Z0-9_-]*(?:API[-_]?KEY|SECRET[-_]?KEY|SECRET[-_]?ACCESS[-_]?KEY|SECRET|ACCESS[-_]?TOKEN|AUTH[-_]?TOKEN|TOKEN|PASSWORD|PASSWD|PASSPHRASE|PRIVATE[-_]?KEY|SIGNING[-_]?KEY)[A-Z0-9_-]*["']?\s*[:=]\s*")([^"\r\n]{12,})(")"#,
            )
            .expect("env_quoted regex"),
            env: Regex::new(
                r#"(?i)(\b[A-Z0-9_-]*(?:API[-_]?KEY|SECRET[-_]?KEY|SECRET[-_]?ACCESS[-_]?KEY|SECRET|ACCESS[-_]?TOKEN|AUTH[-_]?TOKEN|TOKEN|PASSWORD|PASSWD|PASSPHRASE|PRIVATE[-_]?KEY|SIGNING[-_]?KEY)[A-Z0-9_-]*["']?\s*[:=]\s*["']?)([^\s"'\\,;{}]{12,})(["']?)"#,
            )
            .expect("env regex"),
        }
    })
}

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
    let rx = redactors();
    let mut out = input.to_string();

    out = rx
        .b64
        .replace_all(&out, |caps: &regex::Captures| {
            if caps[2].len() < 4096 {
                return caps[0].to_string();
            }
            stats.omitted_blobs += 1;
            format!(
                "[OMITTED_BLOB: {}, {} chars, sha256:{}]",
                &caps[1],
                caps[2].len(),
                short_sha(&caps[2])
            )
        })
        .into_owned();

    for (label, re) in &rx.plain {
        out = re
            .replace_all(&out, |caps: &regex::Captures| {
                stats.redacted += 1;
                format!("[REDACTED:{label}:{}]", short_sha(&caps[0]))
            })
            .into_owned();
    }

    out = rx
        .auth
        .replace_all(&out, |caps: &regex::Captures| {
            if caps[3].starts_with("[REDACTED:") {
                return caps[0].to_string();
            }
            stats.redacted += 1;
            format!(
                "{}{}[REDACTED:AUTH_HEADER:{}]",
                &caps[1],
                &caps[2],
                short_sha(&caps[3])
            )
        })
        .into_owned();

    out = rx
        .uri
        .replace_all(&out, |caps: &regex::Captures| {
            if caps[2].starts_with("[REDACTED:") {
                return caps[0].to_string();
            }
            stats.redacted += 1;
            format!(
                "{}[REDACTED:URI_CRED:{}]{}",
                &caps[1],
                short_sha(&caps[2]),
                &caps[3]
            )
        })
        .into_owned();

    out = rx
        .env_quoted
        .replace_all(&out, |caps: &regex::Captures| {
            if caps[2].starts_with("[REDACTED:") {
                return caps[0].to_string();
            }
            stats.redacted += 1;
            format!(
                "{}[REDACTED:ENV_SECRET:{}]{}",
                &caps[1],
                short_sha(&caps[2]),
                &caps[3]
            )
        })
        .into_owned();

    out = rx
        .env
        .replace_all(&out, |caps: &regex::Captures| {
            if caps[2].starts_with("[REDACTED:") {
                return caps[0].to_string();
            }
            stats.redacted += 1;
            format!(
                "{}[REDACTED:ENV_SECRET:{}]{}",
                &caps[1],
                short_sha(&caps[2]),
                &caps[3]
            )
        })
        .into_owned();

    out
}

fn is_secret_json_key(key: &str) -> bool {
    let k = key.to_ascii_lowercase();
    [
        "api_key",
        "apikey",
        "api-key",
        "secret_key",
        "secret-key",
        "client_secret",
        "access_token",
        "refresh_token",
        "auth_token",
        "password",
        "passwd",
        "passphrase",
        "private_key",
        "signing_key",
    ]
    .iter()
    .any(|needle| k == *needle || k.ends_with(needle))
}

fn sanitize_json_value(val: &Value, stats: &mut RedactionStats, in_tool_result: bool) -> Value {
    match val {
        Value::String(s) => {
            let mut cleaned = redact_text(s, stats);
            if in_tool_result && cleaned.chars().count() > 16384 {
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
                if omitted > 0 {
                    stats.trimmed_outputs += 1;
                    cleaned =
                        format!("{head}\n... [TRUNCATED {omitted} bytes for git sync] ...\n{tail}");
                }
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
            let is_tr = in_tool_result
                || btype == "tool_result"
                || btype == "function_response"
                || role == "tool";

            let mut out = serde_json::Map::new();
            for (k, v) in map {
                if (btype == "image" || btype == "document") && k == "source" {
                    if let Some(src) = v.as_object() {
                        if src.get("type").and_then(|x| x.as_str()) == Some("base64") {
                            if let Some(d) = src.get("data").and_then(|x| x.as_str()) {
                                if d.len() > 4096 {
                                    stats.omitted_blobs += 1;
                                    out.insert(
                                        k.clone(),
                                        serde_json::json!({
                                            "type": "omitted_base64",
                                            "media_type": src.get("media_type").and_then(|x| x.as_str()).unwrap_or(&btype),
                                            "bytes": d.len(),
                                            "sha256": short_sha(d)
                                        }),
                                    );
                                    continue;
                                }
                            }
                        }
                    }
                }
                if k == "inlineData" || k == "inline_data" {
                    if let Some(inline) = v.as_object() {
                        if let Some(d) = inline.get("data").and_then(|x| x.as_str()) {
                            if d.len() > 4096 {
                                stats.omitted_blobs += 1;
                                out.insert(
                                    k.clone(),
                                    serde_json::json!({
                                        "mimeType": inline.get("mimeType").or_else(|| inline.get("mime_type")).and_then(|x| x.as_str()).unwrap_or("application/octet-stream"),
                                        "data": format!("[OMITTED_BLOB: {} bytes, sha256:{}]", d.len(), short_sha(d))
                                    }),
                                );
                                continue;
                            }
                        }
                    }
                }
                if is_secret_json_key(k) {
                    if let Value::String(s) = v {
                        let trimmed = s.trim();
                        if trimmed.len() >= 8 && !trimmed.starts_with("[REDACTED:") {
                            stats.redacted += 1;
                            out.insert(
                                k.clone(),
                                Value::String(format!(
                                    "[REDACTED:JSON_SECRET:{}]",
                                    short_sha(trimmed)
                                )),
                            );
                            continue;
                        }
                    }
                }
                out.insert(k.clone(), sanitize_json_value(v, stats, is_tr));
            }
            Value::Object(out)
        }
        other => other.clone(),
    }
}

/// Sanitize raw `.json` or `.jsonl` session file content for safe GitHub sync.
pub fn sanitize_session_content(
    raw: &str,
    is_jsonl: bool,
    redact: bool,
) -> (String, RedactionStats) {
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
                lines_out.push(
                    serde_json::to_string(&cleaned)
                        .unwrap_or_else(|_| redact_text(line, &mut stats)),
                );
            } else {
                lines_out.push(redact_text(line, &mut stats));
            }
        }
        lines_out.join("\n") + "\n"
    } else if let Ok(v) = serde_json::from_str::<Value>(raw) {
        let cleaned = sanitize_json_value(&v, &mut stats, false);
        serde_json::to_string_pretty(&cleaned).unwrap_or_else(|_| redact_text(raw, &mut stats))
            + "\n"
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn redacts_json_secrets_and_hyphenated_headers() {
        let raw = r#"{"api_key": "my_super_secret_value_1234", "password": "prod_password_9999"} x-api-key: header_secret_value_9999"#;
        let mut stats = RedactionStats::default();
        let cleaned = redact_text(raw, &mut stats);
        assert!(!cleaned.contains("my_super_secret_value_1234"));
        assert!(!cleaned.contains("prod_password_9999"));
        assert!(!cleaned.contains("header_secret_value_9999"));
        assert!(stats.redacted >= 3);
    }

    #[test]
    fn sanitizes_json_secret_keys_and_gemini_inline_data() {
        let blob = "A".repeat(5000);
        let raw = serde_json::json!({
            "api_key": "short_sec",
            "parts": [{ "inlineData": { "mimeType": "image/png", "data": blob } }],
            "type": "document",
            "note": "x-api-key: sibling_secret_value_1234",
            "source": { "type": "base64", "media_type": "application/pdf", "data": blob }
        })
        .to_string();
        let (cleaned, stats) = sanitize_session_content(&raw, false, true);
        assert!(!cleaned.contains("short_sec"));
        assert!(!cleaned.contains("sibling_secret_value_1234"));
        assert!(!cleaned.contains(&"A".repeat(100)));
        assert_eq!(stats.omitted_blobs, 2);
        assert!(stats.redacted >= 2);
    }
}

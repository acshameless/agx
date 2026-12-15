use regex::Regex;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct RedactionStats {
    pub redacted: usize,
    pub omitted_blobs: usize,
    pub trimmed_outputs: usize,
}

fn short_sha(input: &str) -> String {
    let mut hasher = Sha256::new();
    hasher.update(input.as_bytes());
    let hex = format!("{:x}", hasher.finalize());
    hex.chars().take(6).collect()
}

/// Pre-Push secret redaction on copies written to `~/.agx/sync-repo`.
/// Native agent session files are NEVER modified.
pub fn redact_text(input: &str) -> (String, RedactionStats) {
    let mut stats = RedactionStats::default();
    let mut out = input.to_string();

    let patterns: &[(&str, &str)] = &[
        ("PRIVATE_KEY", r"-----BEGIN [A-Z0-9 ]*PRIVATE KEY-----[\s\S]*?-----END [A-Z0-9 ]*PRIVATE KEY-----"),
        ("GITHUB_TOKEN", r"\b(?:gh[pousr]_[A-Za-z0-9]{20,}|github_pat_[A-Za-z0-9_]{20,})\b"),
        ("AI_API_KEY", r"\bsk-(?:proj-|ant-)?[A-Za-z0-9_-]{20,}\b"),
        ("AWS_ACCESS_KEY", r"\bAKIA[0-9A-Z]{16}\b"),
        ("GCP_API_KEY", r"\bAIza[0-9A-Za-z_-]{35}\b"),
        ("SLACK_TOKEN", r"\bxox[baprs]-[0-9A-Za-z-]{10,}\b"),
    ];

    for (label, pat) in patterns {
        if let Ok(re) = Regex::new(pat) {
            out = re
                .replace_all(&out, |caps: &regex::Captures| {
                    stats.redacted += 1;
                    format!("[REDACTED:{label}:{}]", short_sha(&caps[0]))
                })
                .into_owned();
        }
    }

    (out, stats)
}

use crate::config::AgxConfig;
use anyhow::{anyhow, Context, Result};
use chrono::{DateTime, Utc};
use hmac::{Hmac, Mac};
use regex::Regex;
use sha2::{Digest, Sha256};
use std::collections::HashSet;
use std::fmt;
use std::io::Read;
use std::time::Duration;

type HmacSha256 = Hmac<Sha256>;
const MAX_S3_RESPONSE_BYTES: u64 = 40 * 1024 * 1024;
const MAX_S3_LIST_PAGES: usize = 1000;

/// Lightweight, zero-SDK S3-compatible client using AWS Signature Version 4 (`AWS4-HMAC-SHA256`).
/// Works seamlessly with AWS S3, Cloudflare R2, MinIO, Backblaze B2, Aliyun OSS, Tencent COS, etc.
#[derive(Clone)]
pub struct S3Client {
    pub endpoint: String, // e.g. "https://<account>.r2.cloudflarestorage.com" or "https://s3.us-east-1.amazonaws.com"
    pub bucket: String,
    pub region: String, // e.g. "auto" (R2) or "us-east-1" (AWS)
    pub prefix: String, // normalized prefix without leading slash, with trailing slash if non-empty
    pub access_key_id: String,
    pub secret_access_key: String,
    pub session_token: Option<String>,
}

impl fmt::Debug for S3Client {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("S3Client")
            .field("endpoint", &self.endpoint)
            .field("bucket", &self.bucket)
            .field("region", &self.region)
            .field("prefix", &self.prefix)
            .field("access_key_id", &self.access_key_id)
            .field("secret_access_key", &"[REDACTED]")
            .field(
                "session_token",
                &self.session_token.as_ref().map(|_| "[REDACTED]"),
            )
            .finish()
    }
}

impl S3Client {
    pub fn from_config(cfg: &AgxConfig) -> Result<Self> {
        let bucket = cfg.s3_bucket.trim().to_string();
        if bucket.is_empty() {
            return Err(anyhow!(
                "S3/R2 bucket not configured. Run: agx config --s3-bucket <bucket> --s3-endpoint <url> --s3-region <region>"
            ));
        }

        let mut region = if cfg.s3_region.trim().is_empty() {
            "auto".to_string()
        } else {
            cfg.s3_region.trim().to_string()
        };

        let endpoint = if cfg.s3_endpoint.trim().is_empty() {
            if region == "auto" {
                region = "us-east-1".to_string();
            }
            format!("https://s3.{region}.amazonaws.com")
        } else {
            cfg.s3_endpoint.trim().trim_end_matches('/').to_string()
        };

        let access_key_id = std::env::var("AGX_S3_ACCESS_KEY_ID")
            .ok()
            .filter(|v| !v.trim().is_empty())
            .or_else(|| {
                std::env::var("AWS_ACCESS_KEY_ID")
                    .ok()
                    .filter(|v| !v.trim().is_empty())
            })
            .unwrap_or_else(|| cfg.s3_access_key_id.trim().to_string());

        let secret_access_key = std::env::var("AGX_S3_SECRET_ACCESS_KEY")
            .ok()
            .filter(|v| !v.trim().is_empty())
            .or_else(|| {
                std::env::var("AWS_SECRET_ACCESS_KEY")
                    .ok()
                    .filter(|v| !v.trim().is_empty())
            })
            .unwrap_or_else(|| cfg.s3_secret_access_key.trim().to_string());

        if access_key_id.is_empty() || secret_access_key.is_empty() {
            return Err(anyhow!(
                "S3/R2 credentials missing. Set AWS_ACCESS_KEY_ID & AWS_SECRET_ACCESS_KEY (or AGX_S3_ACCESS_KEY_ID / AGX_S3_SECRET_ACCESS_KEY, or agx config --s3-access-key ... --s3-secret-key ...)"
            ));
        }

        let session_token = std::env::var("AGX_S3_SESSION_TOKEN")
            .ok()
            .filter(|v| !v.trim().is_empty())
            .or_else(|| {
                std::env::var("AWS_SESSION_TOKEN")
                    .ok()
                    .filter(|v| !v.trim().is_empty())
            });

        let trimmed_prefix = cfg.s3_prefix.trim().trim_matches('/');
        let prefix = if trimmed_prefix.is_empty() {
            String::new()
        } else {
            format!("{trimmed_prefix}/")
        };

        Ok(Self {
            endpoint,
            bucket,
            region,
            prefix,
            access_key_id,
            secret_access_key,
            session_token,
        })
    }

    pub fn full_key(&self, rel: &str) -> String {
        let clean = rel.trim_start_matches('/');
        format!("{}{clean}", self.prefix)
    }

    pub fn strip_prefix<'a>(&self, key: &'a str) -> Option<&'a str> {
        if self.prefix.is_empty() {
            Some(key)
        } else {
            key.strip_prefix(&self.prefix)
        }
    }

    fn host_header(&self) -> Result<String> {
        let stripped = self.endpoint.split("://").nth(1).unwrap_or(&self.endpoint);
        let host = stripped.split('/').next().unwrap_or("");
        if host.is_empty() {
            return Err(anyhow!("Invalid S3 endpoint URL: {}", self.endpoint));
        }
        Ok(host.to_string())
    }

    fn base_path(&self) -> String {
        let stripped = self.endpoint.split("://").nth(1).unwrap_or(&self.endpoint);
        match stripped.find('/') {
            Some(pos) => stripped[pos..].trim_end_matches('/').to_string(),
            None => String::new(),
        }
    }

    fn send_signed(
        &self,
        method: &str,
        object_key: Option<&str>,
        query: &[(&str, &str)],
        body: &[u8],
        content_type: Option<&str>,
    ) -> Result<(u16, Vec<u8>)> {
        let host = self.host_header()?;
        let base_path = self.base_path();
        let raw_path = match object_key {
            Some(k) => format!("{base_path}/{}/{}", self.bucket, k.trim_start_matches('/')),
            None => format!("{base_path}/{}", self.bucket),
        };
        let encoded_uri = uri_encode_path(&raw_path);
        let canonical_query = build_canonical_query(query);
        let url = if canonical_query.is_empty() {
            format!("{}{}", self.endpoint_origin(), encoded_uri)
        } else {
            format!(
                "{}{}?{}",
                self.endpoint_origin(),
                encoded_uri,
                canonical_query
            )
        };

        let signed = sign_v4_headers(
            method,
            &host,
            &encoded_uri,
            &canonical_query,
            body,
            &self.region,
            &self.access_key_id,
            &self.secret_access_key,
            self.session_token.as_deref(),
            Utc::now(),
        );

        let agent = ureq::AgentBuilder::new()
            .timeout_connect(Duration::from_secs(15))
            .timeout_read(Duration::from_secs(60))
            .timeout_write(Duration::from_secs(60))
            .redirects(0)
            .build();

        let mut req = agent
            .request(method, &url)
            .set("Host", &host)
            .set("x-amz-date", &signed.amz_date)
            .set("x-amz-content-sha256", &signed.payload_hash)
            .set("Authorization", &signed.authorization);
        if let Some(tok) = &self.session_token {
            req = req.set("x-amz-security-token", tok);
        }
        if let Some(ct) = content_type {
            req = req.set("Content-Type", ct);
        }

        let resp_res =
            if body.is_empty() && (method == "GET" || method == "DELETE" || method == "HEAD") {
                req.call()
            } else {
                req.send_bytes(body)
            };

        match resp_res {
            Ok(resp) => {
                let status = resp.status();
                let mut buf = Vec::new();
                resp.into_reader()
                    .take(MAX_S3_RESPONSE_BYTES + 1)
                    .read_to_end(&mut buf)?;
                if buf.len() as u64 > MAX_S3_RESPONSE_BYTES {
                    return Err(anyhow!(
                        "S3 {method} {url} response exceeded max allowed size ({} bytes)",
                        MAX_S3_RESPONSE_BYTES
                    ));
                }
                Ok((status, buf))
            }
            Err(ureq::Error::Status(code, resp)) => {
                let text = resp.into_string().unwrap_or_default();
                Err(anyhow!(
                    "S3 {method} {url} returned HTTP {code}: {}",
                    text.chars().take(320).collect::<String>()
                ))
            }
            Err(e) => Err(anyhow!("S3 {method} {url} transport error: {e}")),
        }
    }

    fn endpoint_origin(&self) -> String {
        if let Some(idx) = self.endpoint.find("://") {
            let after = &self.endpoint[idx + 3..];
            match after.find('/') {
                Some(slash) => self.endpoint[..idx + 3 + slash].to_string(),
                None => self.endpoint.clone(),
            }
        } else {
            format!("https://{}", self.endpoint.split('/').next().unwrap_or(""))
        }
    }

    /// List all object keys under `rel_prefix` (handles S3 ListObjectsV2 pagination).
    pub fn list_objects(&self, rel_prefix: &str) -> Result<Vec<String>> {
        let full_prefix = self.full_key(rel_prefix);
        let mut keys = Vec::new();
        let mut token: Option<String> = None;

        let key_re = Regex::new(r"<Key>([^<]+)</Key>").context("key regex")?;
        let next_re = Regex::new(r"<NextContinuationToken>([^<]+)</NextContinuationToken>")
            .context("token regex")?;
        let trunc_re =
            Regex::new(r"<IsTruncated>\s*true\s*</IsTruncated>").context("trunc regex")?;

        let mut seen_tokens: HashSet<String> = HashSet::new();
        let mut completed = false;
        for _page in 0..MAX_S3_LIST_PAGES {
            let mut query: Vec<(&str, &str)> = vec![("list-type", "2")];
            if !full_prefix.is_empty() {
                query.push(("prefix", &full_prefix));
            }
            let tok_holder = token.clone().unwrap_or_default();
            if !tok_holder.is_empty() {
                query.push(("continuation-token", &tok_holder));
            }

            let (_status, body) = self.send_signed("GET", None, &query, &[], None)?;
            let xml = String::from_utf8_lossy(&body);
            for cap in key_re.captures_iter(&xml) {
                keys.push(xml_unescape(&cap[1]));
            }
            if trunc_re.is_match(&xml) {
                if let Some(cap) = next_re.captures(&xml) {
                    let next_tok = xml_unescape(&cap[1]);
                    if !next_tok.is_empty() && seen_tokens.insert(next_tok.clone()) {
                        token = Some(next_tok);
                        continue;
                    }
                }
            }
            completed = true;
            break;
        }
        if !completed {
            return Err(anyhow!(
                "S3 list_objects exceeded MAX_S3_LIST_PAGES ({MAX_S3_LIST_PAGES}); aborting to avoid partial listing"
            ));
        }
        Ok(keys)
    }

    pub fn get_object(&self, full_key: &str) -> Result<Vec<u8>> {
        let (_status, body) = self.send_signed("GET", Some(full_key), &[], &[], None)?;
        Ok(body)
    }

    pub fn put_object(&self, full_key: &str, body: &[u8], content_type: &str) -> Result<()> {
        let (_status, _resp) =
            self.send_signed("PUT", Some(full_key), &[], body, Some(content_type))?;
        Ok(())
    }

    pub fn delete_object(&self, full_key: &str) -> Result<()> {
        let (_status, _resp) = self.send_signed("DELETE", Some(full_key), &[], &[], None)?;
        Ok(())
    }
}

#[derive(Debug, Clone)]
pub struct SignedHeaders {
    pub amz_date: String,
    pub payload_hash: String,
    pub authorization: String,
}

/// Pure deterministic AWS Signature Version 4 (`AWS4-HMAC-SHA256`) header signer.
#[allow(clippy::too_many_arguments)]
pub fn sign_v4_headers(
    method: &str,
    host: &str,
    canonical_uri: &str,
    canonical_query: &str,
    body: &[u8],
    region: &str,
    access_key: &str,
    secret_key: &str,
    session_token: Option<&str>,
    now: DateTime<Utc>,
) -> SignedHeaders {
    let amz_date = now.format("%Y%m%dT%H%M%SZ").to_string();
    let date_stamp = now.format("%Y%m%d").to_string();
    let payload_hash = sha256_hex(body);

    let mut headers: Vec<(&str, String)> = vec![
        ("host", host.trim().to_string()),
        ("x-amz-content-sha256", payload_hash.clone()),
        ("x-amz-date", amz_date.clone()),
    ];
    if let Some(tok) = session_token {
        headers.push(("x-amz-security-token", tok.trim().to_string()));
    }
    headers.sort_by(|a, b| a.0.cmp(b.0));

    let canonical_headers: String = headers.iter().map(|(k, v)| format!("{k}:{v}\n")).collect();
    let signed_headers: String = headers
        .iter()
        .map(|(k, _)| *k)
        .collect::<Vec<_>>()
        .join(";");

    let canonical_request = format!(
        "{method}\n{canonical_uri}\n{canonical_query}\n{canonical_headers}\n{signed_headers}\n{payload_hash}"
    );
    let scope = format!("{date_stamp}/{region}/s3/aws4_request");
    let string_to_sign = format!(
        "AWS4-HMAC-SHA256\n{amz_date}\n{scope}\n{}",
        sha256_hex(canonical_request.as_bytes())
    );

    let k_date = hmac_sha256(
        format!("AWS4{secret_key}").as_bytes(),
        date_stamp.as_bytes(),
    );
    let k_region = hmac_sha256(&k_date, region.as_bytes());
    let k_service = hmac_sha256(&k_region, b"s3");
    let k_signing = hmac_sha256(&k_service, b"aws4_request");
    let signature = hex_lower(&hmac_sha256(&k_signing, string_to_sign.as_bytes()));

    let authorization = format!(
        "AWS4-HMAC-SHA256 Credential={access_key}/{scope}, SignedHeaders={signed_headers}, Signature={signature}"
    );

    SignedHeaders {
        amz_date,
        payload_hash,
        authorization,
    }
}

fn sha256_hex(data: &[u8]) -> String {
    let mut h = Sha256::new();
    h.update(data);
    hex_lower(&h.finalize())
}

fn hmac_sha256(key: &[u8], data: &[u8]) -> Vec<u8> {
    let mut mac = HmacSha256::new_from_slice(key).expect("HMAC accepts any key length");
    mac.update(data);
    mac.finalize().into_bytes().to_vec()
}

fn hex_lower(bytes: &[u8]) -> String {
    let mut s = String::with_capacity(bytes.len() * 2);
    for b in bytes {
        s.push_str(&format!("{b:02x}"));
    }
    s
}

pub fn uri_encode(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    for b in input.bytes() {
        match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                out.push(b as char);
            }
            _ => out.push_str(&format!("%{b:02X}")),
        }
    }
    out
}

pub fn uri_encode_path(path: &str) -> String {
    let encoded: Vec<String> = path.split('/').map(uri_encode).collect();
    let joined = encoded.join("/");
    if joined.starts_with('/') {
        joined
    } else {
        format!("/{joined}")
    }
}

pub fn build_canonical_query(query: &[(&str, &str)]) -> String {
    if query.is_empty() {
        return String::new();
    }
    let mut pairs: Vec<(String, String)> = query
        .iter()
        .map(|(k, v)| (uri_encode(k), uri_encode(v)))
        .collect();
    pairs.sort();
    pairs
        .into_iter()
        .map(|(k, v)| format!("{k}={v}"))
        .collect::<Vec<_>>()
        .join("&")
}

fn xml_unescape(s: &str) -> String {
    s.replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&quot;", "\"")
        .replace("&apos;", "'")
        .replace("&amp;", "&")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn s3_encoding_and_xml_unescape_work() {
        assert_eq!(
            uri_encode_path("hosts/mac studio/a+b.json"),
            "/hosts/mac%20studio/a%2Bb.json"
        );
        assert_eq!(
            build_canonical_query(&[("prefix", "hosts/a b/"), ("list-type", "2")]),
            "list-type=2&prefix=hosts%2Fa%20b%2F"
        );
        assert_eq!(
            xml_unescape("a&amp;b&lt;c&gt;&quot;d&quot;&apos;e&apos;"),
            "a&b<c>\"d\"'e'"
        );
    }
}

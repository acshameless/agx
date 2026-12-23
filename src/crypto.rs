use crate::config::{expand_tilde, E2eeConfig};
use anyhow::{anyhow, Context, Result};
use argon2::{Algorithm, Argon2, Params, Version};
use base64::engine::general_purpose::STANDARD as B64;
use base64::Engine;
use chacha20poly1305::aead::{Aead, KeyInit, Payload};
use chacha20poly1305::{XChaCha20Poly1305, XNonce};
use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::collections::HashMap;
use std::fs;
use std::sync::{Mutex, OnceLock};

pub const ENVELOPE_VERSION: u32 = 1;
pub const CIPHER_NAME: &str = "xchacha20poly1305";
pub const KDF_NAME: &str = "argon2id";
pub const DEFAULT_ARGON2_M_COST: u32 = 19456;
pub const DEFAULT_ARGON2_T_COST: u32 = 2;
pub const DEFAULT_ARGON2_P_COST: u32 = 1;
pub const MIN_ARGON2_M_COST: u32 = 19456;
pub const MAX_ARGON2_M_COST: u32 = 262_144; // 256 MiB
pub const MAX_ARGON2_T_COST: u32 = 16;
pub const MAX_ARGON2_P_COST: u32 = 8;
pub const MIN_SALT_LEN: usize = 8;
pub const MAX_SALT_LEN: usize = 64;

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct KdfParams {
    pub m_cost: u32,
    pub t_cost: u32,
    pub p_cost: u32,
}

impl Default for KdfParams {
    fn default() -> Self {
        Self {
            m_cost: DEFAULT_ARGON2_M_COST,
            t_cost: DEFAULT_ARGON2_T_COST,
            p_cost: DEFAULT_ARGON2_P_COST,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct EncryptedEnvelope {
    pub version: u32,
    pub cipher: String,
    pub kdf: String,
    pub kdf_params: KdfParams,
    pub salt_b64: String,
    pub nonce_b64: String,
    pub aad: String,
    pub ciphertext_b64: String,
}

type KdfCacheMap = HashMap<(String, [u8; 32]), [u8; 32]>;
static KDF_CACHE: OnceLock<Mutex<KdfCacheMap>> = OnceLock::new();

fn kdf_cache() -> &'static Mutex<KdfCacheMap> {
    KDF_CACHE.get_or_init(|| Mutex::new(HashMap::new()))
}

fn sha256_bytes(input: &[u8]) -> [u8; 32] {
    let mut hasher = Sha256::new();
    hasher.update(input);
    hasher.finalize().into()
}

fn escape_aad_part(s: &str) -> String {
    s.replace('%', "%25").replace(':', "%3A")
}

pub fn session_aad(host: &str, agent: &str, sid: &str) -> String {
    format!(
        "agx:v1:{}:{}:{}",
        escape_aad_part(host),
        escape_aad_part(agent),
        escape_aad_part(sid)
    )
}

pub fn session_messages_aad(host: &str, agent: &str, sid: &str) -> String {
    format!("{}:messages", session_aad(host, agent, sid))
}

pub fn session_meta_aad(host: &str, agent: &str, sid: &str) -> String {
    format!("{}:meta", session_aad(host, agent, sid))
}

/// Resolve E2EE passphrase in priority order:
/// 1. Explicit override passed to API/CLI
/// 2. Environment variable (`cfg.passphrase_env`, default `AGX_E2EE_PASSPHRASE`)
/// 3. Key file (`cfg.key_file`, trimmed UTF-8)
pub fn resolve_passphrase(cfg: &E2eeConfig, explicit: Option<&str>) -> Result<String> {
    if let Some(p) = explicit {
        if !p.is_empty() {
            return Ok(p.to_string());
        }
    }

    let env_name = if cfg.passphrase_env.trim().is_empty() {
        "AGX_E2EE_PASSPHRASE"
    } else {
        cfg.passphrase_env.trim()
    };
    if let Ok(val) = std::env::var(env_name) {
        if !val.is_empty() {
            return Ok(val);
        }
    }

    let key_file_raw = cfg.key_file.trim();
    if !key_file_raw.is_empty() {
        let path = expand_tilde(key_file_raw);
        let content = fs::read_to_string(&path)
            .with_context(|| format!("Failed to read E2EE key file {}", path.display()))?;
        let trimmed = content.trim().to_string();
        if !trimmed.is_empty() {
            return Ok(trimmed);
        }
        return Err(anyhow!("E2EE key file {} is empty", path.display()));
    }

    Err(anyhow!(
        "E2EE passphrase not found (checked explicit key, env `{env_name}`, and key_file)"
    ))
}

fn derive_key(
    passphrase: &str,
    salt: &[u8],
    salt_b64: &str,
    kdf_params: &KdfParams,
) -> Result<[u8; 32]> {
    if passphrase.is_empty() {
        return Err(anyhow!("E2EE passphrase cannot be empty"));
    }
    if salt.len() < MIN_SALT_LEN || salt.len() > MAX_SALT_LEN {
        return Err(anyhow!("Invalid KDF salt length"));
    }
    if kdf_params.m_cost < MIN_ARGON2_M_COST
        || kdf_params.m_cost > MAX_ARGON2_M_COST
        || kdf_params.t_cost == 0
        || kdf_params.t_cost > MAX_ARGON2_T_COST
        || kdf_params.p_cost == 0
        || kdf_params.p_cost > MAX_ARGON2_P_COST
    {
        return Err(anyhow!("Invalid or out-of-bounds Argon2id KDF parameters"));
    }

    let pass_digest = sha256_bytes(passphrase.as_bytes());
    let is_default_params = *kdf_params == KdfParams::default();
    let cache_key = (salt_b64.to_string(), pass_digest);

    if is_default_params {
        if let Ok(guard) = kdf_cache().lock() {
            if let Some(cached) = guard.get(&cache_key) {
                return Ok(*cached);
            }
        }
    }

    let params = Params::new(
        kdf_params.m_cost,
        kdf_params.t_cost,
        kdf_params.p_cost,
        Some(32),
    )
    .map_err(|e| anyhow!("Invalid Argon2id params: {e}"))?;
    let argon2 = Argon2::new(Algorithm::Argon2id, Version::V0x13, params);
    let mut key = [0u8; 32];
    argon2
        .hash_password_into(passphrase.as_bytes(), salt, &mut key)
        .map_err(|e| anyhow!("Argon2id key derivation failed: {e}"))?;

    if is_default_params {
        if let Ok(mut guard) = kdf_cache().lock() {
            // Keep bounded cache in long-running MCP/worker processes
            if guard.len() >= 1024 {
                guard.clear();
            }
            guard.insert(cache_key, key);
        }
    }

    Ok(key)
}

pub fn encrypt_bytes(plaintext: &[u8], passphrase: &str, aad: &str) -> Result<EncryptedEnvelope> {
    if passphrase.is_empty() {
        return Err(anyhow!("E2EE passphrase cannot be empty"));
    }
    let mut salt = [0u8; 16];
    getrandom::getrandom(&mut salt).map_err(|e| anyhow!("RNG error for salt: {e}"))?;
    let mut nonce = [0u8; 24];
    getrandom::getrandom(&mut nonce).map_err(|e| anyhow!("RNG error for nonce: {e}"))?;

    let salt_b64 = B64.encode(salt);
    let nonce_b64 = B64.encode(nonce);
    let kdf_params = KdfParams::default();

    let key = derive_key(passphrase, &salt, &salt_b64, &kdf_params)?;
    let cipher = XChaCha20Poly1305::new((&key).into());
    let ciphertext = cipher
        .encrypt(
            XNonce::from_slice(&nonce),
            Payload {
                msg: plaintext,
                aad: aad.as_bytes(),
            },
        )
        .map_err(|e| anyhow!("XChaCha20-Poly1305 encryption failed: {e}"))?;

    Ok(EncryptedEnvelope {
        version: ENVELOPE_VERSION,
        cipher: CIPHER_NAME.to_string(),
        kdf: KDF_NAME.to_string(),
        kdf_params,
        salt_b64,
        nonce_b64,
        aad: aad.to_string(),
        ciphertext_b64: B64.encode(ciphertext),
    })
}

pub fn decrypt_bytes(
    env: &EncryptedEnvelope,
    passphrase: &str,
    expected_aad: &str,
) -> Result<Vec<u8>> {
    if env.version != ENVELOPE_VERSION {
        return Err(anyhow!(
            "Unsupported encrypted envelope version {}",
            env.version
        ));
    }
    if env.cipher != CIPHER_NAME {
        return Err(anyhow!("Unsupported cipher `{}`", env.cipher));
    }
    if env.kdf != KDF_NAME {
        return Err(anyhow!("Unsupported KDF `{}`", env.kdf));
    }
    if env.aad != expected_aad {
        return Err(anyhow!("Decryption failed: AAD mismatch"));
    }

    let salt = B64
        .decode(env.salt_b64.trim())
        .context("Invalid base64 salt in encrypted envelope")?;
    let nonce = B64
        .decode(env.nonce_b64.trim())
        .context("Invalid base64 nonce in encrypted envelope")?;
    if nonce.len() != 24 {
        return Err(anyhow!(
            "Invalid XChaCha20-Poly1305 nonce length {}",
            nonce.len()
        ));
    }
    let ciphertext = B64
        .decode(env.ciphertext_b64.trim())
        .context("Invalid base64 ciphertext in encrypted envelope")?;

    let key = derive_key(passphrase, &salt, env.salt_b64.trim(), &env.kdf_params)?;
    let cipher = XChaCha20Poly1305::new((&key).into());
    let plaintext = cipher
        .decrypt(
            XNonce::from_slice(&nonce),
            Payload {
                msg: &ciphertext,
                aad: expected_aad.as_bytes(),
            },
        )
        .map_err(|_| anyhow!("Decryption failed: invalid passphrase, AAD, or corrupted payload"))?;
    Ok(plaintext)
}

pub fn encrypt_json<T: Serialize>(
    val: &T,
    passphrase: &str,
    aad: &str,
) -> Result<EncryptedEnvelope> {
    let json_bytes = serde_json::to_vec(val)?;
    encrypt_bytes(&json_bytes, passphrase, aad)
}

pub fn decrypt_json<T: DeserializeOwned>(
    env: &EncryptedEnvelope,
    passphrase: &str,
    expected_aad: &str,
) -> Result<T> {
    let bytes = decrypt_bytes(env, passphrase, expected_aad)?;
    let val =
        serde_json::from_slice(&bytes).context("Failed to deserialize decrypted JSON payload")?;
    Ok(val)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_encrypt_decrypt_roundtrip_and_aad_tamper() {
        let msg = b"hello secret session transcript";
        let aad = session_aad("mac-a", "claude-code", "cc-001");
        let env = encrypt_bytes(msg, "correct-horse-battery", &aad).unwrap();

        assert_eq!(env.version, 1);
        assert_eq!(env.cipher, "xchacha20poly1305");
        assert_eq!(env.kdf, "argon2id");
        assert_eq!(env.kdf_params.m_cost, 19456);
        assert_eq!(env.kdf_params.t_cost, 2);
        assert_eq!(env.kdf_params.p_cost, 1);
        assert_eq!(env.aad, aad);

        let env_json = serde_json::to_string(&env).unwrap();
        assert!(!env_json.contains("hello secret session transcript"));

        let dec = decrypt_bytes(&env, "correct-horse-battery", &aad).unwrap();
        assert_eq!(dec, msg);

        // Wrong passphrase must fail
        assert!(decrypt_bytes(&env, "wrong-passphrase", &aad).is_err());

        // Mismatched expected AAD must fail (cross-session ciphertext swap defense)
        assert!(decrypt_bytes(
            &env,
            "correct-horse-battery",
            "agx:v1:mac-a:claude-code:other"
        )
        .is_err());

        // Tampered envelope AAD must fail
        let mut tampered_aad = env.clone();
        tampered_aad.aad = "agx:v1:mac-a:claude-code:other".into();
        assert!(decrypt_bytes(&tampered_aad, "correct-horse-battery", &aad).is_err());
        assert!(decrypt_bytes(
            &tampered_aad,
            "correct-horse-battery",
            "agx:v1:mac-a:claude-code:other"
        )
        .is_err());

        // Excessive Argon2id KDF parameters must be rejected (DoS defense)
        let mut huge_kdf = env.clone();
        huge_kdf.kdf_params.m_cost = MAX_ARGON2_M_COST + 1;
        assert!(decrypt_bytes(&huge_kdf, "correct-horse-battery", &aad).is_err());

        // Tampered ciphertext must fail
        let mut tampered_ct = env;
        let mut ct_bytes = B64.decode(&tampered_ct.ciphertext_b64).unwrap();
        ct_bytes[0] ^= 0xff;
        tampered_ct.ciphertext_b64 = B64.encode(ct_bytes);
        assert!(decrypt_bytes(&tampered_ct, "correct-horse-battery", &aad).is_err());
    }

    #[test]
    fn test_encrypt_decrypt_json_and_kdf_cache() {
        #[derive(Debug, Serialize, Deserialize, PartialEq)]
        struct Sample {
            title: String,
            turns: usize,
        }
        let sample = Sample {
            title: "Fix OAuth refresh".into(),
            turns: 4,
        };
        let aad = "agx:v1:h:a:s:meta";
        let env = encrypt_json(&sample, "pass-cache-test", aad).unwrap();
        let dec1: Sample = decrypt_json(&env, "pass-cache-test", aad).unwrap();
        assert_eq!(dec1, sample);

        // Second decrypt hits in-memory KDF cache
        let cache_key = (env.salt_b64.clone(), sha256_bytes(b"pass-cache-test"));
        assert!(kdf_cache().lock().unwrap().contains_key(&cache_key));

        let dec2: Sample = decrypt_json(&env, "pass-cache-test", aad).unwrap();
        assert_eq!(dec2, sample);
    }

    #[test]
    fn test_resolve_passphrase_priority() {
        let _guard = crate::ENV_TEST_LOCK.lock().unwrap();
        let tmp = std::env::temp_dir().join(format!(
            "agx_crypto_key_{}_{}.txt",
            std::process::id(),
            chrono::Utc::now().timestamp_nanos_opt().unwrap_or(0)
        ));
        fs::write(&tmp, "  file-secret-key \n").unwrap();

        let env_var = "AGX_TEST_CRYPTO_PASSPHRASE";
        std::env::set_var(env_var, "env-secret-key");

        let cfg = E2eeConfig {
            enabled: true,
            key_file: tmp.to_string_lossy().into_owned(),
            passphrase_env: env_var.to_string(),
        };

        // 1. Explicit wins
        assert_eq!(
            resolve_passphrase(&cfg, Some("explicit-key")).unwrap(),
            "explicit-key"
        );
        // 2. Env wins over file
        assert_eq!(resolve_passphrase(&cfg, None).unwrap(), "env-secret-key");
        // 3. File fallback when env unset
        std::env::remove_var(env_var);
        assert_eq!(resolve_passphrase(&cfg, None).unwrap(), "file-secret-key");

        // 4. Error when none configured
        let empty_cfg = E2eeConfig {
            enabled: true,
            key_file: String::new(),
            passphrase_env: env_var.to_string(),
        };
        assert!(resolve_passphrase(&empty_cfg, None).is_err());

        let _ = fs::remove_file(&tmp);
    }
}

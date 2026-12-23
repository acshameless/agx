use crate::adapters::{discover_all_sessions, parse_messages_for_session};
use crate::config::{index_db_path, load_config, EmbeddingConfig};
use crate::model::{NormalizedMessage, Session};
use crate::redact::{redact_text, RedactionStats};
use crate::store::{load_store, store_key, CachedSessionMeta};
use anyhow::{anyhow, Result};
use rusqlite::{params, Connection, OptionalExtension};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use sha2::{Digest, Sha256};
use std::collections::HashMap;
use std::fs;
use std::path::Path;
use std::time::Duration;

pub const EMBEDDING_DIM: usize = 256;

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct IndexableDoc {
    pub session_key: String,
    pub id: String,
    pub agent: String,
    pub host: String,
    pub is_remote: bool,
    pub is_fork: bool,
    pub cwd: String,
    pub updated_at: String,
    pub mtime: f64,
    pub title: String,
    pub summary: String,
    pub tags: Vec<String>,
    pub decisions: Vec<String>,
    pub lessons: Vec<String>,
    pub messages: Vec<NormalizedMessage>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "lowercase")]
pub enum SearchMode {
    Bm25,
    Semantic,
    #[default]
    Hybrid,
}

impl std::str::FromStr for SearchMode {
    type Err = anyhow::Error;

    fn from_str(s: &str) -> Result<Self> {
        match s.trim().to_ascii_lowercase().as_str() {
            "bm25" => Ok(SearchMode::Bm25),
            "semantic" => Ok(SearchMode::Semantic),
            "hybrid" | "" => Ok(SearchMode::Hybrid),
            other => Err(anyhow!(
                "Invalid search mode `{other}` (choose `hybrid`, `bm25`, or `semantic`)"
            )),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SearchFilter {
    pub agent: Option<String>,
    pub cwd: Option<String>,
    pub include_remote: bool,
    pub include_forks: bool,
}

impl Default for SearchFilter {
    fn default() -> Self {
        Self {
            agent: None,
            cwd: None,
            include_remote: true,
            include_forks: true,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SearchHit {
    pub session_key: String,
    pub id: String,
    pub agent: String,
    pub host: String,
    pub is_remote: bool,
    pub is_fork: bool,
    pub cwd: String,
    pub updated_at: String,
    pub summary: String,
    pub raw_title: String,
    pub tags: Vec<String>,
    pub decisions: Vec<String>,
    pub lessons: Vec<String>,
    pub turn_count: usize,
    pub score: f64,
    pub bm25_score: Option<f64>,
    pub semantic_score: Option<f64>,
}

pub struct SearchIndex {
    conn: Connection,
}

impl SearchIndex {
    pub fn open_default() -> Result<Self> {
        Self::open(&index_db_path())
    }

    pub fn open(path: &Path) -> Result<Self> {
        if let Some(parent) = path.parent() {
            if !parent.as_os_str().is_empty() {
                fs::create_dir_all(parent)?;
            }
        }
        let conn = Connection::open(path)?;
        conn.execute_batch(
            "PRAGMA busy_timeout = 5000;
             PRAGMA journal_mode = WAL;
             PRAGMA synchronous = NORMAL;

             CREATE TABLE IF NOT EXISTS sessions_meta (
                 session_key TEXT PRIMARY KEY,
                 id TEXT NOT NULL,
                 agent TEXT NOT NULL,
                 host TEXT NOT NULL,
                 is_remote INTEGER NOT NULL,
                 is_fork INTEGER NOT NULL,
                 cwd TEXT NOT NULL,
                 updated_at TEXT NOT NULL,
                 mtime REAL NOT NULL,
                 content_hash TEXT NOT NULL,
                 turn_count INTEGER NOT NULL,
                 summary TEXT NOT NULL,
                 raw_title TEXT NOT NULL,
                 tags_json TEXT NOT NULL,
                 decisions_json TEXT NOT NULL,
                 lessons_json TEXT NOT NULL
             );

             CREATE VIRTUAL TABLE IF NOT EXISTS sessions_fts USING fts5(
                 title,
                 summary,
                 tags,
                 decisions,
                 lessons,
                 transcript,
                 tokenize='porter unicode61'
             );

             CREATE TABLE IF NOT EXISTS session_vectors (
                 session_key TEXT PRIMARY KEY,
                 dim INTEGER NOT NULL,
                 vec BLOB NOT NULL,
                 embed_key TEXT NOT NULL DEFAULT ''
             );",
        )?;
        // Safe migration for pre-existing databases lacking embed_key
        let _ = conn.execute(
            "ALTER TABLE session_vectors ADD COLUMN embed_key TEXT NOT NULL DEFAULT ''",
            [],
        );
        Ok(Self { conn })
    }

    pub fn is_empty(&self) -> Result<bool> {
        let count: i64 = self
            .conn
            .query_row("SELECT COUNT(*) FROM sessions_meta", [], |r| r.get(0))?;
        Ok(count == 0)
    }

    pub fn doc_count(&self) -> Result<usize> {
        let count: i64 = self
            .conn
            .query_row("SELECT COUNT(*) FROM sessions_meta", [], |r| r.get(0))?;
        Ok(count.max(0) as usize)
    }

    pub fn upsert_doc(&self, doc: &IndexableDoc) -> Result<()> {
        let content_hash = compute_doc_hash(doc);
        let embed_cfg = load_config().embedding;
        let combined = combined_doc_text(doc);
        let (vec, actual_embed_key) = embed_text_with_key(&embed_cfg, &combined);
        let tx = rusqlite::Transaction::new_unchecked(
            &self.conn,
            rusqlite::TransactionBehavior::Immediate,
        )?;
        upsert_doc_in_tx(&tx, doc, &content_hash, &vec, &actual_embed_key)?;
        tx.commit()?;
        Ok(())
    }

    pub fn sync_docs(&self, docs: &[IndexableDoc], force: bool) -> Result<usize> {
        let embed_cfg = load_config().embedding;
        let desired_embed_key = desired_embedding_key(&embed_cfg);
        let mut existing: HashMap<String, (String, String)> = HashMap::new();
        {
            let mut stmt = self.conn.prepare(
                "SELECT m.session_key, m.content_hash, COALESCE(v.embed_key, '') \
                 FROM sessions_meta m LEFT JOIN session_vectors v ON v.session_key = m.session_key",
            )?;
            let rows = stmt.query_map([], |r| {
                Ok((
                    r.get::<_, String>(0)?,
                    r.get::<_, String>(1)?,
                    r.get::<_, String>(2)?,
                ))
            })?;
            for row in rows {
                let (k, h, ek) = row?;
                existing.insert(k, (h, ek));
            }
        }

        // Compute embeddings OUTSIDE the SQLite write transaction so HTTP latency
        // never holds a SQLite write lock against concurrent hooks/MCP calls.
        let mut pending: Vec<(&IndexableDoc, String, Vec<f32>, String)> = Vec::new();
        for doc in docs {
            let hash = compute_doc_hash(doc);
            if !force {
                if let Some((prev_h, prev_ek)) = existing.get(&doc.session_key) {
                    if *prev_h == hash && *prev_ek == desired_embed_key {
                        continue;
                    }
                }
            }
            let combined = combined_doc_text(doc);
            let (vec, actual_ek) = embed_text_with_key(&embed_cfg, &combined);
            pending.push((doc, hash, vec, actual_ek));
        }

        let live_keys: std::collections::HashSet<&str> =
            docs.iter().map(|d| d.session_key.as_str()).collect();
        let stale_keys: Vec<String> = existing
            .keys()
            .filter(|k| !live_keys.contains(k.as_str()))
            .cloned()
            .collect();

        if pending.is_empty() && stale_keys.is_empty() {
            return Ok(0);
        }

        let tx = rusqlite::Transaction::new_unchecked(
            &self.conn,
            rusqlite::TransactionBehavior::Immediate,
        )?;
        for sk in &stale_keys {
            tx.execute(
                "DELETE FROM session_vectors WHERE session_key = ?1",
                params![sk],
            )?;
            tx.execute(
                "DELETE FROM sessions_fts WHERE rowid IN (SELECT rowid FROM sessions_meta WHERE session_key = ?1)",
                params![sk],
            )?;
            tx.execute(
                "DELETE FROM sessions_meta WHERE session_key = ?1",
                params![sk],
            )?;
        }
        let updated = pending.len();
        for (doc, hash, vec, actual_ek) in pending {
            upsert_doc_in_tx(&tx, doc, &hash, &vec, &actual_ek)?;
        }
        tx.commit()?;
        Ok(updated)
    }

    pub fn search(
        &self,
        query: &str,
        mode: SearchMode,
        filter: &SearchFilter,
        limit: usize,
    ) -> Result<Vec<SearchHit>> {
        let effective_limit = limit.max(1);
        let tokens = extract_query_tokens(query);
        if tokens.is_empty() {
            return self.list_filtered_recent(filter, effective_limit);
        }

        match mode {
            SearchMode::Bm25 => {
                let mut hits = self.search_bm25(&tokens, filter)?;
                hits.truncate(effective_limit);
                Ok(hits)
            }
            SearchMode::Semantic => {
                let mut hits = self.search_semantic(query, filter)?;
                hits.truncate(effective_limit);
                Ok(hits)
            }
            SearchMode::Hybrid => {
                let bm25_hits = self.search_bm25(&tokens, filter)?;
                let sem_hits = self.search_semantic(query, filter)?;

                let mut bm25_map: HashMap<String, (usize, SearchHit)> = HashMap::new();
                for (idx, h) in bm25_hits.into_iter().enumerate() {
                    bm25_map.insert(h.session_key.clone(), (idx + 1, h));
                }

                let mut sem_map: HashMap<String, (usize, SearchHit)> = HashMap::new();
                for (idx, h) in sem_hits.into_iter().enumerate() {
                    sem_map.insert(h.session_key.clone(), (idx + 1, h));
                }

                let mut combined: Vec<SearchHit> = Vec::new();
                let mut seen: HashMap<String, ()> = HashMap::new();

                for (key, (rank_b, hit_b)) in &bm25_map {
                    seen.insert(key.clone(), ());
                    let rrf_b = 1.0 / (60.0 + *rank_b as f64);
                    let (rrf_s, cos_s, sem_score) = match sem_map.get(key) {
                        Some((rank_s, hit_s)) => {
                            let c = hit_s.semantic_score.unwrap_or(0.0);
                            (1.0 / (60.0 + *rank_s as f64), c, Some(c))
                        }
                        None => (0.0, 0.0, None),
                    };
                    let mut merged = hit_b.clone();
                    merged.semantic_score = sem_score;
                    merged.score = rrf_b + rrf_s + 0.15 * cos_s;
                    combined.push(merged);
                }

                for (key, (rank_s, hit_s)) in &sem_map {
                    if seen.contains_key(key) {
                        continue;
                    }
                    let cos_s = hit_s.semantic_score.unwrap_or(0.0);
                    let rrf_s = 1.0 / (60.0 + *rank_s as f64);
                    let mut merged = hit_s.clone();
                    merged.bm25_score = None;
                    merged.score = rrf_s + 0.15 * cos_s;
                    combined.push(merged);
                }

                combined.sort_by(|a, b| {
                    b.score
                        .partial_cmp(&a.score)
                        .unwrap_or(std::cmp::Ordering::Equal)
                        .then_with(|| b.updated_at.cmp(&a.updated_at))
                });
                combined.truncate(effective_limit);
                Ok(combined)
            }
        }
    }

    fn list_filtered_recent(&self, filter: &SearchFilter, limit: usize) -> Result<Vec<SearchHit>> {
        let mut stmt = self.conn.prepare(
            "SELECT session_key, id, agent, host, is_remote, is_fork, cwd, updated_at,
                    summary, raw_title, tags_json, decisions_json, lessons_json, turn_count
             FROM sessions_meta
             ORDER BY updated_at DESC, mtime DESC",
        )?;
        let rows = stmt.query_map([], |row| row_to_search_hit(row, 1.0, None, None))?;
        let mut out = Vec::new();
        for row in rows {
            let hit = row?;
            if matches_filter(&hit, filter) {
                out.push(hit);
                if out.len() >= limit {
                    break;
                }
            }
        }
        Ok(out)
    }

    fn search_bm25(&self, tokens: &[String], filter: &SearchFilter) -> Result<Vec<SearchHit>> {
        let fts_query = build_fts5_query(tokens);
        if fts_query.is_empty() {
            return Ok(Vec::new());
        }
        let mut sql = String::from(
            "SELECT m.session_key, m.id, m.agent, m.host, m.is_remote, m.is_fork, m.cwd, m.updated_at,
                    m.summary, m.raw_title, m.tags_json, m.decisions_json, m.lessons_json, m.turn_count,
                    bm25(sessions_fts, 2.0, 3.0, 2.0, 2.5, 2.5, 1.0) AS raw_bm25
             FROM sessions_fts
             JOIN sessions_meta m ON m.rowid = sessions_fts.rowid
             WHERE sessions_fts MATCH ?1",
        );
        if !filter.include_remote {
            sql.push_str(" AND m.is_remote = 0");
        }
        if !filter.include_forks {
            sql.push_str(" AND m.is_fork = 0");
        }
        if let Some(ref agent) = filter.agent {
            if !agent.trim().is_empty() && !agent.eq_ignore_ascii_case("all") {
                sql.push_str(
                    " AND (LOWER(m.agent) = LOWER(?2) OR LOWER(m.agent) LIKE LOWER(?2) || '-%')",
                );
            }
        }
        sql.push_str(" ORDER BY bm25(sessions_fts, 2.0, 3.0, 2.0, 2.5, 2.5, 1.0) ASC LIMIT 500");
        let mut stmt = self.conn.prepare(&sql)?;
        let use_agent_param = filter
            .agent
            .as_deref()
            .map(|a| !a.trim().is_empty() && !a.eq_ignore_ascii_case("all"))
            .unwrap_or(false);
        let mut out = Vec::new();
        if use_agent_param {
            let agent_val = filter.agent.as_deref().unwrap_or("");
            let rows = stmt.query_map(params![fts_query, agent_val], |row| {
                let raw_bm25: f64 = row.get(14)?;
                let pos_score = (-raw_bm25).max(0.0);
                row_to_search_hit(row, pos_score, Some(pos_score), None)
            })?;
            for row in rows {
                let hit = row?;
                if matches_filter(&hit, filter) {
                    out.push(hit);
                }
            }
        } else {
            let rows = stmt.query_map(params![fts_query], |row| {
                let raw_bm25: f64 = row.get(14)?;
                let pos_score = (-raw_bm25).max(0.0);
                row_to_search_hit(row, pos_score, Some(pos_score), None)
            })?;
            for row in rows {
                let hit = row?;
                if matches_filter(&hit, filter) {
                    out.push(hit);
                }
            }
        }
        Ok(out)
    }

    fn search_semantic(&self, query: &str, filter: &SearchFilter) -> Result<Vec<SearchHit>> {
        let embed_cfg = load_config().embedding;
        let q_vec = embed_text_with_config(&embed_cfg, query);
        if q_vec.iter().all(|v| *v == 0.0) {
            return Ok(Vec::new());
        }
        let mut stmt = self.conn.prepare(
            "SELECT m.session_key, m.id, m.agent, m.host, m.is_remote, m.is_fork, m.cwd, m.updated_at,
                    m.summary, m.raw_title, m.tags_json, m.decisions_json, m.lessons_json, m.turn_count,
                    v.vec
             FROM sessions_meta m
             JOIN session_vectors v ON v.session_key = m.session_key",
        )?;
        let rows = stmt.query_map([], |row| {
            let blob: Vec<u8> = row.get(14)?;
            let doc_vec = decode_f32_blob(&blob);
            let sim = if doc_vec.len() == q_vec.len() {
                cosine_similarity(&q_vec, &doc_vec) as f64
            } else {
                0.0
            };
            row_to_search_hit(row, sim, None, Some(sim))
        })?;
        let mut out = Vec::new();
        for row in rows {
            let hit = row?;
            if hit.score > 1e-6 && matches_filter(&hit, filter) {
                out.push(hit);
            }
        }
        out.sort_by(|a, b| {
            b.score
                .partial_cmp(&a.score)
                .unwrap_or(std::cmp::Ordering::Equal)
                .then_with(|| b.updated_at.cmp(&a.updated_at))
        });
        Ok(out)
    }
}

fn combined_doc_text(doc: &IndexableDoc) -> String {
    let tags_text = doc.tags.join(" ");
    let decisions_text = doc.decisions.join("\n");
    let lessons_text = doc.lessons.join("\n");
    let transcript_text = doc
        .messages
        .iter()
        .map(|m| {
            if m.tools.is_empty() {
                format!("{}: {}", m.role, m.text)
            } else {
                format!("{} [{}]: {}", m.role, m.tools.join(" "), m.text)
            }
        })
        .collect::<Vec<_>>()
        .join("\n");
    format!(
        "{}\n{}\n{}\n{}\n{}\n{}",
        doc.title, doc.summary, tags_text, decisions_text, lessons_text, transcript_text
    )
}

fn desired_embedding_key(cfg: &EmbeddingConfig) -> String {
    let mode = cfg.mode.trim().to_ascii_lowercase();
    if mode == "ollama" || mode == "openai" {
        let model = if !cfg.model.trim().is_empty() {
            cfg.model.trim().to_string()
        } else if mode == "ollama" {
            "nomic-embed-text".to_string()
        } else {
            "text-embedding-3-small".to_string()
        };
        format!("{mode}:{model}")
    } else {
        "offline:hash-256".to_string()
    }
}

fn embed_text_with_key(cfg: &EmbeddingConfig, text: &str) -> (Vec<f32>, String) {
    let mode = cfg.mode.trim().to_ascii_lowercase();
    if mode == "ollama" || mode == "openai" {
        if let Ok(v) = embed_via_http(cfg, &mode, text) {
            if !v.is_empty() {
                return (v, desired_embedding_key(cfg));
            }
        }
    }
    (embed_text(text), "offline:hash-256".to_string())
}

fn upsert_doc_in_tx(
    tx: &Connection,
    doc: &IndexableDoc,
    content_hash: &str,
    vec: &[f32],
    embed_key: &str,
) -> Result<()> {
    let old_rowid: Option<i64> = tx
        .query_row(
            "SELECT rowid FROM sessions_meta WHERE session_key = ?1",
            params![&doc.session_key],
            |r| r.get(0),
        )
        .optional()?;
    if let Some(rid) = old_rowid {
        tx.execute("DELETE FROM sessions_fts WHERE rowid = ?1", params![rid])?;
    }

    let tags_json = serde_json::to_string(&doc.tags)?;
    let decisions_json = serde_json::to_string(&doc.decisions)?;
    let lessons_json = serde_json::to_string(&doc.lessons)?;
    let turn_count = doc.messages.len() as i64;

    tx.execute(
        "INSERT OR REPLACE INTO sessions_meta (
            session_key, id, agent, host, is_remote, is_fork, cwd, updated_at, mtime,
            content_hash, turn_count, summary, raw_title, tags_json, decisions_json, lessons_json
         ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15, ?16)",
        params![
            &doc.session_key,
            &doc.id,
            &doc.agent,
            &doc.host,
            if doc.is_remote { 1i64 } else { 0i64 },
            if doc.is_fork { 1i64 } else { 0i64 },
            &doc.cwd,
            &doc.updated_at,
            doc.mtime,
            content_hash,
            turn_count,
            &doc.summary,
            &doc.title,
            &tags_json,
            &decisions_json,
            &lessons_json,
        ],
    )?;

    let new_rowid = tx.last_insert_rowid();
    let tags_text = doc.tags.join(" ");
    let decisions_text = doc.decisions.join("\n");
    let lessons_text = doc.lessons.join("\n");
    let transcript_text = doc
        .messages
        .iter()
        .map(|m| {
            if m.tools.is_empty() {
                format!("{}: {}", m.role, m.text)
            } else {
                format!("{} [{}]: {}", m.role, m.tools.join(" "), m.text)
            }
        })
        .collect::<Vec<_>>()
        .join("\n");

    tx.execute(
        "INSERT INTO sessions_fts (rowid, title, summary, tags, decisions, lessons, transcript)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
        params![
            new_rowid,
            &doc.title,
            &doc.summary,
            &tags_text,
            &decisions_text,
            &lessons_text,
            &transcript_text,
        ],
    )?;

    let dim = vec.len() as i64;
    let blob = encode_f32_blob(vec);
    tx.execute(
        "INSERT OR REPLACE INTO session_vectors (session_key, dim, vec, embed_key) VALUES (?1, ?2, ?3, ?4)",
        params![&doc.session_key, dim, blob, embed_key],
    )?;

    Ok(())
}

/// Pluggable embedding engine:
/// - `offline` (default): deterministic 256-dim local hash embedding (zero network).
/// - `ollama`: local Ollama `/api/embed` (or `/api/embeddings`), e.g. `nomic-embed-text` / `bge-m3`.
/// - `openai`: OpenAI-compatible `/v1/embeddings` endpoint with Bearer API key from env.
///
/// Always redacts secrets before any HTTP call and transparently falls back to offline on error.
pub fn embed_text_with_config(cfg: &EmbeddingConfig, text: &str) -> Vec<f32> {
    let mode = cfg.mode.trim().to_ascii_lowercase();
    if mode == "ollama" || mode == "openai" {
        if let Ok(v) = embed_via_http(cfg, &mode, text) {
            if !v.is_empty() {
                return v;
            }
        }
    }
    embed_text(text)
}

fn embed_via_http(cfg: &EmbeddingConfig, mode: &str, text: &str) -> Result<Vec<f32>> {
    let endpoint = if !cfg.endpoint.trim().is_empty() {
        cfg.endpoint.trim().to_string()
    } else if mode == "ollama" {
        "http://127.0.0.1:11434/api/embed".to_string()
    } else {
        "https://api.openai.com/v1/embeddings".to_string()
    };

    let model = if !cfg.model.trim().is_empty() {
        cfg.model.trim().to_string()
    } else if mode == "ollama" {
        "nomic-embed-text".to_string()
    } else {
        "text-embedding-3-small".to_string()
    };

    // Always redact secrets before sending text to any embedding endpoint
    let mut stats = RedactionStats::default();
    let redacted = redact_text(text, &mut stats);
    let safe_input: String = redacted.chars().take(6000).collect();

    let body = if mode == "ollama" && endpoint.ends_with("/api/embeddings") {
        serde_json::json!({ "model": model, "prompt": safe_input })
    } else {
        serde_json::json!({ "model": model, "input": safe_input })
    };

    let timeout = Duration::from_secs(cfg.timeout_secs.max(1));
    let agent = ureq::AgentBuilder::new()
        .redirects(0)
        .timeout_connect(timeout)
        .timeout_read(timeout)
        .timeout_write(timeout)
        .build();

    let mut req = agent
        .post(&endpoint)
        .set("Content-Type", "application/json");

    let key_env = if !cfg.api_key_env.trim().is_empty() {
        Some(cfg.api_key_env.trim())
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

    let resp = req
        .send_string(&serde_json::to_string(&body)?)
        .map_err(|e| anyhow!("embedding HTTP request failed: {e}"))?;
    let raw = resp.into_string()?;
    let val: Value = serde_json::from_str(&raw)?;

    // Support OpenAI (`data[0].embedding`), Ollama `/api/embed` (`embeddings[0]`), and legacy Ollama (`embedding`)
    let arr = val
        .pointer("/data/0/embedding")
        .or_else(|| val.pointer("/embeddings/0"))
        .or_else(|| val.get("embedding"))
        .and_then(|v| v.as_array())
        .ok_or_else(|| anyhow!("missing embedding vector in HTTP response"))?;

    let mut vec: Vec<f32> = arr
        .iter()
        .filter_map(|x| x.as_f64().map(|f| f as f32))
        .filter(|f| f.is_finite())
        .collect();
    if vec.len() != arr.len() || vec.is_empty() {
        return Err(anyhow!(
            "invalid non-finite or empty embedding vector from HTTP endpoint"
        ));
    }
    let norm: f32 = vec.iter().map(|x| x * x).sum::<f32>().sqrt();
    if norm > 1e-8 {
        for x in &mut vec {
            *x /= norm;
        }
    }
    Ok(vec)
}

fn row_to_search_hit(
    row: &rusqlite::Row<'_>,
    score: f64,
    bm25_score: Option<f64>,
    semantic_score: Option<f64>,
) -> rusqlite::Result<SearchHit> {
    let tags_json: String = row.get(10)?;
    let decisions_json: String = row.get(11)?;
    let lessons_json: String = row.get(12)?;
    let turn_count: i64 = row.get(13)?;
    Ok(SearchHit {
        session_key: row.get(0)?,
        id: row.get(1)?,
        agent: row.get(2)?,
        host: row.get(3)?,
        is_remote: row.get::<_, i64>(4)? != 0,
        is_fork: row.get::<_, i64>(5)? != 0,
        cwd: row.get(6)?,
        updated_at: row.get(7)?,
        summary: row.get(8)?,
        raw_title: row.get(9)?,
        tags: serde_json::from_str(&tags_json).unwrap_or_default(),
        decisions: serde_json::from_str(&decisions_json).unwrap_or_default(),
        lessons: serde_json::from_str(&lessons_json).unwrap_or_default(),
        turn_count: turn_count.max(0) as usize,
        score,
        bm25_score,
        semantic_score,
    })
}

fn matches_filter(hit: &SearchHit, filter: &SearchFilter) -> bool {
    if !filter.include_remote && hit.is_remote {
        return false;
    }
    if !filter.include_forks && hit.is_fork {
        return false;
    }
    if let Some(ref agent) = filter.agent {
        let al = agent.trim().to_ascii_lowercase();
        if !al.is_empty()
            && !hit.agent.to_ascii_lowercase().starts_with(&al)
            && hit.agent.to_ascii_lowercase() != al
        {
            return false;
        }
    }
    if let Some(ref cwd) = filter.cwd {
        let cc = cwd.trim().replace('\\', "/").to_ascii_lowercase();
        if !cc.is_empty() {
            let sc = hit.cwd.replace('\\', "/").to_ascii_lowercase();
            let cc_trimmed = cc.trim_end_matches('/');
            let is_abs = cc_trimmed.starts_with('/')
                || (cc_trimmed.len() >= 2 && cc_trimmed.as_bytes()[1] == b':');
            let matched = if is_abs {
                sc == cc_trimmed || sc.starts_with(&format!("{cc_trimmed}/"))
            } else {
                sc.contains(cc_trimmed)
            };
            if !matched {
                return false;
            }
        }
    }
    true
}

fn compute_doc_hash(doc: &IndexableDoc) -> String {
    let mut hasher = Sha256::new();
    hasher.update(doc.session_key.as_bytes());
    hasher.update(b"\0");
    hasher.update(doc.id.as_bytes());
    hasher.update(b"\0");
    hasher.update(doc.agent.as_bytes());
    hasher.update(b"\0");
    hasher.update(doc.host.as_bytes());
    hasher.update(b"\0");
    hasher.update(doc.cwd.as_bytes());
    hasher.update(b"\0");
    hasher.update(doc.updated_at.as_bytes());
    hasher.update(doc.mtime.to_le_bytes());
    hasher.update(doc.title.as_bytes());
    hasher.update(b"\0");
    hasher.update(doc.summary.as_bytes());
    for t in &doc.tags {
        hasher.update(b"\x01");
        hasher.update(t.as_bytes());
    }
    for d in &doc.decisions {
        hasher.update(b"\x02");
        hasher.update(d.as_bytes());
    }
    for l in &doc.lessons {
        hasher.update(b"\x03");
        hasher.update(l.as_bytes());
    }
    for m in &doc.messages {
        hasher.update(b"\x04");
        hasher.update(m.role.as_bytes());
        hasher.update(b":");
        hasher.update(m.text.as_bytes());
        for tl in &m.tools {
            hasher.update(b",");
            hasher.update(tl.as_bytes());
        }
    }
    format!("{:x}", hasher.finalize())
}

fn extract_query_tokens(query: &str) -> Vec<String> {
    let mut tokens = Vec::new();
    let mut cur = String::new();
    for ch in query.chars() {
        if ch.is_alphanumeric() {
            for lc in ch.to_lowercase() {
                cur.push(lc);
            }
        } else if !cur.is_empty() {
            tokens.push(std::mem::take(&mut cur));
        }
    }
    if !cur.is_empty() {
        tokens.push(cur);
    }
    tokens
}

fn build_fts5_query(tokens: &[String]) -> String {
    tokens
        .iter()
        .filter(|t| !t.is_empty())
        .map(|t| format!("\"{}\"", t.replace('"', "\"\"")))
        .collect::<Vec<_>>()
        .join(" OR ")
}

fn light_stem(word: &str) -> String {
    let w = word;
    if w.len() <= 4 {
        return w.to_string();
    }
    for suffix in ["ation", "ment", "tion", "ing", "ed", "es", "ly", "s"] {
        if let Some(stem) = w.strip_suffix(suffix) {
            if stem.len() >= 3 {
                return stem.to_string();
            }
        }
    }
    w.to_string()
}

fn domain_concepts(token: &str) -> &'static [&'static str] {
    match token {
        "auth" | "oauth" | "oauth2" | "jwt" | "token" | "login" | "sso" | "credential"
        | "bearer" | "authentication" | "authorization" | "signin" | "session" => &["c:auth"],
        "db" | "database" | "sql" | "sqlite" | "postgres" | "postgresql" | "mysql" | "query"
        | "schema" | "migration" | "fts5" | "rusqlite" => &["c:db"],
        "k8s" | "kubernetes" | "pod" | "container" | "docker" | "dockerfile" | "helm"
        | "compose" => &["c:container"],
        "perf" | "performance" | "latency" | "benchmark" | "cache" | "speedup" | "simd"
        | "optimize" | "throughput" | "memory" | "profiling" => &["c:perf"],
        "secret" | "redact" | "redaction" | "encrypt" | "encryption" | "cipher" | "e2ee"
        | "xchacha20" | "argon2" | "decrypt" | "passphrase" | "tls" => &["c:security"],
        "error" | "bug" | "fix" | "crash" | "panic" | "timeout" | "fail" | "failure"
        | "workaround" | "troubleshoot" | "debug" => &["c:debug"],
        "git" | "branch" | "fork" | "diff" | "merge" | "commit" | "checkout" | "rebase" => {
            &["c:vcs"]
        }
        "mcp" | "tool" | "hook" | "hooks" | "sync" | "handoff" | "distill" | "adapter" => {
            &["c:agent"]
        }
        _ => &[],
    }
}

fn add_hashed_feature(vec: &mut [f32], feature: &str, weight: f32) {
    let mut hasher = Sha256::new();
    hasher.update(feature.as_bytes());
    let digest = hasher.finalize();
    let bucket =
        u32::from_le_bytes([digest[0], digest[1], digest[2], digest[3]]) as usize % EMBEDDING_DIM;
    let sign = if digest[4] & 1 == 0 { 1.0 } else { -1.0 };
    vec[bucket] += sign * weight;
}

/// Deterministic offline 256-dim signed-hash embedding combining:
/// 1. Lowercased word unigrams + light suffix stems
/// 2. Word bigrams
/// 3. Character 3-grams and 4-grams
/// 4. Built-in domain concept expansion
pub fn embed_text(text: &str) -> Vec<f32> {
    let mut vec = vec![0.0f32; EMBEDDING_DIM];
    let words = extract_query_tokens(text);
    if words.is_empty() {
        return vec;
    }

    let mut tf_map: HashMap<String, (f32, f32)> = HashMap::new();
    let mut record = |feat: String, base_weight: f32| {
        let entry = tf_map.entry(feat).or_insert((0.0, base_weight));
        entry.0 += 1.0;
    };

    for (idx, w) in words.iter().enumerate() {
        record(format!("u:{w}"), 1.5);
        let stem = light_stem(w);
        if stem != *w {
            record(format!("s:{stem}"), 1.3);
        }
        for c in domain_concepts(w) {
            record((*c).to_string(), 1.25);
        }
        if stem != *w {
            for c in domain_concepts(&stem) {
                record((*c).to_string(), 1.15);
            }
        }
        if idx + 1 < words.len() {
            record(format!("b:{}_{}", w, words[idx + 1]), 1.0);
        }
        let chars: Vec<char> = w.chars().collect();
        if chars.len() >= 3 {
            for win in chars.windows(3) {
                let g3: String = win.iter().collect();
                record(format!("c3:{g3}"), 0.35);
            }
        }
        if chars.len() >= 4 {
            for win in chars.windows(4) {
                let g4: String = win.iter().collect();
                record(format!("c4:{g4}"), 0.45);
            }
        }
    }

    for (feat, (tf, base_w)) in tf_map {
        let sublinear = 1.0 + tf.ln();
        add_hashed_feature(&mut vec, &feat, base_w * sublinear);
    }

    let norm = vec.iter().map(|x| x * x).sum::<f32>().sqrt();
    if norm > 0.0 {
        for v in &mut vec {
            *v /= norm;
        }
    }
    vec
}

pub fn cosine_similarity(a: &[f32], b: &[f32]) -> f32 {
    if a.len() != b.len() || a.is_empty() {
        return 0.0;
    }
    let dot: f32 = a.iter().zip(b.iter()).map(|(x, y)| x * y).sum();
    dot.clamp(0.0, 1.0)
}

fn encode_f32_blob(vec: &[f32]) -> Vec<u8> {
    let mut out = Vec::with_capacity(vec.len() * 4);
    for &v in vec {
        out.extend_from_slice(&v.to_le_bytes());
    }
    out
}

fn decode_f32_blob(blob: &[u8]) -> Vec<f32> {
    blob.as_chunks::<4>()
        .0
        .iter()
        .map(|c| f32::from_le_bytes([c[0], c[1], c[2], c[3]]))
        .collect()
}

pub fn session_to_indexable_doc(
    session: &Session,
    msgs: &[NormalizedMessage],
    meta: Option<&CachedSessionMeta>,
) -> IndexableDoc {
    let key = store_key(
        &session.host,
        &session.agent,
        &session.id,
        session.is_remote,
    );
    let decisions = meta.map(|m| m.decisions.clone()).unwrap_or_default();
    let lessons = meta.map(|m| m.lessons.clone()).unwrap_or_default();
    IndexableDoc {
        session_key: key,
        id: session.id.clone(),
        agent: session.agent.clone(),
        host: session.host.clone(),
        is_remote: session.is_remote,
        is_fork: session.lineage.as_ref().and_then(|l| l.fork_turn).is_some(),
        cwd: session.cwd.clone(),
        updated_at: session.updated_at.clone(),
        mtime: session.mtime,
        title: session.raw_title.clone(),
        summary: session.summary.clone(),
        tags: session.tags.clone(),
        decisions,
        lessons,
        messages: msgs.to_vec(),
    }
}

pub fn index_discovered_sessions(
    index: &SearchIndex,
    host_id: &str,
    include_remote: bool,
    force: bool,
) -> Result<usize> {
    let store = load_store();
    let sessions = discover_all_sessions(host_id, false, include_remote);
    let docs: Vec<IndexableDoc> = sessions
        .iter()
        .map(|s| {
            let msgs = parse_messages_for_session(s);
            let k = store_key(&s.host, &s.agent, &s.id, s.is_remote);
            session_to_indexable_doc(s, &msgs, store.get(&k))
        })
        .collect();
    index.sync_docs(&docs, force)
}

pub fn ensure_populated_from_discovered(index: &SearchIndex, host_id: &str) -> Result<usize> {
    if index.is_empty()? {
        index_discovered_sessions(index, host_id, true, false)
    } else {
        Ok(0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_db_path(name: &str) -> std::path::PathBuf {
        std::env::temp_dir().join(format!(
            "agx_index_test_{}_{}_{}.db",
            name,
            std::process::id(),
            chrono::Utc::now().timestamp_nanos_opt().unwrap_or(0)
        ))
    }

    #[allow(clippy::too_many_arguments)]
    fn make_doc(
        key: &str,
        id: &str,
        agent: &str,
        cwd: &str,
        title: &str,
        summary: &str,
        decisions: Vec<&str>,
        lessons: Vec<&str>,
        msgs: Vec<(&str, &str)>,
    ) -> IndexableDoc {
        IndexableDoc {
            session_key: key.into(),
            id: id.into(),
            agent: agent.into(),
            host: "mac-a".into(),
            is_remote: false,
            is_fork: false,
            cwd: cwd.into(),
            updated_at: "2026-12-16T01:00:00Z".into(),
            mtime: 1797382800.0,
            title: title.into(),
            summary: summary.into(),
            tags: vec![],
            decisions: decisions.into_iter().map(String::from).collect(),
            lessons: lessons.into_iter().map(String::from).collect(),
            messages: msgs
                .into_iter()
                .map(|(role, text)| NormalizedMessage {
                    role: role.into(),
                    mode: None,
                    text: text.into(),
                    tools: vec![],
                })
                .collect(),
        }
    }

    #[test]
    fn test_bm25_semantic_and_hybrid_search() {
        let db = temp_db_path("hybrid");
        let idx = SearchIndex::open(&db).unwrap();
        assert!(idx.is_empty().unwrap());

        let docs = vec![
            make_doc(
                "claude-code:auth-1",
                "auth-1",
                "claude-code",
                "/workspace/api",
                "Fix OAuth JWT token refresh race",
                "Implemented mutex around OAuth token refresh",
                vec!["Chose single-flight mutex instead of optimistic retry"],
                vec!["Root cause: concurrent refresh invalidated old refresh_token"],
                vec![
                    ("user", "Fix OAuth token refresh"),
                    ("assistant", "Added single-flight lock"),
                ],
            ),
            make_doc(
                "codex:k8s-1",
                "k8s-1",
                "codex",
                "/workspace/infra",
                "Multi-stage Dockerfile for Kubernetes pod",
                "Reduced container image size by 70%",
                vec!["Adopted distroless base image"],
                vec!["Avoid copying target/debug into container"],
                vec![
                    ("user", "Optimize container build"),
                    ("assistant", "Updated Dockerfile"),
                ],
            ),
            make_doc(
                "gemini:perf-1",
                "perf-1",
                "gemini",
                "/workspace/core",
                "SIMD parser benchmark",
                "4x latency reduction on AVX2",
                vec![],
                vec![],
                vec![
                    ("user", "Benchmark SIMD parser"),
                    ("assistant", "Measured 4x speedup"),
                ],
            ),
        ];

        assert_eq!(idx.sync_docs(&docs, false).unwrap(), 3);
        assert_eq!(idx.sync_docs(&docs, false).unwrap(), 0); // hash skip works
        assert!(!idx.is_empty().unwrap());

        // BM25 exact keyword + special punctuation safety
        let bm25_hits = idx
            .search(
                "OAuth: token (NOT broken)",
                SearchMode::Bm25,
                &SearchFilter::default(),
                5,
            )
            .unwrap();
        assert!(!bm25_hits.is_empty());
        assert_eq!(bm25_hits[0].id, "auth-1");
        assert!(bm25_hits[0].score > 0.0);

        // Semantic concept query ("login authentication" -> hits auth-1 via concept cluster)
        let sem_hits = idx
            .search(
                "login authentication",
                SearchMode::Semantic,
                &SearchFilter::default(),
                5,
            )
            .unwrap();
        assert!(!sem_hits.is_empty());
        assert_eq!(sem_hits[0].id, "auth-1");

        // Hybrid query + cwd filter
        let filter = SearchFilter {
            cwd: Some("/workspace/infra".into()),
            ..Default::default()
        };
        let hyb_hits = idx
            .search("container image", SearchMode::Hybrid, &filter, 5)
            .unwrap();
        assert_eq!(hyb_hits.len(), 1);
        assert_eq!(hyb_hits[0].id, "k8s-1");

        let _ = fs::remove_file(&db);
        let _ = fs::remove_file(db.with_extension("db-wal"));
        let _ = fs::remove_file(db.with_extension("db-shm"));
    }

    #[test]
    fn test_embed_text_determinism_and_unit_norm() {
        let v1 = embed_text("OAuth JWT token refresh race condition");
        let v2 = embed_text("OAuth JWT token refresh race condition");
        assert_eq!(v1.len(), EMBEDDING_DIM);
        assert_eq!(v1, v2);
        let norm: f32 = v1.iter().map(|x| x * x).sum::<f32>().sqrt();
        assert!((norm - 1.0).abs() < 1e-4, "norm was {norm}");

        let v_rel = embed_text("login authentication credential");
        let v_unrel = embed_text("kubernetes dockerfile container pod");
        assert!(cosine_similarity(&v1, &v_rel) > cosine_similarity(&v1, &v_unrel));
    }

    #[test]
    fn test_lazy_auto_index_discovered_readonly() {
        let _guard = crate::ENV_TEST_LOCK.lock().unwrap();
        let old_home = std::env::var("HOME").ok();

        let tmp_home = std::env::temp_dir().join(format!(
            "agx_idx_home_{}_{}",
            std::process::id(),
            chrono::Utc::now().timestamp_nanos_opt().unwrap_or(0)
        ));
        let kiro_dir = tmp_home.join(".kiro/sessions");
        fs::create_dir_all(&kiro_dir).unwrap();
        let kiro_file = kiro_dir.join("ki-lazy.json");
        let raw = serde_json::json!({
            "id": "ki-lazy",
            "cwd": "/repo/lazy",
            "model": "claude-3.7-sonnet",
            "messages": [
                {"role": "user", "content": "Diagnose SQLite WAL lock contention"},
                {"role": "assistant", "content": "Set PRAGMA busy_timeout = 5000 to avoid SQLITE_BUSY."}
            ]
        })
        .to_string();
        fs::write(&kiro_file, &raw).unwrap();
        std::env::set_var("HOME", &tmp_home);

        let idx = SearchIndex::open_default().unwrap();
        assert!(idx.is_empty().unwrap());
        let populated = ensure_populated_from_discovered(&idx, "test-host").unwrap();
        assert_eq!(populated, 1);
        assert_eq!(idx.doc_count().unwrap(), 1);

        let hits = idx
            .search(
                "SQLITE_BUSY",
                SearchMode::Hybrid,
                &SearchFilter::default(),
                5,
            )
            .unwrap();
        assert_eq!(hits.len(), 1);
        assert_eq!(hits[0].id, "ki-lazy");
        assert_eq!(fs::read_to_string(&kiro_file).unwrap(), raw);

        if let Some(h) = old_home {
            std::env::set_var("HOME", h);
        }
        let _ = fs::remove_dir_all(&tmp_home);
    }
}

use agx::config::{save_config, AgxConfig, DistillerConfig, EmbeddingConfig};
use agx::distill::distill_session;
use agx::index::{IndexableDoc, SearchFilter, SearchIndex, SearchMode};
use agx::model::{NormalizedMessage, Session, SyncState};
use serde_json::Value;
use std::fs;
use std::io::{Read, Write};
use std::net::TcpListener;
use std::path::PathBuf;
use std::sync::{
    atomic::{AtomicBool, Ordering},
    Arc, Mutex,
};
use std::thread;

static ENV_LOCK: Mutex<()> = Mutex::new(());

fn temp_home(tag: &str) -> PathBuf {
    let p = std::env::temp_dir().join(format!(
        "agx_p3_{}_{}_{}",
        tag,
        std::process::id(),
        chrono::Utc::now().timestamp_nanos_opt().unwrap_or(0)
    ));
    let _ = fs::remove_dir_all(&p);
    fs::create_dir_all(&p).unwrap();
    p
}

/// In-process mock Ollama / OpenAI-compatible HTTP server for testing real cross-lingual
/// semantic embeddings, LLM distillation, and secret-redaction guarantees.
fn spawn_mock_ai_server() -> (String, Arc<Mutex<Vec<String>>>, Arc<AtomicBool>) {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    listener.set_nonblocking(true).unwrap();
    let addr = listener.local_addr().unwrap();
    let captured: Arc<Mutex<Vec<String>>> = Arc::new(Mutex::new(Vec::new()));
    let stop = Arc::new(AtomicBool::new(false));

    let cap_bg = Arc::clone(&captured);
    let stop_bg = Arc::clone(&stop);
    thread::spawn(move || {
        while !stop_bg.load(Ordering::Relaxed) {
            match listener.accept() {
                Ok((mut stream, _)) => {
                    let _ = stream.set_nonblocking(false);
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
                    let Some(h_end) = header_end else { continue };
                    let h_str = String::from_utf8_lossy(&raw[..h_end]).to_string();
                    let req_line = h_str.lines().next().unwrap_or("");
                    let path = req_line.split_whitespace().nth(1).unwrap_or("/");
                    let mut clen = 0usize;
                    for l in h_str.lines() {
                        if let Some(v) = l.to_lowercase().strip_prefix("content-length:") {
                            clen = v.trim().parse().unwrap_or(0);
                        }
                    }
                    let mut body = raw[h_end..].to_vec();
                    while body.len() < clen {
                        match stream.read(&mut buf) {
                            Ok(0) | Err(_) => break,
                            Ok(n) => body.extend_from_slice(&buf[..n]),
                        }
                    }
                    body.truncate(clen);
                    let body_str = String::from_utf8_lossy(&body).to_string();
                    cap_bg.lock().unwrap().push(body_str.clone());

                    let resp_json = if path == "/api/embed" {
                        // Cross-lingual mock semantic space (4-dim):
                        // dim 0 = auth/oauth/令牌/续期, dim 1 = sqlite/wal/数据库, dim 2 = docker/build, dim 3 = other
                        let v: Value = serde_json::from_str(&body_str).unwrap_or(Value::Null);
                        let inp = v
                            .get("input")
                            .and_then(|x| x.as_str())
                            .unwrap_or("")
                            .to_lowercase();
                        let emb = if inp.contains("oauth")
                            || inp.contains("token")
                            || inp.contains("令牌")
                            || inp.contains("续期")
                        {
                            vec![0.98_f32, 0.05, 0.02, 0.01]
                        } else if inp.contains("sqlite")
                            || inp.contains("wal")
                            || inp.contains("数据库")
                        {
                            vec![0.02_f32, 0.99, 0.01, 0.01]
                        } else {
                            vec![0.01_f32, 0.02, 0.98, 0.05]
                        };
                        serde_json::json!({ "embeddings": [emb] }).to_string()
                    } else if path == "/api/chat" {
                        serde_json::json!({
                            "message": {
                                "role": "assistant",
                                "content": serde_json::json!({
                                    "summary": "Fixed OAuth token expiry refresh race with single-flight mutex",
                                    "decisions": ["Adopt single-flight mutex with 30s expiry skew"],
                                    "lessons": ["Never acquire token store lock twice inside 401 retry"],
                                    "tags": ["auth", "oauth", "concurrency"],
                                    "root_causes": ["Concurrent 401 responses triggered parallel refreshes"],
                                    "actions": ["Added RefreshGuard mutex"]
                                }).to_string()
                            }
                        })
                        .to_string()
                    } else {
                        "{}".to_string()
                    };

                    let resp = format!(
                        "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                        resp_json.len(),
                        resp_json
                    );
                    let _ = stream.write_all(resp.as_bytes());
                }
                Err(ref e) if e.kind() == std::io::ErrorKind::WouldBlock => {
                    thread::sleep(std::time::Duration::from_millis(5));
                }
                Err(_) => break,
            }
        }
    });

    (format!("http://{addr}"), captured, stop)
}

#[test]
fn test_ollama_cross_lingual_semantic_recall_redaction_and_distillation() {
    let _guard = ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let old_home = std::env::var("HOME").ok();
    let home = temp_home("ollama");
    std::env::set_var("HOME", &home);

    let (base_url, captured, stop) = spawn_mock_ai_server();
    let cfg = AgxConfig {
        embedding: EmbeddingConfig {
            mode: "ollama".into(),
            endpoint: format!("{base_url}/api/embed"),
            model: "bge-m3".into(),
            api_key_env: String::new(),
            timeout_secs: 5,
        },
        distiller: DistillerConfig {
            mode: "ollama".into(),
            endpoint: format!("{base_url}/api/chat"),
            model: "qwen2.5:7b".into(),
            api_key_env: String::new(),
            timeout_secs: 5,
        },
        ..Default::default()
    };
    save_config(&cfg).unwrap();

    // 1. Index a Chinese session (with a leaked secret) and a SQLite session
    let idx = SearchIndex::open_default().unwrap();
    idx.upsert_doc(&IndexableDoc {
        session_key: "claude-code:zh-auth-1".into(),
        id: "zh-auth-1".into(),
        agent: "claude-code".into(),
        host: "mac".into(),
        cwd: "/workspace/api".into(),
        updated_at: "2026-12-17T08:00:00Z".into(),
        title: "修复令牌过期自动续期竞态".into(),
        summary: "使用单飞互斥锁解决并发续期问题 ghp_1234567890abcdefghij1234567890".into(),
        ..Default::default()
    })
    .unwrap();
    idx.upsert_doc(&IndexableDoc {
        session_key: "codex:db-wal-2".into(),
        id: "db-wal-2".into(),
        agent: "codex".into(),
        host: "mac".into(),
        cwd: "/workspace/db".into(),
        updated_at: "2026-12-17T07:00:00Z".into(),
        title: "SQLite WAL checkpoint lock".into(),
        summary: "Tune busy_timeout for WAL mode".into(),
        ..Default::default()
    })
    .unwrap();

    // Query in ENGLISH -> must semantically recall the CHINESE session as #1!
    let hits = idx
        .search(
            "OAuth token refresh race",
            SearchMode::Semantic,
            &SearchFilter::default(),
            5,
        )
        .unwrap();
    assert!(!hits.is_empty());
    assert_eq!(
        hits[0].id, "zh-auth-1",
        "expected cross-lingual recall of zh-auth-1, got {:?}",
        hits
    );
    assert!(hits[0].semantic_score.unwrap_or(0.0) > 0.95);

    // 2. Test Ollama LLM distillation
    let sess = Session {
        id: "zh-auth-1".into(),
        agent: "claude-code".into(),
        host: "mac".into(),
        is_remote: false,
        shared: false,
        sync_state: SyncState::Local,
        raw_title: "修复令牌过期自动续期竞态".into(),
        summary: String::new(),
        tags: vec![],
        favorite: false,
        cwd: "/workspace/api".into(),
        status: "saved".into(),
        model: "claude-sonnet-4".into(),
        updated_at: "2026-12-17T08:00:00Z".into(),
        mtime: 1.0,
        messages_path: None,
        touched_files: vec![],
        used_tools: vec![],
        env_fingerprint: None,
        lineage: None,
    };
    let msgs = vec![NormalizedMessage {
        role: "user".into(),
        mode: None,
        text: "请帮我修复令牌过期自动续期竞态，临时 token ghp_1234567890abcdefghij1234567890"
            .into(),
        tools: vec![],
    }];
    let out = distill_session(&cfg, &sess, &msgs);
    assert!(out.summary.contains("single-flight mutex"));
    assert_eq!(
        out.decisions,
        vec!["Adopt single-flight mutex with 30s expiry skew"]
    );
    assert_eq!(
        out.lessons,
        vec!["Never acquire token store lock twice inside 401 retry"]
    );

    // Verify ZERO raw secrets ever reached the mock HTTP embedding or LLM endpoints!
    let reqs = captured.lock().unwrap();
    assert!(reqs.len() >= 4);
    for r in reqs.iter() {
        assert!(
            !r.contains("ghp_1234567890"),
            "raw secret leaked to HTTP endpoint: {r}"
        );
    }

    // 3. Graceful offline fallback when endpoint is unreachable
    let broken_cfg = AgxConfig {
        embedding: EmbeddingConfig {
            mode: "ollama".into(),
            endpoint: "http://127.0.0.1:1/api/embed".into(),
            model: "bge-m3".into(),
            api_key_env: String::new(),
            timeout_secs: 1,
        },
        distiller: DistillerConfig {
            mode: "ollama".into(),
            endpoint: "http://127.0.0.1:1/api/chat".into(),
            model: "qwen2.5:7b".into(),
            api_key_env: String::new(),
            timeout_secs: 1,
        },
        ..Default::default()
    };
    save_config(&broken_cfg).unwrap();
    let fallback_out = distill_session(&broken_cfg, &sess, &msgs);
    assert!(!fallback_out.summary.is_empty());
    let fallback_hits = idx
        .search(
            "SQLite WAL",
            SearchMode::Hybrid,
            &SearchFilter::default(),
            5,
        )
        .unwrap();
    assert!(!fallback_hits.is_empty());

    stop.store(true, Ordering::Relaxed);
    match old_home {
        Some(h) => std::env::set_var("HOME", h),
        None => std::env::remove_var("HOME"),
    }
    let _ = fs::remove_dir_all(&home);
}

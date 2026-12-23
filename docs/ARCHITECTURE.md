# `agx` Architecture Specification

## 1. Core Design Invariants
1. **Strictly Read-Only on Native Agent Session Histories & Databases**: `agx` NEVER creates, mutates, or deletes native session histories or databases under `~/.claude`, `~/.codex`, `~/.cline`, `~/.kiro`, `~/.gemini`, `~/.hermes`, `~/.local/share/opencode`, or any declarative/plugin adapter discovery root. All `agx` state (`config.json`, `summaries.json`, `index.db`, `forks/`, `adapters/`, `hook-queue/`, `distilled/`, `handoffs/`, `sync-repo/`, `s3-cache/`) lives exclusively under `~/.agx/`. Native agent config or skill directories are ONLY written when you explicitly run `agx init` (wiring MCP/hooks with `.agx.bak` backups) or `agx skills install` (explicitly copying a skill).
2. **Offline-First & Zero-Network Default**: Full-text BM25 + semantic indexing/search, knowledge distillation, lifecycle hook processing, fork/diff, and the local MCP server operate with zero network calls by default. Outbound network calls occur only when you explicitly configure non-offline `distiller.mode` (`openai` / `ollama` / `http`), non-offline `embedding.mode` (`openai` / `ollama`), or invoke `s3`/`git` sync commands.
3. **Single Self-Contained Binary**: Pure Rust (`ratatui` + `crossterm` + `rusqlite` bundled with FTS5 + `chacha20poly1305` + `argon2`), with no Node/Python/database runtime required (the optional `git` sync backend shells out to the local `git` CLI).
4. **Cross-Machine & Cross-Agent First**: Every session is normalized into an agent-agnostic `Session` + `NormalizedMessage` model backed by the Open Agent Session JSON Schema v1 (`docs/schemas/agent-session.v1.schema.json`).

---

## 2. Subsystem Architecture

### 2.1 Pluggable Adapter Registry (`src/adapters/`)
- **Built-in Adapters (9)**: `claude-code`, `codex`, `opencode`, `reasonix`, `hermes`, `antigravity`, `cline`, `kiro`, `gemini`.
- **Declarative & Plugin Adapters (`~/.agx/adapters/*.toml`)**:
  - `kind = "declarative"`: supports `json_array`, `json_object`, `jsonl`, `markdown`, and strictly read-only `sqlite` (`SQLITE_OPEN_READ_ONLY`) using JSON Pointers and SQL queries. Reference specs live in `docs/adapters/{cursor,windsurf,aider,opencode}.toml`.
  - `kind = "plugin"`: invokes `<command> discover` and `<command> parse <messages_path>` over stdout JSON.
- **In-Memory E2EE Parsing**: When `messages_path` ends with `.agxenc` or `status == "locked"`, `parse_messages_for_session` decrypts via `sync::decrypt_session_payload` and parses via `parse_messages_from_bytes` strictly in memory without writing plaintext to disk.

### 2.2 Local MCP Server (`src/mcp.rs`)
- Transport: newline-delimited JSON-RPC 2.0 over `stdin`/`stdout` (diagnostics on `stderr` only).
- Methods: `initialize` (`2024-11-05` / `2025-03-26`), `notifications/initialized`, `ping`, `tools/list`, `tools/call`.
- Tools:
  - `search_sessions`: offline hybrid BM25 + semantic query over local, remote, and forked sessions (`--workspace` default `cwd` filter).
  - `get_handoff`: renders `EnvDiff`, distilled decisions/lessons, and turn-scoped conversation tail (writes `~/.agx/handoffs/` only when `write_files: true`).
  - `read_transcript_range`: 1-based inclusive `[start_turn, end_turn]` slice with optional Pre-Push secret redaction and `max_chars_per_turn` truncation.
  - `list_branches`: lists forked branches under `~/.agx/forks/`.
  - `list_skills` / `get_skill`: lists and reads redacted skills, rules, and roles across the hub and workspace.
  - `save_memory`: saves redacted summaries, decisions, lessons, and tags into `~/.agx/summaries.json`.

### 2.3 Lifecycle Hooks & Offline Auto-Distillation (`src/hooks.rs`, `src/distill.rs`)
- CLI entrypoints for Claude Code (`Stop`/`SessionEnd`), Cline (`TaskComplete`), and Codex (`stop`/`notify`), plus `agx hook snippet <agent>` and `agx hook status`.
- Incoming hook payloads are normalized and atomically queued under `~/.agx/hook-queue/`. A detached `agx hook worker run` drains the queue under a portable `.worker.lock` with stale-lock recovery and post-unlock lost-wakeup re-check.
- `distill_session_offline` extracts concise summaries, architectural `decisions`, root-cause/resolution `lessons`, and domain tags, updating `~/.agx/summaries.json` (under `~/.agx/summaries.lock`) and `~/.agx/index.db`. Rule-based auto-sync evaluates `AutoSyncRules` (`min_turns`, `agents`, `cwd_prefixes`, `require_tag`, `auto_share_on_match`).

### 2.4 Git-like Session Fork, Diff & Time-Travel (`src/fork.rs`)
- Forks are stored under `~/.agx/forks/<root_session_id>__<branch_name>/` (`branch.json` + `messages.json`) with full `Lineage { root_session_id, origin_host, origin_agent, branch, parent, fork_turn }`.
- `diff_refs` compares branches, sessions, or `<ref>@<turn>` time-travel slices across common prefix turns, divergent turns, decisions, lessons, touched files, used tools, and `EnvDiff`.

### 2.5 Offline Hybrid Search & Knowledge Distillation (`src/index.rs`, `src/distill.rs`)
- `~/.agx/index.db` stores `sessions_meta`, SQLite FTS5 (`sessions_fts` with `porter unicode61` and `bm25()`), and `session_vectors` (256-dim L2-normalized signed-hash embeddings combining unigrams, stems, word bigrams, char 3/4-grams, and domain concepts).
- Hybrid mode fuses BM25 and semantic cosine ranks via Reciprocal Rank Fusion (`1/(60+r_b) + 1/(60+r_s) + 0.15*cos`).
- `agx distill` synthesizes multi-session hits into YAML-safe `SKILL.md` or structured `RUNBOOK.md` under `~/.agx/distilled/`.

### 2.6 Sync Model, Turn-Range Trimming & Client-Side E2EE (`src/sync.rs`, `src/crypto.rs`)
```text
<sync_root>/hosts/<host_id>/sessions/<agent>__<sid>/
├── meta.json              # Plaintext metadata OR { encrypted: true, encrypted_meta: EncryptedEnvelope }
└── messages.*             # messages.jsonl | messages.json | messages.canonical.json | messages.agxenc
```
1. **Turn-Range Trimming**: `agx share <id> --turns S..E` slices `[S..=E]` and emits `CanonicalMessagesEnvelope` (`messages.canonical.json`), strictly excluding turns outside the range.
2. **Pre-Push Secret Redaction**: runs on *all* backends (`git`, `local`, `s3`) before encryption or write.
3. **Client-Side E2EE**: when enabled, derives a 256-bit key via Argon2id (`m=19456, t=2, p=1`, cached in memory by `(salt, sha256(passphrase))`) and encrypts both transcript and sensitive metadata with XChaCha20-Poly1305 AEAD bound to `aad = "agx:v1:<host>:<agent>:<sid>"`.

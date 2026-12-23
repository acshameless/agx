# `agx`

> **Local-first TUI, MCP memory server, and cross-agent context engine** for AI coding agents — search, distill, fork, encrypt, sync, and hand off engineering context **across machines and across agents**.
>
> [English](README.md) | [简体中文](README.zh-CN.md) | [Architecture](docs/ARCHITECTURE.md) | [Add an Adapter](docs/ADAPTER_GUIDE.md) | [Session Schema v1](docs/schemas/agent-session.v1.schema.json)

[![Rust](https://img.shields.io/badge/Rust-Ratatui-orange?logo=rust)](https://ratatui.rs/)
[![License: MIT](https://img.shields.io/badge/License-MIT-cyan.svg)](LICENSE)

---

## Why `agx`?

Every CLI coding agent (**Claude Code**, **OpenAI Codex CLI**, **Cline**, **Kiro**, **Gemini CLI**, **Cursor**, **Windsurf**, **Aider**, **OpenCode**, …) stores history in its own silo, with the exact same universal pain points:
1. **Misleading titles**: native history truncates your first prompt (`"hi"`, `"fix this error"`), making sessions indistinguishable days later.
2. **Lost directories**: remembering which `cwd` each session ran in turns resuming work into archaeology.
3. **Siloed across machines & agents**: moving a debugging session from **Claude Code on Linux** to **Codex or Cline on Windows** means losing context—or triggering path/MCP hallucinations if you copy raw logs blindly.

`agx` solves all three with a **single self-contained Rust binary**, an **offline-first** architecture, and a **strictly read-only** guarantee on your native agent session histories & databases (`~/.claude`, `~/.codex`, `~/.cline`, `~/.kiro`, `~/.gemini`, etc.; native config or skill directories are only written when you explicitly run `agx init`—with `.agx.bak` backups—or `agx skills install`).

---

## Core Capabilities

- **Broad, Continuously Expanding Multi-Agent Compatibility**:
  - Built-in read-only adapters for **Claude Code**, **Codex CLI**, **OpenCode** (SQLite + JSON), **Reasonix**, **Hermes Agent**, **Antigravity**, **Cline**, **Kiro**, and **Gemini CLI**, with ongoing expansion across all mainstream coding agents.
  - **Declarative & Plugin External Adapters** (`~/.agx/adapters/*.toml`): integrate **Cursor**, **Windsurf**, **Aider**, or custom tools via TOML specs (`json_array`, `json_object`, `jsonl`, `markdown`, read-only `sqlite`) or external plugin commands—reference templates in `docs/adapters/`.
  - **One-Command Ecosystem Setup (`agx init`)**: auto-detects installed agents (Claude Code, Codex, Cline, Kiro, Gemini CLI, Antigravity, OpenCode, Reasonix, Hermes, Cursor, Windsurf) and non-destructively wires `agx mcp` + lifecycle hooks with `.agx.bak` backups.
- **Dual Hero Entry (Human TUI + Agent MCP)**:
  - **Interactive TUI (`agx`)**: 3-tab workbench (`Context` / `Branches` / `Workspaces`), wide split-pane inspector with **per-turn conversation summary lists**, **Decisions & Lessons**, `Ctrl+K` Command Palette, `Ctrl+F` hybrid search overlay, and Handoff Pre-flight (`H`).
  - **Local MCP Server (`agx mcp`)**: exposes 7 tools over JSON-RPC 2.0 stdio — `search_sessions`, `get_handoff`, `read_transcript_range` (redacted by default), `list_branches`, `list_skills`, `get_skill`, and `save_memory` — so any agent can autonomously recall or save shared hub context.
- **Model-Driven Auto-Distillation & Per-Turn Summaries (`agx hook`, `agx config --distiller-preset`)**:
  - Works 100% offline out of the box, and recommends configuring a fast local (Ollama) or cloud (`deepseek-chat` / OpenAI-compatible) model via `agx config --distiller-preset deepseek|ollama|openai` for high-quality **per-turn summary lists**, **Decisions**, **Lessons**, and reusable **`SKILL.md` / `RUNBOOK.md`** playbooks.
  - Every outbound LLM/embedding call is redacted first and gracefully falls back to offline mode when unreachable.
- **Git-like Session Fork, Diff & Time-Travel (`agx fork`, `agx diff`, `agx branches`, `agx checkout`)**:
  - Fork any session or branch from turn `N` into isolated branches under `~/.agx/forks/`—native agent directories remain strictly read-only.
  - Compare divergent turns, decisions, lessons, touched files, tools, and `EnvDiff` across branches or `@turn` time-travel slices (`agx diff left@2 right`).
- **Completely Offline Hybrid Search & Knowledge Distillation (`agx index`, `agx search`, `agx distill`)**:
  - Local SQLite FTS5 (`bm25()`) + deterministic 256-dim signed-hash semantic embeddings combined via Reciprocal Rank Fusion (`hybrid` | `bm25` | `semantic`) in `~/.agx/index.db`.
  - Distill multiple troubleshooting sessions into reusable **`SKILL.md`** files or operational **`RUNBOOK.md`** guides under `~/.agx/distilled/`.
- **End-to-End Zero-Knowledge Encryption & Turn-Trimmed Sharing**:
  - **Turn-Trimmed Sharing**: share only selected excerpts (`agx share <id> --turns 3..7`) via canonical messages.
  - **Pre-Push Secret Redaction**: strips API keys, GitHub/AWS/GCP tokens, PEM keys, and large base64 blobs on *every* sync backend (`local`, `s3`, `git`) before encryption or upload.
  - **Client-Side E2EE (opt-in)**: when enabled (`agx config --e2ee true`), XChaCha20-Poly1305 AEAD + Argon2id KDF encrypts both transcripts (`messages.agxenc`) and metadata (`encrypted_meta` in `meta.json`) with payload-hash & monotonic revision rollback protection, keeping zero plaintext at rest in remote/sync storage.
- **Refined Ratatui TUI**:
  - Vim navigation (`j/k/g/G`), live `/` filter, `:` command bar (`:search`, `:branches`, `:fork`, `:pull`, `:push`), directory drill-down (`p`), `[LOCKED]` indicator for locked E2EE sessions, Describe view (`d`) with Decisions/Lessons, and Handoff Pre-flight (`H`).

---

## Quick Start

```bash
# Install from source (Rust 1.88+)
cargo install --path .

# 1. Auto-detect installed agents & wire MCP + hooks (non-destructive, creates .agx.bak)
agx init

# 2. (Recommended) Enable fast model distillation for per-turn summaries, Decisions & Lessons
agx config --distiller-preset deepseek   # uses $DEEPSEEK_API_KEY + deepseek-chat
# or local Ollama: agx config --distiller-preset ollama

# 3. Launch agx TUI across all local & synced coding agents
agx

# Offline hybrid search & knowledge distillation
agx index
agx search "oauth refresh" --mode hybrid
agx distill "oauth refresh" --format skill --name oauth-debug

# Git-like session fork, diff & checkout
agx fork <session_id> --from-turn 4 --name alt-fix --to codex --handoff
agx branches
agx diff <session_id>@4 alt-fix
agx checkout alt-fix --to codex --copy

# Local MCP Server (stdio JSON-RPC 2.0)
agx mcp --workspace /path/to/repo

# Lifecycle hooks (print read-only config snippet or check queue status)
agx hook snippet claude-code
agx hook status

# Turn-trimmed sharing + client-side E2EE
agx config --e2ee true --passphrase-env AGX_E2EE_PASSPHRASE
agx share <session_id> --turns 2..8 --push

# Export schema-validated canonical JSON
agx schema
agx export <session_id> --turns 1..5 --format canonical
```

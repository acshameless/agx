# `agx` — Agent Session eXchange

> **k9s-style terminal UI** for discovering, summarizing, sharing, and handing off AI coding agent sessions **across machines and across agents**.
>
> [English](README.md) | [简体中文](README.zh-CN.md) | [Architecture](docs/ARCHITECTURE.md) | [Add an Adapter](docs/ADAPTER_GUIDE.md)

[![Rust](https://img.shields.io/badge/Rust-Ratatui-orange?logo=rust)](https://ratatui.rs/)
[![License: MIT](https://img.shields.io/badge/License-MIT-cyan.svg)](LICENSE)

---

## Why `agx`?

Every CLI coding agent (**Claude Code**, **OpenAI Codex CLI**, **Cline**, **Kiro**, **Gemini CLI**, …) stores history in its own silo, with the exact same universal pain points:
1. **Misleading titles**: native history truncates your first prompt (`"hi"`, `"fix this error"`), making sessions indistinguishable days later.
2. **Lost directories**: remembering which `cwd` each session ran in turns resuming work into archaeology.
3. **Siloed across machines & agents**: moving a debugging session from **Claude Code on Linux** to **Codex or Cline on Windows** means losing context—or triggering path/MCP hallucinations if you copy raw logs blindly.

`agx` solves all three with a **single static Rust binary** and a **strictly read-only** guarantee on your native agent directories.

---

## Core Capabilities

- **Unified Multi-Agent Discovery**: Built-in read-only adapters for **Claude Code**, **Codex CLI**, **Cline CLI**, **Kiro**, and **Gemini CLI** (extensible via one `AgentAdapter` Rust trait).
- **k9s-Style Ratatui TUI**: Instant startup, Vim navigation (`j/k/g/G`), live `/` filter, `:` command bar, directory drill-down, bottom preview drawer, and full-screen Describe view.
- **Pluggable Opt-In Sync (`local` folder, `s3` / R2 object storage, & `git` cloud)**:
  - **Local / Cloud-Drive Folder (`--local-dir`)**: sync directly via iCloud Drive, Dropbox, OneDrive, Syncthing, NAS/SMB, or any local directory using atomic writes under `hosts/<host_id>/`.
  - **Object Storage (`--s3-bucket`, AWS S3 / Cloudflare R2 / MinIO / B2 / OSS)**: lightweight built-in AWS Signature V4 (`AWS4-HMAC-SHA256`) client — zero `aws` CLI dependency, offline local cache (`~/.agx/s3-cache`), and `AWS_ACCESS_KEY_ID` / `AWS_SECRET_ACCESS_KEY` env-var support.
  - **Git Cloud Repo (`--repo`, GitHub/GitLab/Gitea)**: layered `.gitignore` tracks **only explicitly shared sessions** (never source code or private sessions), with **one permanent branch per host** (`host/<host_id>`, never deleted) merged `--no-ff` into `main`.
  - **Pre-Push Secret Redaction**: runs on *every* sync backend (`local`, `s3`, and `git`), stripping API keys, GitHub/AWS/GCP tokens, PEM keys, and giant tool blobs before writing—never touching original local files.
- **Cross-Machine & Cross-Agent Handoff**:
  - Computes a privacy-safe **4-dimension `EnvDiff`** (`OS/Shell`, `Git Repo/Branch/Dirty`, `MCP Servers`, `Skills/Rules/Workflows`).
  - Renders an indexed read-only `transcript.md` + concise `handoff.md` with grounding rules and optional **`PreHandoff` compatibility hooks**.
  - Hands off seamlessly from any source agent to any target agent (`agx handoff <id> --to codex`).

---

## Architecture Overview

```mermaid
flowchart TB
    subgraph Agents["Native Agent Storage (Strictly Read-Only)"]
        A1["Claude Code<br/>~/.claude/projects"]
        A2["Codex CLI<br/>~/.codex/sessions"]
        A3["Cline CLI<br/>~/.cline/data/sessions"]
        A4["Kiro / Gemini CLI"]
    end

    subgraph Core["agx Core Engine (Rust Single Binary)"]
        C1["AgentAdapter Registry<br/>Normalized Session & Message Model"]
        C2["Pre-Push Secret Redactor<br/>& 4-Dim EnvDiff Engine"]
        C3["Git Sync Engine<br/>Layered .gitignore · host/* Branches"]
        C4["Handoff Engine<br/>handoff.md + transcript.md + PreHandoff Hook"]
    end

    subgraph UX["k9s-Style Ratatui TUI & CLI"]
        U1["Sessions / Dirs / Preview / Handoff Pre-flight"]
        U2["Auto cd + Same-Agent Resume or Cross-Agent Handoff"]
    end

    A1 & A2 & A3 & A4 --> C1
    C1 --> C2 --> C3 --> U1
    C1 --> C4 --> U1 --> U2
```

---

## Quick Start

```bash
# Build from source (Rust 1.80+)
cargo build --release

# Launch k9s-style TUI across all local coding agents
agx

# List discovered sessions in plain text or JSON
agx find
agx find --json

# Option A: Sync via local / cloud-mounted folder (iCloud, Dropbox, OneDrive, Syncthing, NAS)
agx config --local-dir ~/Syncthing/agx-sync --host-name mac-studio

# Option B: Sync via Cloudflare R2 / AWS S3 / MinIO (credentials via AWS_ACCESS_KEY_ID & AWS_SECRET_ACCESS_KEY)
agx config --s3-bucket my-agx-sessions \
  --s3-endpoint https://<account_id>.r2.cloudflarestorage.com \
  --s3-region auto --s3-prefix agx --host-name mac-studio
# (For standard AWS S3, omit --s3-endpoint and set e.g. --s3-region us-east-1)

# Option C: Sync via private Git repository (GitHub / GitLab / Gitea)
agx config --repo git@github.com:<user>/<private-agx-sync>.git --host-name linux-dev-01

# Switch active backend anytime
agx config --backend s3      # or --backend local | --backend git

# Share a session & Pull / Push
agx share <session_id> --push
agx pull
agx push

# Cross-Agent Handoff (e.g. Claude Code -> Codex CLI)
agx handoff <session_id> --to codex --launch
```

---

## Roadmap

- **v0.1.0 (Scaffold & MVP)**: Core `AgentAdapter` trait, Claude Code / Codex / Cline / Kiro / Gemini adapters, Ratatui k9s TUI, Git per-host branch sync, Pre-Push redaction, Cross-Agent Handoff Pack.
- **v0.2.0**: Native `TaskComplete` / `Stop` Hook auto-summarization & auto-sync across Claude Code, Cline, and Codex.
- **v0.3.0**: Community adapter plugins & Homebrew / Winget / Cargo distribution.

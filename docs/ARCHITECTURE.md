# `agx` Architecture Specification

## 1. Core Design Invariants
1. **Strictly Read-Only on Native Agent Data**: `agx` NEVER mutates or deletes files under `~/.claude`, `~/.codex`, `~/.cline`, `~/.kiro`, or `~/.gemini`. All state (`config.json`, `summaries.json`, `sync-repo/`, `handoffs/`, `hooks/`) lives exclusively in `~/.agx/`.
2. **Single Static Binary**: Pure Rust (`ratatui` + `crossterm` + `rusqlite` bundled), zero runtime dependencies on Linux, macOS, and Windows.
3. **Cross-Machine & Cross-Agent First**: Every session is normalized into an agent-agnostic `Session` + `NormalizedMessage` model, enabling both same-agent resume and Cross-Agent Handoff.

## 2. GitHub Sync Model (Zero-Conflict Permanent Host Branches)
```text
~/.agx/sync-repo/
├── .gitattributes                         # *.json / *.md text eol=lf
├── .gitignore                             # /*, !/.gitignore, !/.gitattributes, !/hosts/ (excludes all source code)
└── hosts/
    ├── .gitignore                         # /*, !/.gitignore, !/*/
    └── <host_id>/                         # Single-writer partition owned exclusively by host/<host_id>
        ├── .gitignore                     # /*, !/.gitignore, !/host.json, !/sessions/
        ├── host.json
        └── sessions/
            ├── .gitignore                 # Opt-in allowlist: /*, !/.gitignore, !/<sid>/
            └── <sid>/
                ├── meta.json              # Summary, tags, agent, 4-dim EnvFingerprint (no secret values)
                ├── lineage.json           # Fork provenance (origin_host, origin_agent, root_session_id)
                └── <sid>.messages.json    # Redacted verbatim archive
```

- Each machine pushes to its permanent branch `origin/host/<host_id>` (retained forever) and performs a conflict-free `--no-ff` merge into `main`.

## 3. Hybrid Archive-Backed Cross-Agent Handoff
Instead of blindly importing raw JSON into another agent's internal database (which causes schema breakage, cache misses, and MCP/path hallucinations):
1. `agx` computes a deterministic 4-dimension `EnvDiff` (`[CRITICAL]`, `[WARN]`, `[INFO]`), explicitly flagging any MCP tool called in the source session that is missing on the target machine (`[USED_IN_SOURCE_BUT_MISSING_ON_B]`).
2. `agx` renders an indexed read-only `transcript.md` alongside a concise `handoff.md` under `~/.agx/handoffs/<sid>/`.
3. If `~/.agx/hooks/PreHandoff` (or `PreHandoff.ps1` on Windows) exists, `agx` invokes it with `{source_env, target_env, env_diff, session_meta}` to run custom compatibility adaptations before launching the target agent interactively.

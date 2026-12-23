# `agx`

> **多 Agent 开发者的本地上下文管理与跨工具记忆引擎**——不接管你的 Agent，不改写原生日志，让散落在所有主流 Coding Agent 与多台设备上的工程推理**人能秒查交接、Agent 能自主回忆、随时脱敏分享给朋友或团队**。
>
> [English](README.md) | [简体中文](README.zh-CN.md) | [官网](https://agx.shameless.top) | [架构设计](docs/ARCHITECTURE.md) | [适配器开发指南](docs/ADAPTER_GUIDE.md)

---

## 核心特性

- **全主流 Agent 持续兼容（严格只读原生目录）**：
  - 开箱内置只读适配器覆盖 **Claude Code、Codex CLI、OpenCode（SQLite + JSON）、Reasonix、Hermes Agent、Antigravity、Cline、Kiro、Gemini CLI**，并持续扩展覆盖全部主流 Coding Agent。
  - 支持 `~/.agx/adapters/*.toml` 声明式（JSON / JSONL / Markdown / 只读 SQLite）与 CLI 插件扩展，轻松接入 Cursor、Windsurf、Aider 或内部工具。
  - **`agx init` 一键全生态接入**：自动检测本机已装的主流 Agent（Claude Code、Codex、Cline、Kiro、Gemini、Antigravity、OpenCode、Reasonix、Hermes、Cursor、Windsurf），先做 `.agx.bak` 备份并保留 `0600` 权限，无损注册 `agx mcp` 与生命周期钩子。
- **双第一入口：人主动操作（TUI）+ Agent 自主调用（MCP）**：
  - **高质感 TUI（`agx`）**：`Context` / `Branches` / `Workspaces` 三视图切换、宽屏右侧实时展示**逐轮对话摘要列表（Turn-by-Turn Summary List）**与 **Decisions / Lessons**、`Ctrl+K` 模糊命令面板、`Ctrl+F` 混合检索浮层与 `H` 跨 Agent 交接预览。
  - **本地 MCP Server（`agx mcp`）**：通过标准 JSON-RPC 2.0 stdio 暴露 7 个工具：`search_sessions`、`get_handoff`、`read_transcript_range`（默认脱敏）、`list_branches`、`list_skills`、`get_skill` 与 `save_memory`，让任意 Agent 自主跨工具精准回忆与沉淀共享上下文。
- **模型驱动的王牌自动蒸馏 + 逐轮摘要列表**：
  - 开箱即用纯离线兜底；默认推荐通过 `agx config --distiller-preset deepseek`（使用 `deepseek-chat`）或 `agx config --distiller-preset ollama`（本地 Ollama）配置高速模型，每次任务结束自动提取高质量**逐轮对话摘要列表**、`Decisions`、`Lessons`，并支持一键蒸馏可复用的 `SKILL.md` / `RUNBOOK.md`。
  - 所有出站 LLM / 向量请求均先强制脱敏，网络异常自动静默回退离线引擎。
- **个人多机同步 × 朋友/团队轻分享**：
  - **三端自选存储**：本地/网盘/Syncthing 目录（`--local-dir`）、S3 / Cloudflare R2 / MinIO / OSS / COS（纯 Rust SigV4，`--s3-bucket`）、Git 私有仓（每主机永久分支，`--repo`）。
  - **隐私与零知识加密**：默认 Opt-in 显式共享、全链路 Pre-Push 自动脱敏（正文 + `meta.json` + `SKILL.md` + `agx pr`）、支持 `--turns S..E` 按轮次裁剪分享、支持客户端 E2EE（XChaCha20-Poly1305 + Argon2id + AAD 域分离校验）。
  - **跨机/跨 Agent Handoff 与 PR 思维链附件**：四维 `EnvDiff` 防环境幻觉、`PreHandoff` 钩子、行号索引只读 `transcript.md`、`agx pr <id> --turns S..E` 一键生成脱敏 PR 推理附件，以及 `~/.agx/forks/` 隔离分支 `fork` / `diff`。

---

## 快速开始

```bash
# 从源码编译并安装到 PATH（Rust 1.88+）
cargo install --path .

# 1. 自动检测本机已装 Agent，一键无损接入 MCP 与生命周期钩子（写前生成 .agx.bak 备份）
agx init

# 2. 推荐：一键配置高速模型，解锁逐轮摘要列表与高质量自动蒸馏
agx config --distiller-preset deepseek   # 使用 $DEEPSEEK_API_KEY + deepseek-chat
# 或本地 Ollama：agx config --distiller-preset ollama

# 3. 启动交互式 TUI，跨所有 Agent 统一浏览、检索与交接
agx

# 4. 混合检索、跨 Agent 交接、PR 附件与知识蒸馏
agx search "retry backoff" --mode hybrid
agx handoff <session_id> --to codex --launch
agx pr <session_id> --turns 2..8 --copy
agx distill --sessions <id1>,<id2> --format skill --output ./SKILL.md

# 5. 个人多机同步 / 脱敏分享给朋友（Local / S3 & R2 / Git + 可选 E2EE）
agx config --e2ee true --passphrase-env AGX_E2EE_PASSPHRASE
agx share <session_id> --turns 3..10 --push
agx pull
```

# `agx`

> **面向 AI 编程时代的本地优先 TUI、MCP 记忆引擎与跨 Agent 上下文总线**：统一检索、蒸馏、分叉、零知识加密同步并安全交接 **Claude Code / OpenAI Codex / Cline / Kiro / Gemini CLI** 等主流 Coding Agent 的工程上下文与推理资产。
>
> [English](README.md) | [简体中文](README.zh-CN.md) | [架构设计](docs/ARCHITECTURE.md) | [适配器开发指南](docs/ADAPTER_GUIDE.md)

---

## 解决什么问题？

日常高频使用多个 CLI Coding Agent 时，大家都会遇到完全相同的三大痛点：
1. **标题严重误导**：原生历史只截首句（`"hi"` / `"帮我看下报错"`），过两天根本分不清每条会话干了什么。
2. **路径记忆负担**：几十条会话散落在不同项目目录，每次恢复都要「找目录 → `cd` → 查 ID」。
3. **跨机与跨 Agent 断层**：在 Linux 上用 **Claude Code** 排障到一半，换到 Windows 上想用 **Codex** 或 **Cline** 接着干，直接拷贝原始日志会引发严重的路径与 MCP 幻觉。

`agx` 用一个**零运行时依赖的 Rust 单文件二进制**彻底解决以上问题，并对各 Agent 原生目录保持**严格只读保护**。

---

## 核心特性

- **多 Agent 统一纳管**：内置 **Claude Code**、**Codex CLI**、**Cline CLI**、**Kiro**、**Gemini CLI** 适配器，只需实现一个 `AgentAdapter` Trait 即可扩展新 Agent。
- **高质感 Ratatui TUI**：毫秒级启动、Vim 导航、`/` 实时过滤、`:` 命令栏、按目录钻取、实时预览抽屉（含 Decisions / Lessons）与 `Handoff Pre-flight` 视图。
- **可插拔显式共享同步（本地目录 + S3/R2 对象存储 + Git 云端，零冲突）**：
  - **本地/网盘挂载目录同步 (`--local-dir`)**：直接支持 iCloud Drive、Dropbox、OneDrive、Syncthing、NAS/SMB 或任意本地目录，按 `hosts/<host_id>/` 隔离并原子写入，天然无冲突；
  - **S3 / Cloudflare R2 对象存储 (`--s3-bucket`)**：内置纯 Rust AWS SigV4 (`AWS4-HMAC-SHA256`) 客户端，零外部依赖，直接支持 **AWS S3、Cloudflare R2、MinIO、Backblaze B2、阿里云 OSS、腾讯云 COS** 等 S3 兼容存储，配合 `~/.agx/s3-cache` 本地缓存实现毫秒级离线浏览；
  - **Git 云端仓库同步 (`--repo`，GitHub/GitLab/Gitea)**：分层 `.gitignore` 白名单仅同步显式共享会话，绝不混入业务源码或私密会话；**每主机一个永久分支 (`host/<host_id>`)** 永不删除，推送时 `--no-ff` 无冲突合并入 `main`；
  - **全后端 Pre-Push 密钥脱敏**：无论推送到本地目录、S3/R2 还是 Git 仓库，都会先对副本自动脱敏 API Key / GitHub Token / PEM 私钥，绝不修改原件。
- **跨机器 & 跨 Agent Handoff**：
  - 自动生成四维隐私安全 **`EnvDiff`**（系统/Shell、Git 仓库/分支/脏文件、缺失且曾调用的 MCP、Skills/Rules/Workflows）；
  - 落盘结构化 `handoff.md` + 行号索引只读归档 `transcript.md`，支持自定义 **`PreHandoff` 兼容性预适配 Hook**，一键从任意源 Agent 交接给任意目标 Agent（如 `agx handoff <id> --to codex`）。

---

## 快速开始

```bash
# 从源码编译（Rust 1.80+）
cargo build --release

# 启动 agx 多 Agent TUI
agx

# 纯文本或 JSON 列出所有已发现会话
agx find
agx find --json

# 方案 A：本地/网盘目录同步（iCloud / Dropbox / OneDrive / Syncthing / NAS）
agx config --local-dir ~/Syncthing/agx-sync --host-name mac-studio

# 方案 B：Cloudflare R2 / AWS S3 / MinIO 对象存储（密钥推荐通过 AWS_ACCESS_KEY_ID / AWS_SECRET_ACCESS_KEY 传入）
agx config --s3-bucket my-agx-sessions \
  --s3-endpoint https://<account_id>.r2.cloudflarestorage.com \
  --s3-region auto --s3-prefix agx --host-name mac-studio
# （标准 AWS S3 可省略 --s3-endpoint，仅指定 --s3-region us-east-1 等区域）

# 方案 C：Git 云端仓库同步（GitHub / GitLab / Gitea）
agx config --repo git@github.com:<user>/<private-agx-sync>.git --host-name linux-dev-01

# 随时在已配置的后端之间切换
agx config --backend s3      # 或 --backend local | --backend git

# 共享会话并拉取 / 推送
agx share <session_id> --push
agx pull
agx push

# 跨 Agent 交接（例如 Claude Code -> Codex）
agx handoff <session_id> --to codex --launch
```

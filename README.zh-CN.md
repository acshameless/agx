# `agx` — Agent Session eXchange（跨 Agent / 跨机器会话交接台）

> **k9s 风格的 Rust 终端 UI**：统一发现、智能摘要、安全共享并无缝交接 **Claude Code / OpenAI Codex / Cline / Kiro / Gemini CLI** 等主流 Coding Agent 的历史会话。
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
- **k9s 风格 Ratatui 终端界面**：毫秒级启动、Vim 导航、`/` 实时过滤、`:` 命令栏、按目录钻取、实时预览抽屉与 `Handoff Pre-flight` 视图。
- **GitHub 显式共享同步（零冲突）**：
  - 分层 `.gitignore` 白名单：只同步显式标记为共享的会话，绝不混入业务源码或私密会话；
  - **每主机一个永久分支 (`host/<host_id>`)**：永不删除，推送时 `--no-ff` 无冲突合并入 `main`；
  - **Pre-Push 密钥脱敏**：推送副本自动替换 API Key / GitHub Token / PEM 私钥，绝不修改原件。
- **跨机器 & 跨 Agent Handoff**：
  - 自动生成四维隐私安全 **`EnvDiff`**（系统/Shell、Git 仓库/分支/脏文件、缺失且曾调用的 MCP、Skills/Rules/Workflows）；
  - 落盘结构化 `handoff.md` + 行号索引只读归档 `transcript.md`，支持自定义 **`PreHandoff` 兼容性预适配 Hook**，一键从任意源 Agent 交接给任意目标 Agent（如 `agx handoff <id> --to codex`）。

---

## 快速开始

```bash
# 从源码编译（Rust 1.80+）
cargo build --release

# 启动 k9s 风格多 Agent TUI
agx

# 纯文本列出所有已发现会话
agx find --list

# 配置私有 GitHub 同步仓与本机名
agx config set repo git@github.com:<user>/<private-agx-sync>.git
agx config set host-name linux-dev-01

# 拉取 / 推送共享会话
agx pull
agx push

# 跨 Agent 交接（例如 Claude Code -> Codex）
agx handoff <session_id> --to codex
```

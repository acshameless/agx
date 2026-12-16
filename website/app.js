const COPY = {
  zh: {
    navScenarios: "核心场景",
    navWorkflow: "核心能力",
    navStorage: "存储与加密",
    navInstall: "安装",
    navSpec: "开放规范",
    heroTitle: "Git 统一了代码，MCP 统一了工具，agx 统一推理上下文",
    heroCopy: "面向多 Agent 编程时代的共享上下文总线。单一 Rust 静态二进制，在 Claude Code、Codex、Cline、Kiro 与 Gemini CLI 之间检索、蒸馏、分叉、加密并流转你的工程推理资产。",
    heroCta: "开始使用 agx",
    prismHeading: "五种 Agent，一条共享大脑总线",
    prismDesc: "今天 agx 帮你管好、传好每一次 AI 编程推理；明天它是你所有 Coding Agent 背后的通用上下文交换层。",
    scHeading: "从翻找历史，到让上下文自由流转",
    scDesc: "真正高价值的不是聊天记录本身，而是推理脉络在不同设备、不同模型与团队成员之间的无缝接力。",
    sc1Title: "跨设备无感接力",
    sc1Body: "白天在公司 Linux 用 Claude Code 排查 K8s 网络问题，回家打开 MacBook 或 Windows，一键 Handoff 自动匹配本地代码仓并列出环境差异，无缝接着干。",
    sc2Title: "跨 Agent 接力棒与模型套利",
    sc2Body: "用 Claude Code 定位根因，配额告急或进入大批量重构时按 Tab 切给 Codex 写代码，再交由 Gemini CLI 或 Kiro 做长上下文全仓 Review，打破单厂商锁定。",
    sc3Title: "团队级活的排障剧本",
    sc3Body: "将棘手生产事故的排查过程脱敏后共享到团队 R2 / S3 或私有 Git，值班同事拉取后带着 EnvDiff 直接在自己机器复现与修复，不再重头踩坑。",
    sc4Title: "代码评审的思维链附件",
    sc4Body: "提交 PR 时附带按轮次裁剪的推理归档，Reviewer 不只看冷冰冰的 git diff，更能一眼看清为什么放弃方案 A 以及边界条件是如何验证的。",
    sc5Title: "跨项目工程记忆回溯",
    sc5Body: "半年后遇到似曾相识的 SQLite WAL 锁冲突或 OAuth 竞态，离线混合检索秒级找回当时的完整推理与解法，一键蒸馏为团队 SKILL.md。",
    sc6Title: "Agent 自主跨工具回忆",
    sc6Body: "将 agx 注册为本地 MCP Server，在 Codex 里直接询问昨天在 Claude Code 定下的接口方案，Agent 按需精准召回对应 Turn，共享你的工程记忆。",
    wbHint: "点击列表行实时预览 Decisions 与 Lessons，或切换标签体验跨 Agent Handoff 与 MCP 召回",
    wfHeading: "超越历史记录，构建跨工具记忆总线",
    wfDesc: "会话只是原始载体，真正有价值的是决策、教训、分支路径与可复用的工程知识。agx 让每一次推理都能被下一个 Agent 精准继承。",
    capMcp: "MCP 跨工具记忆",
    capHandoff: "跨 Agent 交接",
    capFork: "分叉与时间旅行",
    capDistill: "离线检索与蒸馏",
    stHeading: "数据主权与零知识同步",
    stDesc: "agx 对所有原生 Agent 目录保持严格只读。共享采用显式授权，离开本机前自动完成密钥脱敏、按轮次裁剪与 XChaCha20-Poly1305 客户端加密。",
    thBackend: "同步后端",
    thTargets: "支持媒介",
    thIsolation: "隔离与架构",
    thSetup: "配置命令",
    stLocalTarget: "iCloud Drive、Dropbox、OneDrive、Syncthing、NAS (SMB/NFS)",
    stLocalIso: "按 hosts/<host_id>/ 分目录原子写入，天然零冲突",
    stS3Target: "AWS S3、Cloudflare R2、MinIO、Backblaze B2、阿里云 OSS",
    stS3Iso: "内置纯 Rust AWS SigV4 客户端与离线本地缓存，零外部依赖",
    stGitTarget: "GitHub、GitLab、Gitea 任意私有仓库",
    stGitIso: "分层 .gitignore 白名单与每主机永久分支 host/<id>",
    p1Title: "严格只读原生目录",
    p1Body: "绝不改写 ~/.claude、~/.codex、~/.cline、~/.kiro 与 ~/.gemini 原件，所有索引、分叉与元数据均隔离在 ~/.agx/。",
    p2Title: "全后端 Pre-Push 脱敏",
    p2Body: "自动擦除 GitHub PAT、API Key、AWS AKIA、PEM 私钥与数据库连接凭据，并智能裁剪超大工具输出与 Base64 图像。",
    p3Title: "零知识加密与按轮裁剪",
    p3Body: "支持 XChaCha20-Poly1305 端到端加密，并可仅分享指定轮次范围（如 8..16），云端与团队只看到你想交付的精华。",
    inHeading: "单一静态二进制，开箱即用",
    inDesc: "支持 macOS、Linux 与 Windows，无需任何运行时依赖，下载即可启动 TUI 或注册为 MCP Server。",
    releasesBtn: "前往 GitHub Releases",
    spHeading: "开放规范与声明式扩展",
    spBody: "agx 发布 Draft 2020-12 开放 JSON Schema，任何工具只需一份声明式 TOML 即可接入统一的检索、蒸馏、同步与交接工作流，无需重新编译。",
    spPt1: "内置五大适配器：Claude Code、OpenAI Codex、Cline CLI、Kiro、Gemini CLI",
    spPt2: "在 ~/.agx/adapters/ 放置 TOML 配置即可接入 Cursor、Windsurf、Aider、OpenCode",
    spPt3: "MIT 开源协议，完整源码与架构文档公开",
    footerTag: "MIT License · 属于开发者的本地优先上下文引擎",
    footArch: "架构设计",
    footAdapter: "适配器指南",
    copyBtn: "复制",
    copiedBtn: "已复制",
    caps: {
      mcp: {
        title: "让正在运行的 Agent 自主回忆你在其他工具里的工作",
        body: "将 agx 注册为本地 MCP Server，在 Codex 里直接询问昨天在 Claude Code 中敲定的接口方案，Agent 自动检索并按需读取精准轮次，无需手动翻日志。",
        points: [
          "提供 search_sessions、get_handoff、read_transcript_range 与 list_branches 工具",
          "完全本地 stdio 通信，支持按 workspace 限定查询范围",
          "按 Turn 范围按需读取，避免撑爆当前上下文窗口"
        ],
        label: "Local MCP Server",
        code: `# 启动本地 MCP Server\nagx mcp --workspace ~/code/api-server\n\n# 在 Claude Code / Codex / Cline MCP 配置中接入\n{\n  "mcpServers": {\n    "agx": { "command": "agx", "args": ["mcp"] }\n  }\n}`
      },
      handoff: {
        title: "带着环境差异，从任意 Agent 交接给任意 Agent",
        body: "在公司 Linux 用 Claude Code 定位到根因，回家在 macOS 用 Codex 继续重构。agx 自动生成四维隐私安全 EnvDiff 与带行号索引的 transcript.md，防止路径与 MCP 幻觉。",
        points: [
          "自动匹配目标机器本地 Git 仓库锚点与相对目录",
          "标出缺失且曾被调用的 MCP 服务、分支偏移与脏文件",
          "支持自定义 PreHandoff 兼容性检查脚本并安全交互启动"
        ],
        label: "Cross-Agent Handoff",
        code: `# 生成交接包并切换目标 Agent 为 Codex\nagx handoff cc-auth-fix --to codex --launch\n\n# 输出文件\n~/.agx/handoffs/claude-code__cc-auth-fix/handoff.md\n~/.agx/handoffs/claude-code__cc-auth-fix/transcript.md`
      },
      fork: {
        title: "像使用 Git 一样对 AI 推理过程做分叉与对比",
        body: "从任意节点的第 N 轮分叉出平行分支，分别交给不同模型探索实现方案，再通过 agx diff 对比两条分支的推理结论与改动文件。",
        points: [
          "全部分支元数据保存在 ~/.agx/forks/，原生目录零写入",
          "支持 @turn 时间旅行，回退到关键决策点重新出发",
          "一键生成带分支谱系的交接包，清楚追溯源上下文"
        ],
        label: "Fork & Diff",
        code: `# 从第 8 轮分叉出两条并行探索分支\nagx fork cc-auth-fix@8 --name try-jwt --to codex\nagx fork cc-auth-fix@8 --name try-session --to claude-code\n\n# 对比两条分支的推理决策与文件差异\nagx diff try-jwt try-session`
      },
      distill: {
        title: "零网络离线混合检索，将排障经验沉淀为 SKILL.md",
        body: "内置 SQLite FTS5 BM25 全文索引与本地 256 维确定性语义检索，任务结束通过 Hook 自动提取 Decisions 与 Lessons，并可将多条高质量记录蒸馏为团队 Runbook。",
        points: [
          "默认 100% 离线运行，无强制 API 依赖；显式配置时可选接入外部模型",
          "支持 Claude Code Stop、Cline TaskComplete 与 Codex 生命周期 Hook",
          "一键导出结构化 SKILL.md 或团队故障排查手册"
        ],
        label: "Hybrid Search & Distill",
        code: `# 离线混合检索历史工程经验\nagx search "postgres deadlock retry" --limit 5\n\n# 将多条排障记录蒸馏为可复用 Skill\nagx distill cc-pg-01 cx-pg-04 --format skill -o ./pg-deadlock/SKILL.md`
      }
    }
  },
  en: {
    navScenarios: "Scenarios",
    navWorkflow: "Capabilities",
    navStorage: "Storage & Privacy",
    navInstall: "Install",
    navSpec: "Open Spec",
    heroTitle: "Git unified code. MCP unified tools. agx unifies context.",
    heroCopy: "The shared context bus for AI coding agents. One static Rust binary to search, distill, fork, encrypt, and move your reasoning assets across Claude Code, Codex, Cline, Kiro, and Gemini CLI.",
    heroCta: "Install agx",
    prismHeading: "Five agents, one shared context bus",
    prismDesc: "Today agx organizes and transfers every coding trail cleanly. Tomorrow it serves as the shared memory bus behind all your AI coding agents.",
    scHeading: "From digging through logs to fluid context handoffs",
    scDesc: "Raw chat logs fade fast. Real value comes when reasoning moves freely across machines, models, and teammates.",
    sc1Title: "Cross-machine relay",
    sc1Body: "Investigate a Kubernetes network bug in Claude Code on Linux at work, then run Handoff on macOS or Windows at home with automatic repo matching and EnvDiff.",
    sc2Title: "Model and agent relay",
    sc2Body: "Use Claude Code for root-cause analysis, switch to Codex with Tab for heavy refactoring, and hand off to Gemini CLI or Kiro for full-repo review with zero vendor lock-in.",
    sc3Title: "Living team runbooks",
    sc3Body: "Share redacted incident investigations via R2, S3, or private Git so on-call teammates pull the reasoning trail and reproduce fixes directly on their own environment.",
    sc4Title: "PR reasoning attachments",
    sc4Body: "Attach turn-trimmed reasoning trails alongside pull requests so reviewers understand rejected alternatives and edge-case checks, not just the final diff.",
    sc5Title: "Long-term engineering memory",
    sc5Body: "Recall how you solved a tricky SQLite WAL lock or OAuth race months later via offline hybrid search, or distill multiple trails into reusable SKILL.md playbooks.",
    sc6Title: "Autonomous cross-tool recall",
    sc6Body: "Expose agx as a local MCP server so Codex can query yesterday's Claude Code architecture decision and load only the exact turns it needs.",
    wbHint: "Click any row to inspect Decisions and Lessons live, or switch tabs to explore Handoff and MCP Recall",
    wfHeading: "Beyond chat logs: a shared memory bus for agents",
    wfDesc: "Chats are only raw input. What lasts are decisions, lessons, branching paths, and reusable skills. agx turns every reasoning trail into durable context any agent can inherit.",
    capMcp: "MCP Memory Server",
    capHandoff: "Cross-Agent Handoff",
    capFork: "Fork & Time-Travel",
    capDistill: "Offline Search & Distill",
    stHeading: "Your storage, your keys, zero lock-in",
    stDesc: "agx stays strictly read-only on native agent directories. Shared context is opt-in and passes secret redaction, turn-range trimming, and optional XChaCha20-Poly1305 encryption before leaving your machine.",
    thBackend: "Sync backend",
    thTargets: "Supported storage",
    thIsolation: "Architecture",
    thSetup: "Configuration",
    stLocalTarget: "iCloud Drive, Dropbox, OneDrive, Syncthing, NAS (SMB/NFS)",
    stLocalIso: "Atomic writes isolated under hosts/<host_id>/ with zero conflicts",
    stS3Target: "AWS S3, Cloudflare R2, MinIO, Backblaze B2, Aliyun OSS",
    stS3Iso: "Built-in pure-Rust AWS SigV4 client with local offline cache",
    stGitTarget: "GitHub, GitLab, Gitea, or any private Git remote",
    stGitIso: "Layered .gitignore allowlist plus permanent host/<id> branches",
    p1Title: "Strictly read-only on native logs",
    p1Body: "Reads ~/.claude, ~/.codex, ~/.cline, ~/.kiro, and ~/.gemini without modifying originals. All state stays inside ~/.agx/.",
    p2Title: "Pre-push secret redaction everywhere",
    p2Body: "Strips GitHub PATs, AI API keys, AWS keys, PEM blocks, and database credentials while trimming oversized base64 blobs.",
    p3Title: "Zero-knowledge encryption and turn trimming",
    p3Body: "Encrypt payloads client-side with XChaCha20-Poly1305 and share only selected turn ranges such as 8..16.",
    inHeading: "One static binary, ready in seconds",
    inDesc: "Prebuilt for macOS, Linux, and Windows with zero runtime dependencies. Launch the TUI or register agx as an MCP server immediately.",
    releasesBtn: "View GitHub Releases",
    spHeading: "Open schema and declarative adapters",
    spBody: "agx publishes a Draft 2020-12 JSON Schema and TOML-based declarative adapters so Cursor, Windsurf, Aider, or OpenCode plug straight into the same engine without recompiling.",
    spPt1: "Five built-in adapters: Claude Code, OpenAI Codex, Cline CLI, Kiro, and Gemini CLI",
    spPt2: "Drop a TOML file into ~/.agx/adapters/ to extend support to any agent",
    spPt3: "MIT licensed with open architecture docs and schema",
    footerTag: "MIT License · Local-first context engine for AI coding agents",
    footArch: "Architecture",
    footAdapter: "Adapter Guide",
    copyBtn: "Copy",
    copiedBtn: "Copied",
    caps: {
      mcp: {
        title: "Let any running agent recall work from another agent",
        body: "Run agx as a local MCP server so Codex can query the API contract you finalized in Claude Code yesterday, retrieving only the exact turns it needs.",
        points: [
          "Exposes search_sessions, get_handoff, read_transcript_range, and list_branches",
          "Local stdio transport with optional workspace scoping",
          "Range-based turn retrieval keeps active context windows lean"
        ],
        label: "Local MCP Server",
        code: `# Run agx as a local MCP server\nagx mcp --workspace ~/code/api-server\n\n# Register in Claude Code, Codex, or Cline MCP settings\n{\n  "mcpServers": {\n    "agx": { "command": "agx", "args": ["mcp"] }\n  }\n}`
      },
      handoff: {
        title: "Hand off context across machines and across agents safely",
        body: "Start debugging in Claude Code on Linux, finish refactoring in Codex on macOS. agx computes a privacy-safe four-dimension EnvDiff and a line-indexed transcript.md so the target agent never hallucinates paths or missing MCP servers.",
        points: [
          "Auto-matches local Git repositories by normalized remote anchor",
          "Flags missing MCP servers called in source, branch drift, and dirty files",
          "Runs custom PreHandoff compatibility hooks before interactive launch"
        ],
        label: "Cross-Agent Handoff",
        code: `# Generate handoff pack and switch target agent to Codex\nagx handoff cc-auth-fix --to codex --launch\n\n# Generated files\n~/.agx/handoffs/claude-code__cc-auth-fix/handoff.md\n~/.agx/handoffs/claude-code__cc-auth-fix/transcript.md`
      },
      fork: {
        title: "Branch and diff AI reasoning trajectories like Git",
        body: "Fork any context at turn N to explore competing architectures across different agents in parallel, then inspect reasoning and file differences with agx diff.",
        points: [
          "Stores every branch under ~/.agx/forks/ while native logs stay untouched",
          "Time-travel to any turn with @N syntax",
          "Preserves lineage back to the root context and source host"
        ],
        label: "Fork & Diff",
        code: `# Fork from turn 8 into two parallel exploration branches\nagx fork cc-auth-fix@8 --name try-jwt --to codex\nagx fork cc-auth-fix@8 --name try-session --to claude-code\n\n# Compare decisions and file changes across branches\nagx diff try-jwt try-session`
      },
      distill: {
        title: "Offline hybrid search and multi-context Skill distillation",
        body: "Combines SQLite FTS5 BM25 with a local 256-dimension semantic ranker completely offline. Lifecycle hooks extract Decisions and Lessons automatically, and agx distill turns solved incidents into reusable SKILL.md files.",
        points: [
          "100% offline by default with optional external model support when configured",
          "Supports Claude Code Stop, Cline TaskComplete, and Codex hooks",
          "Exports structured SKILL.md or team runbooks from multiple sources"
        ],
        label: "Hybrid Search & Distill",
        code: `# Search local and synced context completely offline\nagx search "postgres deadlock retry" --limit 5\n\n# Distill multiple troubleshooting trails into a Skill\nagx distill cc-pg-01 cx-pg-04 --format skill -o ./pg-deadlock/SKILL.md`
      }
    }
  }
};

const CONTEXT_ROWS = [
  {
    id: "cc-auth-fix",
    sh: "●",
    shClass: "c-emerald",
    fav: "★",
    agent: "Claude",
    agentClass: "c-claude",
    title: 'Fix OAuth token refresh race <span class="c-cyan">#auth #p0</span>',
    ws: "~/code/api-server",
    host: "mac-studio",
    hostClass: "c-muted",
    updated: "12-16 08:12",
    model: "claude-sonnet-4",
    tools: "read_file, mcp_postgres_query",
    decisions: "Use single-flight refresh mutex with 30s expiry skew buffer.",
    lessons: "Avoid double-locking token store inside 401 retry middleware."
  },
  {
    id: "cx-wal-opt",
    sh: "↓",
    shClass: "c-violet",
    fav: "",
    agent: "Codex",
    agentClass: "c-emerald",
    title: 'Optimize SQLite WAL lock contention <span class="c-cyan">#sqlite</span>',
    ws: "~/work/storage",
    host: "linux-dev",
    hostClass: "c-violet",
    updated: "12-15 21:40",
    model: "gpt-5-codex",
    tools: "apply_patch, cargo_test",
    decisions: "Set busy_timeout=5000ms and immutable URI fallback on 0444 files.",
    lessons: "Read-only WAL opens fail without immutable=1 when -shm is unwritable."
  },
  {
    id: "cl-docker-ms",
    sh: "↑",
    shClass: "c-amber",
    fav: "",
    agent: "Cline",
    agentClass: "c-cyan",
    title: "Migrate Dockerfile to multi-stage Rust build",
    ws: "~/code/agx",
    host: "mac-studio",
    hostClass: "c-muted",
    updated: "12-15 16:05",
    model: "claude-sonnet-4",
    tools: "write_to_file, execute_command",
    decisions: "Compile with rust-musl builder and copy stripped binary to distroless.",
    lessons: "Cache Cargo.lock dependency layer separately to cut CI time by 68%."
  },
  {
    id: "ki-spec-v1",
    sh: "",
    shClass: "c-muted",
    fav: "",
    agent: "Kiro",
    agentClass: "c-violet",
    title: "Draft 2020-12 Open Context Schema validation",
    ws: "~/code/agx",
    host: "mac-studio",
    hostClass: "c-muted",
    updated: "12-14 19:22",
    model: "claude-3.7-sonnet",
    tools: "read_file, schema_check",
    decisions: "Enforce required host, agent, messages, and privacy-safe env_fingerprint.",
    lessons: "Keep declarative TOML field pointers RFC 6901 JSON Pointer compliant."
  }
];

const INSTALL_SNIPPETS = {
  macos: `# Download macOS arm64 static binary\ncurl -fsSL https://github.com/acshameless/agx/releases/latest/download/agx-darwin-arm64 -o /usr/local/bin/agx\nchmod +x /usr/local/bin/agx\n\n# Launch the TUI\nagx`,
  linux: `# Download Linux amd64 static binary\ncurl -fsSL https://github.com/acshameless/agx/releases/latest/download/agx-linux-amd64 -o ~/.local/bin/agx\nchmod +x ~/.local/bin/agx\n\n# Launch the TUI\nagx`,
  windows: `# Download Windows amd64 binary in PowerShell\nInvoke-WebRequest -Uri "https://github.com/acshameless/agx/releases/latest/download/agx-windows-amd64.exe" -OutFile "$HOME\\bin\\agx.exe"\n\n# Launch the TUI\nagx.exe`,
  source: `# Build from source (Rust 1.80+)\ngit clone https://github.com/acshameless/agx.git\ncd agx\ncargo build --release\n./target/release/agx`
};

const AGENTS = [
  { id: "claude-code", label: "Claude" },
  { id: "codex", label: "Codex" },
  { id: "cline", label: "Cline" },
  { id: "kiro", label: "Kiro" },
  { id: "gemini", label: "Gemini" }
];

let currentLang = "zh";
let currentView = "context";
let currentCap = "mcp";
let currentOs = "macos";
let selectedRow = 0;
let handoffTarget = "codex";

function renderWorkbench() {
  const screen = document.getElementById("wbScreen");
  const crumb = document.getElementById("wbCrumb");

  if (currentView === "context") {
    crumb.textContent = "<context>";
    const rowsHtml = CONTEXT_ROWS.map((r, i) => {
      const sel = i === selectedRow ? "wb-row-selected" : "";
      const marker = i === selectedRow ? "▸ " : "  ";
      return `<tr class="${sel}" data-row="${i}">
        <td class="${r.shClass}">${r.sh}</td>
        <td class="c-amber">${r.fav}</td>
        <td class="${r.agentClass}">${marker}${r.agent}</td>
        <td>${r.title}</td>
        <td class="c-muted">${r.ws}</td>
        <td class="${r.hostClass}">${r.host}</td>
        <td class="c-muted">${r.updated}</td>
      </tr>`;
    }).join("");
    const active = CONTEXT_ROWS[selectedRow];
    screen.innerHTML = `
      <table class="wb-table">
        <thead>
          <tr><th>SH</th><th>★</th><th>AGENT</th><th>CONTEXT</th><th>WORKSPACE</th><th>HOST</th><th>UPDATED</th></tr>
        </thead>
        <tbody>${rowsHtml}</tbody>
      </table>
      <div class="wb-preview">
        <div><strong>Preview</strong> · ID: <span class="c-cyan">${active.id}</span> · Model: ${active.model} · Tools: <span class="c-emerald">${active.tools}</span></div>
        <div><span class="c-amber">Decisions:</span> ${active.decisions}</div>
        <div><span class="c-cyan">Lessons:</span> ${active.lessons}</div>
      </div>`;
  } else if (currentView === "handoff") {
    crumb.textContent = "<handoff>";
    const pills = AGENTS.map(
      (a) =>
        `<button type="button" class="wb-agent-opt ${a.id === handoffTarget ? "is-active" : ""}" data-target-agent="${a.id}">${a.label}</button>`
    ).join("");
    const crossLine =
      handoffTarget !== "claude-code"
        ? `<div><span class="c-cyan">[INFO]</span>     Cross-Agent Handoff: claude-code -> ${handoffTarget} (adapt tool calls to target agent)</div>`
        : `<div><span class="c-emerald">[OK]</span>       Same-Agent Handoff: claude-code -> claude-code</div>`;

    screen.innerHTML = `
      <div><span class="c-muted">Source:</span>       <span class="c-claude">Claude</span> on linux-dev (cc-auth-fix)</div>
      <div style="margin-top:0.4rem"><span class="c-muted">Target Agent:</span><span class="wb-agent-switcher">${pills}</span></div>
      <div style="margin-top:0.4rem"><span class="c-muted">Target CWD:</span>   <span class="c-cyan">~/code/api-server</span> (auto-matched via git remote)</div>
      <div class="wb-preview">
        <div><span class="c-coral">[CRITICAL]</span> MCP [postgres] was called in source context but is missing locally</div>
        <div><span class="c-amber">[WARN]</span>     OS changed: linux (zsh) -> macos (zsh); Git branch differs: feat/oauth vs main</div>
        ${crossLine}
        <div style="margin-top:0.65rem"><span class="c-emerald">[Enter]</span> Generate handoff.md + transcript.md &amp; launch ${handoffTarget} interactively</div>
      </div>`;
  } else if (currentView === "mcp") {
    crumb.textContent = "<mcp>";
    screen.innerHTML = `
      <div><span class="c-cyan">codex&gt;</span> Check the auth interface decision from yesterday's Claude Code run.</div>
      <div style="margin-top:0.65rem"><span class="c-emerald">mcp::agx.search_sessions</span>({ query: "auth refresh mutex", agent: "claude-code" })</div>
      <div class="c-muted">  -&gt; hit: cc-auth-fix (hybrid score 0.94, 14 turns, host: mac-studio)</div>
      <div style="margin-top:0.45rem"><span class="c-emerald">mcp::agx.read_transcript_range</span>({ session_id: "cc-auth-fix", start_turn: 9, end_turn: 11 })</div>
      <div class="wb-preview">
        <div><strong>Turn 10 · ASSISTANT</strong>: Finalized RefreshGuard&lt;T&gt; trait in src/auth/refresh.rs with atomic single-flight token exchange and 30s expiry skew.</div>
        <div><span class="c-emerald">Result:</span> Codex loaded 3 focused turns (420 tokens) without reading raw 180KB JSONL history.</div>
      </div>`;
  } else {
    crumb.textContent = "<fork-diff>";
    screen.innerHTML = `
      <div><span class="c-cyan">$</span> agx fork cc-auth-fix@8 --name try-jwt --to codex</div>
      <div class="c-emerald">Created branch try-jwt under ~/.agx/forks/ (native ~/.claude untouched)</div>
      <div style="margin-top:0.65rem"><span class="c-cyan">$</span> agx diff try-jwt try-session</div>
      <div class="wb-preview">
        <div><span class="c-amber">Branch A (try-jwt · Codex):</span> Stateless EdDSA JWT + 15m rotation · Files: src/auth/jwt.rs, src/middleware.rs</div>
        <div><span class="c-violet">Branch B (try-session · Claude):</span> Redis sliding session + instant revoke · Files: src/auth/session.rs, src/store.rs</div>
        <div style="margin-top:0.45rem"><span class="c-cyan">Shared ancestor:</span> cc-auth-fix @ Turn 8 · 2 diverging decisions, 0 writes to native storage</div>
      </div>`;
  }
}

function setView(view) {
  currentView = view;
  document.querySelectorAll("[data-view]").forEach((t) => {
    const active = t.getAttribute("data-view") === view;
    t.classList.toggle("is-active", active);
    t.setAttribute("aria-selected", String(active));
  });
  renderWorkbench();
}

function renderCap() {
  const cap = COPY[currentLang].caps[currentCap];
  document.getElementById("wfTitle").textContent = cap.title;
  document.getElementById("wfBody").textContent = cap.body;
  document.getElementById("wfPoints").innerHTML = cap.points.map((p) => `<li>${p}</li>`).join("");
  document.getElementById("wfCodeLabel").textContent = cap.label;
  document.getElementById("wfCode").textContent = cap.code;
}

function renderInstall() {
  document.getElementById("installCode").textContent = INSTALL_SNIPPETS[currentOs];
}

function applyLang(lang) {
  currentLang = lang;
  document.documentElement.lang = lang === "zh" ? "zh-CN" : "en";
  const dict = COPY[lang];
  document.querySelectorAll("[data-i18n]").forEach((el) => {
    const key = el.getAttribute("data-i18n");
    if (dict[key]) {
      el.textContent = dict[key];
    }
  });
  document.querySelectorAll("[data-lang]").forEach((btn) => {
    btn.classList.toggle("is-active", btn.getAttribute("data-lang") === lang);
  });
  renderCap();
  renderWorkbench();
}

function bindCopy(btnId, getText) {
  const btn = document.getElementById(btnId);
  btn.addEventListener("click", async () => {
    try {
      await navigator.clipboard.writeText(getText());
      btn.textContent = COPY[currentLang].copiedBtn;
      setTimeout(() => {
        btn.textContent = COPY[currentLang].copyBtn;
      }, 1500);
    } catch {
      // Clipboard blocked
    }
  });
}

document.addEventListener("click", (e) => {
  const langBtn = e.target.closest("[data-lang]");
  if (langBtn) {
    applyLang(langBtn.getAttribute("data-lang"));
    return;
  }

  const wbTab = e.target.closest("[data-view]");
  if (wbTab) {
    setView(wbTab.getAttribute("data-view"));
    return;
  }

  const row = e.target.closest("[data-row]");
  if (row) {
    selectedRow = Number(row.getAttribute("data-row")) || 0;
    renderWorkbench();
    return;
  }

  const targetBtn = e.target.closest("[data-target-agent]");
  if (targetBtn) {
    handoffTarget = targetBtn.getAttribute("data-target-agent");
    renderWorkbench();
    return;
  }

  const capBtn = e.target.closest("[data-cap]");
  if (capBtn) {
    currentCap = capBtn.getAttribute("data-cap");
    document.querySelectorAll("[data-cap]").forEach((b) => {
      const active = b === capBtn;
      b.classList.toggle("is-active", active);
      b.setAttribute("aria-selected", String(active));
    });
    renderCap();
    return;
  }

  const osBtn = e.target.closest("[data-os]");
  if (osBtn) {
    currentOs = osBtn.getAttribute("data-os");
    document.querySelectorAll("[data-os]").forEach((b) => {
      const active = b === osBtn;
      b.classList.toggle("is-active", active);
      b.setAttribute("aria-selected", String(active));
    });
    renderInstall();
  }
});

// Keyboard navigation inside interactive workbench
document.getElementById("workbench").addEventListener("keydown", (e) => {
  if (e.key === "1") setView("context");
  else if (e.key === "2") setView("handoff");
  else if (e.key === "3") setView("mcp");
  else if (e.key === "4") setView("fork");
  else if (currentView === "context" && (e.key === "j" || e.key === "ArrowDown")) {
    e.preventDefault();
    selectedRow = (selectedRow + 1) % CONTEXT_ROWS.length;
    renderWorkbench();
  } else if (currentView === "context" && (e.key === "k" || e.key === "ArrowUp")) {
    e.preventDefault();
    selectedRow = (selectedRow + CONTEXT_ROWS.length - 1) % CONTEXT_ROWS.length;
    renderWorkbench();
  }
});

const header = document.getElementById("siteHeader");
window.addEventListener(
  "scroll",
  () => {
    header.classList.toggle("is-scrolled", window.scrollY > 12);
  },
  { passive: true }
);

// Subtle progressive scroll reveal
if ("IntersectionObserver" in window && !window.matchMedia("(prefers-reduced-motion: reduce)").matches) {
  const obs = new IntersectionObserver(
    (entries) => {
      entries.forEach((entry) => {
        if (entry.isIntersecting) {
          entry.target.classList.remove("is-pending");
          obs.unobserve(entry.target);
        }
      });
    },
    { threshold: 0.12 }
  );
  document.querySelectorAll(".reveal").forEach((el) => {
    const rect = el.getBoundingClientRect();
    if (rect.top > window.innerHeight * 0.92) {
      el.classList.add("is-pending");
      obs.observe(el);
    }
  });
}

// Subtle 2.5D pointer + scroll parallax (honors prefers-reduced-motion)
if (!window.matchMedia("(prefers-reduced-motion: reduce)").matches) {
  const heroBg = document.getElementById("heroBackdrop");
  const prismImg = document.getElementById("prismImg");
  let targetX = 0;
  let targetY = 0;
  let curX = 0;
  let curY = 0;

  window.addEventListener(
    "pointermove",
    (e) => {
      targetX = (e.clientX / window.innerWidth - 0.5) * -14;
      targetY = (e.clientY / window.innerHeight - 0.5) * -10;
    },
    { passive: true }
  );

  const tickParallax = () => {
    curX += (targetX - curX) * 0.08;
    curY += (targetY - curY) * 0.08;
    const scrollY = window.scrollY;
    if (heroBg) {
      const heroShift = Math.min(scrollY * 0.16, 110);
      heroBg.style.transform = `translate3d(${curX.toFixed(2)}px, ${(curY + heroShift).toFixed(2)}px, 0) scale(1.07)`;
    }
    if (prismImg) {
      const rect = prismImg.parentElement.getBoundingClientRect();
      const progress = (window.innerHeight - rect.top) / (window.innerHeight + rect.height);
      const clamped = Math.max(0, Math.min(1, progress));
      const shiftPct = -9 + clamped * 9;
      prismImg.style.transform = `translate3d(0, ${shiftPct.toFixed(2)}%, 0)`;
    }
    requestAnimationFrame(tickParallax);
  };
  requestAnimationFrame(tickParallax);
}

bindCopy("wfCopyBtn", () => COPY[currentLang].caps[currentCap].code);
bindCopy("installCopyBtn", () => INSTALL_SNIPPETS[currentOs]);

applyLang("zh");
renderInstall();

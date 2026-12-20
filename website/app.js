const COPY = {
  zh: {
    navPrism: "定位",
    navQuickstart: "三步上手",
    navWorkflow: "典型场景",
    navStorage: "同步与隐私",
    navInstall: "下载",
    heroTitle: "给所有 AI 编程 Agent，一个共享本地中枢",
    heroCopy: "搜遍本机所有 Agent 的历史对话与逐轮摘要；换工具接着写不用重讲背景；在任意 Agent 里直接调用其他工具的记忆与技能。",
    heroAgents: "Claude Code · Codex · OpenCode · Cline · Cursor · Windsurf · Gemini CLI · Kiro · + TOML 扩展",
    heroCta: "三步开始使用",
    heroInstall: "下载二进制",
    tabHub: "中枢记录",
    tabSearch: "全局搜索",
    tabHandoff: "跨工具交接",
    tabFork: "分叉对比",
    tabMcp: "MCP 互通",
    tabSkills: "技能与同步",
    wbHint: "上方 6 个标签均可点击，直接预览 agx 的终端工作台与全部能力",
    prismHeading: "自然、中枢、唯一",
    prismDesc: "每个 AI 编程工具各有所长，但历史对话、决策记忆与 SKILL 不该散落在十几个隐藏目录里。agx 把它们统一收进 ~/.agx/，原生目录只读不改。",
    entryHumanTitle: "你来用：一个终端搜遍全部 Agent",
    entryHumanBody: "运行 agx，按项目查看 Claude Code、Codex、OpenCode 等所有工具的逐轮摘要；按 H 一键生成环境检查交接包，切给另一个工具接着写。",
    entryAgentTitle: "Agent 自己用：通过 MCP 互相调取",
    entryAgentBody: "写代码时不必手动翻历史。在 Codex 或 OpenCode 里直接问昨天在 Claude Code 定下的方案，它自动通过 agx MCP 按轮次精准拉取。",
    qsHeading: "三步开始使用",
    qsDesc: "单一 Rust 静态二进制，无需数据库或后台常驻服务。",
    qs1Title: "发现并接入本机 Agent",
    qs1Body: "自动扫描本机已安装的编程 Agent，备份原配置后注册本地 MCP 与生命周期钩子。",
    qs2Title: "配置摘要模型（可选）",
    qs2Body: "接入 DeepSeek、OpenAI 或本地 Ollama，对话结束自动提取逐轮摘要与 SKILL；不配也能离线降级运行。",
    qs3Title: "打开终端或直接对话",
    qs3Body: "运行 agx 在终端搜历史、做分叉与交接，或在任意 Agent 内直接提问调取历史记录。",
    wfHeading: "四个典型场景",
    capMcp: "跨工具查记忆",
    capDistill: "搜历史与炼技能",
    capHandoff: "换工具接着干",
    capShare: "多机同步与 PR",
    copyBtn: "复制",
    copiedBtn: "已复制",
    stHeading: "数据完全归你，跨机同步自选存储",
    stDesc: "默认只存本机 ~/.agx/，不经过任何第三方服务器。跨电脑同步直连你自己的同步盘、S3/R2 或私有 Git。",
    stLocalTarget: "iCloud · Syncthing · Dropbox · NAS",
    stS3Target: "AWS S3 · Cloudflare R2 · MinIO · B2",
    stGitTarget: "GitHub · GitLab · Gitea 私有仓库",
    p1Title: "原生目录严格只读",
    p1Body: "绝不改写 Agent 原生日志与 SQLite，索引与缓存全部隔离于 ~/.agx/。",
    p2Title: "自动擦除敏感密钥",
    p2Body: "同步、PR 导出与出站模型请求前自动脱敏 API Key、PAT、JWT 与数据库凭据。",
    p3Title: "客户端端到端加密",
    p3Body: "支持 XChaCha20-Poly1305 + Argon2id 加密（域分离 AAD）与 --turns 按轮裁剪。",
    inHeading: "下载安装",
    inDesc: "单一 Rust 静态二进制，支持 macOS、Linux 与 Windows；未内置的 Agent 可放 TOML 声明式接入。",
    releasesBtn: "GitHub Releases",
    footerTag: "MIT License · Local-first hub for AI coding agents",
    footArch: "架构设计",
    footAdapter: "适配器指南",
    caps: {
      mcp: {
        title: "在 Codex 里，直接调出昨天 Claude Code 的结论",
        points: [
          "通过标准 stdio JSON-RPC 2.0 暴露 search_sessions、get_handoff 与 read_transcript_range",
          "默认脱敏并按轮次切片返回，避免数百 KB 原始日志占满上下文窗口"
        ],
        label: "MCP Hub",
        code: `# 探测本机 Agent 并注入本地 MCP 与钩子\nagx init\n\n# 限定工作区启动 stdio MCP 服务\nagx mcp --workspace /path/to/repo`
      },
      distill: {
        title: "搜遍全机历史记录，把多次排障合成 SKILL.md",
        points: [
          "内置 SQLite FTS5 BM25 + 向量混合检索，支持 --distiller-preset deepseek | ollama | openai",
          "每次对话自动提取逐轮摘要、Decisions 与 Lessons，支持离线降级"
        ],
        label: "Search & Distill",
        code: `# 配置高速蒸馏模型\nagx config --distiller-preset deepseek\n\n# 跨全部 Agent 混合检索历史记录\nagx search "retry backoff jitter" --limit 5\n\n# 将多条排障会话蒸馏为可复用 SKILL.md\nagx distill --sessions cc-01,oc-04 --format skill -o ./SKILL.md`
      },
      handoff: {
        title: "Claude Code 查完根因，一键交给 Codex 写代码",
        points: [
          "交接前自动比对仓库路径、Git 分支、工具链与 MCP 差异，生成行号索引 transcript.md",
          "支持 --turns 裁剪或从第 N 轮分叉出独立分支对比不同 Agent 实现"
        ],
        label: "Handoff & Fork",
        code: `# 交接 Claude Code 会话至 Codex 并启动\nagx handoff cc-auth-fix --to codex --launch\n\n# 从第 8 轮分叉平行探索并 diff 对比\nagx fork cc-auth-fix --from-turn 8 --name try-jwt --to opencode\nagx diff try-jwt try-session`
      },
      share: {
        title: "换电脑无缝续跑，或一键导出脱敏摘要贴进 PR",
        points: [
          "XChaCha20-Poly1305 + Argon2id 本地加密，纯 Rust SigV4 直连 S3 / R2",
          "agx pr 导出带逐轮摘要与决策的 GitHub Markdown，支持 --turns S..E 裁剪"
        ],
        label: "E2EE Sync & PR",
        code: `# 导出脱敏 PR 思维链附件并复制到剪贴板\nagx pr cc-auth-fix --turns 4..10 --copy\n\n# 客户端加密并仅推送核心轮次\nagx share cc-auth-fix --turns 4..10 --push`
      }
    }
  },
  en: {
    navPrism: "Concept",
    navQuickstart: "Quickstart",
    navWorkflow: "Use Cases",
    navStorage: "Sync & Privacy",
    navInstall: "Download",
    heroTitle: "One local hub for every AI coding agent.",
    heroCopy: "Search chat history and turn summaries across every installed agent, hand off tasks without repeating context, and let agents share memory and skills over MCP.",
    heroAgents: "Claude Code · Codex · OpenCode · Cline · Cursor · Windsurf · Gemini CLI · Kiro · + TOML",
    heroCta: "3-Step Setup",
    heroInstall: "Download",
    tabHub: "Hub",
    tabSearch: "Search",
    tabHandoff: "Handoff",
    tabFork: "Fork & Diff",
    tabMcp: "MCP",
    tabSkills: "Skills & Sync",
    wbHint: "Click all 6 tabs above to explore the full agx terminal workbench",
    prismHeading: "Natural. Central. Singular.",
    prismDesc: "Every coding agent has its own strength, but your history, decisions, and skills shouldn't be scattered across a dozen hidden folders. agx unifies them in ~/.agx/ without touching native logs.",
    entryHumanTitle: "For you: one terminal for every agent",
    entryHumanBody: "Run agx to browse turn-by-turn summaries from Claude Code, Codex, OpenCode, and more—press H to hand off a verified context pack to another tool.",
    entryAgentTitle: "For agents: cross-tool recall via MCP",
    entryAgentBody: "Ask Codex or OpenCode about yesterday's Claude Code decision and it fetches only the exact redacted turns over local MCP.",
    qsHeading: "Up and running in 3 steps",
    qsDesc: "Single static Rust binary. No external database, no background daemon.",
    qs1Title: "Detect and wire installed agents",
    qs1Body: "Scans local coding agents, backs up configs, and registers local MCP and lifecycle hooks.",
    qs2Title: "Set a summary model (optional)",
    qs2Body: "Connect DeepSeek, OpenAI, or local Ollama to distill turn summaries and skills automatically, with offline fallback.",
    qs3Title: "Open the TUI or ask any agent",
    qs3Body: "Run agx in your terminal to search, fork, and hand off—or let any agent query shared context directly.",
    wfHeading: "Four everyday workflows",
    capMcp: "Cross-Agent Recall",
    capDistill: "Search & Skills",
    capHandoff: "Switch Agents",
    capShare: "Sync & PR",
    copyBtn: "Copy",
    copiedBtn: "Copied",
    stHeading: "Your data stays yours. Bring your own storage.",
    stDesc: "Local-only in ~/.agx/ by default with zero hosted servers. Sync across machines via your own folder, S3/R2 bucket, or private Git repo.",
    stLocalTarget: "iCloud · Syncthing · Dropbox · NAS",
    stS3Target: "AWS S3 · Cloudflare R2 · MinIO · B2",
    stGitTarget: "Private GitHub · GitLab · Gitea",
    p1Title: "Strictly read-only native logs",
    p1Body: "Never mutates native agent logs or SQLite stores. All state is isolated in ~/.agx/.",
    p2Title: "Automatic secret redaction",
    p2Body: "Scrubs API keys, PATs, JWTs, and DB credentials before sync, PR export, or model calls.",
    p3Title: "Client-side E2EE",
    p3Body: "XChaCha20-Poly1305 + Argon2id with domain-separated AAD and --turns slicing.",
    inHeading: "Download & install",
    inDesc: "Single static Rust binary for macOS, Linux, and Windows. Drop a TOML file in ~/.agx/adapters/ for any custom agent.",
    releasesBtn: "GitHub Releases",
    footerTag: "MIT License · Local-first hub for AI coding agents",
    footArch: "Architecture",
    footAdapter: "Adapter Guide",
    caps: {
      mcp: {
        title: "Pull yesterday's Claude Code decision straight into Codex.",
        points: [
          "Exposes search_sessions, get_handoff, and read_transcript_range over stdio JSON-RPC 2.0",
          "Redacted by default and sliced by turn range so raw logs never bloat context windows"
        ],
        label: "MCP Hub",
        code: `# Detect installed agents and register local MCP + hooks\nagx init\n\n# Run stdio MCP hub scoped to a repository\nagx mcp --workspace /path/to/repo`
      },
      distill: {
        title: "Search every local agent and distill fixes into SKILL.md.",
        points: [
          "SQLite FTS5 BM25 + vector hybrid search with --distiller-preset deepseek | ollama | openai",
          "Extracts per-turn summaries, Decisions, and Lessons with silent offline fallback"
        ],
        label: "Search & Distill",
        code: `# Configure fast distillation model\nagx config --distiller-preset deepseek\n\n# Hybrid BM25 + vector search across all agents\nagx search "retry backoff jitter" --limit 5\n\n# Distill solved sessions into a SKILL.md\nagx distill --sessions cc-01,oc-04 --format skill -o ./SKILL.md`
      },
      handoff: {
        title: "Diagnose in Claude Code, hand off cleanly to Codex.",
        points: [
          "Verifies repo path, git branch, toolchain, and MCP diffs with line-indexed transcript.md",
          "Trim with --turns or fork from turn N to diff competing agent implementations"
        ],
        label: "Handoff & Fork",
        code: `# Hand off a Claude Code session to Codex and launch\nagx handoff cc-auth-fix --to codex --launch\n\n# Fork from turn 8 and diff parallel branches\nagx fork cc-auth-fix --from-turn 8 --name try-jwt --to opencode\nagx diff try-jwt try-session`
      },
      share: {
        title: "Resume on another machine or attach redacted context to a PR.",
        points: [
          "XChaCha20-Poly1305 + Argon2id encryption with pure-Rust SigV4 S3/R2 client",
          "agx pr exports Markdown with turn summaries and decisions sliced to --turns S..E"
        ],
        label: "E2EE Sync & PR",
        code: `# Export a redacted PR reasoning attachment\nagx pr cc-auth-fix --turns 4..10 --copy\n\n# Encrypt locally and push only the decisive turns\nagx share cc-auth-fix --turns 4..10 --push`
      }
    }
  }
};

const CONTEXT_ROWS = [
  {
    agent: "claude",
    cls: "c-claude",
    sync: "S3",
    syncCls: "c-emerald",
    dir: "~/api-gateway",
    title: "Fix OAuth refresh race under concurrent 401 retries",
    time: "14:22",
    turns: [
      "1. Reproduce 401 race -> Double token exchange in middleware",
      "2. Add RefreshGuard<T> -> Single-flight lock with 30s skew",
      "3. Stress test -> 50 parallel requests passed with 1 refresh"
    ],
    decision: "Single-flight RefreshGuard<T> with 30s expiry skew",
    lesson: "Verify clock skew before invalidating pooled refresh tokens"
  },
  {
    agent: "opencode",
    cls: "c-cyan",
    sync: "LOC",
    syncCls: "c-muted",
    dir: "~/demo-project",
    title: "Cap exponential backoff and add jitter in app.py",
    time: "13:05",
    turns: [
      "1. Audit compute_backoff() -> Unbounded 2**attempt float risk",
      "2. Add 60s ceiling + jitter -> Stops synchronized retry storms"
    ],
    decision: "Cap retry delay at 60s with full random jitter",
    lesson: "Never deploy exponential backoff without an explicit ceiling"
  },
  {
    agent: "codex",
    cls: "c-emerald",
    sync: "S3",
    syncCls: "c-emerald",
    dir: "~/billing-svc",
    title: "Resolve SQLite WAL busy lock during webhook bursts",
    time: "11:40",
    turns: [
      "1. Trace SQLITE_BUSY -> HTTP calls held open write tx",
      "2. Move network I/O outside tx -> P99 write latency dropped 14x"
    ],
    decision: "Compute remote embeddings outside SQLite write transactions",
    lesson: "Never run blocking network I/O while holding a write lock"
  },
  {
    agent: "reasonix",
    cls: "c-violet",
    sync: "E2E",
    syncCls: "c-amber",
    dir: "~/k8s-netpol",
    title: "Trace CoreDNS intermittent 5s timeout on Alpine pods",
    time: "09:18",
    turns: [
      "1. Capture tcpdump -> Parallel A/AAAA conntrack collision",
      "2. Set ndots:2 + single-request-reopen -> Zero 5s stalls"
    ],
    decision: "Switch pod dnsConfig to ndots:2 and single-request-reopen",
    lesson: "Check conntrack UDP races on Alpine/musl before scaling CoreDNS"
  }
];

const SEARCH_PRESETS = [
  {
    id: "oauth",
    query: "oauth refresh race",
    mode: "BM25 + Vector (hybrid · 14ms)",
    hits: [
      { agent: "claude", cls: "c-claude", score: "0.94", session: "cc-auth-fix", turns: "Turns 9..11", snippet: "Introduced single-flight RefreshGuard<T> with 30s expiry skew to stop concurrent 401 refresh races." },
      { agent: "codex", cls: "c-emerald", score: "0.78", session: "cx-jwt-test", turns: "Turns 4..6", snippet: "Added 50-goroutine stress test verifying exactly 1 upstream token exchange." }
    ]
  },
  {
    id: "sqlite",
    query: "sqlite wal busy lock",
    mode: "BM25 + Vector (hybrid · 11ms)",
    hits: [
      { agent: "codex", cls: "c-emerald", score: "0.96", session: "cx-billing-wal", turns: "Turns 2..5", snippet: "Moved remote embedding HTTP call outside SQLite write tx; P99 latency dropped 14x." },
      { agent: "opencode", cls: "c-cyan", score: "0.81", session: "oc-retry-cap", turns: "Turns 1..2", snippet: "Added busy_timeout=5000ms and jittered backoff on transient lock contention." }
    ]
  },
  {
    id: "dns",
    query: "coredns 5s timeout alpine",
    mode: "BM25 + Vector (hybrid · 9ms)",
    hits: [
      { agent: "reasonix", cls: "c-violet", score: "0.97", session: "rx-k8s-dns", turns: "Turns 3..7", snippet: "Conntrack UDP race on parallel A/AAAA lookups; fixed with ndots:2 and single-request-reopen." },
      { agent: "claude", cls: "c-claude", score: "0.72", session: "cc-helm-chart", turns: "Turns 12..13", snippet: "Updated deployment dnsConfig template across staging and prod clusters." }
    ]
  }
];

const HANDOFF_TARGETS = {
  codex: {
    name: "codex",
    cls: "c-emerald",
    cmd: "agx handoff cc-auth-fix --to codex --turns 4..12 --launch",
    checks: [
      { level: "OK", cls: "c-emerald", text: "Git repo matched ~/api-gateway (branch main, 0 dirty files)" },
      { level: "OK", cls: "c-emerald", text: "Toolchain parity: rustc 1.84, cargo, docker detected" },
      { level: "WARN", cls: "c-amber", text: "Source used MCP server `postgres_query`; verify ~/.codex/config.toml" },
      { level: "OK", cls: "c-cyan", text: "Written ~/.agx/handoffs/cc-auth-fix/handoff.md + indexed transcript.md" }
    ]
  },
  opencode: {
    name: "opencode",
    cls: "c-cyan",
    cmd: "agx handoff cc-auth-fix --to opencode --turns 4..12 --launch",
    checks: [
      { level: "OK", cls: "c-emerald", text: "Git repo matched ~/api-gateway (HEAD f9c0487)" },
      { level: "OK", cls: "c-emerald", text: "OpenCode MCP config already wired to local `agx mcp`" },
      { level: "OK", cls: "c-emerald", text: "PreHandoff hook `.agx/hooks/pre-handoff.sh` exited 0" },
      { level: "OK", cls: "c-cyan", text: "Context sliced to 9 core turns (1,180 tokens, 2 secrets scrubbed)" }
    ]
  },
  claude: {
    name: "claude-code",
    cls: "c-claude",
    cmd: "agx handoff rx-k8s-dns --to claude --launch",
    checks: [
      { level: "OK", cls: "c-emerald", text: "Cross-machine sync pulled from R2 (host: linux-dev -> mac-studio)" },
      { level: "WARN", cls: "c-amber", text: "Path remapped /srv/k8s-netpol -> ~/k8s-netpol automatically" },
      { level: "OK", cls: "c-emerald", text: "Client E2EE decrypted locally (XChaCha20-Poly1305 verified)" },
      { level: "OK", cls: "c-cyan", text: "Ready to resume in Claude Code with full turn-by-turn summary" }
    ]
  }
};

const MCP_TOOLS = {
  search: {
    label: "search_sessions",
    req: `opencode -> agx.search_sessions({ query: "oauth refresh race", mode: "hybrid", limit: 3 })`,
    res: `{
  "hits": [
    { "session_id": "cc-auth-fix", "agent": "claude-code", "score": 0.94, "turns": 14,
      "summary": "Fixed concurrent 401 token refresh race with single-flight RefreshGuard<T>" }
  ]
}`
  },
  read: {
    label: "read_transcript_range",
    req: `opencode -> agx.read_transcript_range({ session_id: "cc-auth-fix", start_turn: 9, end_turn: 11, redact: true })`,
    res: `Turn 9  [USER]      Can RefreshGuard avoid holding the mutex across HTTP I/O?
Turn 10 [ASSISTANT] Yes—use a tokio::sync::watch channel so waiters subscribe to one in-flight refresh.
Turn 11 [ASSISTANT] Stress test passed: 50 parallel 401s triggered 1 refresh (420 tokens loaded, 0 secrets).`
  },
  handoff: {
    label: "get_handoff",
    req: `codex -> agx.get_handoff({ session_id: "cc-auth-fix", target_agent: "codex" })`,
    res: `{
  "env_diff": { "git_branch": "main", "clean": true, "missing_mcp": ["postgres_query"] },
  "decisions": ["Single-flight RefreshGuard<T> with 30s expiry skew"],
  "handoff_md": "~/.agx/handoffs/cc-auth-fix/handoff.md"
}`
  }
};

const SKILLS_MODES = {
  skill: {
    label: "Distill SKILL.md",
    cmd: "$ agx distill --sessions cc-auth-fix,oc-retry-cap --format skill -o ./SKILL.md",
    body: `# Skill: Resilient OAuth & Retry Guardrails
- Always wrap token refresh behind a single-flight channel (30s expiry skew).
- Cap exponential backoff at 60s with full random jitter to prevent retry storms.
- Source: distilled from claude-code:cc-auth-fix + opencode:oc-retry-cap (0 secrets)`
  },
  pr: {
    label: "PR Attachment",
    cmd: "$ agx pr cc-auth-fix --turns 4..10 --copy",
    body: `## Reasoning Context (agx)
- Turn 4..6: Reproduced concurrent 401 refresh storm with 50 parallel requests
- Turn 7..9: Evaluated mutex vs watch-channel single-flight; chose watch channel
- Turn 10: Verified 1 upstream refresh under load · 2 API keys automatically redacted`
  },
  sync: {
    label: "E2EE Sync",
    cmd: "$ agx share cc-auth-fix --turns 4..10 --push",
    body: `[1/3] Redact: scrubbed 2 credentials (OPENAI_API_KEY, DATABASE_URL)
[2/3] Encrypt: XChaCha20-Poly1305 + Argon2id (domain-separated AAD)
[3/3] Push S3/R2: uploaded hosts/mac-studio/cc-auth-fix.agx.enc (4.2 KB)`
  }
};

const INSTALL_SNIPPETS = {
  macos: `# macOS (Apple Silicon)
curl -fsSL https://github.com/acshameless/agx/releases/latest/download/agx-darwin-arm64 -o /usr/local/bin/agx
chmod +x /usr/local/bin/agx
agx init && agx`,
  linux: `# Linux (x86_64)
curl -fsSL https://github.com/acshameless/agx/releases/latest/download/agx-linux-amd64 -o ~/.local/bin/agx
chmod +x ~/.local/bin/agx
agx init && agx`,
  windows: `# Windows (PowerShell)
Invoke-WebRequest -Uri "https://github.com/acshameless/agx/releases/latest/download/agx-windows-amd64.exe" -OutFile "$HOME\\agx.exe"
& "$HOME\\agx.exe" init`,
  source: `# Build from source (Rust 1.80+)
git clone https://github.com/acshameless/agx.git
cd agx && cargo install --path .
agx init && agx`
};

let currentLang = "zh";
let currentView = "hub";
let currentRow = 0;
let currentAgentFilter = "all";
let currentSearchIdx = 0;
let currentHandoffTarget = "codex";
let currentForkMode = "diff";
let currentMcpTool = "search";
let currentSkillMode = "skill";
let currentCap = "mcp";
let currentOs = "macos";

function renderWorkbench() {
  const screen = document.getElementById("wbScreen");
  const crumb = document.getElementById("wbCrumb");
  if (!screen || !crumb) return;

  if (currentView === "hub") {
    crumb.textContent = "<hub · split-inspector>";
    const filtered = currentAgentFilter === "all"
      ? CONTEXT_ROWS
      : CONTEXT_ROWS.filter((r) => r.agent === currentAgentFilter);
    if (currentRow >= filtered.length) currentRow = 0;
    const sel = filtered[currentRow] || CONTEXT_ROWS[0];
    const filters = ["all", "claude", "opencode", "codex", "reasonix"];
    const filterHtml = filters.map((f) => `
      <button type="button" class="wb-pill ${f === currentAgentFilter ? "is-active" : ""}" data-filter="${f}">${f}</button>
    `).join("");
    const rowsHtml = filtered.map((r, i) => `
      <div class="wb-row ${i === currentRow ? "is-selected" : ""}" data-row="${i}">
        <span class="${r.cls}">${r.agent}</span>
        <span class="${r.syncCls}">${r.sync}</span>
        <span>${r.title}</span>
        <span class="c-muted">${r.time}</span>
      </div>`).join("");
    const turnsHtml = sel.turns.map((t) => `<li>${t}</li>`).join("");
    screen.innerHTML = `
      <div class="wb-bar">
        <span class="wb-bar-label">Agent:</span>
        ${filterHtml}
      </div>
      <div class="wb-split">
        <div class="wb-list">
          <div class="wb-row wb-head">
            <span>Agent</span><span>Sync</span><span>Record</span><span>Time</span>
          </div>
          ${rowsHtml}
        </div>
        <div class="wb-inspector">
          <div class="wb-ins-title">Conversation Summary (${sel.turns.length} turns · ${sel.dir})</div>
          <ul class="wb-ins-list">${turnsHtml}</ul>
          <div class="wb-ins-meta">
            <div><span class="c-amber">Decision:</span> ${sel.decision}</div>
            <div><span class="c-cyan">Lesson:</span> ${sel.lesson}</div>
          </div>
        </div>
      </div>`;
    screen.querySelectorAll(".wb-pill[data-filter]").forEach((el) => {
      el.addEventListener("click", () => {
        currentAgentFilter = el.getAttribute("data-filter");
        currentRow = 0;
        renderWorkbench();
      });
    });
    screen.querySelectorAll(".wb-row[data-row]").forEach((el) => {
      el.addEventListener("click", () => {
        currentRow = Number(el.getAttribute("data-row"));
        renderWorkbench();
      });
    });
  } else if (currentView === "search") {
    crumb.textContent = "<search · bm25+vector>";
    const preset = SEARCH_PRESETS[currentSearchIdx];
    const pillsHtml = SEARCH_PRESETS.map((p, i) => `
      <button type="button" class="wb-pill ${i === currentSearchIdx ? "is-active" : ""}" data-search="${i}">"${p.query}"</button>
    `).join("");
    const hitsHtml = preset.hits.map((h) => `
      <div class="wb-card">
        <div class="wb-card-head">
          <span><span class="${h.cls}">${h.agent}</span> · ${h.session}</span>
          <span class="c-emerald">score ${h.score} · ${h.turns}</span>
        </div>
        <div>${h.snippet}</div>
      </div>`).join("");
    screen.innerHTML = `
      <div class="wb-bar">
        <span class="wb-bar-label">Query:</span>
        ${pillsHtml}
      </div>
      <div class="c-muted" style="font-size:0.75rem;margin-bottom:0.55rem">$ agx search "${preset.query}" --limit 5  ·  ${preset.mode}</div>
      <div class="wb-diff-grid">${hitsHtml}</div>`;
    screen.querySelectorAll(".wb-pill[data-search]").forEach((el) => {
      el.addEventListener("click", () => {
        currentSearchIdx = Number(el.getAttribute("data-search"));
        renderWorkbench();
      });
    });
  } else if (currentView === "handoff") {
    crumb.textContent = "<handoff · envdiff>";
    const target = HANDOFF_TARGETS[currentHandoffTarget];
    const pillsHtml = Object.keys(HANDOFF_TARGETS).map((k) => `
      <button type="button" class="wb-pill ${k === currentHandoffTarget ? "is-active" : ""}" data-target="${k}">-> ${HANDOFF_TARGETS[k].name}</button>
    `).join("");
    const checksHtml = target.checks.map((c) => `
      <div><span class="${c.cls}">[${c.level}]</span> ${c.text}</div>
    `).join("");
    screen.innerHTML = `
      <div class="wb-bar">
        <span class="wb-bar-label">Target:</span>
        ${pillsHtml}
      </div>
      <div><span class="c-cyan">$</span> ${target.cmd}</div>
      <div class="wb-preview">${checksHtml}</div>`;
    screen.querySelectorAll(".wb-pill[data-target]").forEach((el) => {
      el.addEventListener("click", () => {
        currentHandoffTarget = el.getAttribute("data-target");
        renderWorkbench();
      });
    });
  } else if (currentView === "fork") {
    crumb.textContent = "<fork & diff>";
    const pillsHtml = `
      <button type="button" class="wb-pill ${currentForkMode === "diff" ? "is-active" : ""}" data-fork="diff">Side-by-Side Diff</button>
      <button type="button" class="wb-pill ${currentForkMode === "tree" ? "is-active" : ""}" data-fork="tree">Branch Lineage</button>
    `;
    const bodyHtml = currentForkMode === "diff"
      ? `<div class="wb-diff-grid">
          <div class="wb-card">
            <div class="wb-card-head"><span class="c-cyan">try-jwt (opencode)</span><span class="c-muted">forked @ turn 8</span></div>
            <div><span class="c-emerald">+</span> Stateless short-lived JWT (15m) + Redis revoke list</div>
            <div><span class="c-amber">~</span> Zero DB reads on hot path; needs Redis HA</div>
          </div>
          <div class="wb-card">
            <div class="wb-card-head"><span class="c-emerald">try-session (codex)</span><span class="c-muted">forked @ turn 8</span></div>
            <div><span class="c-emerald">+</span> Opaque cookie + single-flight RefreshGuard&lt;T&gt;</div>
            <div><span class="c-cyan">★</span> Chosen: instant revocation with zero extra infra</div>
          </div>
        </div>`
      : `<pre class="wb-code-block">claude-code:cc-auth-fix (Turns 1..8 — Root cause identified)
 ├── fork/try-jwt      [opencode]  -> 4 turns · stateless JWT prototype
 └── fork/try-session  [codex]     -> 5 turns · RefreshGuard&lt;T&gt; (merged)</pre>`;
    screen.innerHTML = `
      <div class="wb-bar">
        <span class="wb-bar-label">View:</span>
        ${pillsHtml}
      </div>
      <div class="c-muted" style="font-size:0.75rem">$ agx diff try-jwt try-session</div>
      ${bodyHtml}`;
    screen.querySelectorAll(".wb-pill[data-fork]").forEach((el) => {
      el.addEventListener("click", () => {
        currentForkMode = el.getAttribute("data-fork");
        renderWorkbench();
      });
    });
  } else if (currentView === "mcp") {
    crumb.textContent = "<mcp · json-rpc stdio>";
    const tool = MCP_TOOLS[currentMcpTool];
    const pillsHtml = Object.keys(MCP_TOOLS).map((k) => `
      <button type="button" class="wb-pill ${k === currentMcpTool ? "is-active" : ""}" data-mcp="${k}">${MCP_TOOLS[k].label}</button>
    `).join("");
    screen.innerHTML = `
      <div class="wb-bar">
        <span class="wb-bar-label">MCP Tool:</span>
        ${pillsHtml}
      </div>
      <div style="font-size:0.78rem"><span class="c-cyan">Call:</span> ${tool.req}</div>
      <pre class="wb-code-block">${tool.res}</pre>`;
    screen.querySelectorAll(".wb-pill[data-mcp]").forEach((el) => {
      el.addEventListener("click", () => {
        currentMcpTool = el.getAttribute("data-mcp");
        renderWorkbench();
      });
    });
  } else {
    crumb.textContent = "<skills · pr · e2ee sync>";
    const mode = SKILLS_MODES[currentSkillMode];
    const pillsHtml = Object.keys(SKILLS_MODES).map((k) => `
      <button type="button" class="wb-pill ${k === currentSkillMode ? "is-active" : ""}" data-skill="${k}">${SKILLS_MODES[k].label}</button>
    `).join("");
    screen.innerHTML = `
      <div class="wb-bar">
        <span class="wb-bar-label">Action:</span>
        ${pillsHtml}
      </div>
      <div class="c-emerald" style="font-size:0.78rem">${mode.cmd}</div>
      <pre class="wb-code-block">${mode.body}</pre>`;
    screen.querySelectorAll(".wb-pill[data-skill]").forEach((el) => {
      el.addEventListener("click", () => {
        currentSkillMode = el.getAttribute("data-skill");
        renderWorkbench();
      });
    });
  }
}

function setView(view) {
  currentView = view;
  document.querySelectorAll(".wb-tab").forEach((btn) => {
    const active = btn.getAttribute("data-view") === view;
    btn.classList.toggle("is-active", active);
    btn.setAttribute("aria-selected", String(active));
  });
  renderWorkbench();
}

function renderCap() {
  const cap = COPY[currentLang].caps[currentCap];
  const titleEl = document.getElementById("wfTitle");
  const labelEl = document.getElementById("wfCodeLabel");
  const codeEl = document.getElementById("wfCode");
  const ul = document.getElementById("wfPoints");
  if (titleEl) titleEl.textContent = cap.title;
  if (labelEl) labelEl.textContent = cap.label;
  if (codeEl) codeEl.textContent = cap.code;
  if (ul) ul.innerHTML = cap.points.map((p) => `<li>${p}</li>`).join("");
}

function renderInstall() {
  const el = document.getElementById("installCode");
  if (el) el.textContent = INSTALL_SNIPPETS[currentOs];
}

function applyLang(lang) {
  currentLang = lang;
  document.documentElement.lang = lang === "zh" ? "zh-CN" : "en";
  document.querySelectorAll("[data-i18n]").forEach((el) => {
    const key = el.getAttribute("data-i18n");
    if (COPY[lang][key]) el.textContent = COPY[lang][key];
  });
  document.querySelectorAll(".seg-btn[data-lang]").forEach((b) => {
    const active = b.getAttribute("data-lang") === lang;
    b.classList.toggle("is-active", active);
    b.setAttribute("aria-pressed", String(active));
  });
  renderCap();
  renderWorkbench();
}

function bindCopy(btn, getText) {
  if (!btn) return;
  let timer = null;
  btn.addEventListener("click", async () => {
    try {
      await navigator.clipboard.writeText(getText());
      btn.textContent = COPY[currentLang].copiedBtn;
      if (timer) clearTimeout(timer);
      timer = setTimeout(() => {
        btn.textContent = COPY[currentLang].copyBtn;
      }, 1500);
    } catch (_) {}
  });
}

document.querySelectorAll(".seg-btn[data-lang]").forEach((btn) => {
  btn.addEventListener("click", () => applyLang(btn.getAttribute("data-lang")));
});

document.querySelectorAll(".wb-tab").forEach((btn) => {
  btn.addEventListener("click", () => setView(btn.getAttribute("data-view")));
});

document.querySelectorAll(".seg-btn[data-cap]").forEach((btn) => {
  btn.addEventListener("click", () => {
    currentCap = btn.getAttribute("data-cap");
    document.querySelectorAll(".seg-btn[data-cap]").forEach((b) => {
      const active = b === btn;
      b.classList.toggle("is-active", active);
      b.setAttribute("aria-selected", String(active));
    });
    renderCap();
  });
});

document.querySelectorAll(".seg-btn[data-os]").forEach((btn) => {
  btn.addEventListener("click", () => {
    currentOs = btn.getAttribute("data-os");
    document.querySelectorAll(".seg-btn[data-os]").forEach((b) => {
      const active = b === btn;
      b.classList.toggle("is-active", active);
      b.setAttribute("aria-selected", String(active));
    });
    renderInstall();
  });
});

document.querySelectorAll(".step-copy").forEach((btn) => {
  bindCopy(btn, () => btn.getAttribute("data-cmd") || "");
});

const wb = document.getElementById("workbench");
if (wb) {
  wb.addEventListener("keydown", (e) => {
    if (currentView !== "hub") return;
    const filteredLen = (currentAgentFilter === "all"
      ? CONTEXT_ROWS
      : CONTEXT_ROWS.filter((r) => r.agent === currentAgentFilter)).length;
    if (!filteredLen) return;
    if (e.key === "j" || e.key === "ArrowDown") {
      currentRow = (currentRow + 1) % filteredLen;
      renderWorkbench();
      e.preventDefault();
    } else if (e.key === "k" || e.key === "ArrowUp") {
      currentRow = (currentRow - 1 + filteredLen) % filteredLen;
      renderWorkbench();
      e.preventDefault();
    }
  });
}

const header = document.getElementById("siteHeader");
window.addEventListener(
  "scroll",
  () => {
    if (header) header.classList.toggle("is-scrolled", window.scrollY > 18);
  },
  { passive: true }
);

if (!window.matchMedia("(prefers-reduced-motion: reduce)").matches) {
  const heroBg = document.getElementById("heroBackdrop");
  const prismImg = document.getElementById("prismImg");
  let targetX = 0;
  let targetY = 0;
  let curX = 0;
  let curY = 0;
  let rafId = null;

  const scheduleParallax = () => {
    if (rafId === null) {
      rafId = requestAnimationFrame(tickParallax);
    }
  };

  window.addEventListener(
    "pointermove",
    (e) => {
      targetX = (e.clientX / window.innerWidth - 0.5) * -14;
      targetY = (e.clientY / window.innerHeight - 0.5) * -10;
      scheduleParallax();
    },
    { passive: true }
  );
  window.addEventListener("scroll", scheduleParallax, { passive: true });

  const tickParallax = () => {
    rafId = null;
    curX += (targetX - curX) * 0.1;
    curY += (targetY - curY) * 0.1;
    const scrollY = window.scrollY;
    if (heroBg) {
      const heroShift = Math.min(scrollY * 0.16, 110);
      heroBg.style.transform = `translate3d(${curX.toFixed(2)}px, ${(curY + heroShift).toFixed(2)}px, 0) scale(1.06)`;
    }
    if (prismImg) {
      const rect = prismImg.parentElement.getBoundingClientRect();
      const progress = (window.innerHeight - rect.top) / (window.innerHeight + rect.height);
      const clamped = Math.max(0, Math.min(1, progress));
      const shiftPct = -9 + clamped * 9;
      prismImg.style.transform = `translate3d(0, ${shiftPct.toFixed(2)}%, 0)`;
    }
    if (Math.abs(targetX - curX) > 0.05 || Math.abs(targetY - curY) > 0.05) {
      rafId = requestAnimationFrame(tickParallax);
    }
  };
  scheduleParallax();
}

bindCopy(document.getElementById("wfCopyBtn"), () => COPY[currentLang].caps[currentCap].code);
bindCopy(document.getElementById("installCopyBtn"), () => INSTALL_SNIPPETS[currentOs]);

applyLang("zh");
renderInstall();

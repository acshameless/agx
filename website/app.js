const COPY = {
  zh: {
    navQuickstart: "三步上手",
    navWorkflow: "核心能力",
    navStorage: "同步与隐私",
    navInstall: "下载安装",
    heroTitle: "所有 AI 编程 Agent 的共享记忆与交接台",
    heroCopy: "不接管 Agent，不改动原生日志。在终端秒查全部历史与逐轮摘要，一键跨工具交接，并通过 MCP 让任意 Agent 自主回忆。",
    heroCta: "30 秒上手",
    wbHint: "点击左侧任意会话，右侧实时展示逐轮摘要列表与 Decisions / Lessons",
    qsHeading: "三步上手，平时零打扰",
    qsDesc: "单一 Rust 静态二进制，无需数据库或常驻服务。安装后三行命令即可把整机 Agent 接入共享记忆。",
    qs1Title: "一键接入本机全部 Agent",
    qs1Body: "自动检测 Claude Code、Codex、OpenCode、Reasonix、Hermes、Antigravity、Cline、Kiro、Gemini、Cursor、Windsurf，备份原配置后无损注册 MCP 与钩子。",
    qs2Title: "配置高速模型解锁王牌蒸馏",
    qs2Body: "推荐接入低价云端模型（如 deepseek-flash）或本地 Ollama，每次对话自动提取逐轮摘要列表、Decisions 与 Lessons；断网自动回退离线引擎。",
    qs3Title: "双入口随时检索、交接与回忆",
    qs3Body: "运行 agx 打开终端工作台秒查跨工具历史并一键 Handoff，或直接在任意 Agent 里提问，由它调用 agx mcp 精准召回历史轮次。",
    prismHeading: "全主流 Agent，同一套本地上下文记忆",
    prismDesc: "持续覆盖所有主流编程 Agent。原生目录严格只读，无论你在哪个工具或哪台电脑开工，推理脉络始终找得到、接得上、带得走。",
    entryHumanTitle: "人主动操作：高密度终端工作台",
    entryHumanBody: "不用翻十几个目录猜标题。打开 agx 即按工作区汇总全部历史，右侧直接浏览逐轮对话摘要列表与关键决策，按 H 生成带环境差异检查的 Handoff 包切给下一个 Agent。",
    entryAgentTitle: "Agent 自主调用：本地 MCP 记忆服务",
    entryAgentBody: "平时无需手动打开 agx。任务结束钩子自动蒸馏沉淀；你在 Codex、OpenCode 或 Claude Code 里直接询问昨天的接口方案，Agent 自动通过 MCP 按轮次精准取回上下文。",
    wfHeading: "核心工作流，一行命令直达",
    wfDesc: "个人多机无感接力，也支持按轮次脱敏分享给朋友或附带到代码评审。",
    capMcp: "MCP 跨工具回忆",
    capDistill: "逐轮摘要与蒸馏",
    capHandoff: "跨 Agent 交接",
    capShare: "脱敏分享与 PR 附件",
    copyBtn: "复制",
    copiedBtn: "已复制",
    stHeading: "个人多机同步与隐私防线",
    stDesc: "数据完全留在你自己的存储中。默认仅本机可见，显式共享前自动完成密钥脱敏、按轮次裁剪与 XChaCha20-Poly1305 客户端加密。",
    thBackend: "同步后端",
    thTargets: "支持媒介",
    thIsolation: "隔离方式",
    thSetup: "配置命令",
    stLocalTarget: "iCloud Drive、Dropbox、OneDrive、Syncthing、NAS",
    stLocalIso: "按 hosts/<host_id>/ 分目录原子写入，零冲突",
    stS3Target: "AWS S3、Cloudflare R2、MinIO、Backblaze B2、OSS",
    stS3Iso: "内置纯 Rust SigV4 客户端与离线本地缓存",
    stGitTarget: "GitHub、GitLab、Gitea 任意私有仓库",
    stGitIso: "白名单隔离与每主机永久分支 host/<id>",
    p1Title: "原生目录严格只读",
    p1Body: "绝不改写任何 Agent 原生日志与 SQLite 库，所有索引、摘要、分支与同步缓存均隔离在 ~/.agx/。",
    p2Title: "全链路密钥自动脱敏",
    p2Body: "同步正文、meta.json、PR 附件、SKILL.md 与出站模型请求统一擦除 API Key、PAT、JWT、AWS 凭据与数据库密码。",
    p3Title: "客户端零知识加密",
    p3Body: "支持 XChaCha20-Poly1305 与 Argon2id 客户端加密（含 AAD 域分离校验）及 --turns 按轮裁剪，云端只存密文。",
    inHeading: "下载单一静态二进制",
    inDesc: "支持 macOS、Linux 与 Windows，零外部运行时依赖。也支持在 ~/.agx/adapters/ 放置 TOML 配置扩展任意新 Agent。",
    releasesBtn: "查看全部版本 (GitHub Releases)",
    footerTag: "MIT License · 面向多 Agent 开发者的本地上下文与记忆引擎",
    footArch: "架构设计",
    footAdapter: "适配器指南",
    caps: {
      mcp: {
        title: "让任意 Agent 自主跨工具回忆历史决策",
        body: "跑一次 agx init，所有本机主流 Agent 自动接上本地 MCP 服务。当你在 Codex 或 OpenCode 里写代码时，直接提问即可精准召回昨天在 Claude Code 定下的方案。",
        points: [
          "通过标准 stdio JSON-RPC 2.0 暴露 search_sessions、get_handoff 与 read_transcript_range",
          "默认自动脱敏并按轮次精确加载，不把数百 KB 原始日志塞进窗口",
          "支持 Claude Code、Codex、OpenCode、Reasonix、Hermes、Antigravity、Cursor、Windsurf 等 11+ 工具一键接入"
        ],
        label: "MCP Memory Server",
        code: `# 一键自动检测本机 Agent 并注册 agx MCP 与钩子\nagx init\n\n# 也可手动启动本地 MCP 服务（限定工作区）\nagx mcp --workspace /path/to/repo`
      },
      distill: {
        title: "每次对话自动提取逐轮摘要列表，一键沉淀 SKILL.md",
        body: "配好高速云端模型（如 deepseek-flash）或本地 Ollama，任务结束自动提炼逐轮对话摘要列表、Decisions 与 Lessons；无需重翻聊天记录，还能把多次排障蒸馏为团队 SKILL.md。",
        points: [
          "支持 --distiller-preset deepseek | ollama | openai 一键配置模型",
          "所有出站请求先做密钥脱敏，断网或超时自动静默回退离线引擎",
          "内置 SQLite FTS5 BM25 与向量混合检索，支持跨语种语义召回"
        ],
        label: "Per-Turn Summary & Distill",
        code: `# 一键开启 DeepSeek / Ollama 高质量自动蒸馏\nagx config --distiller-preset deepseek\n\n# 跨全部 Agent 混合检索历史经验\nagx search "retry backoff jitter" --limit 5\n\n# 将多条排障记录蒸馏为可复用 SKILL.md\nagx distill --sessions cc-01,oc-04 \\\n  --format skill --output ./SKILL.md`
      },
      handoff: {
        title: "带四维 EnvDiff 的跨工具与跨设备无损交接",
        body: "用 Claude Code 定位根因，切给 Codex 重构，再交由 OpenCode 或 Reasonix 补测试。agx 自动比对路径、Git 分支、工具链与 MCP 差异，防止新 Agent 盲目覆盖代码。",
        points: [
          "自动匹配本地仓库路径并生成行号索引只读 transcript.md",
          "支持按轮次交接（--turns 4..12）或从第 N 轮分叉平行探索（agx fork）",
          "支持自定义 PreHandoff 钩子完成环境预检"
        ],
        label: "Cross-Agent Handoff",
        code: `# 将 Claude Code 会话无损交接给 Codex 并启动\nagx handoff cc-auth-fix --to codex --launch\n\n# 或从第 8 轮分叉出平行分支对比实现\nagx fork cc-auth-fix --from-turn 8 --name try-jwt --to opencode\nagx diff try-jwt try-session`
      },
      share: {
        title: "个人多机加密同步，随时脱敏分享给朋友或贴入 PR",
        body: "支持 Local/NAS、S3/R2、Git 三端存储。给自己用可开端到端加密；分享给朋友或贴到 PR 时，自动脱敏并只裁剪核心排查轮次。",
        points: [
          "agx pr 一键生成带逐轮摘要、决策与教训的 GitHub Markdown 附件",
          "正文与 meta.json 全链路脱敏，杜绝 API Key、JWT 与数据库密码外泄",
          "支持 --turns S..E 精细裁剪，只共享精华排查片段"
        ],
        label: "Redacted Share & PR",
        code: `# 生成脱敏 PR 思维链附件并复制到剪贴板\nagx pr cc-auth-fix --turns 4..10 --copy\n\n# 开启客户端 E2EE 并仅同步指定轮次\nagx config --e2ee true --passphrase-env AGX_E2EE_PASSPHRASE\nagx share cc-auth-fix --turns 4..10 --push`
      }
    }
  },
  en: {
    navQuickstart: "Quickstart",
    navWorkflow: "Workflows",
    navStorage: "Sync & Privacy",
    navInstall: "Install",
    heroTitle: "One local memory and handoff desk for every coding agent.",
    heroCopy: "Never wraps your agents. Never mutates native logs. Browse turn-by-turn summaries in your terminal, hand off across tools with EnvDiff, and let any agent recall past decisions over MCP.",
    heroCta: "Start in 30 seconds",
    wbHint: "Click any row on the left to inspect its live turn-by-turn summary list, Decisions, and Lessons",
    qsHeading: "Up and running in three steps.",
    qsDesc: "One static Rust binary with zero database or daemon required. Connect every coding agent on your machine in thirty seconds.",
    qs1Title: "Wire every installed agent at once",
    qs1Body: "Auto-detects Claude Code, Codex, OpenCode, Reasonix, Hermes, Antigravity, Cline, Kiro, Gemini CLI, Cursor, and Windsurf, backing up configs before registering MCP and hooks.",
    qs2Title: "Enable fast model distillation",
    qs2Body: "Point agx at a fast cloud model (like deepseek-flash) or local Ollama to extract per-turn summary lists, Decisions, and Lessons automatically, with seamless offline fallback.",
    qs3Title: "Use both entry points immediately",
    qs3Body: "Run agx for the terminal workbench to search and hand off context, or ask any coding agent directly and let it recall exact turns via agx mcp.",
    prismHeading: "Every mainstream coding agent, one local context memory.",
    prismDesc: "Continuously expanding across all major coding agents. Native directories stay strictly read-only while your reasoning stays searchable, transferable, and yours.",
    entryHumanTitle: "Human-led: high-density terminal workbench",
    entryHumanBody: "Stop digging through hidden directories and vague titles. Open agx to browse unified workspace history, scan turn-by-turn summary lists and Decisions, and press H to hand off cleanly.",
    entryAgentTitle: "Agent-led: local MCP memory server",
    entryAgentBody: "Zero daily overhead. Lifecycle hooks distill context in the background; ask Codex, OpenCode, or Claude Code about yesterday's design and it fetches the exact turns via MCP.",
    wfHeading: "Core workflows, one command away.",
    wfDesc: "Built for personal multi-machine relay as well as safe, redacted sharing with friends and reviewers.",
    capMcp: "MCP Recall",
    capDistill: "Turn Summaries & Distill",
    capHandoff: "Cross-Agent Handoff",
    capShare: "Share & PR Attachment",
    copyBtn: "Copy",
    copiedBtn: "Copied",
    stHeading: "Personal sync with strict privacy guardrails.",
    stDesc: "Your context stays on your own storage. Local-only by default; explicit sharing runs secret redaction, turn trimming, and optional XChaCha20-Poly1305 encryption before upload.",
    thBackend: "Backend",
    thTargets: "Supported targets",
    thIsolation: "Isolation",
    thSetup: "Configure command",
    stLocalTarget: "iCloud Drive, Dropbox, OneDrive, Syncthing, NAS",
    stLocalIso: "Atomic per-host directories under hosts/<host_id>/",
    stS3Target: "AWS S3, Cloudflare R2, MinIO, Backblaze B2, OSS",
    stS3Iso: "Pure-Rust SigV4 client with local offline cache",
    stGitTarget: "Any private GitHub, GitLab, or Gitea repository",
    stGitIso: "Allowlist isolation plus permanent host/<id> branch",
    p1Title: "Strictly read-only native dirs",
    p1Body: "Never modifies native agent logs or SQLite databases. All indexes, summaries, branches, and caches live strictly inside ~/.agx/.",
    p2Title: "Full-pipeline secret redaction",
    p2Body: "Scrubs API keys, PATs, JWTs, AWS credentials, and DB passwords across transcripts, meta.json, PR attachments, SKILL.md, and outbound model calls.",
    p3Title: "Zero-knowledge client encryption",
    p3Body: "Encrypts with XChaCha20-Poly1305 and Argon2id (with domain-separated AAD verification) and trims to --turns S..E before leaving your machine.",
    inHeading: "Single static binary, zero runtime dependencies.",
    inDesc: "Available for macOS, Linux, and Windows. Extend to any custom agent by dropping a declarative TOML file into ~/.agx/adapters/.",
    releasesBtn: "All releases on GitHub",
    footerTag: "MIT License · Local-first context & memory engine for AI coding agents",
    footArch: "Architecture",
    footAdapter: "Adapter Guide",
    caps: {
      mcp: {
        title: "Let any agent recall past decisions across tools.",
        body: "Run agx init once to wire local MCP across every detected agent. While coding in Codex or OpenCode, ask about yesterday's Claude Code decision and pull only the exact turns needed.",
        points: [
          "Exposes search_sessions, get_handoff, and read_transcript_range over JSON-RPC 2.0 stdio",
          "Redacted by default with turn-range slicing so raw logs never bloat context windows",
          "Auto-wires Claude Code, Codex, OpenCode, Reasonix, Hermes, Antigravity, Cursor, Windsurf, and more"
        ],
        label: "MCP Memory Server",
        code: `# Auto-detect installed agents and wire agx MCP + hooks\nagx init\n\n# Or run the local MCP server scoped to a workspace\nagx mcp --workspace /path/to/repo`
      },
      distill: {
        title: "Turn-by-turn summary lists and reusable SKILL.md.",
        body: "Configure a fast cloud model (like deepseek-flash) or local Ollama to distill per-turn summary lists, Decisions, and Lessons automatically, or turn solved incidents into SKILL.md playbooks.",
        points: [
          "One-command setup via --distiller-preset deepseek | ollama | openai",
          "Redacts secrets before every outbound call with automatic offline fallback",
          "Combines SQLite FTS5 BM25 with vector search for cross-lingual recall"
        ],
        label: "Per-Turn Summary & Distill",
        code: `# Enable fast DeepSeek or local Ollama distillation\nagx config --distiller-preset deepseek\n\n# Hybrid search across all local and synced agents\nagx search "retry backoff jitter" --limit 5\n\n# Distill multiple sessions into a reusable SKILL.md\nagx distill --sessions cc-01,oc-04 \\\n  --format skill --output ./SKILL.md`
      },
      handoff: {
        title: "Lossless cross-agent handoff with four-dimensional EnvDiff.",
        body: "Diagnose in Claude Code, refactor in Codex, and review in OpenCode or Reasonix. agx checks repo paths, git state, tools, and MCP servers so the next agent never hallucinates.",
        points: [
          "Matches local repositories automatically and writes a line-indexed transcript.md",
          "Supports --turns slicing and isolated branching under ~/.agx/forks/",
          "Runs optional PreHandoff hooks to validate local prerequisites"
        ],
        label: "Cross-Agent Handoff",
        code: `# Hand off a Claude Code session to Codex and launch\nagx handoff cc-auth-fix --to codex --launch\n\n# Or fork from turn 8 to compare parallel approaches\nagx fork cc-auth-fix --from-turn 8 --name try-jwt --to opencode\nagx diff try-jwt try-session`
      },
      share: {
        title: "Encrypted multi-machine sync and redacted PR attachments.",
        body: "Sync across your own machines via Local/NAS, S3/R2, or Git with optional E2EE, or generate trimmed, secret-redacted reasoning attachments for teammates and pull requests.",
        points: [
          "agx pr generates clean GitHub Markdown with turn summaries, Decisions, and Lessons",
          "Redacts both transcripts and meta.json before encryption or upload",
          "Use --turns S..E to share only the decisive troubleshooting turns"
        ],
        label: "Redacted Share & PR",
        code: `# Generate a redacted PR reasoning attachment and copy it\nagx pr cc-auth-fix --turns 4..10 --copy\n\n# Enable client-side E2EE and push a trimmed turn range\nagx config --e2ee true --passphrase-env AGX_E2EE_PASSPHRASE\nagx share cc-auth-fix --turns 4..10 --push`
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
      "1. Reproduce 401 refresh race → Found double token exchange in middleware",
      "2. Design RefreshGuard<T> → Single-flight lock with 30s expiry skew",
      "3. Add concurrent stress test → 50 parallel requests passed with 1 refresh"
    ],
    decision: "Introduced single-flight RefreshGuard<T> with 30s skew buffer",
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
      "1. Audit compute_backoff() → Unbounded 2**attempt risks float overflow",
      "2. Add 60s ceiling + full jitter → Prevents synchronized retry storms"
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
      "1. Trace SQLITE_BUSY spikes → HTTP calls held open write transactions",
      "2. Move network I/O outside tx → P99 write latency dropped 14x"
    ],
    decision: "Compute remote embeddings outside SQLite write transactions",
    lesson: "Never perform blocking network I/O while holding a write lock"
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
      "1. Capture tcpdump on worker-03 → Parallel A/AAAA conntrack collision",
      "2. Set ndots:2 + single-request-reopen → Zero 5s stalls over 24h"
    ],
    decision: "Switch pod dnsConfig to ndots:2 and single-request-reopen",
    lesson: "Check conntrack UDP races on Alpine/musl before scaling CoreDNS"
  }
];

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
let currentView = "context";
let currentRow = 0;
let currentCap = "mcp";
let currentOs = "macos";

function renderWorkbench() {
  const screen = document.getElementById("wbScreen");
  const crumb = document.getElementById("wbCrumb");
  if (!screen || !crumb) return;

  if (currentView === "context") {
    crumb.textContent = "<context · split-inspector>";
    const rowsHtml = CONTEXT_ROWS.map((r, i) => `
      <div class="wb-row ${i === currentRow ? "is-selected" : ""}" data-row="${i}">
        <span class="${r.cls}">${r.agent}</span>
        <span class="${r.syncCls}">${r.sync}</span>
        <span>${r.title}</span>
        <span class="c-muted">${r.time}</span>
      </div>`).join("");
    const sel = CONTEXT_ROWS[currentRow];
    const turnsHtml = sel.turns.map((t) => `<li>${t}</li>`).join("");
    screen.innerHTML = `
      <div class="wb-split">
        <div class="wb-list">
          <div class="wb-row wb-head">
            <span>Agent</span><span>Sync</span><span>Context</span><span>Time</span>
          </div>
          ${rowsHtml}
        </div>
        <div class="wb-inspector">
          <div class="wb-ins-title">Conversation Summary (${sel.turns.length} exchanges)</div>
          <ul class="wb-ins-list">${turnsHtml}</ul>
          <div class="wb-ins-meta">
            <div><span class="c-amber">Decision:</span> ${sel.decision}</div>
            <div><span class="c-cyan">Lesson:</span> ${sel.lesson}</div>
          </div>
        </div>
      </div>`;
    screen.querySelectorAll(".wb-row[data-row]").forEach((el) => {
      el.addEventListener("click", () => {
        currentRow = Number(el.getAttribute("data-row"));
        renderWorkbench();
      });
    });
  } else if (currentView === "handoff") {
    crumb.textContent = "<handoff-preflight>";
    const sel = CONTEXT_ROWS[currentRow];
    screen.innerHTML = `
      <div><span class="c-cyan">Source:</span> ${sel.agent} · ${sel.dir}</div>
      <div><span class="c-emerald">Target:</span> codex (matched local git repo on mac-studio)</div>
      <div class="wb-preview">
        <div><span class="c-emerald">[OK]</span> Git repo anchor matched · branch main · 0 uncommitted conflicts</div>
        <div><span class="c-amber">[WARN]</span> Source used MCP tool <code>postgres_query</code>; verify local MCP config</div>
        <div><span class="c-cyan">Artifacts:</span> ~/.agx/handoffs/${sel.agent}__session/handoff.md + indexed transcript.md</div>
      </div>`;
  } else if (currentView === "mcp") {
    crumb.textContent = "<mcp-server · stdio>";
    screen.innerHTML = `
      <div><span class="c-cyan">opencode</span> -&gt; <span class="c-emerald">agx.search_sessions</span>({ query: "oauth refresh race", mode: "hybrid" })</div>
      <div class="c-muted">  -&gt; hit: claude-code:cc-auth-fix (score 0.94, 14 turns, host: mac-studio)</div>
      <div style="margin-top:0.5rem"><span class="c-emerald">agx.read_transcript_range</span>({ session_id: "cc-auth-fix", start_turn: 9, end_turn: 11, redact: true })</div>
      <div class="wb-preview">
        <div><strong>Turn 10 · ASSISTANT</strong>: Finalized RefreshGuard&lt;T&gt; in src/auth/refresh.rs with single-flight exchange and 30s skew.</div>
        <div><span class="c-emerald">Result:</span> Loaded 3 redacted turns (420 tokens) without reading 180KB raw JSONL.</div>
      </div>`;
  } else {
    crumb.textContent = "<share-and-pr>";
    screen.innerHTML = `
      <div><span class="c-cyan">$</span> agx pr cc-auth-fix --turns 4..10 --copy</div>
      <div class="c-emerald">Copied redacted PR attachment (7/14 turns, 2 secrets redacted)</div>
      <div class="wb-preview">
        <div><strong>## Reasoning Context (agx)</strong></div>
        <div><span class="c-emerald">Turn-by-Turn Summary:</span> 1. Reproduced 401 race -&gt; 2. Added RefreshGuard&lt;T&gt; -&gt; 3. Verified 50 concurrent retries</div>
        <div><span class="c-amber">Key Decision:</span> Single-flight lock with 30s expiry skew · Zero API keys leaked</div>
      </div>`;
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
  document.getElementById("wfTitle").textContent = cap.title;
  document.getElementById("wfBody").textContent = cap.body;
  document.getElementById("wfCodeLabel").textContent = cap.label;
  document.getElementById("wfCode").textContent = cap.code;
  const ul = document.getElementById("wfPoints");
  ul.innerHTML = cap.points.map((p) => `<li>${p}</li>`).join("");
}

function renderInstall() {
  document.getElementById("installCode").textContent = INSTALL_SNIPPETS[currentOs];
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
    if (e.key === "j" || e.key === "ArrowDown") {
      currentRow = (currentRow + 1) % CONTEXT_ROWS.length;
      renderWorkbench();
      e.preventDefault();
    } else if (e.key === "k" || e.key === "ArrowUp") {
      currentRow = (currentRow - 1 + CONTEXT_ROWS.length) % CONTEXT_ROWS.length;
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

// On-demand 2.5D pointer + scroll parallax (stops when settled)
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
      heroBg.style.transform = `translate3d(${curX.toFixed(2)}px, ${(curY + heroShift).toFixed(2)}px, 0) scale(1.07)`;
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

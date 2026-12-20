const COPY = {
  zh: {
    navPrism: "理念",
    navQuickstart: "三步上手",
    navWorkflow: "日常用法",
    navStorage: "同步与隐私",
    navInstall: "下载",
    heroTitle: "让所有 AI Agent，共享同一个家",
    heroCopy: "在多个 Agent 之间来回切换，不必再重复交代上下文。思考、记忆、技能与记录，全都安静地留在你本地。",
    heroCta: "三步上手",
    heroInstall: "下载安装",
    wbHint: "点一点上面的标签和选项，提前感受 agx 的日常用法",
    prismHeading: "自然、中枢、唯一",
    prismDesc: "一束自然光穿过三棱镜，分出赤橙黄绿青蓝紫；你手里的每个 Agent 各有所长，背后却共用 ~/.agx/ 这一座安静的本地中枢。",
    entryHumanTitle: "你来翻看：打开终端就能用",
    entryHumanBody: "敲下 agx，所有项目的对话脉络、逐轮摘要和决定都在眼前，按 H 就能把现场交接给下一个 Agent。",
    entryAgentTitle: "Agent 自己查：接入即共享",
    entryAgentBody: "平时完全不用管它。你在 Codex 或 OpenCode 里随口一问，它自己就能翻出昨天在 Claude Code 里定好的方案。",
    qsHeading: "三步装好，平时几乎感觉不到它的存在",
    qsDesc: "单个可执行文件，不装数据库，也不占后台常驻。",
    qs1Title: "接入本机已有的 Agent",
    qs1Body: "自动认出你装过的 Agent，先备份原配置，再无损接进同一个家。",
    qs2Title: "顺手配一个轻量模型",
    qs2Body: "连上低价云端模型或本地 Ollama，聊完自动整理逐轮摘要与经验；没网也能离线跑。",
    qs3Title: "照常干活，需要时唤出",
    qs3Body: "随时敲 agx 打开终端翻记录、换工具接着干，或者直接让 Agent 自己去查。",
    wfHeading: "日常最常用的四件事",
    capMcp: "跨工具回忆",
    capDistill: "摘要与技能",
    capHandoff: "换 Agent 接着干",
    capShare: "同步与分享",
    copyBtn: "复制",
    copiedBtn: "已复制",
    stHeading: "你的记录，只留在你自己的地方",
    stDesc: "默认只在本地，不上传任何服务器；要跨设备同步时，直接接你自己的网盘、对象存储或私有仓库。",
    stLocalTarget: "iCloud · Syncthing · Dropbox · NAS",
    stS3Target: "AWS S3 · Cloudflare R2 · MinIO · B2",
    stGitTarget: "GitHub · GitLab · Gitea 私有仓库",
    p1Title: "绝不动你的原文件",
    p1Body: "所有 Agent 的原始日志只读不改，整理出来的索引和摘要都收在 ~/.agx/。",
    p2Title: "敏感信息自动抹掉",
    p2Body: "API Key、Token 和数据库密码在同步、分享或发给模型前都会自动清理。",
    p3Title: "加密后才离开本机",
    p3Body: "支持端到端加密（XChaCha20-Poly1305）和按轮次裁剪，云端只存密文。",
    inHeading: "一个文件，下载即用",
    inDesc: "支持 macOS、Linux 和 Windows；想接入其他小众 Agent，放一份 TOML 配置就行。",
    releasesBtn: "GitHub Releases",
    footerTag: "MIT License · 所有 AI Agent 的本地共享之家",
    footArch: "架构设计",
    footAdapter: "适配器指南",
    caps: {
      mcp: {
        title: "在任何 Agent 里，随口问起昨天的决定",
        points: [
          "跑完 agx init，每个 Agent 都能直接查共享记录",
          "只精准取出相关的几轮对话，不把整份原始日志塞进窗口"
        ],
        label: "MCP Hub",
        code: `# 认出本机已装的 Agent，一键接进共享中枢\nagx init\n\n# 也可以只针对当前项目启动 MCP 服务\nagx mcp --workspace /path/to/repo`
      },
      distill: {
        title: "不用翻几百行聊天记录，踩过的坑一键变成 SKILL",
        points: [
          "每次对话自动按轮次整理要点，关键决定和教训一起留档",
          "支持关键词与语义混合搜过去，也能把多次排障合成 SKILL.md"
        ],
        label: "Summary & Skills",
        code: `# 配一个轻量模型帮你在后台整理摘要\nagx config --distiller-preset deepseek\n\n# 跨全部 Agent 搜过去的排查记录\nagx search "retry backoff jitter" --limit 5\n\n# 把几次踩坑合成为一份团队可复用的 SKILL.md\nagx distill --sessions cc-01,oc-04 --format skill -o ./SKILL.md`
      },
      handoff: {
        title: "换工具、换电脑，现场和思路都不丢",
        points: [
          "交接前先帮你核对目录、Git 分支和 MCP 环境，避免新 Agent 瞎改",
          "可以从第 N 轮分叉出两条路，让两个 Agent 同时试不同方案"
        ],
        label: "Handoff & Fork",
        code: `# 把 Claude Code 的现场交给 Codex 接着写\nagx handoff cc-auth-fix --to codex --launch\n\n# 从第 8 轮分叉，让 OpenCode 顺手试试另一条思路\nagx fork cc-auth-fix --from-turn 8 --name try-jwt --to opencode`
      },
      share: {
        title: "自己多台电脑同步，也能放心发给朋友或贴进 PR",
        points: [
          "一键导出干净的排查摘要附在 PR 里，讲清当初为什么这么改",
          "发出去之前自动抹掉密钥，还能只挑关键的几轮分享"
        ],
        label: "Sync & Share",
        code: `# 复制一份脱敏后的 PR 排查摘要\nagx pr cc-auth-fix --turns 4..10 --copy\n\n# 加密后只同步关键的几轮到自己的存储\nagx share cc-auth-fix --turns 4..10 --push`
      }
    }
  },
  en: {
    navPrism: "Philosophy",
    navQuickstart: "Quickstart",
    navWorkflow: "Daily Use",
    navStorage: "Sync & Privacy",
    navInstall: "Download",
    heroTitle: "One shared home for every AI agent.",
    heroCopy: "Switch between coding agents without repeating yourself. Their thinking, memory, skills, and history stay quietly together on your machine.",
    heroCta: "Get started",
    heroInstall: "Download",
    wbHint: "Click through the 6 tabs and inner pills to try every agx workflow",
    prismHeading: "Natural. Central. Singular.",
    prismDesc: "One beam of natural light splits cleanly through a prism into seven colors—each agent plays to its strength while sharing ~/.agx/ as one quiet local home.",
    entryHumanTitle: "For you: a calm terminal desk",
    entryHumanBody: "Run agx to scan every project's conversation history, turn summaries, and decisions—then press H to hand the baton to another agent.",
    entryAgentTitle: "For your agents: shared on demand",
    entryAgentBody: "Stays out of your way all day. Ask Codex or OpenCode about yesterday's design and it quietly pulls the exact turns from Claude Code.",
    qsHeading: "Set up in three steps, then forget it's there.",
    qsDesc: "One standalone binary. No database to maintain, no daemon to babysit.",
    qs1Title: "Connect the agents you already use",
    qs1Body: "Finds installed agents automatically, backs up existing configs, and brings them into one home.",
    qs2Title: "Attach a lightweight model",
    qs2Body: "Point to a fast cloud model or local Ollama to distill turn summaries and lessons automatically, with offline fallback.",
    qs3Title: "Work normally, call it when needed",
    qs3Body: "Run agx whenever you want to browse history or switch tools—or let any agent look things up over MCP.",
    wfHeading: "Four things you'll use every day.",
    capMcp: "Cross-Agent Recall",
    capDistill: "Summaries & Skills",
    capHandoff: "Switch Agents",
    capShare: "Sync & Share",
    copyBtn: "Copy",
    copiedBtn: "Copied",
    stHeading: "Your history stays where you put it.",
    stDesc: "Local-only by default, with no hosted servers. When you want multi-machine sync, bring your own folder, bucket, or private repo.",
    stLocalTarget: "iCloud · Syncthing · Dropbox · NAS",
    stS3Target: "AWS S3 · Cloudflare R2 · MinIO · B2",
    stGitTarget: "Private GitHub · GitLab · Gitea",
    p1Title: "Never touches native files",
    p1Body: "Agent logs stay strictly read-only. Every index and summary lives cleanly under ~/.agx/.",
    p2Title: "Secrets scrubbed automatically",
    p2Body: "API keys, tokens, and database passwords are stripped before sync, sharing, or model calls.",
    p3Title: "Encrypted before it leaves",
    p3Body: "Optional XChaCha20-Poly1305 encryption plus turn-range slicing keeps cloud buckets ciphertext-only.",
    inHeading: "One binary, ready to run.",
    inDesc: "Works on macOS, Linux, and Windows. Drop a small TOML file in ~/.agx/adapters/ to add any other agent.",
    releasesBtn: "GitHub Releases",
    footerTag: "MIT License · One shared local home for AI coding agents",
    footArch: "Architecture",
    footAdapter: "Adapter Guide",
    caps: {
      mcp: {
        title: "Ask any agent about yesterday's decision.",
        points: [
          "Run agx init once so every agent can look up shared history",
          "Loads only the exact turns needed instead of dumping raw logs"
        ],
        label: "MCP Hub",
        code: `# Detect installed agents and connect them to one local hub\nagx init\n\n# Or scope the MCP hub to a single repository\nagx mcp --workspace /path/to/repo`
      },
      distill: {
        title: "Skip scrolling raw logs—turn fixes into reusable skills.",
        points: [
          "Summarizes every conversation turn-by-turn with key decisions",
          "Search with BM25 + vectors, or distill solved sessions into SKILL.md"
        ],
        label: "Summary & Skills",
        code: `# Attach a fast model to summarize conversations in the background\nagx config --distiller-preset deepseek\n\n# Search across every agent's history\nagx search "retry backoff jitter" --limit 5\n\n# Distill solved debugging runs into a reusable SKILL.md\nagx distill --sessions cc-01,oc-04 --format skill -o ./SKILL.md`
      },
      handoff: {
        title: "Switch tools or machines without losing the thread.",
        points: [
          "Checks repo path, git branch, and MCP tools before the next agent starts",
          "Fork from turn N to let two agents explore competing designs in parallel"
        ],
        label: "Handoff & Fork",
        code: `# Hand a Claude Code session to Codex and launch right into it\nagx handoff cc-auth-fix --to codex --launch\n\n# Fork from turn 8 so OpenCode can try an alternate design\nagx fork cc-auth-fix --from-turn 8 --name try-jwt --to opencode`
      },
      share: {
        title: "Sync across your own machines, or attach context to a PR.",
        points: [
          "Export clean, redacted reasoning summaries for teammates and reviewers",
          "Scrubs secrets automatically and trims to just the turns that matter"
        ],
        label: "Sync & Share",
        code: `# Copy a redacted reasoning summary for your pull request\nagx pr cc-auth-fix --turns 4..10 --copy\n\n# Encrypt and push only the decisive turns to your storage\nagx share cc-auth-fix --turns 4..10 --push`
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

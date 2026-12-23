const COPY = {
  zh: {
    navRelay: "中继原理",
    navKeyboard: "交互与快捷键",
    navMcp: "MCP 互通",
    navFeatures: "特性",
    navFaq: "FAQ",
    navInstall: "安装",
    heroLine1: "每个 Agent 各司其职。",
    heroLine2: "所有上下文，归于一处。",
    heroLede: "agx 是多 Agent 的共享中枢与中继层。把不同 Agent 的思考、记忆、技能与对话收在一起，随时检索、分叉，也能在任意 Agent 与设备之间无缝接力。",
    heroCta: "安装 agx",
    heroGh: "查看 GitHub",
    heroMeta: "macOS · Linux · Windows · 开源免费 · 无需账号",
    vContext: "会话与摘要",
    vHandoff: "跨 Agent 交接",
    vBranches: "分叉与对比",
    vSearch: "混合检索",
    vMcp: "MCP 与同步",
    vHelp: "快捷键",
    kMove: "上下移动",
    kAgent: "切换 Agent",
    kSearch: "混合搜索",
    kHandoff: "交接",
    kBranch: "分支",
    kHelp: "全部键位",
    stat1: "内置主流 Agent 适配器，TOML 任意扩展",
    stat2: "原生目录零改写，始终严格只读",
    stat3: "本地目录、S3 / R2 与私有 Git 自由同步",
    stat4: "密钥自动脱敏 + XChaCha20 端到端加密",
    relayTitle: "从任意 Agent 出发，在任意 Agent 续写。",
    relayLede: "左侧聚合不同 Agent 的思考、记忆与历史，收束为一束纯粹的上下文；右侧按需中继分发给下一个 Agent 或另一台设备——不绑定厂商，也不割裂思路。",
    relayL: "Claude · Codex · OpenCode · Cline · …",
    relayR: "任意 Agent · 任意设备 · 团队协作者",
    kbTitle: "始终顺手，全键盘驱动。",
    kbDesc: "不接管你的 Agent，也不打断当前终端流。随时唤出 agx，几下按键就能定位上下文并安全交接。",
    mcpTitle: "不必手动翻找，Agent 自己查。",
    mcpDesc: "运行一次 agx init，本机主流 Agent 自动接入本地 MCP 中枢。你在任意 Agent 中随口提问，它只拉取精准脱敏后的几轮上下文。",
    mcpT1: "跨 Agent 混合检索，按相关度返回会话与轮次范围",
    mcpT2: "按起止轮次精准读取，默认自动脱敏，不塞爆上下文窗口",
    mcpT3: "返回带环境差异检查、关键决策与教训的结构化交接包",
    mcpT4: "列出 ~/.agx/forks/ 下全部平行分叉及其血缘关系",
    featTitle: "为多 Agent 日常打磨的细节。",
    b1Title: "单一静态编译，无后台常驻",
    b1Desc: "不依赖 Node、Python 或外部数据库。启动即开，退出即释放，内置纯 Rust SigV4 S3/R2 客户端与 SQLite FTS5。",
    b2Title: "逐轮摘要自动整理，踩坑沉淀为 SKILL.md",
    b2Desc: "支持 DeepSeek、OpenAI 或本地 Ollama（--distiller-preset），对话结束异步提取逐轮摘要、Decisions 与 Lessons；离线自动降级。多条排障记录一键合成为团队可复用的 SKILL.md。",
    b3Title: "平行分叉与 Diff",
    b3Desc: "从第 N 轮 agx fork 出两个分支，交给不同 Agent 并行探索，再用 agx diff 对比思路。",
    b4Title: "脱敏 PR 思维链",
    b4Desc: "agx pr cc-auth-fix --turns 4..10 --copy 一键生成干净的排查摘要附在 PR 里，讲清当初为什么这么改。",
    b5Title: "TOML 声明式扩展",
    b5Desc: "任何新 Agent 只需在 ~/.agx/adapters/ 放置一份 TOML 即可接入统一检索与交接，无需重新编译。",
    b6Title: "多机与团队自由同步",
    b6Desc: "直连 iCloud / Syncthing、AWS S3 / Cloudflare R2 或私有 Git 仓库，按主机隔离，零合并冲突。",
    privTitle: "你的上下文，始终留在你手里。",
    privDesc: "没有云端托管服务，没有账号体系。默认完全留在本地，需要跨设备同步或分享给协作者时，数据直接走你自己的存储。",
    st1: "iCloud Drive · Syncthing · Dropbox · NAS",
    st2: "AWS S3 · Cloudflare R2 · MinIO · Backblaze B2",
    st3: "GitHub · GitLab · Gitea 私有仓库（每主机独立分支）",
    faqTitle: "常见问题",
    q1: "agx 会修改或接管我的 Agent 吗？",
    a1: "不会。agx 对所有 Agent 的原生会话历史与数据库保持严格只读，也不会包裹或代理你的 Agent 进程；所有索引、逐轮摘要、分叉与同步缓存都隔离存放在 ~/.agx/。仅在你显式运行 agx init（自动生成 .agx.bak 备份）或 agx skills install 时，才会写入对应的 MCP/Hook 配置或技能目录。",
    q2: "支持哪些 AI Agent？未内置的工具能接入吗？",
    a2: "内置 9 款主流适配器：Claude Code、Codex、OpenCode、Reasonix、Hermes、Antigravity、Cline、Kiro、Gemini CLI。Cursor、Windsurf、Aider 或其他保存本地 JSON / JSONL / SQLite 记录的工具，只需在 ~/.agx/adapters/ 放置一份声明式 TOML 配置即可接入。",
    q3: "必须配置云端模型才能使用吗？",
    a3: "不需要。agx 内置离线启发式摘要与 SQLite FTS5 全文检索，断网也能完整使用。配置低价高速云端模型（如 deepseek-chat）或本地 Ollama 后，会自动升级为更精准的逐轮摘要、决策提取与语义混合检索。",
    q4: "跨电脑同步时如何保证密钥不泄露？",
    a4: "默认所有记录仅本机可见，只有显式共享的会话才会同步。推送前会自动扫描并擦除常见 API Key、PAT、JWT、AWS 凭据与数据库连接串；开启 E2EE 后会在离开本机前完成 XChaCha20-Poly1305 客户端加密。",
    closeTitle: "多 Agent 协作，从此不断线。",
    copyBtn: "复制",
    copiedBtn: "已复制",
    releasesBtn: "查看 GitHub Releases",
    footerTag: "MIT License · 多 Agent 共享中枢与中继层",
    footArch: "架构设计",
    footAdapter: "适配器指南"
  },
  en: {
    navRelay: "Relay",
    navKeyboard: "Shortcuts",
    navMcp: "MCP",
    navFeatures: "Features",
    navFaq: "FAQ",
    navInstall: "Install",
    heroLine1: "Every agent runs free.",
    heroLine2: "One home holds it all.",
    heroLede: "agx is the shared hub and relay for all your AI agents. Keep their reasoning, memory, skills, and history together—searchable, forkable, and ready to hand off across agents and machines.",
    heroCta: "Install agx",
    heroGh: "View on GitHub",
    heroMeta: "macOS · Linux · Windows · Open source · No account",
    vContext: "Context",
    vHandoff: "Handoff",
    vBranches: "Branches",
    vSearch: "Search",
    vMcp: "MCP & Sync",
    vHelp: "Shortcuts",
    kMove: "Move",
    kAgent: "Agent",
    kSearch: "Search",
    kHandoff: "Handoff",
    kBranch: "Branches",
    kHelp: "All keys",
    stat1: "Built-in agents, extensible via declarative TOML",
    stat2: "Native session histories never mutated—strictly read-only",
    stat3: "Sync backends: Local folder, S3 / R2, Private Git",
    stat4: "Automatic secret redaction + XChaCha20 encryption",
    relayTitle: "Start in one agent. Continue in any other.",
    relayLede: "Converge scattered history, decisions, and skills from every agent into one clean hub—then relay verified context out to whichever agent or machine comes next.",
    relayL: "Claude · Codex · OpenCode · Cline · …",
    relayR: "Any agent · Any machine · Teammates",
    kbTitle: "Always one key away.",
    kbDesc: "Never wraps your agents or breaks your terminal flow. Summon agx anytime to locate context and hand it off cleanly.",
    mcpTitle: "No digging required. Agents query it directly.",
    mcpDesc: "Run agx init once to wire installed agents into the local MCP hub. Ask any agent about past work and it pulls only the exact redacted turns.",
    mcpT1: "Hybrid search across all agents returning ranked sessions and turn ranges",
    mcpT2: "Reads exact start..end turns, redacted by default so raw logs never bloat context",
    mcpT3: "Returns a structured handoff pack with 4D EnvDiff, Decisions, and Lessons",
    mcpT4: "Lists all forked branches under ~/.agx/forks/ with full lineage",
    featTitle: "Built for multi-agent everyday work.",
    b1Title: "Single static binary, zero daemon",
    b1Desc: "No Node, Python, or external database. Starts instantly, exits cleanly, with pure-Rust SigV4 S3/R2 and SQLite FTS5 built in.",
    b2Title: "Per-turn summaries distilled into SKILL.md",
    b2Desc: "Connect DeepSeek, OpenAI, or local Ollama (--distiller-preset) to extract turn summaries, Decisions, and Lessons asynchronously, with offline fallback and one-command SKILL.md synthesis.",
    b3Title: "Parallel forks & diff",
    b3Desc: "Fork from turn N with agx fork so two agents explore competing designs, then compare with agx diff.",
    b4Title: "Redacted PR reasoning",
    b4Desc: "Run agx pr cc-auth-fix --turns 4..10 --copy to attach clean troubleshooting context straight to a pull request.",
    b5Title: "Declarative TOML adapters",
    b5Desc: "Drop a small TOML file into ~/.agx/adapters/ to connect any other agent without recompiling.",
    b6Title: "Sync on your own terms",
    b6Desc: "Use iCloud / Syncthing, AWS S3 / Cloudflare R2, or private Git—isolated per host with zero merge conflicts.",
    privTitle: "Your context stays yours.",
    privDesc: "No hosted servers, no accounts. Everything stays local by default; when syncing across machines or sharing, traffic goes directly to your own storage.",
    st1: "iCloud Drive · Syncthing · Dropbox · NAS",
    st2: "AWS S3 · Cloudflare R2 · MinIO · Backblaze B2",
    st3: "GitHub · GitLab · Gitea private repo (per-host branches)",
    faqTitle: "Questions",
    q1: "Does agx modify or wrap my agents?",
    a1: "Never. Native agent session histories and databases remain strictly read-only, and agx never proxies your agent processes. All indexes, summaries, forks, and caches stay isolated under ~/.agx/. Native config or skill dirs are only touched when you explicitly run agx init (with .agx.bak backups) or agx skills install.",
    q2: "Which AI agents are supported?",
    a2: "9 built-in adapters ship out of the box: Claude Code, Codex, OpenCode, Reasonix, Hermes, Antigravity, Cline, Kiro, and Gemini CLI. Cursor, Windsurf, Aider, or any other tool storing JSON, JSONL, or SQLite locally can be added via a declarative TOML file in ~/.agx/adapters/.",
    q3: "Do I need a cloud LLM key to use agx?",
    a3: "No. Offline heuristic summaries and SQLite FTS5 search work out of the box with zero network calls. Adding a fast cloud model or local Ollama upgrades summaries to structured per-turn lists and hybrid vector recall.",
    q4: "How are secrets protected during sync?",
    a4: "Everything stays local-only unless explicitly shared. Before leaving your machine, agx strips API keys, PATs, JWTs, AWS credentials, and DB URLs—and optionally encrypts with XChaCha20-Poly1305.",
    closeTitle: "Switch agents. Never lose the thread.",
    copyBtn: "Copy",
    copiedBtn: "Copied",
    releasesBtn: "View GitHub Releases",
    footerTag: "MIT License · Shared hub & relay for AI agents",
    footArch: "Architecture",
    footAdapter: "Adapter Guide"
  }
};

const SESSIONS = [
  {
    agent: "claude",
    cls: "t-claude",
    sync: "S3",
    syncCls: "t-ok",
    dir: "~/api-gateway",
    title: "Fix OAuth refresh race under concurrent 401 retries",
    time: "14:22",
    turns: [
      "1. Reproduce 401 race → Double token exchange in middleware",
      "2. Add RefreshGuard<T> → Single-flight watch channel + 30s skew",
      "3. Stress test → 50 parallel 401s triggered exactly 1 refresh"
    ],
    decision: "Single-flight RefreshGuard<T> with 30s expiry skew",
    lesson: "Verify clock skew before invalidating pooled refresh tokens"
  },
  {
    agent: "opencode",
    cls: "t-cyan",
    sync: "LOC",
    syncCls: "t-muted",
    dir: "~/demo-project",
    title: "Cap exponential backoff and add full jitter in app.py",
    time: "13:05",
    turns: [
      "1. Audit compute_backoff() → Unbounded 2**attempt float risk",
      "2. Add 60s ceiling + full jitter → Eliminates retry storms"
    ],
    decision: "Cap retry delay at 60s with full random jitter",
    lesson: "Never ship exponential backoff without an explicit ceiling"
  },
  {
    agent: "codex",
    cls: "t-ok",
    sync: "S3",
    syncCls: "t-ok",
    dir: "~/billing-svc",
    title: "Resolve SQLite WAL busy lock during webhook bursts",
    time: "11:40",
    turns: [
      "1. Trace SQLITE_BUSY → Remote embedding HTTP held write tx open",
      "2. Move network I/O outside tx → P99 write latency dropped 14x"
    ],
    decision: "Compute remote embeddings outside SQLite write transactions",
    lesson: "Never run blocking network I/O while holding a write lock"
  },
  {
    agent: "reasonix",
    cls: "t-violet",
    sync: "E2E",
    syncCls: "t-warn",
    dir: "~/k8s-netpol",
    title: "Trace CoreDNS intermittent 5s timeout on Alpine pods",
    time: "09:18",
    turns: [
      "1. Capture tcpdump → Parallel A/AAAA conntrack UDP collision",
      "2. Set ndots:2 + single-request-reopen → Zero 5s stalls over 24h"
    ],
    decision: "Configure pod dnsConfig with ndots:2 and single-request-reopen",
    lesson: "Check Alpine/musl conntrack races before scaling CoreDNS"
  }
];

const AGENTS_CYCLE = ["all", "claude", "opencode", "codex", "reasonix"];
const SEARCH_QUERIES = [
  {
    q: "oauth refresh race",
    meta: "BM25 + Vector · 14ms",
    hits: [
      { agent: "claude", cls: "t-claude", id: "cc-auth-fix", score: "0.94", turns: "9..11", text: "Single-flight RefreshGuard&lt;T&gt; using tokio::sync::watch with 30s skew." },
      { agent: "codex", cls: "t-ok", id: "cx-jwt-test", score: "0.78", turns: "4..6", text: "50-request concurrency test verifying single upstream token refresh." }
    ]
  },
  {
    q: "sqlite wal busy lock",
    meta: "BM25 + Vector · 11ms",
    hits: [
      { agent: "codex", cls: "t-ok", id: "cx-billing-wal", score: "0.96", turns: "2..5", text: "Moved remote embedding HTTP outside SQLite write tx; P99 latency -14x." },
      { agent: "opencode", cls: "t-cyan", id: "oc-retry-cap", score: "0.81", turns: "1..2", text: "Configured busy_timeout=5000ms with full jittered backoff." }
    ]
  },
  {
    q: "coredns 5s timeout",
    meta: "BM25 + Vector · 9ms",
    hits: [
      { agent: "reasonix", cls: "t-violet", id: "rx-k8s-dns", score: "0.97", turns: "3..7", text: "Parallel A/AAAA conntrack collision fixed via ndots:2 + single-request-reopen." },
      { agent: "claude", cls: "t-claude", id: "cc-helm-chart", score: "0.72", turns: "12..13", text: "Rolled out dnsConfig patch across staging and production Helm charts." }
    ]
  }
];

const HANDOFFS = {
  codex: {
    cmd: "agx handoff cc-auth-fix --to codex --turns 4..12 --launch",
    lines: [
      ["OK", "t-ok", "Git repo matched ~/api-gateway (branch main, 0 dirty files)"],
      ["OK", "t-ok", "Toolchain parity: rustc 1.84, cargo, docker detected"],
      ["WARN", "t-warn", "Source used MCP server `postgres_query`; check ~/.codex/config.toml"],
      ["OK", "t-cyan", "Generated ~/.agx/handoffs/cc-auth-fix/handoff.md + indexed transcript.md"]
    ]
  },
  opencode: {
    cmd: "agx handoff cc-auth-fix --to opencode --turns 4..12 --launch",
    lines: [
      ["OK", "t-ok", "Git repo matched ~/api-gateway (HEAD f9c0487)"],
      ["OK", "t-ok", "OpenCode MCP already wired to local `agx mcp`"],
      ["OK", "t-ok", "PreHandoff hook exited 0 · 2 secrets scrubbed"],
      ["OK", "t-cyan", "Context sliced to 9 core turns (1,180 tokens)"]
    ]
  },
  claude: {
    cmd: "agx handoff rx-k8s-dns --to claude-code --launch",
    lines: [
      ["OK", "t-ok", "Cross-machine bundle pulled from Cloudflare R2 (linux-dev → mac-studio)"],
      ["WARN", "t-warn", "Auto-remapped /srv/k8s-netpol → ~/k8s-netpol"],
      ["OK", "t-ok", "Decrypted locally via XChaCha20-Poly1305 (AAD verified)"],
      ["OK", "t-cyan", "Ready to resume in Claude Code with per-turn summaries"]
    ]
  }
};

const INSTALL_SNIPPETS = {
  macos: `# macOS (Apple Silicon)
mkdir -p ~/.local/bin
curl -fsSL https://github.com/acshameless/agx/releases/latest/download/agx-darwin-arm64 -o ~/.local/bin/agx
chmod +x ~/.local/bin/agx
export PATH="$HOME/.local/bin:$PATH"
agx init && agx`,
  linux: `# Linux (x86_64)
mkdir -p ~/.local/bin
curl -fsSL https://github.com/acshameless/agx/releases/latest/download/agx-linux-amd64 -o ~/.local/bin/agx
chmod +x ~/.local/bin/agx
export PATH="$HOME/.local/bin:$PATH"
agx init && agx`,
  windows: `# Windows (PowerShell)
Invoke-WebRequest -Uri "https://github.com/acshameless/agx/releases/latest/download/agx-windows-amd64.exe" -OutFile "$HOME\\agx.exe"
& "$HOME\\agx.exe" init`,
  source: `# Build from source (Rust 1.88+)
git clone https://github.com/acshameless/agx.git
cd agx && cargo install --path .
agx init && agx`
};

let lang = "zh";
let view = "context";
let rowIdx = 0;
let agentIdx = 0;
let searchIdx = 0;
let handoffTarget = "codex";
let mcpMode = "mcp";
let os = "macos";

function filteredSessions() {
  const f = AGENTS_CYCLE[agentIdx];
  return f === "all" ? SESSIONS : SESSIONS.filter((s) => s.agent === f);
}

function renderTui() {
  const body = document.getElementById("tuiBody");
  const status = document.getElementById("tuiStatus");
  if (!body || !status) return;

  document.querySelectorAll(".tui-view-btn").forEach((b) => {
    const active = b.getAttribute("data-view") === view;
    b.classList.toggle("is-active", active);
    b.setAttribute("aria-selected", String(active));
  });

  if (view === "context") {
    const list = filteredSessions();
    if (rowIdx >= list.length) rowIdx = 0;
    const sel = list[rowIdx] || SESSIONS[0];
    status.textContent = `<context> · filter:${AGENTS_CYCLE[agentIdx]} · ${rowIdx + 1}/${list.length}`;
    const pills = AGENTS_CYCLE.map((a, i) => `
      <button type="button" class="tui-pill ${i === agentIdx ? "is-active" : ""}" data-agent="${i}">${a}</button>
    `).join("");
    const rows = list.map((s, i) => `
      <div class="tui-row ${i === rowIdx ? "is-selected" : ""}" data-row="${i}">
        <span class="${s.cls}">${s.agent}</span>
        <span class="${s.syncCls}">${s.sync}</span>
        <span>${s.title}</span>
        <span class="t-muted">${s.time}</span>
      </div>`).join("");
    const turns = sel.turns.map((t) => `<li>${t}</li>`).join("");
    body.innerHTML = `
      <div class="tui-bar">
        <span class="t-muted">t:</span>${pills}
      </div>
      <div class="tui-split">
        <div class="tui-list">
          <div class="tui-row tui-head"><span>Agent</span><span>Sync</span><span>Session</span><span>Time</span></div>
          ${rows}
        </div>
        <div class="tui-inspector">
          <div class="ins-title">Conversation Summary (${sel.turns.length} turns · ${sel.dir})</div>
          <ul class="ins-turns">${turns}</ul>
          <div class="ins-meta">
            <div><span class="t-warn">Decision:</span> ${sel.decision}</div>
            <div><span class="t-cyan">Lesson:</span> ${sel.lesson}</div>
          </div>
        </div>
      </div>`;
    body.querySelectorAll("[data-agent]").forEach((el) => {
      el.addEventListener("click", () => {
        agentIdx = Number(el.getAttribute("data-agent"));
        rowIdx = 0;
        renderTui();
      });
    });
    body.querySelectorAll("[data-row]").forEach((el) => {
      el.addEventListener("click", () => {
        rowIdx = Number(el.getAttribute("data-row"));
        renderTui();
      });
    });
  } else if (view === "handoff") {
    const h = HANDOFFS[handoffTarget];
    status.textContent = `<handoff · envdiff> · target:${handoffTarget}`;
    const pills = Object.keys(HANDOFFS).map((k) => `
      <button type="button" class="tui-pill ${k === handoffTarget ? "is-active" : ""}" data-target="${k}">→ ${k}</button>
    `).join("");
    const lines = h.lines.map(([lvl, cls, txt]) => `<div><span class="${cls}">[${lvl}]</span> ${txt}</div>`).join("");
    body.innerHTML = `
      <div class="tui-bar"><span class="t-muted">Target:</span>${pills}</div>
      <div><span class="t-accent">$</span> ${h.cmd}</div>
      <div class="tui-pre">${lines}</div>`;
    body.querySelectorAll("[data-target]").forEach((el) => {
      el.addEventListener("click", () => {
        handoffTarget = el.getAttribute("data-target");
        renderTui();
      });
    });
  } else if (view === "branches") {
    status.textContent = `<branches · fork & diff>`;
    body.innerHTML = `
      <div><span class="t-accent">$</span> agx diff try-jwt try-session</div>
      <div class="tui-cards">
        <div class="tui-card">
          <div class="tui-card-top"><span class="t-cyan">try-jwt (opencode)</span><span class="t-muted">forked @ turn 8</span></div>
          <div><span class="t-ok">+</span> Stateless 15m JWT + Redis revocation list</div>
          <div><span class="t-warn">~</span> Zero DB lookups on hot path; adds Redis HA dependency</div>
        </div>
        <div class="tui-card">
          <div class="tui-card-top"><span class="t-ok">try-session (codex)</span><span class="t-muted">forked @ turn 8</span></div>
          <div><span class="t-ok">+</span> Opaque session + single-flight RefreshGuard&lt;T&gt;</div>
          <div><span class="t-accent">★</span> Selected: instant revocation, zero extra infra</div>
        </div>
      </div>
      <pre class="tui-pre">claude-code:cc-auth-fix (Turns 1..8 — root cause verified)
 ├── fork/try-jwt      [opencode]  4 turns · stateless JWT
 └── fork/try-session  [codex]     5 turns · RefreshGuard&lt;T&gt; (merged)</pre>`;
  } else if (view === "search") {
    const cur = SEARCH_QUERIES[searchIdx];
    status.textContent = `<search> · ${cur.meta}`;
    const pills = SEARCH_QUERIES.map((s, i) => `
      <button type="button" class="tui-pill ${i === searchIdx ? "is-active" : ""}" data-q="${i}">"${s.q}"</button>
    `).join("");
    const cards = cur.hits.map((h) => `
      <div class="tui-card">
        <div class="tui-card-top"><span><span class="${h.cls}">${h.agent}</span> · ${h.id}</span><span class="t-ok">${h.score} · turns ${h.turns}</span></div>
        <div>${h.text}</div>
      </div>`).join("");
    body.innerHTML = `
      <div class="tui-bar"><span class="t-muted">Ctrl+F:</span>${pills}</div>
      <div class="t-muted">$ agx search "${cur.q}" --limit 5  (${cur.meta})</div>
      <div class="tui-cards">${cards}</div>`;
    body.querySelectorAll("[data-q]").forEach((el) => {
      el.addEventListener("click", () => {
        searchIdx = Number(el.getAttribute("data-q"));
        renderTui();
      });
    });
  } else if (view === "mcp") {
    status.textContent = `<mcp · skill · e2ee>`;
    const pills = [
      ["mcp", "MCP Recall"],
      ["skill", "Distill SKILL.md"],
      ["e2ee", "E2EE Sync & PR"]
    ].map(([k, lbl]) => `
      <button type="button" class="tui-pill ${k === mcpMode ? "is-active" : ""}" data-m="${k}">${lbl}</button>
    `).join("");
    const content = mcpMode === "mcp"
      ? `opencode → agx.search_sessions({ query: "oauth refresh race" })
  hit: claude-code:cc-auth-fix (score 0.94, 14 turns)

opencode → agx.read_transcript_range({ session_id: "cc-auth-fix", start_turn: 9, end_turn: 11, redact: true })
  Turn 10: Finalized RefreshGuard<T> using tokio::sync::watch + 30s skew.
  Result : 3 redacted turns loaded (420 tokens, 0 secrets).`
      : mcpMode === "skill"
      ? `$ agx distill --sessions cc-auth-fix,oc-retry-cap --format skill -o ./SKILL.md

# Skill: Resilient OAuth & Retry Guardrails
- Wrap token refresh behind a single-flight channel with 30s expiry skew.
- Cap exponential backoff at 60s with full random jitter.
- Distilled from 2 cross-agent sessions (0 secrets leaked).`
      : `$ agx share cc-auth-fix --turns 4..10 --push
[1/3] Redact : scrubbed 2 credentials (OPENAI_API_KEY, DATABASE_URL)
[2/3] Encrypt: XChaCha20-Poly1305 + Argon2id (domain-separated AAD)
[3/3] Push R2: uploaded hosts/mac-studio/cc-auth-fix.agx.enc (4.2 KB)`;
    body.innerHTML = `
      <div class="tui-bar">${pills}</div>
      <pre class="tui-pre">${content}</pre>`;
    body.querySelectorAll("[data-m]").forEach((el) => {
      el.addEventListener("click", () => {
        mcpMode = el.getAttribute("data-m");
        renderTui();
      });
    });
  } else {
    status.textContent = `<shortcuts · press Esc or 1 to return>`;
    body.innerHTML = `
      <div class="tui-cards">
        <div class="tui-card">
          <div class="tui-card-top"><span class="t-accent">Navigation &amp; Views</span><span class="t-muted">Global</span></div>
          <div><kbd class="kbd-dark">1</kbd> Context &nbsp; <kbd class="kbd-dark">2</kbd>/<kbd class="kbd-dark">b</kbd> Branches &nbsp; <kbd class="kbd-dark">3</kbd>/<kbd class="kbd-dark">p</kbd> Workspaces</div>
          <div><kbd class="kbd-dark">j</kbd>/<kbd class="kbd-dark">k</kbd> Move &nbsp; <kbd class="kbd-dark">g</kbd>/<kbd class="kbd-dark">G</kbd> Top/Bottom &nbsp; <kbd class="kbd-dark">v</kbd> Toggle Inspector</div>
          <div><kbd class="kbd-dark">t</kbd> Cycle Agent &nbsp; <kbd class="kbd-dark">/</kbd> Filter &nbsp; <kbd class="kbd-dark">:</kbd> Command Mode</div>
        </div>
        <div class="tui-card">
          <div class="tui-card-top"><span class="t-accent">Actions &amp; Overlays</span><span class="t-muted">Workflow</span></div>
          <div><kbd class="kbd-dark">H</kbd> Cross-Agent Handoff (4D EnvDiff)</div>
          <div><kbd class="kbd-dark">Ctrl+F</kbd> Offline Hybrid Search (BM25 + Vector)</div>
          <div><kbd class="kbd-dark">Ctrl+K</kbd> Command Palette &nbsp; <kbd class="kbd-dark">S</kbd> Share/Sync &nbsp; <kbd class="kbd-dark">?</kbd> Help</div>
        </div>
      </div>`;
  }
}

function applyLang(next) {
  lang = next;
  document.documentElement.lang = next === "zh" ? "zh-CN" : "en";
  document.querySelectorAll("[data-i18n]").forEach((el) => {
    const key = el.getAttribute("data-i18n");
    if (COPY[next][key]) el.textContent = COPY[next][key];
  });
  document.querySelectorAll(".lang-btn").forEach((b) => {
    const active = b.getAttribute("data-lang") === next;
    b.classList.toggle("is-active", active);
    b.setAttribute("aria-pressed", String(active));
  });
}

function renderInstall() {
  const el = document.getElementById("installCode");
  if (el) el.textContent = INSTALL_SNIPPETS[os];
}

document.querySelectorAll(".lang-btn").forEach((b) => {
  b.addEventListener("click", () => applyLang(b.getAttribute("data-lang")));
});

document.querySelectorAll(".tui-view-btn").forEach((b) => {
  b.addEventListener("click", () => {
    view = b.getAttribute("data-view");
    renderTui();
  });
});

document.querySelectorAll(".key-chip").forEach((b) => {
  b.addEventListener("click", () => {
    const act = b.getAttribute("data-action");
    if (act === "down") {
      view = "context";
      rowIdx = (rowIdx + 1) % filteredSessions().length;
    } else if (act === "cycle") {
      view = "context";
      agentIdx = (agentIdx + 1) % AGENTS_CYCLE.length;
      rowIdx = 0;
    } else if (act === "search") view = "search";
    else if (act === "handoff") view = "handoff";
    else if (act === "branches") view = "branches";
    else if (act === "help") view = "help";
    renderTui();
  });
});

const shell = document.getElementById("tuiShell");
if (shell) {
  shell.addEventListener("keydown", (e) => {
    if (e.key === "1" || e.key === "Escape") { view = "context"; renderTui(); e.preventDefault(); }
    else if (e.key === "2" || e.key === "b") { view = "branches"; renderTui(); e.preventDefault(); }
    else if (e.key === "h" || e.key === "H") { view = "handoff"; renderTui(); e.preventDefault(); }
    else if (e.key === "s" || e.key === "S") { view = "mcp"; renderTui(); e.preventDefault(); }
    else if (e.key === "?") { view = "help"; renderTui(); e.preventDefault(); }
    else if (e.key === "t") { view = "context"; agentIdx = (agentIdx + 1) % AGENTS_CYCLE.length; rowIdx = 0; renderTui(); e.preventDefault(); }
    else if ((e.ctrlKey || e.metaKey) && e.key.toLowerCase() === "f") { view = "search"; renderTui(); e.preventDefault(); }
    else if (view === "context" && (e.key === "j" || e.key === "ArrowDown")) { rowIdx = (rowIdx + 1) % filteredSessions().length; renderTui(); e.preventDefault(); }
    else if (view === "context" && (e.key === "k" || e.key === "ArrowUp")) { const len = filteredSessions().length; rowIdx = (rowIdx - 1 + len) % len; renderTui(); e.preventDefault(); }
  });
}

document.querySelectorAll(".os-btn").forEach((b) => {
  b.addEventListener("click", () => {
    os = b.getAttribute("data-os");
    document.querySelectorAll(".os-btn").forEach((x) => {
      const active = x === b;
      x.classList.toggle("is-active", active);
      x.setAttribute("aria-selected", String(active));
    });
    renderInstall();
  });
});

const copyBtn = document.getElementById("installCopyBtn");
if (copyBtn) {
  let timer = null;
  copyBtn.addEventListener("click", async () => {
    try {
      await navigator.clipboard.writeText(INSTALL_SNIPPETS[os]);
      copyBtn.textContent = COPY[lang].copiedBtn;
      if (timer) clearTimeout(timer);
      timer = setTimeout(() => { copyBtn.textContent = COPY[lang].copyBtn; }, 1500);
    } catch (_) {}
  });
}

const header = document.getElementById("siteHeader");
window.addEventListener("scroll", () => {
  if (header) header.classList.toggle("is-scrolled", window.scrollY > 12);
}, { passive: true });

applyLang("zh");
renderTui();
renderInstall();

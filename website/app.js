const COPY = {
  zh: {
    navPrism: "原理",
    navQuickstart: "三步上手",
    navWorkflow: "高频命令",
    navStorage: "同步",
    navInstall: "下载",
    heroTitle: "所有 AI Agent，共享一份记忆",
    heroCopy: "不改动原生日志。终端秒查逐轮摘要，一键跨工具交接，MCP 自主回忆。",
    heroCta: "三步上手",
    heroInstall: "下载二进制",
    wbHint: "点击会话切换右侧逐轮摘要，或切换标签预览 Handoff 与 MCP",
    prismHeading: "多工具并行，上下文不再散落",
    prismDesc: "只读接入主流编程 Agent。无论换工具还是换设备，推理脉络始终找得到、接得上。",
    entryHumanTitle: "人用终端工作台",
    entryHumanBody: "运行 agx 按项目看逐轮摘要，按 H 生成环境检查交接包。",
    entryAgentTitle: "Agent 调 MCP 回忆",
    entryAgentBody: "直接向任意 Agent 提问，自动按轮次召回历史决策。",
    qsHeading: "三步上手，平时零打扰",
    qsDesc: "单一 Rust 二进制，无需数据库与常驻进程。",
    qs1Title: "一键接入本机 Agent",
    qs1Body: "自动发现主流 Agent，备份原配置并注册 MCP 与钩子。",
    qs2Title: "配置高速模型蒸馏",
    qs2Body: "接云端或本地 Ollama，自动生成逐轮摘要，断网回退离线引擎。",
    qs3Title: "随时检索与交接",
    qs3Body: "打开 TUI 秒查全机历史，或在任意 Agent 里直接提问回忆。",
    wfHeading: "四个高频命令",
    capMcp: "MCP 回忆",
    capDistill: "逐轮摘要",
    capHandoff: "跨工具交接",
    capShare: "脱敏分享",
    copyBtn: "复制",
    copiedBtn: "已复制",
    stHeading: "你的数据，留在你的存储",
    stDesc: "默认仅本机可见；跨机同步前自动脱敏与端到端加密。",
    stLocalTarget: "iCloud · Syncthing · Dropbox · NAS",
    stS3Target: "AWS S3 · Cloudflare R2 · MinIO · B2",
    stGitTarget: "GitHub · GitLab · Gitea 私有仓库",
    p1Title: "原生目录只读",
    p1Body: "绝不改写原日志，索引隔离在 ~/.agx/。",
    p2Title: "全链路自动脱敏",
    p2Body: "出站前统一擦除 API Key、JWT 与密码。",
    p3Title: "客户端零知识加密",
    p3Body: "XChaCha20-Poly1305 加密 + 按轮次裁剪。",
    inHeading: "单一二进制，开箱即用",
    inDesc: "支持 macOS、Linux 与 Windows，也可放 TOML 扩展任意 Agent。",
    releasesBtn: "GitHub Releases",
    footerTag: "MIT License · Local-first context engine",
    footArch: "架构设计",
    footAdapter: "适配器指南",
    caps: {
      mcp: {
        title: "让任意 Agent 自主回忆跨工具历史",
        points: [
          "跑一次 agx init，主流 Agent 自动接入本地 MCP",
          "按轮次精准加载，不把数百 KB 原日志塞进窗口"
        ],
        label: "MCP Memory",
        code: `# 自动检测本机 Agent 并注册 MCP 与钩子\nagx init\n\n# 或按项目启动本地 MCP 服务\nagx mcp --workspace /path/to/repo`
      },
      distill: {
        title: "自动提取逐轮摘要，一键沉淀 SKILL.md",
        points: [
          "支持 DeepSeek / Ollama / OpenAI，断网静默回退离线",
          "混合 BM25 与向量检索，秒查任意历史踩坑"
        ],
        label: "Turn Summary & Distill",
        code: `# 一键配置高速蒸馏模型\nagx config --distiller-preset deepseek\n\n# 跨全部 Agent 混合检索\nagx search "retry backoff jitter" --limit 5\n\n# 多条排障蒸馏为团队 SKILL.md\nagx distill --sessions cc-01,oc-04 --format skill -o ./SKILL.md`
      },
      handoff: {
        title: "带环境差异检查的无损跨 Agent 交接",
        points: [
          "自动核对目录、Git 分支与 MCP 差异，避免幻觉",
          "支持 --turns 裁剪或从第 N 轮分叉平行探索"
        ],
        label: "Cross-Agent Handoff",
        code: `# 交接 Claude Code 会话给 Codex 并启动\nagx handoff cc-auth-fix --to codex --launch\n\n# 从第 8 轮分叉平行对比不同实现\nagx fork cc-auth-fix --from-turn 8 --name try-jwt --to opencode`
      },
      share: {
        title: "加密多机同步，一键生成脱敏 PR 附件",
        points: [
          "agx pr 导出带逐轮摘要与决策的 Markdown 附件",
          "全链路自动脱敏，支持 --turns 只分享核心轮次"
        ],
        label: "Redacted Share & PR",
        code: `# 复制脱敏 PR 思维链附件\nagx pr cc-auth-fix --turns 4..10 --copy\n\n# 端到端加密并仅推送核心轮次\nagx share cc-auth-fix --turns 4..10 --push`
      }
    }
  },
  en: {
    navPrism: "How it works",
    navQuickstart: "Quickstart",
    navWorkflow: "Commands",
    navStorage: "Sync",
    navInstall: "Install",
    heroTitle: "One memory for every AI agent.",
    heroCopy: "Read-only on native logs. Search turn summaries, hand off across tools, recall via MCP.",
    heroCta: "Start in 3 steps",
    heroInstall: "Download",
    wbHint: "Click any session to inspect turn summaries, or switch tabs for Handoff and MCP",
    prismHeading: "Every agent in. One context out.",
    prismDesc: "Strictly read-only across mainstream coding agents. Switch tools or machines without losing context.",
    entryHumanTitle: "Terminal workbench",
    entryHumanBody: "Run agx to scan turn summaries by repo and press H to hand off.",
    entryAgentTitle: "MCP memory server",
    entryAgentBody: "Ask any coding agent directly to recall exact past decisions.",
    qsHeading: "Up and running in 3 steps.",
    qsDesc: "One static Rust binary. Zero database, zero daemon.",
    qs1Title: "Wire local agents",
    qs1Body: "Auto-detects installed agents, backs up configs, wires MCP and hooks.",
    qs2Title: "Enable fast summaries",
    qs2Body: "Connect cloud or local Ollama for turn summaries with offline fallback.",
    qs3Title: "Search or recall",
    qs3Body: "Launch agx TUI anytime, or ask your agent directly over MCP.",
    wfHeading: "Four daily commands.",
    capMcp: "MCP Recall",
    capDistill: "Summaries",
    capHandoff: "Handoff",
    capShare: "Share & PR",
    copyBtn: "Copy",
    copiedBtn: "Copied",
    stHeading: "Your context, your storage.",
    stDesc: "Local-only by default. Redacted and encrypted before sync.",
    stLocalTarget: "iCloud · Syncthing · Dropbox · NAS",
    stS3Target: "AWS S3 · Cloudflare R2 · MinIO · B2",
    stGitTarget: "Private GitHub · GitLab · Gitea",
    p1Title: "Read-only native logs",
    p1Body: "Never mutates agent files. All state stays in ~/.agx/.",
    p2Title: "Automatic redaction",
    p2Body: "Scrubs API keys, JWTs, and passwords before upload.",
    p3Title: "Zero-knowledge E2EE",
    p3Body: "XChaCha20-Poly1305 encryption plus --turns trimming.",
    inHeading: "One binary. Zero dependencies.",
    inDesc: "macOS, Linux, and Windows. Drop a TOML file to add any agent.",
    releasesBtn: "GitHub Releases",
    footerTag: "MIT License · Local-first context engine",
    footArch: "Architecture",
    footAdapter: "Adapter Guide",
    caps: {
      mcp: {
        title: "Let any agent recall past decisions automatically.",
        points: [
          "Run agx init once to wire local MCP across detected agents",
          "Loads only exact redacted turns instead of raw log dumps"
        ],
        label: "MCP Memory",
        code: `# Auto-detect installed agents and wire MCP + hooks\nagx init\n\n# Or run the local MCP server scoped to a repo\nagx mcp --workspace /path/to/repo`
      },
      distill: {
        title: "Turn-by-turn summaries and reusable SKILL.md.",
        points: [
          "Works with DeepSeek, Ollama, or OpenAI plus offline fallback",
          "Hybrid BM25 and vector search across every tool"
        ],
        label: "Turn Summary & Distill",
        code: `# Configure a fast distillation model\nagx config --distiller-preset deepseek\n\n# Hybrid search across every agent\nagx search "retry backoff jitter" --limit 5\n\n# Distill solved sessions into a SKILL.md\nagx distill --sessions cc-01,oc-04 --format skill -o ./SKILL.md`
      },
      handoff: {
        title: "Lossless cross-agent handoff with EnvDiff.",
        points: [
          "Verifies repo path, git branch, and MCP diffs before launch",
          "Trim with --turns or fork from turn N to compare approaches"
        ],
        label: "Cross-Agent Handoff",
        code: `# Hand off a Claude Code session to Codex and launch\nagx handoff cc-auth-fix --to codex --launch\n\n# Fork from turn 8 to test an alternate approach\nagx fork cc-auth-fix --from-turn 8 --name try-jwt --to opencode`
      },
      share: {
        title: "Encrypted sync and redacted PR attachments.",
        points: [
          "agx pr exports clean Markdown with turn summaries and decisions",
          "Redacts secrets automatically and slices to --turns S..E"
        ],
        label: "Redacted Share & PR",
        code: `# Copy a redacted PR reasoning attachment\nagx pr cc-auth-fix --turns 4..10 --copy\n\n# Push an encrypted, trimmed turn range\nagx share cc-auth-fix --turns 4..10 --push`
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
    crumb.textContent = "<context>";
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
          <div class="wb-ins-title">Conversation Summary (${sel.turns.length} turns)</div>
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
    crumb.textContent = "<handoff>";
    const sel = CONTEXT_ROWS[currentRow];
    screen.innerHTML = `
      <div><span class="c-cyan">Source:</span> ${sel.agent} · ${sel.dir}</div>
      <div><span class="c-emerald">Target:</span> codex (matched local repo on mac-studio)</div>
      <div class="wb-preview">
        <div><span class="c-emerald">[OK]</span> Git repo matched · branch main · clean working tree</div>
        <div><span class="c-amber">[WARN]</span> Source used MCP tool <code>postgres_query</code></div>
        <div><span class="c-cyan">Ready:</span> ~/.agx/handoffs/${sel.agent}__session/handoff.md</div>
      </div>`;
  } else if (currentView === "mcp") {
    crumb.textContent = "<mcp · stdio>";
    screen.innerHTML = `
      <div><span class="c-cyan">opencode</span> -&gt; <span class="c-emerald">agx.search_sessions</span>({ query: "oauth refresh race" })</div>
      <div class="c-muted">  -&gt; hit: claude-code:cc-auth-fix (score 0.94, 14 turns)</div>
      <div style="margin-top:0.5rem"><span class="c-emerald">agx.read_transcript_range</span>({ session_id: "cc-auth-fix", start_turn: 9, end_turn: 11 })</div>
      <div class="wb-preview">
        <div><strong>Turn 10 · ASSISTANT</strong>: Finalized RefreshGuard&lt;T&gt; with single-flight lock and 30s skew.</div>
        <div><span class="c-emerald">Loaded:</span> 3 redacted turns (420 tokens) instead of 180KB raw JSONL.</div>
      </div>`;
  } else {
    crumb.textContent = "<share & pr>";
    screen.innerHTML = `
      <div><span class="c-cyan">$</span> agx pr cc-auth-fix --turns 4..10 --copy</div>
      <div class="c-emerald">Copied redacted PR attachment (7/14 turns, 2 secrets scrubbed)</div>
      <div class="wb-preview">
        <div><strong>## Reasoning Context (agx)</strong></div>
        <div><span class="c-emerald">Turns:</span> 1. Reproduced 401 race -&gt; 2. Added RefreshGuard&lt;T&gt; -&gt; 3. 50 concurrent tests passed</div>
        <div><span class="c-amber">Decision:</span> Single-flight lock with 30s skew · Zero secrets leaked</div>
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

const COPY = {
  zh: {
    brandSub: "Agent Session eXchange",
    navWorkflow: "核心工作流",
    navStorage: "存储与隐私",
    navInstall: "快速安装",
    navSpec: "开放规范",
    heroTitle: "把 AI 编程上下文握在自己手里",
    heroCopy: "单一 Rust 静态二进制文件，在 Claude Code、Codex、Cline、Kiro 与 Gemini CLI 之间统一检索、分叉、加密同步并安全交接会话。",
    heroCta: "立即安装 agx",
    wbHintSessions: "点击顶部标签体验四个核心视图，在 Handoff 中可切换目标 Agent 实时观察 EnvDiff",
    wfHeading: "让每一次推理过程成为可复用的工程资产",
    wfDesc: "不只是查历史记录。agx 将分散在不同机器与不同 Agent 中的对话变成可检索、可分叉、可被其他 Agent 自主调用的共享上下文总线。",
    capHandoff: "跨 Agent 交接",
    capMcp: "MCP 跨工具记忆",
    capFork: "会话分叉与对比",
    capDistill: "离线检索与蒸馏",
    stHeading: "数据完全归你，按需选择同步媒介",
    stDesc: "agx 对所有原生 Agent 目录保持严格只读，绝不修改原件。同步采用显式共享机制，在离开本机前依次经过密钥脱敏、轮次裁剪与 XChaCha20-Poly1305 客户端零知识加密。",
    thBackend: "同步后端",
    thTargets: "适用媒介",
    thIsolation: "冲突隔离策略",
    thSetup: "一键配置",
    stLocalTarget: "iCloud Drive、Dropbox、OneDrive、Syncthing、NAS (SMB/NFS)",
    stLocalIso: "按 hosts/<host_id>/ 分目录原子写入，天然零冲突",
    stS3Target: "AWS S3、Cloudflare R2、MinIO、Backblaze B2、阿里云 OSS",
    stS3Iso: "内置纯 Rust AWS SigV4 客户端与离线本地缓存，零外部 SDK 依赖",
    stGitTarget: "GitHub、GitLab、Gitea 任意私有仓库",
    stGitIso: "分层 .gitignore 白名单与每主机永久分支 host/<id>，合并零冲突",
    p1Title: "严格只读原生目录",
    p1Body: "仅读取 ~/.claude、~/.codex、~/.cline、~/.kiro 与 ~/.gemini，所有摘要、分叉与缓存全部隔离在 ~/.agx/。",
    p2Title: "全后端 Pre-Push 脱敏",
    p2Body: "自动替换 GitHub PAT、OpenAI/Anthropic Key、AWS AKIA、PEM 私钥与数据库连接串，并裁剪超大 Base64 图像。",
    p3Title: "客户端零知识加密与按轮裁剪",
    p3Body: "支持 XChaCha20-Poly1305 本地加密后上传，并可仅分享指定轮次范围（如 8..16），不暴露多余上下文。",
    inHeading: "三十秒开始使用",
    inDesc: "提供 Linux、macOS 与 Windows 预编译静态二进制，无需安装 Python 或 Node.js 运行时。",
    releasesBtn: "查看 GitHub Releases",
    spHeading: "开放会话规范与声明式适配器",
    spBody: "agx 发布 Draft 2020-12 开放 JSON Schema（agent-session.v1.schema.json），任何社区工具只需几行 TOML 声明式配置，即可把 Cursor、Windsurf、Aider 或 OpenCode 接入统一的检索、同步与交接工作流。",
    spPt1: "内置五大适配器：Claude Code、OpenAI Codex、Cline CLI、Kiro、Gemini CLI",
    spPt2: "通过 ~/.agx/adapters/*.toml 零代码扩展更多工具",
    spPt3: "MIT 开源协议，欢迎贡献新适配器与规范演进",
    footerTag: "MIT 开源协议 · 属于开发者的会话上下文交换层",
    footArch: "架构设计",
    footAdapter: "适配器指南",
    copyBtn: "复制",
    copiedBtn: "已复制",
    caps: {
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
      fork: {
        title: "像使用 Git 一样对 AI 推理过程做分叉与对比",
        body: "从任意会话的第 N 轮分叉出平行分支，分别交给不同模型探索实现方案，再通过 agx diff 对比两条分支的推理结论与改动文件。",
        points: [
          "全部分支元数据保存在 ~/.agx/forks/，原生目录零写入",
          "支持 @turn 时间旅行，回退到关键决策点重新出发",
          "一键生成带分支谱系的交接包，清楚追溯源会话"
        ],
        label: "Fork & Diff",
        code: `# 从第 8 轮分叉出两条并行探索分支\nagx fork cc-auth-fix@8 --name try-jwt --to codex\nagx fork cc-auth-fix@8 --name try-session --to claude-code\n\n# 对比两条分支的推理决策与文件差异\nagx diff try-jwt try-session`
      },
      distill: {
        title: "零网络离线混合检索，将排障经验沉淀为 SKILL.md",
        body: "内置 SQLite FTS5 BM25 全文索引与本地 256 维确定性语义检索，任务结束通过 Hook 自动提取 Decisions 与 Lessons，并可将多条高质量会话蒸馏为团队 Runbook。",
        points: [
          "默认 100% 离线运行，无强制 API 依赖；显式配置时可选接入外部模型",
          "支持 Claude Code Stop、Cline TaskComplete 与 Codex 生命周期 Hook",
          "一键导出结构化 SKILL.md 或团队故障排查手册"
        ],
        label: "Hybrid Search & Distill",
        code: `# 离线混合检索历史工程经验\nagx search "postgres deadlock retry" --limit 5\n\n# 将多条排障会话蒸馏为可复用 Skill\nagx distill cc-pg-01 cx-pg-04 --format skill -o ./pg-deadlock/SKILL.md`
      }
    }
  },
  en: {
    brandSub: "Agent Session eXchange",
    navWorkflow: "Workflows",
    navStorage: "Storage & Privacy",
    navInstall: "Install",
    navSpec: "Open Spec",
    heroTitle: "Own your AI coding context",
    heroCopy: "One static Rust binary to search, fork, encrypt, sync, and hand off sessions across Claude Code, Codex, Cline, Kiro, and Gemini CLI.",
    heroCta: "Install agx",
    wbHintSessions: "Switch tabs above to inspect each view, or toggle target agents inside Handoff Pre-flight",
    wfHeading: "Turn ephemeral agent chats into durable engineering assets",
    wfDesc: "More than a history viewer. agx turns scattered local logs into a searchable, forkable, zero-knowledge context bus shared across machines and coding agents.",
    capHandoff: "Cross-Agent Handoff",
    capMcp: "MCP Memory Server",
    capFork: "Fork & Diff",
    capDistill: "Offline Search & Distill",
    stHeading: "Your storage, your keys, zero vendor lock-in",
    stDesc: "agx stays strictly read-only on native agent directories. Shared sessions are opt-in and pass secret redaction, turn-range trimming, and optional XChaCha20-Poly1305 encryption before leaving your machine.",
    thBackend: "Sync backend",
    thTargets: "Supported storage",
    thIsolation: "Conflict isolation",
    thSetup: "Configuration",
    stLocalTarget: "iCloud Drive, Dropbox, OneDrive, Syncthing, NAS (SMB/NFS)",
    stLocalIso: "Atomic writes isolated under hosts/<host_id>/ with zero merge conflicts",
    stS3Target: "AWS S3, Cloudflare R2, MinIO, Backblaze B2, Aliyun OSS",
    stS3Iso: "Built-in pure-Rust AWS SigV4 client with local offline cache and zero SDK bloat",
    stGitTarget: "GitHub, GitLab, Gitea, or any private Git remote",
    stGitIso: "Layered .gitignore allowlist plus permanent host/<id> branches merged cleanly",
    p1Title: "Strictly read-only on native logs",
    p1Body: "Reads ~/.claude, ~/.codex, ~/.cline, ~/.kiro, and ~/.gemini without ever modifying originals. All state lives under ~/.agx/.",
    p2Title: "Pre-push secret redaction everywhere",
    p2Body: "Strips GitHub PATs, AI API keys, AWS keys, PEM blocks, and database credentials while trimming oversized base64 blobs.",
    p3Title: "Zero-knowledge encryption and turn trimming",
    p3Body: "Encrypt payloads client-side with XChaCha20-Poly1305 and share only selected turn ranges such as 8..16.",
    inHeading: "Up and running in thirty seconds",
    inDesc: "Prebuilt static binaries for Linux, macOS, and Windows with zero Python or Node.js runtime requirements.",
    releasesBtn: "View GitHub Releases",
    spHeading: "Open session schema and declarative adapters",
    spBody: "agx publishes a Draft 2020-12 JSON Schema (agent-session.v1.schema.json) and TOML-based declarative adapters so tools like Cursor, Windsurf, Aider, or OpenCode plug straight into the same workflow.",
    spPt1: "Five built-in adapters: Claude Code, OpenAI Codex, Cline CLI, Kiro, and Gemini CLI",
    spPt2: "Drop a TOML spec in ~/.agx/adapters/ to support additional agents without compiling",
    spPt3: "MIT licensed and built for community extension",
    footerTag: "MIT License · Context exchange layer for AI coding agents",
    footArch: "Architecture",
    footAdapter: "Adapter Guide",
    copyBtn: "Copy",
    copiedBtn: "Copied",
    caps: {
      handoff: {
        title: "Hand off context across machines and across agents safely",
        body: "Start debugging in Claude Code on Linux, finish refactoring in Codex on macOS. agx builds a privacy-safe four-dimension EnvDiff and a line-indexed transcript.md so the receiving agent never hallucinates paths or missing MCP servers.",
        points: [
          "Auto-matches local Git repositories by normalized remote anchor",
          "Flags missing MCP servers called in source, branch drift, and dirty files",
          "Runs custom PreHandoff compatibility hooks before interactive launch"
        ],
        label: "Cross-Agent Handoff",
        code: `# Generate handoff pack and switch target agent to Codex\nagx handoff cc-auth-fix --to codex --launch\n\n# Generated files\n~/.agx/handoffs/claude-code__cc-auth-fix/handoff.md\n~/.agx/handoffs/claude-code__cc-auth-fix/transcript.md`
      },
      mcp: {
        title: "Let any running agent recall work from another agent",
        body: "Run agx as a local MCP server so Codex can look up the API design you finalized in Claude Code yesterday, pulling only the exact transcript turns it needs.",
        points: [
          "Exposes search_sessions, get_handoff, read_transcript_range, and list_branches",
          "Local stdio transport with optional workspace scoping",
          "Range-based turn retrieval keeps active context windows lean"
        ],
        label: "Local MCP Server",
        code: `# Run agx as a local MCP server\nagx mcp --workspace ~/code/api-server\n\n# Register in Claude Code, Codex, or Cline MCP settings\n{\n  "mcpServers": {\n    "agx": { "command": "agx", "args": ["mcp"] }\n  }\n}`
      },
      fork: {
        title: "Branch and diff AI reasoning trajectories like Git",
        body: "Fork any session at turn N to explore competing architectures across different agents in parallel, then inspect reasoning and file differences with agx diff.",
        points: [
          "Stores every branch under ~/.agx/forks/ while native logs stay untouched",
          "Time-travel to any turn with session@N syntax",
          "Preserves lineage back to the root session and source host"
        ],
        label: "Fork & Diff",
        code: `# Fork from turn 8 into two parallel exploration branches\nagx fork cc-auth-fix@8 --name try-jwt --to codex\nagx fork cc-auth-fix@8 --name try-session --to claude-code\n\n# Compare decisions and file changes across branches\nagx diff try-jwt try-session`
      },
      distill: {
        title: "Offline hybrid search and multi-session Skill distillation",
        body: "Combines SQLite FTS5 BM25 with a local 256-dimension semantic ranker completely offline. Lifecycle hooks extract Decisions and Lessons automatically, and agx distill turns solved incidents into reusable SKILL.md files.",
        points: [
          "100% offline by default with optional external model support when configured",
          "Supports Claude Code Stop, Cline TaskComplete, and Codex hooks",
          "Exports structured SKILL.md or team runbooks from multiple sessions"
        ],
        label: "Hybrid Search & Distill",
        code: `# Search local and synced sessions completely offline\nagx search "postgres deadlock retry" --limit 5\n\n# Distill multiple troubleshooting sessions into a Skill\nagx distill cc-pg-01 cx-pg-04 --format skill -o ./pg-deadlock/SKILL.md`
      }
    }
  }
};

const INSTALL_SNIPPETS = {
  macos: `# Download macOS arm64 binary from GitHub Releases\ncurl -fsSL https://github.com/acshameless/agx/releases/latest/download/agx-darwin-arm64 -o /usr/local/bin/agx\nchmod +x /usr/local/bin/agx\n\n# Launch the k9s-style TUI\nagx`,
  linux: `# Download Linux amd64 static binary\ncurl -fsSL https://github.com/acshameless/agx/releases/latest/download/agx-linux-amd64 -o ~/.local/bin/agx\nchmod +x ~/.local/bin/agx\n\n# Launch the k9s-style TUI\nagx`,
  windows: `# Download Windows amd64 binary in PowerShell\nInvoke-WebRequest -Uri "https://github.com/acshameless/agx/releases/latest/download/agx-windows-amd64.exe" -OutFile "$HOME\\bin\\agx.exe"\n\n# Launch the k9s-style TUI\nagx.exe`,
  source: `# Build from source (Rust 1.80+)\ngit clone https://github.com/acshameless/agx.git\ncd agx\ncargo build --release\n./target/release/agx`
};

let currentLang = "zh";
let currentView = "sessions";
let currentCap = "handoff";
let currentOs = "macos";
let handoffTarget = "codex";

const AGENTS = [
  { id: "claude-code", label: "Claude" },
  { id: "codex", label: "Codex" },
  { id: "cline", label: "Cline" },
  { id: "kiro", label: "Kiro" },
  { id: "gemini", label: "Gemini" }
];

function renderWorkbench() {
  const screen = document.getElementById("wbScreen");
  const crumb = document.getElementById("wbCrumb");

  if (currentView === "sessions") {
    crumb.textContent = "<sessions>";
    screen.innerHTML = `
      <table class="wb-table">
        <thead>
          <tr><th>SH</th><th>★</th><th>AGENT</th><th>SUMMARY / TITLE</th><th>WORKSPACE</th><th>HOST</th><th>UPDATED</th></tr>
        </thead>
        <tbody>
          <tr class="wb-row-selected">
            <td class="c-emerald">●</td><td class="c-amber">★</td><td class="c-claude">Claude</td>
            <td>Fix OAuth token refresh race <span class="c-cyan">#auth #p0</span></td>
            <td class="c-muted">~/code/api-server</td><td class="c-muted">mac-studio</td><td class="c-muted">12-16 08:12</td>
          </tr>
          <tr>
            <td class="c-violet">↓</td><td></td><td class="c-emerald">Codex</td>
            <td>Optimize WAL checkpoint lock contention <span class="c-cyan">#sqlite</span></td>
            <td class="c-muted">~/work/storage</td><td class="c-violet">linux-dev</td><td class="c-muted">12-15 21:40</td>
          </tr>
          <tr>
            <td class="c-amber">↑</td><td></td><td class="c-cyan">Cline</td>
            <td>Migrate Dockerfile to multi-stage Rust build</td>
            <td class="c-muted">~/code/agx</td><td class="c-muted">mac-studio</td><td class="c-muted">12-15 16:05</td>
          </tr>
          <tr>
            <td></td><td></td><td class="c-violet">Kiro</td>
            <td>Spec validation for Open Agent Session v1</td>
            <td class="c-muted">~/code/agx</td><td class="c-muted">mac-studio</td><td class="c-muted">12-14 19:22</td>
          </tr>
        </tbody>
      </table>
      <div class="wb-preview">
        <div><strong>Preview</strong> · ID: <span class="c-cyan">cc-auth-fix</span> · Model: claude-sonnet-4 · Tools: <span class="c-emerald">read_file, mcp_postgres_query</span></div>
        <div><span class="c-amber">Decisions:</span> Use single-flight refresh mutex with 30s skew buffer. <span class="c-cyan">Lessons:</span> Avoid double-locking token store on 401 retry.</div>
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
      <div style="margin-top:0.35rem"><span class="c-muted">Target Agent:</span><span class="wb-agent-switcher">${pills}</span></div>
      <div style="margin-top:0.35rem"><span class="c-muted">Target CWD:</span>   <span class="c-cyan">~/code/api-server</span> (auto-matched via git remote)</div>
      <div class="wb-preview">
        <div><span class="c-coral">[CRITICAL]</span> MCP [postgres] was called in source session but is missing locally</div>
        <div><span class="c-amber">[WARN]</span>     OS changed: linux (zsh) -> macos (zsh); Git branch differs: feat/oauth vs main</div>
        ${crossLine}
        <div style="margin-top:0.6rem"><span class="c-emerald">[Enter]</span> Generate handoff.md + transcript.md &amp; launch ${handoffTarget} interactively</div>
      </div>`;
  } else if (currentView === "mcp") {
    crumb.textContent = "<mcp>";
    screen.innerHTML = `
      <div><span class="c-cyan">codex&gt;</span> Check the auth interface decision from yesterday's Claude Code session.</div>
      <div style="margin-top:0.6rem"><span class="c-emerald">mcp::agx.search_sessions</span>({ query: "auth refresh mutex", agent: "claude-code" })</div>
      <div class="c-muted">  -&gt; hit: cc-auth-fix (score 0.94, 14 turns, host: mac-studio)</div>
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
        <div style="margin-top:0.45rem"><span class="c-cyan">Shared ancestor:</span> cc-auth-fix @ Turn 8 · 2 diverging decisions, 0 conflicts on native storage</div>
      </div>`;
  }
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
      // Fallback ignored if clipboard is restricted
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
    currentView = wbTab.getAttribute("data-view");
    document.querySelectorAll("[data-view]").forEach((t) => {
      const active = t === wbTab;
      t.classList.toggle("is-active", active);
      t.setAttribute("aria-selected", String(active));
    });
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

const header = document.getElementById("siteHeader");
window.addEventListener(
  "scroll",
  () => {
    header.classList.toggle("is-scrolled", window.scrollY > 12);
  },
  { passive: true }
);

bindCopy("wfCopyBtn", () => COPY[currentLang].caps[currentCap].code);
bindCopy("installCopyBtn", () => INSTALL_SNIPPETS[currentOs]);

applyLang("zh");
renderInstall();

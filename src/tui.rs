use crate::adapters::{discover_all_sessions, find_adapter, parse_messages_for_session};
use crate::config::{load_config, sanitize_host_id, AgxConfig};
use crate::env_diff::{collect_env_fingerprint, compute_env_diff, shorten_path};
use crate::fork::{checkout_branch, fork_session, list_branches, resolve_branch, ForkBranchMeta};
use crate::handoff::{
    auto_match_local_cwd, copy_to_clipboard, generate_handoff_pack, launch_handoff_interactive,
    resume_local_session,
};
use crate::index::{SearchFilter, SearchIndex, SearchMode};
use crate::mcp::sync_full_search_index;
use crate::model::{EnvDiff, EnvFingerprint, NormalizedMessage, Session, SyncState};
use crate::store::{load_store, store_key, update_store, CachedSessionMeta};
use crate::sync::{mark_session_shared, sync_pull, sync_push};
use anyhow::Result;
use chrono::Utc;
use crossterm::event::{self, Event, KeyCode, KeyEvent, KeyEventKind, KeyModifiers};
use crossterm::execute;
use crossterm::terminal::{
    disable_raw_mode, enable_raw_mode, EnterAlternateScreen, LeaveAlternateScreen,
};
use ratatui::backend::CrosstermBackend;
use ratatui::layout::{Constraint, Direction, Layout, Rect};
use ratatui::style::{Color, Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::{
    Block, BorderType, Borders, Cell, Clear, Paragraph, Row, Scrollbar, ScrollbarOrientation,
    ScrollbarState, Table, TableState, Wrap,
};
use ratatui::{Frame, Terminal};
use std::collections::{BTreeMap, BTreeSet};
use std::io;
use std::time::Duration;

// ── Refined Palette (Obsidian + Platinum + Ice-Cyan + Semantic Accents) ──────
const C_CYAN: Color = Color::Rgb(56, 189, 248);
const C_EMERALD: Color = Color::Rgb(52, 211, 153);
const C_AMBER: Color = Color::Rgb(245, 180, 56);
const C_CORAL: Color = Color::Rgb(248, 113, 113);
const C_VIOLET: Color = Color::Rgb(167, 139, 250);
const C_CLAUDE: Color = Color::Rgb(234, 138, 102);
const C_GEMINI: Color = Color::Rgb(96, 165, 250);
const C_TEXT: Color = Color::Rgb(236, 241, 248);
const C_MUTED: Color = Color::Rgb(152, 166, 186);
const C_DIM: Color = Color::Rgb(96, 110, 132);
const C_BORDER: Color = Color::Rgb(46, 58, 76);
const C_SEL_BG: Color = Color::Rgb(24, 38, 56);
const C_BAR_BG: Color = Color::Rgb(15, 20, 29);
const C_BADGE_FG: Color = Color::Rgb(10, 14, 21);

const AGENT_CYCLE: &[&str] = &[
    "all",
    "claude-code",
    "codex",
    "cline",
    "kiro",
    "gemini",
    "opencode",
    "reasonix",
    "hermes",
    "antigravity",
];
const TARGET_AGENTS: &[(&str, &str)] = &[
    ("claude-code", "Claude"),
    ("codex", "Codex"),
    ("cline", "Cline"),
    ("kiro", "Kiro"),
    ("gemini", "Gemini"),
    ("opencode", "OpenCode"),
    ("reasonix", "Reasonix"),
    ("hermes", "Hermes"),
    ("antigravity", "Antigravity"),
];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ViewMode {
    Sessions,
    Dirs,
    Describe,
    Handoff,
    Branches,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum InputMode {
    Normal,
    Filter,
    Command,
    Rename,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ScopeFilter {
    All,
    Shared,
    Local,
    Remote,
}

impl ScopeFilter {
    fn label(&self) -> &'static str {
        match self {
            ScopeFilter::All => "all",
            ScopeFilter::Shared => "shared",
            ScopeFilter::Local => "local",
            ScopeFilter::Remote => "remote",
        }
    }
}

#[derive(Debug, Clone)]
pub enum TuiAction {
    Quit,
    ResumeLocal(Session),
    LaunchHandoff {
        session: Session,
        target_agent: String,
        target_cwd: String,
    },
}

#[derive(Debug, Clone)]
pub struct DirGroup {
    pub cwd: String,
    pub count: usize,
    pub shared_count: usize,
    pub agents: Vec<String>,
    pub latest_updated: String,
}

#[derive(Debug, Clone)]
pub struct SearchHitRow {
    pub session_id: String,
    pub agent: String,
    pub host: String,
    pub is_remote: bool,
    pub is_fork: bool,
    pub summary: String,
    pub snippet: String,
    pub score: f64,
}

#[derive(Debug, Clone, Copy)]
struct PaletteAction {
    id: &'static str,
    label: &'static str,
    shortcut: &'static str,
}

const PALETTE_ACTIONS: &[PaletteAction] = &[
    PaletteAction {
        id: "view_context",
        label: "View: Context Stream",
        shortcut: "1",
    },
    PaletteAction {
        id: "view_branches",
        label: "View: Branches & Lineage Tree",
        shortcut: "2 / b",
    },
    PaletteAction {
        id: "view_dirs",
        label: "View: Workspaces",
        shortcut: "3 / p",
    },
    PaletteAction {
        id: "hybrid_search",
        label: "Search: Offline Hybrid Search (BM25 + Semantic)",
        shortcut: "Ctrl+F",
    },
    PaletteAction {
        id: "handoff",
        label: "Action: Cross-Agent Handoff Pre-flight",
        shortcut: "H",
    },
    PaletteAction {
        id: "describe",
        label: "Action: Full Context Inspector",
        shortcut: "d",
    },
    PaletteAction {
        id: "toggle_preview",
        label: "Layout: Toggle Inspector Split Pane",
        shortcut: "v",
    },
    PaletteAction {
        id: "toggle_share",
        label: "Sync: Toggle Shared Opt-in",
        shortcut: "S",
    },
    PaletteAction {
        id: "toggle_pin",
        label: "Context: Toggle Favorite Pin",
        shortcut: "f",
    },
    PaletteAction {
        id: "sync_pull",
        label: "Sync: Pull from Active Backend",
        shortcut: ":pull",
    },
    PaletteAction {
        id: "sync_push",
        label: "Sync: Push Shared Contexts",
        shortcut: ":push",
    },
    PaletteAction {
        id: "cycle_agent",
        label: "Filter: Cycle Agent",
        shortcut: "t",
    },
    PaletteAction {
        id: "clear_filters",
        label: "Filter: Clear All Filters",
        shortcut: "Esc",
    },
    PaletteAction {
        id: "quit",
        label: "Quit agx",
        shortcut: "q",
    },
];

pub struct TuiApp {
    pub cfg: AgxConfig,
    pub host_id: String,
    pub all_sessions: Vec<Session>,
    pub filtered_indices: Vec<usize>,
    pub table_state: TableState,
    pub dirs: Vec<DirGroup>,
    pub dir_state: TableState,
    pub view: ViewMode,
    pub input_mode: InputMode,
    pub show_help: bool,
    pub show_preview: bool,
    pub filter_text: String,
    pub command_text: String,
    pub rename_text: String,
    pub rename_target_key: Option<String>,
    pub scope_filter: ScopeFilter,
    pub agent_filter_idx: usize,
    pub cwd_filter: Option<String>,
    pub search_filter_ids: Option<BTreeSet<String>>,
    pub status_msg: String,
    pub status_is_err: bool,
    // Describe view cache
    pub describe_msgs: Vec<NormalizedMessage>,
    pub describe_decisions: Vec<String>,
    pub describe_lessons: Vec<String>,
    pub describe_scroll: u16,
    // Preview / Inspector drawer cache
    pub preview_sid: String,
    pub preview_msgs: Vec<NormalizedMessage>,
    pub preview_decisions: Vec<String>,
    pub preview_lessons: Vec<String>,
    pub preview_turn_summaries: Vec<String>,
    // Handoff pre-flight state
    pub handoff_target_idx: usize,
    pub handoff_target_cwd: String,
    pub handoff_diff: EnvDiff,
    // Branches view state
    pub branches: Vec<ForkBranchMeta>,
    pub branch_state: TableState,
    // Command Palette (Ctrl+K / Ctrl+P)
    pub show_palette: bool,
    pub palette_query: String,
    pub palette_idx: usize,
    // Offline Hybrid Search Overlay (Ctrl+F)
    pub show_search_overlay: bool,
    pub search_overlay_query: String,
    pub search_overlay_hits: Vec<SearchHitRow>,
    pub search_overlay_idx: usize,
}

impl TuiApp {
    pub fn new(
        cfg: AgxConfig,
        sessions: Vec<Session>,
        initial_filter: String,
        initial_cwd: Option<String>,
    ) -> Self {
        let host_id = sanitize_host_id(&cfg.host_name);
        let mut app = Self {
            cfg,
            host_id,
            all_sessions: sessions,
            filtered_indices: Vec::new(),
            table_state: TableState::default(),
            dirs: Vec::new(),
            dir_state: TableState::default(),
            view: ViewMode::Sessions,
            input_mode: InputMode::Normal,
            show_help: false,
            show_preview: true,
            filter_text: initial_filter,
            command_text: String::new(),
            rename_text: String::new(),
            rename_target_key: None,
            scope_filter: ScopeFilter::All,
            agent_filter_idx: 0,
            cwd_filter: initial_cwd,
            search_filter_ids: None,
            status_msg: "Ready · Ctrl+K palette · Ctrl+F hybrid search".into(),
            status_is_err: false,
            describe_msgs: Vec::new(),
            describe_decisions: Vec::new(),
            describe_lessons: Vec::new(),
            describe_scroll: 0,
            preview_sid: String::new(),
            preview_msgs: Vec::new(),
            preview_decisions: Vec::new(),
            preview_lessons: Vec::new(),
            preview_turn_summaries: Vec::new(),
            handoff_target_idx: 0,
            handoff_target_cwd: std::env::current_dir()
                .map(|p| p.to_string_lossy().into_owned())
                .unwrap_or_default(),
            handoff_diff: EnvDiff::default(),
            branches: Vec::new(),
            branch_state: TableState::default(),
            show_palette: false,
            palette_query: String::new(),
            palette_idx: 0,
            show_search_overlay: false,
            search_overlay_query: String::new(),
            search_overlay_hits: Vec::new(),
            search_overlay_idx: 0,
        };
        app.rebuild_dirs();
        app.apply_filters();
        app.refresh_preview_cache();
        app
    }

    pub fn reload_sessions(&mut self) {
        self.all_sessions = discover_all_sessions(&self.host_id, false, true);
        self.rebuild_dirs();
        self.apply_filters();
        self.refresh_preview_cache();
    }

    pub fn selected_session(&self) -> Option<&Session> {
        let row = self.table_state.selected()?;
        let idx = *self.filtered_indices.get(row)?;
        self.all_sessions.get(idx)
    }

    fn rebuild_dirs(&mut self) {
        let mut map: BTreeMap<String, (usize, usize, BTreeSet<String>, String)> = BTreeMap::new();
        for s in &self.all_sessions {
            let key = if s.cwd.is_empty() {
                "(no cwd)".to_string()
            } else {
                s.cwd.clone()
            };
            let entry = map
                .entry(key)
                .or_insert_with(|| (0, 0, BTreeSet::new(), String::new()));
            entry.0 += 1;
            if s.shared {
                entry.1 += 1;
            }
            entry.2.insert(agent_badge_label(&s.agent).to_string());
            if s.updated_at > entry.3 {
                entry.3 = s.updated_at.clone();
            }
        }
        let mut groups: Vec<DirGroup> = map
            .into_iter()
            .map(
                |(cwd, (count, shared_count, agents, latest_updated))| DirGroup {
                    cwd,
                    count,
                    shared_count,
                    agents: agents.into_iter().collect(),
                    latest_updated,
                },
            )
            .collect();
        groups.sort_by(|a, b| b.latest_updated.cmp(&a.latest_updated));
        self.dirs = groups;
        if self.dirs.is_empty() {
            self.dir_state.select(None);
        } else {
            let clamped = self
                .dir_state
                .selected()
                .map(|i| i.min(self.dirs.len() - 1))
                .unwrap_or(0);
            self.dir_state.select(Some(clamped));
        }
    }

    pub fn apply_filters(&mut self) {
        let needle = self.filter_text.trim().to_lowercase();
        let agent_filter = AGENT_CYCLE[self.agent_filter_idx];
        let mut indices = Vec::new();
        for (idx, s) in self.all_sessions.iter().enumerate() {
            match self.scope_filter {
                ScopeFilter::All => {}
                ScopeFilter::Shared if !s.shared => continue,
                ScopeFilter::Local if s.is_remote => continue,
                ScopeFilter::Remote if !s.is_remote => continue,
                _ => {}
            }
            if agent_filter != "all" && s.agent != agent_filter {
                continue;
            }
            if let Some(ref cf) = self.cwd_filter {
                let sc = s.cwd.replace('\\', "/").to_lowercase();
                let cc = cf.replace('\\', "/").to_lowercase();
                if !sc.starts_with(&cc) && sc != cc {
                    continue;
                }
            }
            if let Some(ref ids) = self.search_filter_ids {
                if !ids.contains(&s.id) {
                    continue;
                }
            }
            if !needle.is_empty() {
                let hay = format!(
                    "{} {} {} {} {} {} {}",
                    s.id,
                    s.agent,
                    s.host,
                    s.raw_title,
                    s.summary,
                    s.cwd,
                    s.tags.join(" ")
                )
                .to_lowercase();
                if !needle.split_whitespace().all(|tok| hay.contains(tok)) {
                    continue;
                }
            }
            indices.push(idx);
        }
        self.filtered_indices = indices;
        if self.filtered_indices.is_empty() {
            self.table_state.select(None);
        } else {
            let cur = self.table_state.selected().unwrap_or(0);
            self.table_state
                .select(Some(cur.min(self.filtered_indices.len() - 1)));
        }
    }

    fn refresh_preview_cache(&mut self) {
        if let Some(s) = self.selected_session().cloned() {
            let cache_key = format!("{}:{}:{}", s.host, s.agent, s.id);
            if self.preview_sid != cache_key {
                self.preview_sid = cache_key;
                self.preview_msgs = parse_messages_for_session(&s);
                let store = load_store();
                let k = store_key(&s.host, &s.agent, &s.id, s.is_remote);
                if let Some(meta) = store.get(&k) {
                    self.preview_decisions = meta.decisions.clone();
                    self.preview_lessons = meta.lessons.clone();
                    self.preview_turn_summaries = if !meta.turn_summaries.is_empty() {
                        meta.turn_summaries.clone()
                    } else {
                        crate::distill::extract_turn_summaries(&self.preview_msgs)
                    };
                } else {
                    self.preview_decisions.clear();
                    self.preview_lessons.clear();
                    self.preview_turn_summaries =
                        crate::distill::extract_turn_summaries(&self.preview_msgs);
                }
            }
        } else {
            self.preview_sid.clear();
            self.preview_msgs.clear();
            self.preview_decisions.clear();
            self.preview_lessons.clear();
            self.preview_turn_summaries.clear();
        }
    }

    fn open_handoff_view(&mut self) {
        let Some(s) = self.selected_session().cloned() else {
            return;
        };
        self.handoff_target_idx = TARGET_AGENTS
            .iter()
            .position(|(id, _)| *id == s.agent)
            .unwrap_or(0);
        let fallback_cwd = std::env::current_dir()
            .map(|p| p.to_string_lossy().into_owned())
            .unwrap_or_default();
        self.handoff_target_cwd = auto_match_local_cwd(&s, &fallback_cwd);
        self.recompute_handoff_diff(&s);
        self.view = ViewMode::Handoff;
        self.set_status(
            "Handoff Pre-flight: Tab to switch target agent, Enter to launch",
            false,
        );
    }

    fn recompute_handoff_diff(&mut self, session: &Session) {
        let target_agent = TARGET_AGENTS[self.handoff_target_idx].0;
        let src_fp = session
            .env_fingerprint
            .clone()
            .unwrap_or_else(|| EnvFingerprint {
                host: session.host.clone(),
                agent: session.agent.clone(),
                cwd_display: shorten_path(&session.cwd),
                ..Default::default()
            });
        let dst_fp = collect_env_fingerprint(&self.host_id, target_agent, &self.handoff_target_cwd);
        self.handoff_diff = compute_env_diff(&src_fp, &dst_fp, &session.used_tools);
    }

    fn set_status(&mut self, msg: impl Into<String>, is_err: bool) {
        self.status_msg = msg.into();
        self.status_is_err = is_err;
    }

    pub fn handle_key(&mut self, key: KeyEvent) -> Option<TuiAction> {
        if key.kind != KeyEventKind::Press {
            return None;
        }
        if key.modifiers.contains(KeyModifiers::CONTROL) && key.code == KeyCode::Char('c') {
            return Some(TuiAction::Quit);
        }

        // Global Ctrl+K / Ctrl+P toggles Command Palette
        if key.modifiers.contains(KeyModifiers::CONTROL)
            && matches!(key.code, KeyCode::Char('k') | KeyCode::Char('p'))
        {
            self.show_help = false;
            self.show_search_overlay = false;
            self.show_palette = !self.show_palette;
            self.palette_query.clear();
            self.palette_idx = 0;
            return None;
        }

        // Global Ctrl+F toggles Offline Hybrid Search Overlay
        if key.modifiers.contains(KeyModifiers::CONTROL) && key.code == KeyCode::Char('f') {
            self.show_help = false;
            self.show_palette = false;
            self.show_search_overlay = !self.show_search_overlay;
            self.search_overlay_query.clear();
            self.search_overlay_hits.clear();
            self.search_overlay_idx = 0;
            if self.show_search_overlay {
                if let Ok(idx) = SearchIndex::open_default() {
                    let _ = sync_full_search_index(&idx, &self.host_id, true, false);
                }
            }
            return None;
        }

        // Command Palette intercepts input when open
        if self.show_palette {
            return self.handle_palette_key(key);
        }

        // Hybrid Search Overlay intercepts input when open
        if self.show_search_overlay {
            return self.handle_search_overlay_key(key);
        }

        // Help modal intercepts everything except ? / Esc / q
        if self.show_help {
            match key.code {
                KeyCode::Esc | KeyCode::Char('?') | KeyCode::Char('q') | KeyCode::Enter => {
                    self.show_help = false;
                }
                _ => {}
            }
            return None;
        }

        // Input modes (/, :, r)
        match self.input_mode {
            InputMode::Filter => return self.handle_filter_input(key),
            InputMode::Command => return self.handle_command_input(key),
            InputMode::Rename => return self.handle_rename_input(key),
            InputMode::Normal => {}
        }

        // Top-level numeric view switches (1 = Context, 2 = Branches, 3 = Workspaces)
        match key.code {
            KeyCode::Char('1') => {
                self.view = ViewMode::Sessions;
                return None;
            }
            KeyCode::Char('2') | KeyCode::Char('b') if self.view != ViewMode::Describe => {
                self.open_branches_view();
                return None;
            }
            KeyCode::Char('3') if self.view != ViewMode::Describe => {
                self.view = ViewMode::Dirs;
                return None;
            }
            _ => {}
        }

        // Global shortcuts in Normal mode
        match self.view {
            ViewMode::Sessions => self.handle_sessions_key(key),
            ViewMode::Dirs => self.handle_dirs_key(key),
            ViewMode::Describe => self.handle_describe_key(key),
            ViewMode::Handoff => self.handle_handoff_key(key),
            ViewMode::Branches => self.handle_branches_key(key),
        }
    }

    fn open_branches_view(&mut self) {
        self.branches = list_branches(None).unwrap_or_default();
        if self.branches.is_empty() {
            self.branch_state.select(None);
        } else {
            self.branch_state.select(Some(0));
        }
        self.view = ViewMode::Branches;
    }

    fn filtered_palette_actions(&self) -> Vec<PaletteAction> {
        let q = self.palette_query.trim().to_lowercase();
        let session_only =
            |id: &str| matches!(id, "handoff" | "describe" | "toggle_share" | "toggle_pin");
        PALETTE_ACTIONS
            .iter()
            .copied()
            .filter(|a| self.view == ViewMode::Sessions || !session_only(a.id))
            .filter(|a| {
                if q.is_empty() {
                    return true;
                }
                let hay = format!("{} {} {}", a.label, a.shortcut, a.id).to_lowercase();
                q.split_whitespace().all(|tok| hay.contains(tok))
            })
            .collect()
    }

    fn handle_palette_key(&mut self, key: KeyEvent) -> Option<TuiAction> {
        let items = self.filtered_palette_actions();
        match key.code {
            KeyCode::Esc => {
                self.show_palette = false;
            }
            KeyCode::Down | KeyCode::Tab => {
                if !items.is_empty() {
                    self.palette_idx = (self.palette_idx + 1) % items.len();
                }
            }
            KeyCode::Up | KeyCode::BackTab => {
                if !items.is_empty() {
                    self.palette_idx = (self.palette_idx + items.len() - 1) % items.len();
                }
            }
            KeyCode::Backspace => {
                self.palette_query.pop();
                self.palette_idx = 0;
            }
            KeyCode::Char(c) => {
                self.palette_query.push(c);
                self.palette_idx = 0;
            }
            KeyCode::Enter => {
                let chosen = items.get(self.palette_idx).copied();
                self.show_palette = false;
                if let Some(act) = chosen {
                    return self.run_palette_action(act.id);
                }
            }
            _ => {}
        }
        None
    }

    fn run_palette_action(&mut self, id: &str) -> Option<TuiAction> {
        match id {
            "view_context" => self.view = ViewMode::Sessions,
            "view_branches" => self.open_branches_view(),
            "view_dirs" => self.view = ViewMode::Dirs,
            "hybrid_search" => {
                self.show_search_overlay = true;
                self.search_overlay_query.clear();
                self.search_overlay_hits.clear();
                self.search_overlay_idx = 0;
                if let Ok(idx) = SearchIndex::open_default() {
                    let _ = sync_full_search_index(&idx, &self.host_id, true, false);
                }
            }
            "handoff" => self.open_handoff_view(),
            "describe" => {
                if let Some(s) = self.selected_session().cloned() {
                    self.describe_msgs = parse_messages_for_session(&s);
                    let store = load_store();
                    let k = store_key(&s.host, &s.agent, &s.id, s.is_remote);
                    if let Some(meta) = store.get(&k) {
                        self.describe_decisions = meta.decisions.clone();
                        self.describe_lessons = meta.lessons.clone();
                    } else if s.status == "fork" {
                        if let Ok(bm) = resolve_branch(&s.id) {
                            self.describe_decisions = bm.decisions;
                            self.describe_lessons = bm.lessons;
                        } else {
                            self.describe_decisions.clear();
                            self.describe_lessons.clear();
                        }
                    } else {
                        self.describe_decisions.clear();
                        self.describe_lessons.clear();
                    }
                    self.describe_scroll = 0;
                    self.view = ViewMode::Describe;
                }
            }
            "toggle_preview" => self.show_preview = !self.show_preview,
            "toggle_share" => {
                return self
                    .handle_sessions_key(KeyEvent::new(KeyCode::Char('S'), KeyModifiers::NONE));
            }
            "toggle_pin" => {
                return self
                    .handle_sessions_key(KeyEvent::new(KeyCode::Char('f'), KeyModifiers::NONE));
            }
            "sync_pull" => return self.execute_command("pull"),
            "sync_push" => return self.execute_command("push"),
            "cycle_agent" => {
                return self
                    .handle_sessions_key(KeyEvent::new(KeyCode::Char('t'), KeyModifiers::NONE));
            }
            "clear_filters" => return self.execute_command("all"),
            "quit" => return Some(TuiAction::Quit),
            _ => {}
        }
        None
    }

    fn run_overlay_hybrid_search(&mut self) {
        let q = self.search_overlay_query.trim().to_string();
        if q.is_empty() {
            self.search_overlay_hits.clear();
            self.search_overlay_idx = 0;
            return;
        }
        if let Ok(idx) = SearchIndex::open_default() {
            let filter = SearchFilter::default();
            if let Ok(hits) = idx.search(&q, SearchMode::Hybrid, &filter, 10) {
                self.search_overlay_hits = hits
                    .into_iter()
                    .map(|h| {
                        let summary = if !h.summary.is_empty() {
                            h.summary
                        } else if !h.raw_title.is_empty() {
                            h.raw_title
                        } else {
                            h.id.clone()
                        };
                        let snippet = h
                            .decisions
                            .first()
                            .cloned()
                            .or_else(|| h.lessons.first().cloned())
                            .unwrap_or_else(|| shorten_path(&h.cwd));
                        SearchHitRow {
                            session_id: h.id,
                            agent: h.agent,
                            host: h.host,
                            is_remote: h.is_remote,
                            is_fork: h.is_fork,
                            summary,
                            snippet,
                            score: h.score,
                        }
                    })
                    .collect();
                self.search_overlay_idx = 0;
            }
        }
    }

    fn handle_search_overlay_key(&mut self, key: KeyEvent) -> Option<TuiAction> {
        match key.code {
            KeyCode::Esc => {
                self.show_search_overlay = false;
            }
            KeyCode::Down | KeyCode::Tab => {
                if !self.search_overlay_hits.is_empty() {
                    self.search_overlay_idx =
                        (self.search_overlay_idx + 1) % self.search_overlay_hits.len();
                }
            }
            KeyCode::Up | KeyCode::BackTab => {
                if !self.search_overlay_hits.is_empty() {
                    self.search_overlay_idx =
                        (self.search_overlay_idx + self.search_overlay_hits.len() - 1)
                            % self.search_overlay_hits.len();
                }
            }
            KeyCode::Backspace => {
                self.search_overlay_query.pop();
                self.run_overlay_hybrid_search();
            }
            KeyCode::Char(c) => {
                self.search_overlay_query.push(c);
                self.run_overlay_hybrid_search();
            }
            KeyCode::Enter => {
                if self.search_overlay_hits.is_empty() {
                    self.run_overlay_hybrid_search();
                }
                if let Some(hit) = self
                    .search_overlay_hits
                    .get(self.search_overlay_idx)
                    .cloned()
                {
                    self.show_search_overlay = false;
                    if hit.is_fork {
                        self.open_branches_view();
                        if let Some(pos) = self
                            .branches
                            .iter()
                            .position(|b| b.branch_id == hit.session_id)
                        {
                            self.branch_state.select(Some(pos));
                            self.set_status(
                                format!(
                                    "Jumped to branch {} (hybrid score {:.2})",
                                    hit.session_id, hit.score
                                ),
                                false,
                            );
                        } else {
                            self.set_status(
                                format!("Branch {} not found in ~/.agx/forks/", hit.session_id),
                                true,
                            );
                        }
                        return None;
                    }
                    self.view = ViewMode::Sessions;
                    self.filter_text.clear();
                    self.cwd_filter = None;
                    self.scope_filter = ScopeFilter::All;
                    self.agent_filter_idx = 0;
                    self.search_filter_ids = None;
                    self.apply_filters();
                    if let Some(pos) = self.filtered_indices.iter().position(|&idx| {
                        self.all_sessions
                            .get(idx)
                            .map(|s| {
                                s.id == hit.session_id
                                    && s.agent == hit.agent
                                    && s.host == hit.host
                                    && s.is_remote == hit.is_remote
                            })
                            .unwrap_or(false)
                    }) {
                        self.table_state.select(Some(pos));
                        self.refresh_preview_cache();
                        self.set_status(
                            format!(
                                "Jumped to {}:{} (hybrid score {:.2})",
                                hit.agent, hit.session_id, hit.score
                            ),
                            false,
                        );
                    }
                }
            }
            _ => {}
        }
        None
    }

    fn handle_filter_input(&mut self, key: KeyEvent) -> Option<TuiAction> {
        match key.code {
            KeyCode::Esc => {
                self.filter_text.clear();
                self.input_mode = InputMode::Normal;
                self.apply_filters();
                self.refresh_preview_cache();
            }
            KeyCode::Enter => {
                self.input_mode = InputMode::Normal;
            }
            KeyCode::Backspace => {
                self.filter_text.pop();
                self.apply_filters();
                self.refresh_preview_cache();
            }
            KeyCode::Char(c) => {
                self.filter_text.push(c);
                self.apply_filters();
                self.refresh_preview_cache();
            }
            _ => {}
        }
        None
    }

    fn handle_command_input(&mut self, key: KeyEvent) -> Option<TuiAction> {
        match key.code {
            KeyCode::Esc => {
                self.command_text.clear();
                self.input_mode = InputMode::Normal;
            }
            KeyCode::Backspace => {
                self.command_text.pop();
            }
            KeyCode::Char(c) => {
                self.command_text.push(c);
            }
            KeyCode::Enter => {
                let cmd = self.command_text.trim().to_string();
                self.command_text.clear();
                self.input_mode = InputMode::Normal;
                return self.execute_command(&cmd);
            }
            _ => {}
        }
        None
    }

    fn execute_command(&mut self, cmd: &str) -> Option<TuiAction> {
        let parts: Vec<&str> = cmd.split_whitespace().collect();
        let &head = parts.first()?;
        match head.to_lowercase().as_str() {
            "q" | "quit" | "exit" => return Some(TuiAction::Quit),
            "all" => {
                self.scope_filter = ScopeFilter::All;
                self.cwd_filter = None;
                self.search_filter_ids = None;
                self.agent_filter_idx = 0;
                self.apply_filters();
                self.set_status("Showing all sessions", false);
            }
            "shared" => {
                self.scope_filter = ScopeFilter::Shared;
                self.apply_filters();
                self.set_status("Filtered: shared sessions", false);
            }
            "local" => {
                self.scope_filter = ScopeFilter::Local;
                self.apply_filters();
                self.set_status("Filtered: local sessions", false);
            }
            "remote" => {
                self.scope_filter = ScopeFilter::Remote;
                self.apply_filters();
                self.set_status("Filtered: remote sessions", false);
            }
            "dirs" | "projects" => {
                self.view = ViewMode::Dirs;
            }
            "here" => {
                if let Ok(cwd) = std::env::current_dir() {
                    self.cwd_filter = Some(cwd.to_string_lossy().into_owned());
                    self.view = ViewMode::Sessions;
                    self.apply_filters();
                    self.set_status("Filtered to current workspace", false);
                }
            }
            "agent" => {
                let target = parts.get(1).copied().unwrap_or("all").to_lowercase();
                if let Some(pos) = AGENT_CYCLE.iter().position(|a| *a == target || a.starts_with(&target)) {
                    self.agent_filter_idx = pos;
                    self.apply_filters();
                    self.set_status(format!("Agent filter: {}", AGENT_CYCLE[pos]), false);
                } else {
                    self.set_status(format!("Unknown agent: {target}"), true);
                }
            }
            "handoff" => {
                self.open_handoff_view();
            }
            "pull" => match sync_pull(&self.cfg) {
                Ok(msg) => {
                    self.reload_sessions();
                    self.set_status(msg, false);
                }
                Err(e) => self.set_status(format!("Pull failed: {e}"), true),
            },
            "push" => {
                // Reload latest sessions & store state before push so stale TUI snapshots never prune newly shared sessions.
                self.reload_sessions();
                match sync_push(&self.cfg, &self.all_sessions, false) {
                    Ok(rep) => {
                        self.reload_sessions();
                        self.set_status(rep.message, false);
                    }
                    Err(e) => self.set_status(format!("Push failed: {e}"), true),
                }
            }
            "search" => {
                let query = parts[1..].join(" ");
                if query.trim().is_empty() {
                    self.search_filter_ids = None;
                    self.view = ViewMode::Sessions;
                    self.apply_filters();
                    self.refresh_preview_cache();
                    self.set_status("Cleared search filter", false);
                } else {
                    match SearchIndex::open_default() {
                        Ok(idx) => {
                            let _ = sync_full_search_index(&idx, &self.host_id, true, false);
                            match idx.search(&query, SearchMode::Hybrid, &SearchFilter::default(), 50) {
                                Ok(hits) => {
                                    let ids: BTreeSet<String> = hits.iter().map(|h| h.id.clone()).collect();
                                    let n = ids.len();
                                    self.search_filter_ids = Some(ids);
                                    self.view = ViewMode::Sessions;
                                    self.apply_filters();
                                    self.refresh_preview_cache();
                                    self.set_status(format!("Search `{query}`: {n} hit(s)"), false);
                                }
                                Err(e) => self.set_status(format!("Search failed: {e}"), true),
                            }
                        }
                        Err(e) => self.set_status(format!("Index open failed: {e}"), true),
                    }
                }
            }
            "branches" => match list_branches(None) {
                Ok(branches) => {
                    let n = branches.len();
                    self.branches = branches;
                    if self.branches.is_empty() {
                        self.branch_state.select(None);
                    } else {
                        self.branch_state.select(Some(0));
                    }
                    self.view = ViewMode::Branches;
                    self.set_status(format!("Forked branches ({n})"), false);
                }
                Err(e) => self.set_status(format!("Failed to list branches: {e}"), true),
            },
            "fork" => {
                let Some(turn_str) = parts.get(1) else {
                    self.set_status("Usage: :fork <turn> <branch_name>", true);
                    return None;
                };
                let Some(name) = parts.get(2) else {
                    self.set_status("Usage: :fork <turn> <branch_name>", true);
                    return None;
                };
                let Ok(turn) = turn_str.parse::<usize>() else {
                    self.set_status(format!("Invalid turn `{turn_str}`"), true);
                    return None;
                };
                let Some(s) = self.selected_session().cloned() else {
                    self.set_status("No session selected to fork", true);
                    return None;
                };
                match fork_session(&s.id, turn, name, None, None, true) {
                    Ok(meta) => {
                        self.set_status(
                            format!("Forked `{}` at turn {} -> {}", meta.name, meta.fork_turn, meta.branch_id),
                            false,
                        );
                    }
                    Err(e) => self.set_status(format!("Fork failed: {e}"), true),
                }
            }
            _ => self.set_status(format!("Unknown command :{cmd} (try :search :branches :fork :pull :push :shared :dirs :agent :q)"), true),
        }
        None
    }

    fn handle_rename_input(&mut self, key: KeyEvent) -> Option<TuiAction> {
        match key.code {
            KeyCode::Esc => {
                self.rename_text.clear();
                self.rename_target_key = None;
                self.input_mode = InputMode::Normal;
            }
            KeyCode::Backspace => {
                self.rename_text.pop();
            }
            KeyCode::Char(c) => {
                self.rename_text.push(c);
            }
            KeyCode::Enter => {
                let raw = self.rename_text.trim().to_string();
                self.rename_text.clear();
                let bound_key = self.rename_target_key.take();
                self.input_mode = InputMode::Normal;
                let target_idx = bound_key.as_deref().and_then(|bk| {
                    self.all_sessions
                        .iter()
                        .position(|s| store_key(&s.host, &s.agent, &s.id, s.is_remote) == bk)
                });
                let session_opt = target_idx
                    .and_then(|i| self.all_sessions.get(i).cloned())
                    .or_else(|| self.selected_session().cloned());
                if let Some(s) = session_opt {
                    let mut tags = Vec::new();
                    let mut words = Vec::new();
                    for tok in raw.split_whitespace() {
                        if let Some(t) = tok.strip_prefix('#') {
                            if !t.is_empty() {
                                tags.push(t.to_string());
                            }
                        } else {
                            words.push(tok);
                        }
                    }
                    let summary = words.join(" ");
                    let k = store_key(&s.host, &s.agent, &s.id, s.is_remote);
                    let summary_val = summary.clone();
                    let tags_val = tags.clone();
                    let s_cwd = s.cwd.clone();
                    let s_mtime = s.mtime;
                    match update_store(|store| {
                        let entry = store.entry(k).or_insert_with(CachedSessionMeta::default);
                        if !summary_val.is_empty() {
                            entry.summary = summary_val;
                            entry.source = "manual".into();
                        }
                        if !tags_val.is_empty() {
                            entry.tags = tags_val;
                        }
                        entry.cwd = s_cwd;
                        entry.mtime = s_mtime;
                        entry.updated_at = Utc::now().to_rfc3339();
                    }) {
                        Ok(_) => {
                            // Update the bound in-memory session immediately
                            if let Some(idx) = target_idx.or_else(|| {
                                self.table_state
                                    .selected()
                                    .and_then(|row| self.filtered_indices.get(row).copied())
                            }) {
                                if let Some(target) = self.all_sessions.get_mut(idx) {
                                    if !summary.is_empty() {
                                        target.summary = summary;
                                    }
                                    if !tags.is_empty() {
                                        target.tags = tags;
                                    }
                                }
                            }
                            self.set_status("Updated summary & tags", false);
                        }
                        Err(e) => self.set_status(format!("Save failed: {e}"), true),
                    }
                }
            }
            _ => {}
        }
        None
    }

    fn handle_sessions_key(&mut self, key: KeyEvent) -> Option<TuiAction> {
        match key.code {
            KeyCode::Char('q') => return Some(TuiAction::Quit),
            KeyCode::Char('?') => self.show_help = true,
            KeyCode::Char('/') => {
                self.input_mode = InputMode::Filter;
            }
            KeyCode::Char(':') => {
                self.command_text.clear();
                self.input_mode = InputMode::Command;
            }
            KeyCode::Char('v') => {
                self.show_preview = !self.show_preview;
            }
            KeyCode::Char('p') => {
                self.view = ViewMode::Dirs;
            }
            KeyCode::Char('t') => {
                self.agent_filter_idx = (self.agent_filter_idx + 1) % AGENT_CYCLE.len();
                self.apply_filters();
                self.refresh_preview_cache();
                self.set_status(
                    format!("Agent filter: {}", AGENT_CYCLE[self.agent_filter_idx]),
                    false,
                );
            }
            KeyCode::Esc => {
                if self.cwd_filter.is_some()
                    || !self.filter_text.is_empty()
                    || self.search_filter_ids.is_some()
                    || self.scope_filter != ScopeFilter::All
                    || self.agent_filter_idx != 0
                {
                    self.cwd_filter = None;
                    self.filter_text.clear();
                    self.search_filter_ids = None;
                    self.scope_filter = ScopeFilter::All;
                    self.agent_filter_idx = 0;
                    self.apply_filters();
                    self.refresh_preview_cache();
                    self.set_status("Cleared all filters", false);
                }
            }
            KeyCode::Down | KeyCode::Char('j') => {
                self.move_session_selection(1);
            }
            KeyCode::Up | KeyCode::Char('k') => {
                self.move_session_selection(-1);
            }
            KeyCode::Char('g') => {
                if !self.filtered_indices.is_empty() {
                    self.table_state.select(Some(0));
                    self.refresh_preview_cache();
                }
            }
            KeyCode::Char('G') => {
                if !self.filtered_indices.is_empty() {
                    self.table_state
                        .select(Some(self.filtered_indices.len() - 1));
                    self.refresh_preview_cache();
                }
            }
            KeyCode::Char('d') => {
                if let Some(s) = self.selected_session().cloned() {
                    self.describe_msgs = parse_messages_for_session(&s);
                    let store = load_store();
                    let k = store_key(&s.host, &s.agent, &s.id, s.is_remote);
                    if let Some(meta) = store.get(&k) {
                        self.describe_decisions = meta.decisions.clone();
                        self.describe_lessons = meta.lessons.clone();
                    } else if s.status == "fork" {
                        if let Ok(bmeta) = resolve_branch(&s.id) {
                            self.describe_decisions = bmeta.decisions;
                            self.describe_lessons = bmeta.lessons;
                        } else {
                            self.describe_decisions.clear();
                            self.describe_lessons.clear();
                        }
                    } else {
                        self.describe_decisions.clear();
                        self.describe_lessons.clear();
                    }
                    self.describe_scroll = 0;
                    self.view = ViewMode::Describe;
                }
            }
            KeyCode::Char('H') => {
                if self
                    .selected_session()
                    .map(|s| s.status == "locked")
                    .unwrap_or(false)
                {
                    self.set_status(
                        "Session is E2EE-locked; configure AGX_E2EE_PASSPHRASE first",
                        true,
                    );
                } else {
                    self.open_handoff_view();
                }
            }
            KeyCode::Enter => {
                if let Some(s) = self.selected_session().cloned() {
                    if s.status == "locked" {
                        self.set_status(
                            "Session is E2EE-locked; configure AGX_E2EE_PASSPHRASE first",
                            true,
                        );
                    } else if s.is_remote {
                        self.open_handoff_view();
                    } else {
                        return Some(TuiAction::ResumeLocal(s));
                    }
                }
            }
            KeyCode::Char('r') => {
                if let Some(s) = self.selected_session() {
                    let cur = if !s.summary.is_empty() {
                        s.summary.clone()
                    } else {
                        s.raw_title.clone()
                    };
                    let tags = s
                        .tags
                        .iter()
                        .map(|t| format!("#{t}"))
                        .collect::<Vec<_>>()
                        .join(" ");
                    let bound_key = store_key(&s.host, &s.agent, &s.id, s.is_remote);
                    self.rename_text = if tags.is_empty() {
                        cur
                    } else {
                        format!("{cur} {tags}")
                    };
                    self.rename_target_key = Some(bound_key);
                    self.input_mode = InputMode::Rename;
                }
            }
            KeyCode::Char('f') => {
                if let Some(s) = self.selected_session().cloned() {
                    let next_fav = !s.favorite;
                    let k = store_key(&s.host, &s.agent, &s.id, s.is_remote);
                    let s_cwd = s.cwd.clone();
                    let s_mtime = s.mtime;
                    match update_store(|store| {
                        let entry = store.entry(k).or_insert_with(CachedSessionMeta::default);
                        entry.favorite = next_fav;
                        entry.cwd = s_cwd;
                        entry.mtime = s_mtime;
                        entry.updated_at = Utc::now().to_rfc3339();
                    }) {
                        Ok(_) => {
                            if let Some(row) = self.table_state.selected() {
                                if let Some(&idx) = self.filtered_indices.get(row) {
                                    if let Some(target) = self.all_sessions.get_mut(idx) {
                                        target.favorite = next_fav;
                                    }
                                }
                            }
                            self.set_status(
                                if next_fav {
                                    "Pinned to favorites ★"
                                } else {
                                    "Unpinned favorite"
                                },
                                false,
                            );
                        }
                        Err(e) => self.set_status(format!("Save favorite failed: {e}"), true),
                    }
                }
            }
            KeyCode::Char('S') => {
                if let Some(s) = self.selected_session().cloned() {
                    if s.is_remote {
                        self.set_status("Remote sessions are already shared by source host", false);
                    } else {
                        let next_shared = !s.shared;
                        match mark_session_shared(&s, next_shared, &self.host_id) {
                            Ok(_) => {
                                if let Some(row) = self.table_state.selected() {
                                    if let Some(&idx) = self.filtered_indices.get(row) {
                                        if let Some(target) = self.all_sessions.get_mut(idx) {
                                            target.shared = next_shared;
                                            target.sync_state = if next_shared {
                                                SyncState::Dirty
                                            } else {
                                                SyncState::Local
                                            };
                                        }
                                    }
                                }
                                self.rebuild_dirs();
                                let backend = self.cfg.active_backend();
                                self.set_status(
                                    if next_shared {
                                        format!("Marked SHARED (run :push to sync via {backend})")
                                    } else {
                                        format!(
                                            "Unmarked share (run :push to prune from {backend})"
                                        )
                                    },
                                    false,
                                );
                            }
                            Err(e) => self.set_status(format!("Share toggle failed: {e}"), true),
                        }
                    }
                }
            }
            KeyCode::Char('c') => {
                if let Some(s) = self.selected_session() {
                    if let Some(adapter) = find_adapter(&s.agent) {
                        let shell_quote = |arg: &str| -> String {
                            if !arg.is_empty()
                                && arg.bytes().all(|b| {
                                    b.is_ascii_alphanumeric()
                                        || matches!(b, b'/' | b'.' | b'_' | b'-' | b':' | b'=')
                                })
                            {
                                arg.to_string()
                            } else {
                                format!("'{}'", arg.replace('\'', "'\\''"))
                            }
                        };
                        let cmd = adapter
                            .resume_command(&s.id, &s.cwd)
                            .iter()
                            .map(|a| shell_quote(a))
                            .collect::<Vec<_>>()
                            .join(" ");
                        let full = if s.cwd.is_empty() {
                            cmd.clone()
                        } else {
                            format!("cd {} && {cmd}", shell_quote(&s.cwd))
                        };
                        match copy_to_clipboard(&full) {
                            Ok(how) => self.set_status(format!("{how}: {cmd}"), false),
                            Err(e) => self.set_status(format!("Copy failed: {e}"), true),
                        }
                    }
                }
            }
            KeyCode::Char('R') => {
                self.reload_sessions();
                self.set_status("Reloaded local & remote sessions", false);
            }
            _ => {}
        }
        None
    }

    fn handle_dirs_key(&mut self, key: KeyEvent) -> Option<TuiAction> {
        match key.code {
            KeyCode::Char('q') => return Some(TuiAction::Quit),
            KeyCode::Char('?') => self.show_help = true,
            KeyCode::Esc | KeyCode::Char('p') => self.view = ViewMode::Sessions,
            KeyCode::Down | KeyCode::Char('j') => {
                if !self.dirs.is_empty() {
                    let next =
                        (self.dir_state.selected().unwrap_or(0) + 1).min(self.dirs.len() - 1);
                    self.dir_state.select(Some(next));
                }
            }
            KeyCode::Up | KeyCode::Char('k') => {
                if !self.dirs.is_empty() {
                    let prev = self.dir_state.selected().unwrap_or(0).saturating_sub(1);
                    self.dir_state.select(Some(prev));
                }
            }
            KeyCode::Enter => {
                if let Some(idx) = self.dir_state.selected() {
                    if let Some(g_cwd) = self.dirs.get(idx).map(|g| g.cwd.clone()) {
                        self.cwd_filter = if g_cwd == "(no cwd)" {
                            None
                        } else {
                            Some(g_cwd.clone())
                        };
                        self.view = ViewMode::Sessions;
                        self.apply_filters();
                        self.refresh_preview_cache();
                        self.set_status(format!("Workspace: {}", shorten_path(&g_cwd)), false);
                    }
                }
            }
            _ => {}
        }
        None
    }

    fn handle_describe_key(&mut self, key: KeyEvent) -> Option<TuiAction> {
        match key.code {
            KeyCode::Char('q') => return Some(TuiAction::Quit),
            KeyCode::Char('?') => self.show_help = true,
            KeyCode::Esc | KeyCode::Char('d') => self.view = ViewMode::Sessions,
            KeyCode::Down | KeyCode::Char('j') => {
                self.describe_scroll = self.describe_scroll.saturating_add(2);
            }
            KeyCode::Up | KeyCode::Char('k') => {
                self.describe_scroll = self.describe_scroll.saturating_sub(2);
            }
            KeyCode::PageDown => {
                self.describe_scroll = self.describe_scroll.saturating_add(12);
            }
            KeyCode::PageUp => {
                self.describe_scroll = self.describe_scroll.saturating_sub(12);
            }
            KeyCode::Char('H') => {
                self.open_handoff_view();
            }
            _ => {}
        }
        None
    }

    fn handle_handoff_key(&mut self, key: KeyEvent) -> Option<TuiAction> {
        match key.code {
            KeyCode::Char('q') => return Some(TuiAction::Quit),
            KeyCode::Char('?') => self.show_help = true,
            KeyCode::Esc => {
                self.view = ViewMode::Sessions;
            }
            KeyCode::Tab | KeyCode::Right | KeyCode::Char('l') => {
                self.handoff_target_idx = (self.handoff_target_idx + 1) % TARGET_AGENTS.len();
                if let Some(s) = self.selected_session().cloned() {
                    self.recompute_handoff_diff(&s);
                }
            }
            KeyCode::BackTab | KeyCode::Left | KeyCode::Char('h') => {
                self.handoff_target_idx =
                    (self.handoff_target_idx + TARGET_AGENTS.len() - 1) % TARGET_AGENTS.len();
                if let Some(s) = self.selected_session().cloned() {
                    self.recompute_handoff_diff(&s);
                }
            }
            KeyCode::Char('c') => {
                if let Some(s) = self.selected_session().cloned() {
                    let target_agent = TARGET_AGENTS[self.handoff_target_idx].0;
                    match generate_handoff_pack(
                        &s,
                        &self.host_id,
                        target_agent,
                        &self.handoff_target_cwd,
                    ) {
                        Ok(pack) => {
                            let how = copy_to_clipboard(&pack.pointer_prompt).unwrap_or_default();
                            self.set_status(
                                format!("Exported {} ({how})", pack.handoff_md_path.display()),
                                false,
                            );
                        }
                        Err(e) => self.set_status(format!("Handoff failed: {e}"), true),
                    }
                }
            }
            KeyCode::Enter => {
                if let Some(s) = self.selected_session().cloned() {
                    let target_agent = TARGET_AGENTS[self.handoff_target_idx].0.to_string();
                    return Some(TuiAction::LaunchHandoff {
                        session: s,
                        target_agent,
                        target_cwd: self.handoff_target_cwd.clone(),
                    });
                }
            }
            _ => {}
        }
        None
    }

    fn handle_branches_key(&mut self, key: KeyEvent) -> Option<TuiAction> {
        match key.code {
            KeyCode::Char('q') => return Some(TuiAction::Quit),
            KeyCode::Char('?') => self.show_help = true,
            KeyCode::Esc => self.view = ViewMode::Sessions,
            KeyCode::Down | KeyCode::Char('j') => {
                if !self.branches.is_empty() {
                    let next = (self.branch_state.selected().unwrap_or(0) + 1)
                        .min(self.branches.len() - 1);
                    self.branch_state.select(Some(next));
                }
            }
            KeyCode::Up | KeyCode::Char('k') => {
                if !self.branches.is_empty() {
                    let prev = self.branch_state.selected().unwrap_or(0).saturating_sub(1);
                    self.branch_state.select(Some(prev));
                }
            }
            KeyCode::Enter => {
                if let Some(idx) = self.branch_state.selected() {
                    if let Some(b) = self.branches.get(idx) {
                        match checkout_branch(&b.branch_id, None, None) {
                            Ok(pack) => {
                                self.set_status(
                                    format!(
                                        "Checked out {} -> {}",
                                        b.branch_id,
                                        pack.handoff_md_path.display()
                                    ),
                                    false,
                                );
                            }
                            Err(e) => self.set_status(format!("Checkout failed: {e}"), true),
                        }
                    }
                }
            }
            _ => {}
        }
        None
    }

    fn move_session_selection(&mut self, delta: isize) {
        if self.filtered_indices.is_empty() {
            return;
        }
        let cur = self.table_state.selected().unwrap_or(0) as isize;
        let max = (self.filtered_indices.len() - 1) as isize;
        let next = (cur + delta).clamp(0, max) as usize;
        self.table_state.select(Some(next));
        self.refresh_preview_cache();
    }

    // ── Rendering ────────────────────────────────────────────────────────────
    pub fn draw(&mut self, f: &mut Frame) {
        let area = f.area();
        let has_input = self.input_mode != InputMode::Normal || !self.filter_text.is_empty();
        let constraints = if has_input {
            vec![
                Constraint::Length(1),
                Constraint::Length(1),
                Constraint::Min(8),
                Constraint::Length(1),
            ]
        } else {
            vec![
                Constraint::Length(1),
                Constraint::Min(8),
                Constraint::Length(1),
            ]
        };
        let chunks = Layout::default()
            .direction(Direction::Vertical)
            .constraints(constraints)
            .split(area);

        self.render_header(f, chunks[0]);
        let (main_area, footer_area) = if has_input {
            self.render_input_bar(f, chunks[1]);
            (chunks[2], chunks[3])
        } else {
            (chunks[1], chunks[2])
        };

        match self.view {
            ViewMode::Sessions => self.render_sessions_view(f, main_area),
            ViewMode::Dirs => self.render_dirs_view(f, main_area),
            ViewMode::Describe => self.render_describe_view(f, main_area),
            ViewMode::Handoff => self.render_handoff_view(f, main_area),
            ViewMode::Branches => self.render_branches_view(f, main_area),
        }

        self.render_footer(f, footer_area);

        if self.show_palette {
            self.render_palette_modal(f, area);
        } else if self.show_search_overlay {
            self.render_search_overlay(f, area);
        } else if self.show_help {
            self.render_help_modal(f, area);
        }
    }

    fn render_header(&self, f: &mut Frame, area: Rect) {
        let cols = Layout::default()
            .direction(Direction::Horizontal)
            .constraints([Constraint::Min(40), Constraint::Length(52)])
            .split(area);

        let tab_span = |num: &str, label: &str, active: bool| -> Vec<Span<'static>> {
            if active {
                vec![
                    Span::styled(
                        format!(" {num} {label} "),
                        Style::default()
                            .fg(C_CYAN)
                            .bg(C_SEL_BG)
                            .add_modifier(Modifier::BOLD),
                    ),
                    Span::raw(" "),
                ]
            } else {
                vec![
                    Span::styled(format!(" {num} "), Style::default().fg(C_DIM)),
                    Span::styled(format!("{label}  "), Style::default().fg(C_MUTED)),
                ]
            }
        };

        let mut left = vec![
            Span::styled(
                " agx ",
                Style::default()
                    .fg(C_BADGE_FG)
                    .bg(C_CYAN)
                    .add_modifier(Modifier::BOLD),
            ),
            Span::raw("  "),
        ];
        left.extend(tab_span(
            "1",
            "Context",
            self.view == ViewMode::Sessions
                || self.view == ViewMode::Describe
                || self.view == ViewMode::Handoff,
        ));
        left.extend(tab_span("2", "Branches", self.view == ViewMode::Branches));
        left.extend(tab_span("3", "Workspaces", self.view == ViewMode::Dirs));

        let sync_badge = if !self.cfg.is_sync_configured() {
            Span::styled("sync:off", Style::default().fg(C_DIM))
        } else {
            let kind = self.cfg.active_backend();
            if self.cfg.auto_sync {
                Span::styled(
                    format!("sync:{kind}(auto)"),
                    Style::default().fg(C_EMERALD).add_modifier(Modifier::BOLD),
                )
            } else {
                Span::styled(format!("sync:{kind}"), Style::default().fg(C_CYAN))
            }
        };

        let right = Line::from(vec![
            Span::styled(format!("{}  ", self.host_id), Style::default().fg(C_MUTED)),
            sync_badge,
            Span::styled("  │  ", Style::default().fg(C_BORDER)),
            Span::styled(
                "Ctrl+K",
                Style::default().fg(C_CYAN).add_modifier(Modifier::BOLD),
            ),
            Span::styled(" Palette  ", Style::default().fg(C_MUTED)),
            Span::styled(
                "?",
                Style::default().fg(C_CYAN).add_modifier(Modifier::BOLD),
            ),
            Span::styled(" Help", Style::default().fg(C_MUTED)),
        ])
        .alignment(ratatui::layout::Alignment::Right);

        f.render_widget(
            Paragraph::new(Line::from(left)).style(Style::default().bg(C_BAR_BG)),
            cols[0],
        );
        f.render_widget(
            Paragraph::new(right).style(Style::default().bg(C_BAR_BG)),
            cols[1],
        );
    }

    fn render_input_bar(&self, f: &mut Frame, area: Rect) {
        let (prefix, text, color) = match self.input_mode {
            InputMode::Filter => (" / ", self.filter_text.as_str(), C_CYAN),
            InputMode::Command => (" : ", self.command_text.as_str(), C_AMBER),
            InputMode::Rename => (" rename (#tag) > ", self.rename_text.as_str(), C_EMERALD),
            InputMode::Normal => (" filter: ", self.filter_text.as_str(), C_MUTED),
        };
        let cursor = if self.input_mode != InputMode::Normal {
            "█"
        } else {
            ""
        };
        let line = Line::from(vec![
            Span::styled(
                prefix,
                Style::default()
                    .fg(C_BADGE_FG)
                    .bg(color)
                    .add_modifier(Modifier::BOLD),
            ),
            Span::styled(
                format!(" {text}{cursor}"),
                Style::default().fg(C_TEXT).bg(C_BAR_BG),
            ),
        ]);
        f.render_widget(
            Paragraph::new(line).style(Style::default().bg(C_BAR_BG)),
            area,
        );
    }

    fn render_sessions_view(&mut self, f: &mut Frame, area: Rect) {
        let wide_split = self.show_preview && area.width >= 118 && area.height >= 14;
        let vertical_split = self.show_preview && !wide_split && area.height >= 16;
        let (table_area, preview_area) = if wide_split {
            let parts = Layout::default()
                .direction(Direction::Horizontal)
                .constraints([Constraint::Percentage(57), Constraint::Percentage(43)])
                .split(area);
            (parts[0], Some(parts[1]))
        } else if vertical_split {
            let parts = Layout::default()
                .direction(Direction::Vertical)
                .constraints([Constraint::Percentage(62), Constraint::Percentage(38)])
                .split(area);
            (parts[0], Some(parts[1]))
        } else {
            (area, None)
        };

        let header = Row::new(vec![
            Cell::from("SH"),
            Cell::from("★"),
            Cell::from("AGENT"),
            Cell::from("CONTEXT"),
            Cell::from("WORKSPACE"),
            Cell::from("HOST"),
            Cell::from("UPDATED"),
        ])
        .style(Style::default().fg(C_CYAN).add_modifier(Modifier::BOLD));

        let rows: Vec<Row> = self
            .filtered_indices
            .iter()
            .filter_map(|&idx| self.all_sessions.get(idx))
            .map(|s| {
                let (sh_glyph, sh_color) = match s.sync_state {
                    SyncState::Shared => ("●", C_EMERALD),
                    SyncState::Dirty => ("↑", C_AMBER),
                    SyncState::Remote => ("↓", C_VIOLET),
                    SyncState::Local => (" ", C_DIM),
                };
                let fav_cell = if s.favorite {
                    Cell::from("★").style(Style::default().fg(C_AMBER))
                } else {
                    Cell::from(" ")
                };
                let agent_cell = Cell::from(agent_badge_label(&s.agent)).style(
                    Style::default()
                        .fg(agent_color(&s.agent))
                        .add_modifier(Modifier::BOLD),
                );
                let title_base = if !s.summary.is_empty() {
                    s.summary.as_str()
                } else {
                    s.raw_title.as_str()
                };
                let title_with_lock = if s.status == "locked" && !title_base.contains("[LOCKED]") {
                    format!("[LOCKED] {title_base}")
                } else {
                    title_base.to_string()
                };
                let title_full = if s.tags.is_empty() {
                    title_with_lock
                } else {
                    let t = s
                        .tags
                        .iter()
                        .map(|x| format!("#{x}"))
                        .collect::<Vec<_>>()
                        .join(" ");
                    format!("{title_with_lock}  {t}")
                };
                let title_color = if s.status == "locked" {
                    C_CORAL
                } else {
                    C_TEXT
                };
                let ws = shorten_path(&s.cwd);
                let upd = compact_time(&s.updated_at);
                Row::new(vec![
                    Cell::from(sh_glyph).style(Style::default().fg(sh_color)),
                    fav_cell,
                    agent_cell,
                    Cell::from(title_full).style(Style::default().fg(title_color)),
                    Cell::from(ws).style(Style::default().fg(C_MUTED)),
                    Cell::from(s.host.clone()).style(Style::default().fg(if s.is_remote {
                        C_VIOLET
                    } else {
                        C_DIM
                    })),
                    Cell::from(upd).style(Style::default().fg(C_DIM)),
                ])
            })
            .collect();

        let title = format!(
            " Context ({}/{}) · ● shared ↑ dirty ↓ remote ",
            self.filtered_indices.len(),
            self.all_sessions.len()
        );
        let widths = [
            Constraint::Length(2),
            Constraint::Length(2),
            Constraint::Length(8),
            Constraint::Min(24),
            Constraint::Percentage(24),
            Constraint::Length(12),
            Constraint::Length(11),
        ];

        let table = Table::new(rows, widths)
            .header(header)
            .block(
                Block::default()
                    .title(Span::styled(
                        title,
                        Style::default().fg(C_CYAN).add_modifier(Modifier::BOLD),
                    ))
                    .borders(Borders::ALL)
                    .border_type(BorderType::Rounded)
                    .border_style(Style::default().fg(C_BORDER)),
            )
            .row_highlight_style(
                Style::default()
                    .bg(C_SEL_BG)
                    .fg(C_TEXT)
                    .add_modifier(Modifier::BOLD),
            )
            .highlight_symbol("▸ ");

        f.render_stateful_widget(table, table_area, &mut self.table_state);

        // Vertical scrollbar
        let total = self.filtered_indices.len();
        if total > 0 {
            let mut sb_state =
                ScrollbarState::new(total).position(self.table_state.selected().unwrap_or(0));
            f.render_stateful_widget(
                Scrollbar::new(ScrollbarOrientation::VerticalRight)
                    .thumb_style(Style::default().fg(C_CYAN))
                    .track_style(Style::default().fg(C_BORDER)),
                table_area.inner(ratatui::layout::Margin {
                    vertical: 1,
                    horizontal: 0,
                }),
                &mut sb_state,
            );
        }

        if let Some(p_area) = preview_area {
            self.render_preview_drawer(f, p_area);
        }
    }

    fn render_preview_drawer(&self, f: &mut Frame, area: Rect) {
        let mut lines = Vec::new();
        if let Some(s) = self.selected_session() {
            let title_text = if !s.summary.is_empty() {
                s.summary.as_str()
            } else {
                s.raw_title.as_str()
            };
            lines.push(Line::from(vec![
                Span::styled(
                    format!(" {} ", agent_badge_label(&s.agent)),
                    Style::default()
                        .fg(C_BADGE_FG)
                        .bg(agent_color(&s.agent))
                        .add_modifier(Modifier::BOLD),
                ),
                Span::raw(" "),
                Span::styled(
                    title_text,
                    Style::default().fg(C_TEXT).add_modifier(Modifier::BOLD),
                ),
            ]));
            lines.push(Line::from(vec![
                Span::styled("ID: ", Style::default().fg(C_DIM)),
                Span::styled(&s.id, Style::default().fg(C_CYAN)),
                Span::styled("  Host: ", Style::default().fg(C_DIM)),
                Span::styled(
                    &s.host,
                    Style::default().fg(if s.is_remote { C_VIOLET } else { C_MUTED }),
                ),
                Span::styled("  Model: ", Style::default().fg(C_DIM)),
                Span::styled(
                    if s.model.is_empty() { "—" } else { &s.model },
                    Style::default().fg(C_TEXT),
                ),
            ]));
            lines.push(Line::from(vec![
                Span::styled("Dir: ", Style::default().fg(C_DIM)),
                Span::styled(shorten_path(&s.cwd), Style::default().fg(C_MUTED)),
            ]));

            // First-class Decisions & Lessons in Context Inspector
            if !self.preview_decisions.is_empty() {
                lines.push(Line::from(""));
                lines.push(Line::from(Span::styled(
                    "Decisions",
                    Style::default().fg(C_AMBER).add_modifier(Modifier::BOLD),
                )));
                for d in self.preview_decisions.iter().take(3) {
                    lines.push(Line::from(vec![
                        Span::styled("  ◆ ", Style::default().fg(C_AMBER)),
                        Span::styled(d.as_str(), Style::default().fg(C_TEXT)),
                    ]));
                }
            }
            if !self.preview_lessons.is_empty() {
                lines.push(Line::from(""));
                lines.push(Line::from(Span::styled(
                    "Lessons",
                    Style::default().fg(C_CYAN).add_modifier(Modifier::BOLD),
                )));
                for l in self.preview_lessons.iter().take(3) {
                    lines.push(Line::from(vec![
                        Span::styled("  ◈ ", Style::default().fg(C_CYAN)),
                        Span::styled(l.as_str(), Style::default().fg(C_TEXT)),
                    ]));
                }
            }

            if !s.used_tools.is_empty() || !s.touched_files.is_empty() {
                lines.push(Line::from(""));
                lines.push(Line::from(vec![
                    Span::styled("Tools: ", Style::default().fg(C_DIM)),
                    Span::styled(
                        if s.used_tools.is_empty() {
                            "—".into()
                        } else {
                            s.used_tools
                                .iter()
                                .take(5)
                                .cloned()
                                .collect::<Vec<_>>()
                                .join(", ")
                        },
                        Style::default().fg(C_EMERALD),
                    ),
                ]));
                if !s.touched_files.is_empty() {
                    lines.push(Line::from(vec![
                        Span::styled("Files: ", Style::default().fg(C_DIM)),
                        Span::styled(
                            s.touched_files
                                .iter()
                                .take(5)
                                .cloned()
                                .collect::<Vec<_>>()
                                .join(", "),
                            Style::default().fg(C_AMBER),
                        ),
                    ]));
                }
            }

            lines.push(Line::from(Span::styled(
                "─".repeat(area.width.saturating_sub(4) as usize),
                Style::default().fg(C_BORDER),
            )));
            if self.preview_turn_summaries.is_empty() {
                lines.push(Line::from(Span::styled(
                    "(No parsed turns available for summary list)",
                    Style::default().fg(C_DIM),
                )));
            } else {
                lines.push(Line::from(Span::styled(
                    format!(
                        "Conversation Summary ({} exchanges)",
                        self.preview_turn_summaries.len()
                    ),
                    Style::default().fg(C_EMERALD).add_modifier(Modifier::BOLD),
                )));
                let max_show = if area.height >= 26 { 8 } else { 4 };
                for item in self.preview_turn_summaries.iter().take(max_show) {
                    let snippet: String = item.chars().take(120).collect();
                    lines.push(Line::from(vec![
                        Span::styled("  ", Style::default()),
                        Span::styled(snippet, Style::default().fg(C_TEXT)),
                    ]));
                }
            }
        } else {
            lines.push(Line::from(Span::styled(
                "No context selected",
                Style::default().fg(C_DIM),
            )));
        }

        let block = Block::default()
            .title(Span::styled(
                " Context Inspector (v toggle · d full) ",
                Style::default().fg(C_CYAN),
            ))
            .borders(Borders::ALL)
            .border_type(BorderType::Rounded)
            .border_style(Style::default().fg(C_BORDER));

        f.render_widget(
            Paragraph::new(lines).block(block).wrap(Wrap { trim: true }),
            area,
        );
    }

    fn render_dirs_view(&mut self, f: &mut Frame, area: Rect) {
        let header = Row::new(vec![
            Cell::from("WORKSPACE"),
            Cell::from("SESSIONS"),
            Cell::from("SHARED"),
            Cell::from("AGENTS"),
            Cell::from("LATEST"),
        ])
        .style(Style::default().fg(C_CYAN).add_modifier(Modifier::BOLD));

        let rows: Vec<Row> = self
            .dirs
            .iter()
            .map(|g| {
                Row::new(vec![
                    Cell::from(shorten_path(&g.cwd)).style(Style::default().fg(C_TEXT)),
                    Cell::from(g.count.to_string()).style(Style::default().fg(C_CYAN)),
                    Cell::from(g.shared_count.to_string()).style(Style::default().fg(C_EMERALD)),
                    Cell::from(g.agents.join(", ")).style(Style::default().fg(C_AMBER)),
                    Cell::from(compact_time(&g.latest_updated)).style(Style::default().fg(C_DIM)),
                ])
            })
            .collect();

        let widths = [
            Constraint::Min(28),
            Constraint::Length(10),
            Constraint::Length(8),
            Constraint::Length(24),
            Constraint::Length(12),
        ];
        let table = Table::new(rows, widths)
            .header(header)
            .block(
                Block::default()
                    .title(Span::styled(
                        format!(" Workspaces ({}) — Enter to drill down ", self.dirs.len()),
                        Style::default().fg(C_CYAN).add_modifier(Modifier::BOLD),
                    ))
                    .borders(Borders::ALL)
                    .border_type(BorderType::Rounded)
                    .border_style(Style::default().fg(C_BORDER)),
            )
            .row_highlight_style(Style::default().bg(C_SEL_BG).add_modifier(Modifier::BOLD))
            .highlight_symbol("▸ ");

        f.render_stateful_widget(table, area, &mut self.dir_state);
    }

    fn render_describe_view(&self, f: &mut Frame, area: Rect) {
        let mut lines = Vec::new();
        if let Some(s) = self.selected_session() {
            lines.push(Line::from(vec![
                Span::styled("Session: ", Style::default().fg(C_DIM)),
                Span::styled(
                    &s.id,
                    Style::default().fg(C_CYAN).add_modifier(Modifier::BOLD),
                ),
                Span::styled("   Agent: ", Style::default().fg(C_DIM)),
                Span::styled(
                    agent_badge_label(&s.agent),
                    Style::default()
                        .fg(agent_color(&s.agent))
                        .add_modifier(Modifier::BOLD),
                ),
                Span::styled("   Host: ", Style::default().fg(C_DIM)),
                Span::styled(&s.host, Style::default().fg(C_TEXT)),
            ]));
            lines.push(Line::from(vec![
                Span::styled("CWD:     ", Style::default().fg(C_DIM)),
                Span::styled(&s.cwd, Style::default().fg(C_TEXT)),
            ]));
            lines.push(Line::from(vec![
                Span::styled("Summary: ", Style::default().fg(C_DIM)),
                Span::styled(
                    if !s.summary.is_empty() {
                        &s.summary
                    } else {
                        &s.raw_title
                    },
                    Style::default().fg(C_AMBER),
                ),
            ]));
            if let Some(fp) = &s.env_fingerprint {
                lines.push(Line::from(vec![
                    Span::styled("Env:     ", Style::default().fg(C_DIM)),
                    Span::styled(
                        format!(
                            "{}/{} | git:{} ({} @ {}) | skills:{} rules:{} mcp:{}",
                            fp.os,
                            fp.shell,
                            if fp.git.repo_anchor.is_empty() {
                                "—"
                            } else {
                                &fp.git.repo_anchor
                            },
                            fp.git.branch,
                            fp.git.commit,
                            fp.skills.len(),
                            fp.rules.len(),
                            fp.mcp_servers.len()
                        ),
                        Style::default().fg(C_MUTED),
                    ),
                ]));
            }
            if s.status == "locked" {
                lines.push(Line::from(vec![
                    Span::styled("Status:  ", Style::default().fg(C_DIM)),
                    Span::styled(
                        "[LOCKED] E2EE key required to decrypt transcript and metadata",
                        Style::default().fg(C_CORAL).add_modifier(Modifier::BOLD),
                    ),
                ]));
            }
            if !self.describe_decisions.is_empty() {
                lines.push(Line::from(""));
                lines.push(Line::from(Span::styled(
                    "Decisions:",
                    Style::default().fg(C_EMERALD).add_modifier(Modifier::BOLD),
                )));
                for d in &self.describe_decisions {
                    lines.push(Line::from(Span::styled(
                        format!("  • {d}"),
                        Style::default().fg(C_TEXT),
                    )));
                }
            }
            if !self.describe_lessons.is_empty() {
                lines.push(Line::from(""));
                lines.push(Line::from(Span::styled(
                    "Lessons:",
                    Style::default().fg(C_AMBER).add_modifier(Modifier::BOLD),
                )));
                for l in &self.describe_lessons {
                    lines.push(Line::from(Span::styled(
                        format!("  • {l}"),
                        Style::default().fg(C_TEXT),
                    )));
                }
            }
            lines.push(Line::from(""));
            lines.push(Line::from(Span::styled(
                format!(
                    "── Transcript ({} messages) ─────────────────────────",
                    self.describe_msgs.len()
                ),
                Style::default().fg(C_CYAN),
            )));
            for (idx, m) in self.describe_msgs.iter().enumerate() {
                let col = if m.role == "user" { C_CYAN } else { C_EMERALD };
                lines.push(Line::from(vec![
                    Span::styled(
                        format!("[Turn {} · {}]", idx + 1, m.role.to_uppercase()),
                        Style::default().fg(col).add_modifier(Modifier::BOLD),
                    ),
                    if !m.tools.is_empty() {
                        Span::styled(
                            format!(" tools: {}", m.tools.join(", ")),
                            Style::default().fg(C_AMBER),
                        )
                    } else {
                        Span::raw("")
                    },
                ]));
                for l in m.text.lines() {
                    lines.push(Line::from(Span::styled(
                        format!("  {l}"),
                        Style::default().fg(C_TEXT),
                    )));
                }
                lines.push(Line::from(""));
            }
        }
        let block = Block::default()
            .title(Span::styled(
                " Describe (j/k scroll · H handoff · Esc back) ",
                Style::default().fg(C_CYAN).add_modifier(Modifier::BOLD),
            ))
            .borders(Borders::ALL)
            .border_type(BorderType::Rounded)
            .border_style(Style::default().fg(C_CYAN));

        f.render_widget(
            Paragraph::new(lines)
                .block(block)
                .scroll((self.describe_scroll, 0))
                .wrap(Wrap { trim: false }),
            area,
        );
    }

    fn render_handoff_view(&self, f: &mut Frame, area: Rect) {
        let mut lines = Vec::new();
        if let Some(s) = self.selected_session() {
            lines.push(Line::from(vec![
                Span::styled("Source:      ", Style::default().fg(C_DIM)),
                Span::styled(
                    agent_badge_label(&s.agent),
                    Style::default()
                        .fg(agent_color(&s.agent))
                        .add_modifier(Modifier::BOLD),
                ),
                Span::styled(
                    format!("  on {}  ({})", s.host, s.id),
                    Style::default().fg(C_TEXT),
                ),
            ]));

            // Interactive Target Agent Switcher pills
            let mut pills = vec![Span::styled("Target Agent: ", Style::default().fg(C_DIM))];
            for (i, (id, label)) in TARGET_AGENTS.iter().enumerate() {
                if i == self.handoff_target_idx {
                    pills.push(Span::styled(
                        format!(" {label} "),
                        Style::default()
                            .fg(C_BADGE_FG)
                            .bg(agent_color(id))
                            .add_modifier(Modifier::BOLD),
                    ));
                } else {
                    pills.push(Span::styled(
                        format!(" {label} "),
                        Style::default().fg(C_MUTED),
                    ));
                }
                pills.push(Span::raw(" "));
            }
            pills.push(Span::styled("(Tab / ← / →)", Style::default().fg(C_DIM)));
            lines.push(Line::from(pills));

            lines.push(Line::from(vec![
                Span::styled("Target CWD:   ", Style::default().fg(C_DIM)),
                Span::styled(
                    shorten_path(&self.handoff_target_cwd),
                    Style::default().fg(C_CYAN),
                ),
            ]));
            lines.push(Line::from(""));
            lines.push(Line::from(Span::styled(
                "── Environment Compatibility Diff ─────────────────────────────",
                Style::default().fg(C_CYAN),
            )));

            if self.handoff_diff.critical.is_empty()
                && self.handoff_diff.warn.is_empty()
                && self.handoff_diff.info.is_empty()
            {
                lines.push(Line::from(Span::styled(
                    "  ✓ Environments match cleanly — safe to hand off!",
                    Style::default().fg(C_EMERALD).add_modifier(Modifier::BOLD),
                )));
            } else {
                for c in &self.handoff_diff.critical {
                    lines.push(Line::from(vec![
                        Span::styled(
                            "  [CRITICAL] ",
                            Style::default().fg(C_CORAL).add_modifier(Modifier::BOLD),
                        ),
                        Span::styled(c.as_str(), Style::default().fg(C_TEXT)),
                    ]));
                }
                for w in &self.handoff_diff.warn {
                    lines.push(Line::from(vec![
                        Span::styled(
                            "  [WARN]     ",
                            Style::default().fg(C_AMBER).add_modifier(Modifier::BOLD),
                        ),
                        Span::styled(w.as_str(), Style::default().fg(C_TEXT)),
                    ]));
                }
                for i in &self.handoff_diff.info {
                    lines.push(Line::from(vec![
                        Span::styled("  [INFO]     ", Style::default().fg(C_CYAN)),
                        Span::styled(i.as_str(), Style::default().fg(C_MUTED)),
                    ]));
                }
            }

            lines.push(Line::from(""));
            lines.push(Line::from(vec![
                Span::styled(
                    " [Enter] Generate Pack & Launch Interactively ",
                    Style::default()
                        .fg(C_BADGE_FG)
                        .bg(C_EMERALD)
                        .add_modifier(Modifier::BOLD),
                ),
                Span::raw("   "),
                Span::styled(
                    " [c] Export & Copy Pointer Prompt ",
                    Style::default().fg(C_TEXT).bg(C_SEL_BG),
                ),
                Span::raw("   "),
                Span::styled(" [Esc] Back ", Style::default().fg(C_MUTED)),
            ]));
        }

        let block = Block::default()
            .title(Span::styled(
                " Handoff Pre-flight (Cross-Machine & Cross-Agent) ",
                Style::default().fg(C_EMERALD).add_modifier(Modifier::BOLD),
            ))
            .borders(Borders::ALL)
            .border_type(BorderType::Rounded)
            .border_style(Style::default().fg(C_EMERALD));

        f.render_widget(
            Paragraph::new(lines).block(block).wrap(Wrap { trim: true }),
            area,
        );
    }

    fn render_branches_view(&mut self, f: &mut Frame, area: Rect) {
        let header = Row::new(vec![
            Cell::from("LINEAGE TREE"),
            Cell::from("BRANCH"),
            Cell::from("@TURN"),
            Cell::from("TARGET"),
            Cell::from("TURNS"),
            Cell::from("UPDATED"),
        ])
        .style(Style::default().fg(C_CYAN).add_modifier(Modifier::BOLD));

        let total_b = self.branches.len();
        let rows: Vec<Row> = self
            .branches
            .iter()
            .enumerate()
            .map(|(i, b)| {
                let is_last_for_parent = self
                    .branches
                    .get(i + 1)
                    .map(|next| next.parent_id != b.parent_id)
                    .unwrap_or(true);
                let glyph = if is_last_for_parent || i + 1 == total_b {
                    "└─"
                } else {
                    "├─"
                };
                let tree_cell = format!("{} {} {}", b.parent_id, glyph, b.branch_id);
                Row::new(vec![
                    Cell::from(tree_cell).style(Style::default().fg(C_TEXT)),
                    Cell::from(b.name.clone())
                        .style(Style::default().fg(C_EMERALD).add_modifier(Modifier::BOLD)),
                    Cell::from(format!("@{}", b.fork_turn)).style(Style::default().fg(C_AMBER)),
                    Cell::from(agent_badge_label(&b.target_agent)).style(
                        Style::default()
                            .fg(agent_color(&b.target_agent))
                            .add_modifier(Modifier::BOLD),
                    ),
                    Cell::from(b.turn_count.to_string()).style(Style::default().fg(C_CYAN)),
                    Cell::from(compact_time(&b.updated_at)).style(Style::default().fg(C_DIM)),
                ])
            })
            .collect();

        let widths = [
            Constraint::Percentage(44),
            Constraint::Length(16),
            Constraint::Length(7),
            Constraint::Length(10),
            Constraint::Length(7),
            Constraint::Length(12),
        ];
        let table = Table::new(rows, widths)
            .header(header)
            .block(
                Block::default()
                    .title(Span::styled(
                        format!(
                            " Branches & Lineage ({}) · Enter checkout · Esc back ",
                            self.branches.len()
                        ),
                        Style::default().fg(C_CYAN).add_modifier(Modifier::BOLD),
                    ))
                    .borders(Borders::ALL)
                    .border_type(BorderType::Rounded)
                    .border_style(Style::default().fg(C_BORDER)),
            )
            .row_highlight_style(Style::default().bg(C_SEL_BG).add_modifier(Modifier::BOLD))
            .highlight_symbol("▸ ");

        f.render_stateful_widget(table, area, &mut self.branch_state);
    }

    fn render_footer(&self, f: &mut Frame, area: Rect) {
        let cols = Layout::default()
            .direction(Direction::Horizontal)
            .constraints([Constraint::Min(30), Constraint::Length(44)])
            .split(area);

        let crumb = match self.view {
            ViewMode::Sessions => " <context> ",
            ViewMode::Dirs => " <workspaces> ",
            ViewMode::Describe => " <describe> ",
            ViewMode::Handoff => " <handoff> ",
            ViewMode::Branches => " <branches> ",
        };
        let status_color = if self.status_is_err { C_CORAL } else { C_MUTED };
        let mut left = vec![Span::styled(
            crumb,
            Style::default()
                .fg(C_BADGE_FG)
                .bg(C_CYAN)
                .add_modifier(Modifier::BOLD),
        )];
        if self.scope_filter != ScopeFilter::All {
            left.push(Span::styled(
                format!(" scope:{}", self.scope_filter.label()),
                Style::default().fg(C_AMBER),
            ));
        }
        if self.agent_filter_idx != 0 {
            left.push(Span::styled(
                format!(" agent:{}", AGENT_CYCLE[self.agent_filter_idx]),
                Style::default().fg(C_EMERALD),
            ));
        }
        if let Some(ref d) = self.cwd_filter {
            left.push(Span::styled(
                format!(" dir:{}", shorten_path(d)),
                Style::default().fg(C_CYAN),
            ));
        }
        left.push(Span::styled(
            format!("  {}", self.status_msg),
            Style::default().fg(status_color),
        ));

        let right = Line::from(vec![
            Span::styled(
                "↵",
                Style::default().fg(C_CYAN).add_modifier(Modifier::BOLD),
            ),
            Span::styled(" Open  ", Style::default().fg(C_DIM)),
            Span::styled(
                "H",
                Style::default().fg(C_CYAN).add_modifier(Modifier::BOLD),
            ),
            Span::styled(" Handoff  ", Style::default().fg(C_DIM)),
            Span::styled(
                "Ctrl+F",
                Style::default().fg(C_CYAN).add_modifier(Modifier::BOLD),
            ),
            Span::styled(" Search  ", Style::default().fg(C_DIM)),
            Span::styled(
                "Ctrl+K",
                Style::default().fg(C_CYAN).add_modifier(Modifier::BOLD),
            ),
            Span::styled(" Palette", Style::default().fg(C_DIM)),
        ])
        .alignment(ratatui::layout::Alignment::Right);

        f.render_widget(
            Paragraph::new(Line::from(left)).style(Style::default().bg(C_BAR_BG)),
            cols[0],
        );
        f.render_widget(
            Paragraph::new(right).style(Style::default().bg(C_BAR_BG)),
            cols[1],
        );
    }

    fn render_palette_modal(&self, f: &mut Frame, area: Rect) {
        let popup = centered_rect(64, 66, area);
        f.render_widget(Clear, popup);
        let items = self.filtered_palette_actions();
        let mut lines = vec![
            Line::from(vec![
                Span::styled(
                    " ❯ ",
                    Style::default().fg(C_CYAN).add_modifier(Modifier::BOLD),
                ),
                Span::styled(
                    format!("{}█", self.palette_query),
                    Style::default().fg(C_TEXT).add_modifier(Modifier::BOLD),
                ),
            ]),
            Line::from(Span::styled(
                "─".repeat(popup.width.saturating_sub(2) as usize),
                Style::default().fg(C_BORDER),
            )),
        ];
        if items.is_empty() {
            lines.push(Line::from(Span::styled(
                "  No matching commands",
                Style::default().fg(C_DIM),
            )));
        } else {
            for (i, act) in items.iter().enumerate() {
                let selected = i == self.palette_idx;
                let bg = if selected { C_SEL_BG } else { C_BAR_BG };
                let fg = if selected { C_TEXT } else { C_MUTED };
                let prefix = if selected { " ▸ " } else { "   " };
                lines.push(Line::from(vec![
                    Span::styled(prefix, Style::default().fg(C_CYAN).bg(bg)),
                    Span::styled(
                        format!("{:<46}", act.label),
                        Style::default().fg(fg).bg(bg).add_modifier(if selected {
                            Modifier::BOLD
                        } else {
                            Modifier::empty()
                        }),
                    ),
                    Span::styled(
                        format!(" {}", act.shortcut),
                        Style::default().fg(C_CYAN).bg(bg),
                    ),
                ]));
            }
        }
        let block = Block::default()
            .title(Span::styled(
                " Command Palette (↑/↓ select · Enter run · Esc close) ",
                Style::default().fg(C_CYAN).add_modifier(Modifier::BOLD),
            ))
            .borders(Borders::ALL)
            .border_type(BorderType::Rounded)
            .border_style(Style::default().fg(C_CYAN))
            .style(Style::default().bg(C_BAR_BG).fg(C_TEXT));
        f.render_widget(Paragraph::new(lines).block(block), popup);
    }

    fn render_search_overlay(&self, f: &mut Frame, area: Rect) {
        let popup = centered_rect(76, 70, area);
        f.render_widget(Clear, popup);
        let mut lines = vec![
            Line::from(vec![
                Span::styled(
                    " ⌕ ",
                    Style::default().fg(C_CYAN).add_modifier(Modifier::BOLD),
                ),
                Span::styled(
                    format!("{}█", self.search_overlay_query),
                    Style::default().fg(C_TEXT).add_modifier(Modifier::BOLD),
                ),
            ]),
            Line::from(Span::styled(
                "─".repeat(popup.width.saturating_sub(2) as usize),
                Style::default().fg(C_BORDER),
            )),
        ];
        if self.search_overlay_query.trim().is_empty() {
            lines.push(Line::from(Span::styled(
                "  Type to search offline BM25 + semantic index across all agents...",
                Style::default().fg(C_DIM),
            )));
        } else if self.search_overlay_hits.is_empty() {
            lines.push(Line::from(Span::styled(
                "  No matching contexts found",
                Style::default().fg(C_DIM),
            )));
        } else {
            for (i, hit) in self.search_overlay_hits.iter().take(10).enumerate() {
                let selected = i == self.search_overlay_idx;
                let bg = if selected { C_SEL_BG } else { C_BAR_BG };
                let prefix = if selected { " ▸ " } else { "   " };
                lines.push(Line::from(vec![
                    Span::styled(prefix, Style::default().fg(C_CYAN).bg(bg)),
                    Span::styled(
                        format!("[{:.2}] ", hit.score),
                        Style::default().fg(C_AMBER).bg(bg),
                    ),
                    Span::styled(
                        format!("{:<7} ", agent_badge_label(&hit.agent)),
                        Style::default()
                            .fg(agent_color(&hit.agent))
                            .bg(bg)
                            .add_modifier(Modifier::BOLD),
                    ),
                    Span::styled(
                        hit.summary.chars().take(52).collect::<String>(),
                        Style::default()
                            .fg(C_TEXT)
                            .bg(bg)
                            .add_modifier(if selected {
                                Modifier::BOLD
                            } else {
                                Modifier::empty()
                            }),
                    ),
                ]));
                if !hit.snippet.is_empty() {
                    let snip: String = hit.snippet.replace('\n', " ").chars().take(80).collect();
                    lines.push(Line::from(Span::styled(
                        format!("      {snip}"),
                        Style::default().fg(C_MUTED).bg(bg),
                    )));
                }
            }
        }
        let block = Block::default()
            .title(Span::styled(
                " Offline Hybrid Search (BM25 + Semantic · Enter jump · Esc close) ",
                Style::default().fg(C_CYAN).add_modifier(Modifier::BOLD),
            ))
            .borders(Borders::ALL)
            .border_type(BorderType::Rounded)
            .border_style(Style::default().fg(C_CYAN))
            .style(Style::default().bg(C_BAR_BG).fg(C_TEXT));
        f.render_widget(
            Paragraph::new(lines).block(block).wrap(Wrap { trim: true }),
            popup,
        );
    }

    fn render_help_modal(&self, f: &mut Frame, area: Rect) {
        let popup = centered_rect(72, 74, area);
        f.render_widget(Clear, popup);
        let lines = vec![
            Line::from(Span::styled(
                "Navigation & Views",
                Style::default().fg(C_CYAN).add_modifier(Modifier::BOLD),
            )),
            Line::from("  1 / 2 / 3      Context / Branches / Workspaces"),
            Line::from("  Ctrl+K         Command Palette        Ctrl+F     Hybrid Search Overlay"),
            Line::from("  j/k or ↑/↓     Move selection         g / G      Top / Bottom"),
            Line::from("  Enter          Open local / Handoff   H          Cross-Agent Handoff"),
            Line::from("  d              Full Describe view     v          Toggle Split Inspector"),
            Line::from("  b / p          Branches / Workspaces  Esc        Back / Clear filters"),
            Line::from(""),
            Line::from(Span::styled(
                "Filtering & Metadata",
                Style::default().fg(C_CYAN).add_modifier(Modifier::BOLD),
            )),
            Line::from("  /              Live fuzzy filter      t          Cycle Agent filter"),
            Line::from("  r              Rename & #tags         f          Pin favorite ★"),
            Line::from("  S              Toggle Shared (opt-in) c          Copy resume command"),
            Line::from("  R              Reload contexts        q          Quit"),
            Line::from(""),
            Line::from(Span::styled(
                "Command Mode (:)",
                Style::default().fg(C_AMBER).add_modifier(Modifier::BOLD),
            )),
            Line::from("  :search <q>  :branches  :fork <turn> <name>  :pull  :push"),
            Line::from("  :shared  :local  :remote  :all  :dirs  :here  :agent <id>  :q"),
            Line::from(""),
            Line::from(Span::styled(
                "Press Esc or ? to close",
                Style::default().fg(C_DIM),
            )),
        ];
        let block = Block::default()
            .title(Span::styled(
                " agx Keybindings ",
                Style::default().fg(C_CYAN).add_modifier(Modifier::BOLD),
            ))
            .borders(Borders::ALL)
            .border_type(BorderType::Rounded)
            .border_style(Style::default().fg(C_CYAN))
            .style(Style::default().bg(C_BAR_BG).fg(C_TEXT));
        f.render_widget(
            Paragraph::new(lines)
                .block(block)
                .wrap(Wrap { trim: false }),
            popup,
        );
    }
}

pub fn agent_badge_label(agent: &str) -> &'static str {
    match agent {
        "claude-code" => "Claude",
        "codex" => "Codex",
        "cline" => "Cline",
        "kiro" => "Kiro",
        "gemini" => "Gemini",
        "opencode" => "OpenCode",
        "reasonix" => "Reasonix",
        "hermes" => "Hermes",
        "antigravity" => "AGY",
        "cursor" => "Cursor",
        "windsurf" => "Windsurf",
        "aider" => "Aider",
        _ => "Agent",
    }
}

fn agent_color(agent: &str) -> Color {
    match agent {
        "claude-code" => C_CLAUDE,
        "codex" => C_EMERALD,
        "cline" => C_CYAN,
        "kiro" => C_VIOLET,
        "gemini" => C_GEMINI,
        "opencode" => Color::Rgb(56, 189, 248),
        "reasonix" => Color::Rgb(192, 132, 252),
        "hermes" => Color::Rgb(251, 191, 36),
        "antigravity" => Color::Rgb(96, 165, 250),
        _ => C_TEXT,
    }
}

fn compact_time(rfc3339: &str) -> String {
    if rfc3339.is_ascii() && rfc3339.len() >= 16 {
        format!("{} {}", &rfc3339[5..10], &rfc3339[11..16])
    } else {
        rfc3339.chars().take(16).collect()
    }
}

fn centered_rect(percent_x: u16, percent_y: u16, r: Rect) -> Rect {
    let v = Layout::default()
        .direction(Direction::Vertical)
        .constraints([
            Constraint::Percentage((100 - percent_y) / 2),
            Constraint::Percentage(percent_y),
            Constraint::Percentage((100 - percent_y) / 2),
        ])
        .split(r);
    Layout::default()
        .direction(Direction::Horizontal)
        .constraints([
            Constraint::Percentage((100 - percent_x) / 2),
            Constraint::Percentage(percent_x),
            Constraint::Percentage((100 - percent_x) / 2),
        ])
        .split(v[1])[1]
}

struct TerminalGuard;

impl TerminalGuard {
    fn restore() {
        let _ = disable_raw_mode();
        let mut stdout = io::stdout();
        let _ = execute!(stdout, LeaveAlternateScreen, crossterm::cursor::Show);
    }
}

impl Drop for TerminalGuard {
    fn drop(&mut self) {
        Self::restore();
    }
}

/// Run the interactive alternate-screen TUI loop, returning cleanly on Quit or handing off to a child CLI.
pub fn run_tui(initial_filter: String, initial_cwd: Option<String>) -> Result<()> {
    let cfg = load_config();
    let host_id = sanitize_host_id(&cfg.host_name);
    let sessions = discover_all_sessions(&host_id, false, true);
    let mut app = TuiApp::new(cfg, sessions, initial_filter, initial_cwd);

    let prev_hook = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        TerminalGuard::restore();
        prev_hook(info);
    }));

    enable_raw_mode()?;
    let _term_guard = TerminalGuard;
    let mut stdout = io::stdout();
    execute!(stdout, EnterAlternateScreen)?;
    let backend = CrosstermBackend::new(stdout);
    let mut terminal = Terminal::new(backend)?;

    let pending_action: Option<TuiAction> = loop {
        terminal.draw(|f| app.draw(f))?;
        if event::poll(Duration::from_millis(120))? {
            if let Event::Key(key) = event::read()? {
                if let Some(act) = app.handle_key(key) {
                    break Some(act);
                }
            }
        }
    };

    drop(terminal);
    drop(_term_guard);

    if let Some(action) = pending_action {
        match action {
            TuiAction::Quit => {}
            TuiAction::ResumeLocal(session) => {
                resume_local_session(&session)?;
            }
            TuiAction::LaunchHandoff {
                session,
                target_agent,
                target_cwd,
            } => {
                let pack =
                    generate_handoff_pack(&session, &app.host_id, &target_agent, &target_cwd)?;
                launch_handoff_interactive(&pack)?;
            }
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::store::update_store;
    use ratatui::backend::TestBackend;
    use std::fs;
    use std::path::PathBuf;

    #[test]
    fn test_tui_locked_indicator_decisions_lessons_and_commands() {
        let _guard = crate::ENV_TEST_LOCK
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        let old_home = std::env::var("HOME").ok();
        let home = std::env::temp_dir().join(format!(
            "agx_tui_m4_{}_{}",
            std::process::id(),
            Utc::now().timestamp_nanos_opt().unwrap_or(0)
        ));
        let _ = fs::remove_dir_all(&home);
        let cc_dir = home.join(".claude/projects/demo");
        fs::create_dir_all(&cc_dir).unwrap();
        let ws = "/workspace/agx-tui-demo";

        let jsonl = format!(
            "{}\n{}\n",
            serde_json::json!({"type": "user", "cwd": ws, "message": {"role": "user", "content": "Fix WAL lock"}}),
            serde_json::json!({"type": "assistant", "cwd": ws, "message": {"role": "assistant", "content": "Decided to use WAL mode. Root cause was missing busy_timeout."}})
        );
        fs::write(cc_dir.join("cc-tui-1.jsonl"), jsonl).unwrap();
        std::env::set_var("HOME", &home);

        update_store(|st| {
            st.insert(
                "claude-code:cc-tui-1".into(),
                CachedSessionMeta {
                    summary: "WAL lock fix".into(),
                    decisions: vec!["Decided to use WAL mode".into()],
                    lessons: vec!["Root cause was missing busy_timeout".into()],
                    ..Default::default()
                },
            );
        })
        .unwrap();

        let mut sessions = discover_all_sessions("local-host", false, false);
        sessions.push(Session {
            id: "locked-1".into(),
            agent: "codex".into(),
            host: "remote-a".into(),
            is_remote: true,
            shared: true,
            sync_state: SyncState::Remote,
            raw_title: "[LOCKED: E2EE key required or invalid]".into(),
            summary: String::new(),
            tags: vec![],
            favorite: false,
            cwd: String::new(),
            status: "locked".into(),
            model: String::new(),
            updated_at: "2026-12-16T01:00:00Z".into(),
            mtime: 1.0,
            messages_path: None,
            touched_files: vec![],
            used_tools: vec![],
            env_fingerprint: None,
            lineage: None,
        });

        let mut app = TuiApp::new(AgxConfig::default(), sessions, String::new(), None);
        let key = |code: KeyCode| KeyEvent::new(code, KeyModifiers::NONE);

        // 1. [LOCKED] indicator visible in session list
        let mut term = Terminal::new(TestBackend::new(120, 32)).unwrap();
        term.draw(|f| app.draw(f)).unwrap();
        let screen: String = term
            .backend()
            .buffer()
            .content()
            .iter()
            .map(|c| c.symbol())
            .collect();
        assert!(
            screen.contains("[LOCKED]"),
            "expected [LOCKED] in session list: {screen}"
        );

        // 2. Describe view shows distilled Decisions & Lessons for cc-tui-1
        app.table_state.select(Some(0));
        app.handle_key(key(KeyCode::Char('d')));
        assert_eq!(app.view, ViewMode::Describe);
        term.draw(|f| app.draw(f)).unwrap();
        let desc_screen: String = term
            .backend()
            .buffer()
            .content()
            .iter()
            .map(|c| c.symbol())
            .collect();
        assert!(
            desc_screen.contains("Decisions:"),
            "missing Decisions in Describe"
        );
        assert!(desc_screen.contains("Decided to use WAL mode"));
        assert!(
            desc_screen.contains("Lessons:"),
            "missing Lessons in Describe"
        );
        assert!(desc_screen.contains("Root cause was missing busy_timeout"));
        app.handle_key(key(KeyCode::Esc));

        // 3. :fork 2 exp-tui
        app.handle_key(key(KeyCode::Char(':')));
        for ch in "fork 2 exp-tui".chars() {
            app.handle_key(key(KeyCode::Char(ch)));
        }
        app.handle_key(key(KeyCode::Enter));
        assert!(
            app.status_msg.contains("Forked"),
            "status: {}",
            app.status_msg
        );

        // 4. :branches switches to ViewMode::Branches and shows exp-tui
        app.handle_key(key(KeyCode::Char(':')));
        for ch in "branches".chars() {
            app.handle_key(key(KeyCode::Char(ch)));
        }
        app.handle_key(key(KeyCode::Enter));
        assert_eq!(app.view, ViewMode::Branches);
        term.draw(|f| app.draw(f)).unwrap();
        let br_screen: String = term
            .backend()
            .buffer()
            .content()
            .iter()
            .map(|c| c.symbol())
            .collect();
        assert!(br_screen.contains("exp-tui"));
        app.handle_key(key(KeyCode::Esc));
        assert_eq!(app.view, ViewMode::Sessions);

        // 5. :search WAL filters via offline hybrid SearchIndex
        app.handle_key(key(KeyCode::Char(':')));
        for ch in "search WAL".chars() {
            app.handle_key(key(KeyCode::Char(ch)));
        }
        app.handle_key(key(KeyCode::Enter));
        assert_eq!(app.filtered_indices.len(), 1);
        assert_eq!(app.selected_session().unwrap().id, "cc-tui-1");

        // 6. Wide-screen (140x34) horizontal split-pane shows Decisions & Lessons directly in Context Inspector
        let mut wide_term = Terminal::new(TestBackend::new(140, 34)).unwrap();
        wide_term.draw(|f| app.draw(f)).unwrap();
        let wide_screen: String = wide_term
            .backend()
            .buffer()
            .content()
            .iter()
            .map(|c| c.symbol())
            .collect();
        assert!(
            wide_screen.contains("Context Inspector"),
            "missing split Context Inspector"
        );
        assert!(
            wide_screen.contains("Decided to use WAL mode"),
            "missing live Decisions in split pane"
        );
        assert!(
            wide_screen.contains("Root cause was missing busy_timeout"),
            "missing live Lessons in split pane"
        );

        // 7. Ctrl+K Command Palette fuzzy filter -> Branches Lineage Tree
        app.handle_key(KeyEvent::new(KeyCode::Char('k'), KeyModifiers::CONTROL));
        assert!(app.show_palette);
        for ch in "branch".chars() {
            app.handle_key(key(KeyCode::Char(ch)));
        }
        wide_term.draw(|f| app.draw(f)).unwrap();
        let pal_screen: String = wide_term
            .backend()
            .buffer()
            .content()
            .iter()
            .map(|c| c.symbol())
            .collect();
        assert!(pal_screen.contains("Command Palette"));
        app.handle_key(key(KeyCode::Enter));
        assert!(!app.show_palette);
        assert_eq!(app.view, ViewMode::Branches);
        wide_term.draw(|f| app.draw(f)).unwrap();
        let tree_screen: String = wide_term
            .backend()
            .buffer()
            .content()
            .iter()
            .map(|c| c.symbol())
            .collect();
        assert!(
            tree_screen.contains("└─"),
            "expected lineage tree connector in Branches view"
        );

        // 8. Ctrl+F Hybrid Search Overlay -> live hits -> Enter jump
        app.handle_key(KeyEvent::new(KeyCode::Char('f'), KeyModifiers::CONTROL));
        assert!(app.show_search_overlay);
        for ch in "WAL".chars() {
            app.handle_key(key(KeyCode::Char(ch)));
        }
        wide_term.draw(|f| app.draw(f)).unwrap();
        let search_screen: String = wide_term
            .backend()
            .buffer()
            .content()
            .iter()
            .map(|c| c.symbol())
            .collect();
        assert!(search_screen.contains("Offline Hybrid Search"));
        assert!(
            !app.search_overlay_hits.is_empty(),
            "expected hybrid search overlay hit"
        );
        app.handle_key(key(KeyCode::Enter));
        assert!(!app.show_search_overlay);
        assert_eq!(app.view, ViewMode::Sessions);
        assert_eq!(app.selected_session().unwrap().id, "cc-tui-1");

        match old_home {
            Some(h) => std::env::set_var("HOME", h),
            None => std::env::remove_var("HOME"),
        }
        let _ = fs::remove_dir_all(&home);
        let _ = PathBuf::new();
    }
}

use crate::model::{Session, SyncState};
use anyhow::Result;
use crossterm::event::{self, Event, KeyCode};
use crossterm::execute;
use crossterm::terminal::{
    disable_raw_mode, enable_raw_mode, EnterAlternateScreen, LeaveAlternateScreen,
};
use ratatui::backend::CrosstermBackend;
use ratatui::layout::{Constraint, Direction, Layout};
use ratatui::style::{Color, Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::{Block, Borders, Cell, Paragraph, Row, Table, TableState};
use ratatui::Terminal;
use std::io;
use std::time::Duration;

/// Launch the k9s-style Ratatui TUI and return the selected session (if any).
pub fn run_tui(sessions: Vec<Session>, host_name: &str) -> Result<Option<Session>> {
    enable_raw_mode()?;
    let mut stdout = io::stdout();
    execute!(stdout, EnterAlternateScreen)?;
    let backend = CrosstermBackend::new(stdout);
    let mut terminal = Terminal::new(backend)?;

    let mut state = TableState::default();
    if !sessions.is_empty() {
        state.select(Some(0));
    }
    let mut chosen: Option<Session> = None;

    loop {
        terminal.draw(|f| {
            let chunks = Layout::default()
                .direction(Direction::Vertical)
                .constraints([
                    Constraint::Length(4),
                    Constraint::Min(8),
                    Constraint::Length(5),
                    Constraint::Length(1),
                ])
                .split(f.area());

            let header = Paragraph::new(vec![
                Line::from(vec![
                    Span::styled("Context:  ", Style::default().fg(Color::Yellow)),
                    Span::styled(
                        format!("agx ({host_name})"),
                        Style::default().fg(Color::White).add_modifier(Modifier::BOLD),
                    ),
                    Span::styled(
                        "   <enter> Resume/Handoff  <S> Share  <H> Cross-Agent Handoff  <q> Quit",
                        Style::default().fg(Color::Cyan),
                    ),
                ]),
                Line::from(vec![
                    Span::styled("Sessions: ", Style::default().fg(Color::Yellow)),
                    Span::raw(format!("{} discovered across Claude / Codex / Cline / Kiro / Gemini", sessions.len())),
                ]),
            ]);
            f.render_widget(header, chunks[0]);

            let rows: Vec<Row> = sessions
                .iter()
                .map(|s| {
                    let sh = match s.sync_state {
                        SyncState::Shared => "●",
                        SyncState::Dirty => "↑",
                        SyncState::Remote => "↓",
                        SyncState::Local => " ",
                    };
                    let title = if s.summary.is_empty() {
                        s.raw_title.as_str()
                    } else {
                        s.summary.as_str()
                    };
                    Row::new(vec![
                        Cell::from(sh),
                        Cell::from(s.agent.as_str()),
                        Cell::from(s.updated_at.chars().take(16).collect::<String>()),
                        Cell::from(s.cwd.as_str()),
                        Cell::from(title),
                    ])
                })
                .collect();

            let table = Table::new(
                rows,
                [
                    Constraint::Length(2),
                    Constraint::Length(12),
                    Constraint::Length(17),
                    Constraint::Percentage(28),
                    Constraint::Percentage(45),
                ],
            )
            .header(
                Row::new(["SH", "AGENT", "UPDATED", "DIRECTORY (CWD)", "SUMMARY / TITLE"])
                    .style(Style::default().fg(Color::Gray).add_modifier(Modifier::BOLD)),
            )
            .block(
                Block::default()
                    .borders(Borders::ALL)
                    .border_style(Style::default().fg(Color::Cyan))
                    .title(format!(" Sessions[{}] ", sessions.len())),
            )
            .row_highlight_style(
                Style::default()
                    .bg(Color::Blue)
                    .fg(Color::White)
                    .add_modifier(Modifier::BOLD),
            );

            f.render_stateful_widget(table, chunks[1], &mut state);

            let preview_text = state
                .selected()
                .and_then(|i| sessions.get(i))
                .map(|s| format!("ID: {} | Agent: {} | CWD: {}\nSummary: {}", s.id, s.agent, s.cwd, if s.summary.is_empty() { &s.raw_title } else { &s.summary }))
                .unwrap_or_else(|| "No sessions discovered yet.".into());

            let preview = Paragraph::new(preview_text).block(
                Block::default()
                    .borders(Borders::ALL)
                    .border_style(Style::default().fg(Color::Cyan))
                    .title(" Preview "),
            );
            f.render_widget(preview, chunks[2]);

            let footer = Paragraph::new(" [ sessions ]  agx k9s-style TUI · read-only protection ")
                .style(Style::default().bg(Color::DarkGray).fg(Color::White));
            f.render_widget(footer, chunks[3]);
        })?;

        if event::poll(Duration::from_millis(120))? {
            if let Event::Key(key) = event::read()? {
                match key.code {
                    KeyCode::Char('q') | KeyCode::Esc => break,
                    KeyCode::Down | KeyCode::Char('j') => {
                        if !sessions.is_empty() {
                            let next = state.selected().map(|i| (i + 1).min(sessions.len() - 1)).unwrap_or(0);
                            state.select(Some(next));
                        }
                    }
                    KeyCode::Up | KeyCode::Char('k') => {
                        if !sessions.is_empty() {
                            let prev = state.selected().map(|i| i.saturating_sub(1)).unwrap_or(0);
                            state.select(Some(prev));
                        }
                    }
                    KeyCode::Enter => {
                        if let Some(i) = state.selected() {
                            chosen = sessions.get(i).cloned();
                        }
                        break;
                    }
                    _ => {}
                }
            }
        }
    }

    disable_raw_mode()?;
    execute!(terminal.backend_mut(), LeaveAlternateScreen)?;
    terminal.show_cursor()?;
    Ok(chosen)
}

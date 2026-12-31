use std::io;
use std::path::{Path, PathBuf};

use anyhow::{Context, Result};
use crossterm::event::{self, Event, KeyCode};
use crossterm::execute;
use crossterm::terminal::{
    EnterAlternateScreen, LeaveAlternateScreen, disable_raw_mode, enable_raw_mode,
};
use ratatui::backend::CrosstermBackend;
use ratatui::layout::{Constraint, Direction, Layout, Rect};
use ratatui::style::{Modifier, Style};
use ratatui::text::Line;
use ratatui::widgets::{Block, Borders, Paragraph};
use ratatui::{Frame, Terminal};
use tracing_appender::non_blocking::{NonBlocking, WorkerGuard};
use tracing_subscriber::fmt;

pub struct TracingGuard {
    _worker: WorkerGuard,
}

/// Restores terminal state after a panic or normal TUI shutdown.
pub fn restore_terminal() -> io::Result<()> {
    let raw_result = disable_raw_mode();
    let screen_result = execute!(io::stdout(), LeaveAlternateScreen);

    match (raw_result, screen_result) {
        (Ok(()), Ok(())) => Ok(()),
        (Err(error), _) | (_, Err(error)) => Err(error),
    }
}

/// Installs a panic hook that leaves raw/alternate-screen mode before reporting the panic.
pub fn install_panic_hook() {
    let previous = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        let _ = restore_terminal();
        previous(info);
    }));
}

fn log_path() -> Result<PathBuf> {
    if let Some(path) = std::env::var_os("LOCAL_CHAOS_LOG") {
        Ok(PathBuf::from(path))
    } else {
        Ok(std::env::current_dir()
            .context("failed to determine current directory")?
            .join("local-chaos.log"))
    }
}

fn open_log(path: &Path) -> Result<std::fs::File> {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)
            .with_context(|| format!("failed to create log directory {}", parent.display()))?;
    }

    std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(path)
        .with_context(|| format!("failed to open log file {}", path.display()))
}

fn configure_file_tracing(file: std::fs::File) -> Result<TracingGuard> {
    let (writer, worker): (NonBlocking, WorkerGuard) = tracing_appender::non_blocking(file);
    let subscriber = fmt()
        .with_ansi(false)
        .with_target(true)
        .with_writer(writer)
        .finish();

    tracing::subscriber::set_global_default(subscriber)
        .context("failed to install file tracing subscriber")?;
    Ok(TracingGuard { _worker: worker })
}

pub fn init_file_tracing_at(path: &Path) -> Result<TracingGuard> {
    let file = open_log(path)?;
    configure_file_tracing(file)
}

pub fn init_file_tracing() -> Result<TracingGuard> {
    init_file_tracing_at(&log_path()?)
}

pub struct TerminalSession {
    terminal: Terminal<CrosstermBackend<io::Stdout>>,
}

impl TerminalSession {
    pub fn enter() -> Result<Self> {
        enable_raw_mode().context("failed to enable terminal raw mode")?;
        if let Err(error) = execute!(io::stdout(), EnterAlternateScreen) {
            let _ = restore_terminal();
            return Err(error).context("failed to enter terminal alternate screen");
        }

        let backend = CrosstermBackend::new(io::stdout());
        let terminal = match Terminal::new(backend) {
            Ok(terminal) => terminal,
            Err(error) => {
                let _ = restore_terminal();
                return Err(error).context("failed to create the Ratatui terminal");
            }
        };
        Ok(Self { terminal })
    }

    pub fn terminal_mut(&mut self) -> &mut Terminal<CrosstermBackend<io::Stdout>> {
        &mut self.terminal
    }

    pub fn exit(self) -> Result<()> {
        restore_terminal().context("failed to restore terminal")
    }
}

impl Drop for TerminalSession {
    fn drop(&mut self) {
        let _ = restore_terminal();
    }
}

fn pane_layout(area: Rect) -> (Rect, Rect, Rect) {
    let vertical = Layout::default()
        .direction(Direction::Vertical)
        .constraints([Constraint::Min(1), Constraint::Length(3)])
        .split(area);

    let body = Layout::default()
        .direction(Direction::Horizontal)
        .constraints([Constraint::Length(24), Constraint::Min(1)])
        .split(vertical[0]);

    (body[0], body[1], vertical[1])
}

pub fn render(frame: &mut Frame<'_>) {
    let (sidebar, main, footer) = pane_layout(frame.area());

    frame.render_widget(
        Block::default()
            .borders(Borders::ALL)
            .title("Targets")
            .border_style(Style::default().fg(ratatui::style::Color::Cyan)),
        sidebar,
    );

    frame.render_widget(
        Paragraph::new(vec![
            Line::from("Local Chaos Controller"),
            Line::from(""),
            Line::from("Controls and telemetry will appear here."),
        ])
        .block(
            Block::default()
                .borders(Borders::ALL)
                .title("Main")
                .border_style(Style::default().fg(ratatui::style::Color::Green)),
        )
        .style(Style::default().add_modifier(Modifier::BOLD)),
        main,
    );

    frame.render_widget(
        Paragraph::new("No active faults | Esc: quit").block(
            Block::default()
                .borders(Borders::ALL)
                .title("Status")
                .border_style(Style::default().fg(ratatui::style::Color::Yellow)),
        ),
        footer,
    );
}

pub fn run() -> Result<()> {
    let mut session = TerminalSession::enter()?;

    loop {
        session
            .terminal_mut()
            .draw(render)
            .context("failed to draw terminal UI")?;

        if event::poll(std::time::Duration::from_millis(100))
            .context("failed to poll terminal events")?
        {
            match event::read().context("failed to read terminal event")? {
                Event::Key(key) if key.code == KeyCode::Esc => break,
                Event::Key(key) if key.code == KeyCode::Char('q') => break,
                _ => {}
            }
        }
    }

    session.exit()
}

#[cfg(test)]
mod tests {
    use super::*;
    use ratatui::Terminal;
    use ratatui::backend::TestBackend;

    #[test]
    fn three_pane_layout_handles_standard_and_small_sizes() {
        for (width, height) in [(80, 24), (1, 1), (40, 8)] {
            let area = Rect::new(0, 0, width, height);
            let (sidebar, main, footer) = pane_layout(area);
            assert!(sidebar.width <= width);
            assert!(main.width <= width);
            assert!(footer.width <= width);
        }
    }

    #[test]
    fn render_draws_all_three_panes() {
        let backend = TestBackend::new(80, 24);
        let mut terminal = Terminal::new(backend).expect("test terminal");
        terminal.draw(render).expect("render");

        let buffer = terminal.backend().buffer();
        assert!(buffer.content().iter().any(|cell| cell.symbol() == "T"));
    }
}

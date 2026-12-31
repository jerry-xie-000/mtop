mod accel;
mod collect;
mod model;
mod proc;
mod soc;
mod sysfs;
mod ui;
mod util;

use anyhow::{Context, Result};
use clap::Parser;
use collect::Collector;
use crossterm::{
    event::{self, Event, KeyCode, KeyEventKind, KeyModifiers},
    execute,
    terminal::{EnterAlternateScreen, LeaveAlternateScreen, disable_raw_mode, enable_raw_mode},
};
use model::Snapshot;
use ratatui::{Terminal, backend::CrosstermBackend};
use std::io::{self, IsTerminal, Write};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError};
use std::thread;
use std::time::{Duration, Instant};
use ui::{App, Sort};

#[derive(Parser, Debug)]
#[command(
    name = "mtop",
    about = "A btop-style SoC monitor written with Rust and ratatui"
)]
struct Args {
    /// Refresh interval, for example 1s or 500ms
    #[arg(short, long, default_value = "1s")]
    interval: humantime::Duration,
    /// Print one JSON snapshot and exit
    #[arg(long)]
    once: bool,
    /// Render one text dashboard frame at WxH, e.g. 160x40
    #[arg(long)]
    frame: Option<String>,
    /// Colour mode: true, auto, or 256
    #[arg(short = 'C', long, default_value = "true")]
    color: String,
}

fn main() -> Result<()> {
    let args = Args::parse();
    let interval = args.interval.into();
    if interval < Duration::from_millis(100) {
        anyhow::bail!("interval must be at least 100ms");
    }
    ui::set_color_mode(&args.color)?;

    let mut collector = Collector::new();
    collector.sample(false);
    thread::sleep(Duration::from_millis(500).min(interval));
    let snapshot = collector.sample(args.once);

    if let Some(frame) = args.frame {
        let (width, height) = parse_frame_size(&frame)?;
        print!("{}", ui::frame_string(snapshot, width, height, args.once));
        return Ok(());
    }

    if args.once || !io::stdout().is_terminal() {
        let mut out = io::stdout().lock();
        serde_json::to_writer_pretty(&mut out, &snapshot)?;
        writeln!(out)?;
        return Ok(());
    }

    run_dashboard(collector, snapshot, interval)
}

fn parse_frame_size(value: &str) -> Result<(u16, u16)> {
    let (w, h) = value
        .split_once('x')
        .context("frame wants WxH, e.g. 160x40")?;
    let width = w.parse::<u16>()?;
    let height = h.parse::<u16>()?;
    if width < 40 || height < 10 {
        anyhow::bail!("frame must be at least 40x10");
    }
    Ok((width, height))
}

fn run_dashboard(mut collector: Collector, snapshot: Snapshot, interval: Duration) -> Result<()> {
    enable_raw_mode().context("failed to enable terminal raw mode")?;
    let mut stdout = io::stdout();
    execute!(stdout, EnterAlternateScreen)?;
    let backend = CrosstermBackend::new(stdout);
    let mut terminal = Terminal::new(backend)?;
    terminal.hide_cursor()?;

    let event_rx: Receiver<Event> = {
        let (tx, rx) = mpsc::channel();
        thread::spawn(move || {
            while let Ok(event) = event::read() {
                if tx.send(event).is_err() {
                    break;
                }
            }
        });
        rx
    };

    let mut app = App::new(snapshot);
    let mut next_sample = Instant::now() + interval;
    let mut result: Result<()> = Ok(());

    loop {
        terminal
            .draw(|f| ui::draw(f, &mut app))
            .context("terminal draw failed")?;
        let timeout = next_sample.saturating_duration_since(Instant::now());
        match event_rx.recv_timeout(timeout) {
            Ok(Event::Key(key)) if key.kind == KeyEventKind::Press => {
                if key.modifiers.contains(KeyModifiers::CONTROL)
                    && matches!(key.code, KeyCode::Char('c') | KeyCode::Char('q'))
                {
                    break;
                }
                match key.code {
                    KeyCode::Char('q') | KeyCode::Esc => break,
                    KeyCode::Char('t') => {
                        app.show_threads = !app.show_threads;
                        app.selected = 0;
                        app.offset = 0;
                        app.scroll_x = 0;
                        app.status = if app.show_threads {
                            "Thread mode"
                        } else {
                            "Process mode"
                        }
                        .into();
                        app.set_snapshot(collector.sample(app.show_threads));
                        next_sample = Instant::now() + interval;
                    }
                    KeyCode::Char('y') => {
                        app.two_columns = !app.two_columns;
                        app.offset = 0;
                        app.status = if app.two_columns {
                            "Two-column process table"
                        } else {
                            "Single-column process table"
                        }
                        .into();
                    }
                    KeyCode::Char('s') => {
                        app.sort = match app.sort {
                            Sort::Cpu => Sort::Mem,
                            Sort::Mem => Sort::Io,
                            Sort::Io => Sort::Cpu,
                        };
                        app.status = format!("Sorted by {}", ui::SORTS[app.sort as usize]);
                    }
                    KeyCode::Char('c') => {
                        app.sort = Sort::Cpu;
                        app.status = "Sorted by CPU".into();
                    }
                    KeyCode::Char('m') => {
                        app.sort = Sort::Mem;
                        app.status = "Sorted by MEM".into();
                    }
                    KeyCode::Char('i') => {
                        app.sort = Sort::Io;
                        app.status = "Sorted by I/O".into();
                    }
                    KeyCode::Up | KeyCode::Char('k') => {
                        app.selected = app.selected.saturating_sub(1)
                    }
                    KeyCode::Down | KeyCode::Char('j') => {
                        app.selected = app.selected.saturating_add(1)
                    }
                    KeyCode::PageUp => app.selected = app.selected.saturating_sub(10),
                    KeyCode::PageDown => app.selected = app.selected.saturating_add(10),
                    KeyCode::Home => app.selected = 0,
                    KeyCode::End => app.selected = usize::MAX,
                    KeyCode::Left => app.scroll_x = app.scroll_x.saturating_sub(10),
                    KeyCode::Right => app.scroll_x = (app.scroll_x + 10).min(app.max_scroll),
                    _ => {}
                }
            }
            Ok(Event::Resize(_, _)) => {}
            Ok(_) => {}
            Err(RecvTimeoutError::Timeout) => {
                app.set_snapshot(collector.sample(app.show_threads));
                app.status.clear();
                next_sample = Instant::now() + interval;
            }
            Err(RecvTimeoutError::Disconnected) => {
                result = Err(anyhow::anyhow!("terminal event thread stopped"));
                break;
            }
        }
    }

    restore_terminal(&mut terminal)?;
    result
}

fn restore_terminal(terminal: &mut Terminal<CrosstermBackend<io::Stdout>>) -> Result<()> {
    let mut stdout = io::stdout();
    execute!(stdout, LeaveAlternateScreen)?;
    disable_raw_mode()?;
    terminal.show_cursor()?;
    Ok(())
}

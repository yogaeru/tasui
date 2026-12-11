mod app;
mod config;
mod input;
mod metrics;
mod theme;
mod ui;

use std::env;
use std::fs;
use std::io::{self, Stdout};
use std::path::PathBuf;
use std::sync::mpsc;
use std::time::Duration;

use crossterm::event::{self, DisableMouseCapture, EnableMouseCapture, Event};
use crossterm::execute;
use crossterm::terminal::{
    EnterAlternateScreen, LeaveAlternateScreen, disable_raw_mode, enable_raw_mode,
};
use ratatui::Terminal;
use ratatui::backend::CrosstermBackend;

use crate::app::{ActiveTab, App};
use crate::config::Config;
use crate::metrics::{CollectorCommand, spawn_collector};
use crate::theme::Theme;

enum CliAction {
    Run {
        interval_ms: Option<u64>,
        tab: Option<ActiveTab>,
        theme_spec: Option<String>,
        config_path: Option<PathBuf>,
    },
    InitTheme(Option<PathBuf>),
    InitConfig(Option<PathBuf>),
    ListThemes,
    Help,
    Version,
}

struct TerminalGuard {
    terminal: Terminal<CrosstermBackend<Stdout>>,
}

impl TerminalGuard {
    fn init() -> io::Result<Self> {
        enable_raw_mode()?;
        let mut stdout = io::stdout();
        execute!(stdout, EnterAlternateScreen, EnableMouseCapture)?;
        let backend = CrosstermBackend::new(stdout);
        let terminal = Terminal::new(backend)?;
        Ok(Self { terminal })
    }
}

impl Drop for TerminalGuard {
    fn drop(&mut self) {
        let _ = disable_raw_mode();
        let _ = execute!(
            self.terminal.backend_mut(),
            LeaveAlternateScreen,
            DisableMouseCapture
        );
        let _ = self.terminal.show_cursor();
    }
}

fn parse_cli_args() -> Result<CliAction, String> {
    let mut args = env::args().skip(1);
    let mut interval_ms: Option<u64> = None;
    let mut tab: Option<ActiveTab> = None;
    let mut theme_spec: Option<String> = None;
    let mut config_path: Option<PathBuf> = None;

    while let Some(arg) = args.next() {
        match arg.as_str() {
            "-h" | "--help" => return Ok(CliAction::Help),
            "-V" | "--version" => return Ok(CliAction::Version),
            "--list-themes" => return Ok(CliAction::ListThemes),
            "--init-theme" => {
                let next = args.next().map(PathBuf::from);
                return Ok(CliAction::InitTheme(next));
            }
            "--init-config" => {
                let next = args.next().map(PathBuf::from);
                return Ok(CliAction::InitConfig(next));
            }
            "--config" | "-c" => {
                let p = args
                    .next()
                    .ok_or_else(|| "'--config' requires a <path> argument".to_string())?;
                config_path = Some(PathBuf::from(p));
            }
            "--interval" | "-i" => {
                let raw = args
                    .next()
                    .ok_or_else(|| "'--interval' requires milliseconds (e.g. 1000)".to_string())?;
                let ms = raw
                    .parse::<u64>()
                    .map_err(|_| format!("invalid interval '{raw}'"))?;
                interval_ms = Some(ms.clamp(250, 10_000));
            }
            "--tab" | "-t" => {
                let raw = args
                    .next()
                    .ok_or_else(|| "'--tab' requires 'perf' or 'apps'".to_string())?;
                let parsed = match raw.to_ascii_lowercase().as_str() {
                    "perf" | "performance" | "1" => ActiveTab::Performance,
                    "apps" | "processes" | "2" => ActiveTab::Apps,
                    _ => return Err(format!("unknown tab '{raw}', expected 'perf' or 'apps'")),
                };
                tab = Some(parsed);
            }
            "--theme" => {
                let p = args
                    .next()
                    .ok_or_else(|| "'--theme' requires a <preset|path> argument".to_string())?;
                theme_spec = Some(p);
            }
            other => return Err(format!("unknown argument '{other}' (try --help)")),
        }
    }

    Ok(CliAction::Run {
        interval_ms,
        tab,
        theme_spec,
        config_path,
    })
}

fn print_help() {
    println!(
        "\
tasui {} — Lightweight Linux system monitor TUI (Task Manager / Mission Center style)

USAGE:
  tasui [OPTIONS]

OPTIONS:
  -i, --interval <MS>       Sampling interval in ms (250..10000, default: 1000)
  -t, --tab <perf|apps>     Initial tab (default: perf)
  -c, --config <PATH>       Path to config.toml (borders, widths, icons)
      --theme <PRESET|PATH> Built-in preset name or path to theme.toml
      --list-themes         List built-in theme presets and exit
      --init-config [PATH]  Write commented config.toml template and exit
      --init-theme [PATH]   Write simplified 11-token theme.toml template and exit
  -h, --help                Show this help message
  -V, --version             Show version

THEME & SIDEBAR CONTROLS:
  Press 'c' for interactive Theme Picker, 'R' to reload config.toml & theme.toml,
  '['/']' or '{{'/'}}' (or mouse drag) to resize sidebars, and '0' to reset widths.
",
        env!("CARGO_PKG_VERSION")
    );
}

fn run_init_config(custom_path: Option<PathBuf>) -> Result<(), String> {
    let target = custom_path
        .or_else(Config::default_path)
        .ok_or_else(|| "cannot determine $XDG_CONFIG_HOME or $HOME".to_string())?;

    if let Some(parent) = target.parent() {
        fs::create_dir_all(parent)
            .map_err(|e| format!("failed to create '{}': {e}", parent.display()))?;
    }
    fs::write(&target, Config::default_toml_template())
        .map_err(|e| format!("failed to write '{}': {e}", target.display()))?;
    println!("Wrote config template to {}", target.display());
    Ok(())
}

fn run_init_theme(custom_path: Option<PathBuf>) -> Result<(), String> {
    let target = custom_path
        .or_else(Theme::default_init_path)
        .ok_or_else(|| "cannot determine $XDG_CONFIG_HOME or $HOME".to_string())?;

    if let Some(parent) = target.parent() {
        fs::create_dir_all(parent)
            .map_err(|e| format!("failed to create '{}': {e}", parent.display()))?;
    }
    fs::write(&target, Theme::default_toml_template())
        .map_err(|e| format!("failed to write '{}': {e}", target.display()))?;
    println!("Wrote Material You theme template to {}", target.display());
    Ok(())
}

fn main() {
    let action = match parse_cli_args() {
        Ok(a) => a,
        Err(err) => {
            eprintln!("Error: {err}");
            std::process::exit(2);
        }
    };

    match action {
        CliAction::Help => {
            print_help();
        }
        CliAction::Version => {
            println!("tasui {}", env!("CARGO_PKG_VERSION"));
        }
        CliAction::InitTheme(path) => {
            if let Err(err) = run_init_theme(path) {
                eprintln!("Error: {err}");
                std::process::exit(1);
            }
        }
        CliAction::InitConfig(path) => {
            if let Err(err) = run_init_config(path) {
                eprintln!("Error: {err}");
                std::process::exit(1);
            }
        }
        CliAction::ListThemes => {
            println!("Available built-in theme presets:");
            for name in Theme::preset_names() {
                println!("  - {name}");
            }
        }
        CliAction::Run {
            interval_ms,
            tab,
            theme_spec,
            config_path,
        } => {
            if let Err(err) = run_tui(interval_ms, tab, theme_spec, config_path) {
                eprintln!("Fatal error: {err}");
                std::process::exit(1);
            }
        }
    }
}

fn install_panic_hook() {
    let orig = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        let _ = disable_raw_mode();
        let _ = execute!(io::stdout(), LeaveAlternateScreen, DisableMouseCapture);
        orig(info);
    }));
}

fn run_tui(
    cli_interval_ms: Option<u64>,
    cli_tab: Option<ActiveTab>,
    cli_theme: Option<String>,
    explicit_config_path: Option<PathBuf>,
) -> io::Result<()> {
    install_panic_hook();

    let (config, config_path, config_warn) = Config::load_or_default(explicit_config_path.as_deref());
    let interval_ms = cli_interval_ms.unwrap_or(config.interval_ms);
    let initial_tab = cli_tab.unwrap_or_else(|| {
        if config.default_tab.eq_ignore_ascii_case("apps") {
            ActiveTab::Apps
        } else {
            ActiveTab::Performance
        }
    });

    let effective_theme_spec = cli_theme.clone().or_else(|| Some(config.theme.clone()));
    let (theme, theme_warn) = Theme::resolve(
        effective_theme_spec.as_deref(),
        config.transparent_background,
    );

    let (snap_tx, snap_rx) = mpsc::channel();
    let (cmd_tx, collector_handle) = spawn_collector(
        Duration::from_millis(interval_ms),
        initial_tab == ActiveTab::Apps,
        config.process_memory_mode,
        snap_tx,
    );

    let mut guard = TerminalGuard::init()?;
    let mut app = App::new(
        config,
        config_path,
        theme,
        cli_theme,
        initial_tab,
        interval_ms,
        Some(cmd_tx.clone()),
    );
    if let Some(warn) = config_warn.or(theme_warn) {
        app.set_toast(warn, true);
    }

    while !app.should_quit {
        let mut latest_snap = None;
        while let Ok(s) = snap_rx.try_recv() {
            latest_snap = Some(s);
        }
        if let Some(s) = latest_snap {
            app.apply_snapshot(s);
        }

        // Expire toast notifications
        app.expire_toast();

        // 5. Render UI
        guard.terminal.draw(|f| ui::render(f, &mut app))?;

        // 6. Poll input events
        if event::poll(Duration::from_millis(33))? {
            match event::read()? {
                Event::Key(key) if key.kind == crossterm::event::KeyEventKind::Press => {
                    input::handle_key(&mut app, key);
                }
                Event::Mouse(mouse) => {
                    input::handle_mouse(&mut app, mouse);
                }
                _ => {}
            }
        }
    }

    let _ = cmd_tx.send(CollectorCommand::Shutdown);
    drop(guard);
    let _ = collector_handle.join();
    Ok(())
}

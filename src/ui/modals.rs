use ratatui::Frame;
use ratatui::layout::{Constraint, Direction, Layout, Rect};
use ratatui::style::{Color, Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::{Block, Clear, Paragraph, Wrap};

use crate::app::{App, ModalState, SIGNAL_CHOICES};
use crate::theme::Theme;
use crate::ui::format::{format_bytes, format_pct, format_rate_bytes, truncate_ellipsis};

pub fn render(f: &mut Frame, app: &App, area: Rect) {
    match &app.modal {
        ModalState::None => {}
        ModalState::ConfirmKill {
            target_name,
            pids,
            signal_name,
            ..
        } => {
            let popup = centered_rect(58, 10, area);
            render_confirm_kill(f, app, target_name, pids.len(), signal_name, popup);
        }
        ModalState::SignalPicker {
            target_name,
            pids,
            selected,
        } => {
            let popup = centered_rect(58, 14, area);
            render_signal_picker(f, app, target_name, pids.len(), *selected, popup);
        }
        ModalState::ProcessDetails { details, scroll } => {
            let max_w = ((area.width as u32 * 92) / 100).clamp(60, 108) as u16;
            let max_h = ((area.height as u32 * 86) / 100).clamp(18, 34) as u16;
            let popup = centered_rect(max_w, max_h, area);
            render_process_details(f, app, details, *scroll, popup);
        }
        ModalState::Help { scroll } => {
            let max_w = ((area.width as u32 * 92) / 100).clamp(64, 116) as u16;
            let max_h = ((area.height as u32 * 88) / 100).clamp(18, 34) as u16;
            let popup = centered_rect(max_w, max_h, area);
            render_help(f, app, *scroll, popup);
        }
        ModalState::ThemePicker {
            items, selected, ..
        } => {
            let popup = centered_rect(60, 19, area);
            render_theme_picker(f, app, items, *selected, popup);
        }
    }
}

fn render_confirm_kill(
    f: &mut Frame,
    app: &App,
    target_name: &str,
    pid_count: usize,
    signal_name: &str,
    area: Rect,
) {
    let t = &app.theme;
    let icons = app.icons();
    f.render_widget(Clear, area);

    let block = app
        .config
        .border_style
        .apply_to_block(Block::default().title(Span::styled(
            format!(" {} Confirm {signal_name} ", icons.warn),
            Style::default().fg(t.error).add_modifier(Modifier::BOLD),
        )))
        .border_style(Style::default().fg(t.error))
        .style(Style::default().bg(t.surface));
    let inner = block.inner(area);
    f.render_widget(block, area);

    let lines = vec![
        Line::from(""),
        Line::from(vec![
            Span::styled("Target: ", Style::default().fg(t.muted)),
            Span::styled(
                target_name.to_string(),
                Style::default().fg(t.text).add_modifier(Modifier::BOLD),
            ),
        ]),
        Line::from(vec![
            Span::styled("Scope:  ", Style::default().fg(t.muted)),
            Span::styled(
                format!(
                    "{pid_count} PID{}",
                    if pid_count == 1 { "" } else { "s" }
                ),
                Style::default().fg(t.text),
            ),
        ]),
        Line::from(""),
        Line::from(vec![
            Span::styled(
                " [y / Enter] Confirm ",
                Style::default()
                    .fg(t.on_error_container)
                    .bg(t.error_container)
                    .add_modifier(Modifier::BOLD),
            ),
            Span::raw("   "),
            Span::styled(
                " [n / Esc] Cancel ",
                Style::default().fg(t.text).bg(t.surface_high),
            ),
        ]),
    ];

    f.render_widget(
        Paragraph::new(lines)
            .alignment(ratatui::layout::Alignment::Center)
            .style(Style::default().bg(t.surface)),
        inner,
    );
}

fn render_signal_picker(
    f: &mut Frame,
    app: &App,
    target_name: &str,
    pid_count: usize,
    selected: usize,
    area: Rect,
) {
    let t = &app.theme;
    let icons = app.icons();
    f.render_widget(Clear, area);

    let block = app
        .config
        .border_style
        .apply_to_block(Block::default().title(Span::styled(
            format!(" {} Send Signal (btop-style) ", icons.signal),
            Style::default().fg(t.tertiary).add_modifier(Modifier::BOLD),
        )))
        .border_style(Style::default().fg(t.tertiary))
        .style(Style::default().bg(t.surface));
    let inner = block.inner(area);
    f.render_widget(block, area);

    let mut lines = vec![
        Line::from(vec![
            Span::styled(" Target: ", Style::default().fg(t.muted)),
            Span::styled(
                format!(
                    "{target_name} ({pid_count} PID{})",
                    if pid_count == 1 { "" } else { "s" }
                ),
                Style::default().fg(t.text).add_modifier(Modifier::BOLD),
            ),
        ]),
        Line::from(""),
    ];

    for (idx, (sig_label, _, desc)) in SIGNAL_CHOICES.iter().enumerate() {
        let is_sel = idx == selected;
        let style = if is_sel {
            Style::default()
                .fg(t.on_primary_container)
                .bg(t.primary_container)
                .add_modifier(Modifier::BOLD)
        } else {
            Style::default().fg(t.text).bg(t.surface)
        };
        lines.push(Line::from(Span::styled(
            format!("  [{}] {:<14}  {desc}", idx + 1, sig_label),
            style,
        )));
    }

    lines.push(Line::from(""));
    lines.push(Line::from(Span::styled(
        "  j/k: Select  Enter / 1-6: Send  Esc: Cancel",
        Style::default().fg(t.muted),
    )));

    f.render_widget(
        Paragraph::new(lines).style(Style::default().bg(t.surface)),
        inner,
    );
}

fn render_process_details(
    f: &mut Frame,
    app: &App,
    d: &crate::metrics::process::ProcessDetails,
    scroll: u16,
    area: Rect,
) {
    let t = &app.theme;
    let icons = app.icons();
    f.render_widget(Clear, area);

    let block = app
        .config
        .border_style
        .apply_to_block(Block::default().title(Span::styled(
            format!(" {} Details: {} (PID {}) ", icons.details, d.name, d.pid),
            Style::default().fg(t.primary).add_modifier(Modifier::BOLD),
        )))
        .border_style(Style::default().fg(t.primary))
        .style(Style::default().bg(t.surface));
    let inner = block.inner(area);
    f.render_widget(block, area);

    let padded = Rect {
        x: inner.x.saturating_add(1),
        y: inner.y,
        width: inner.width.saturating_sub(2),
        height: inner.height,
    };

    if padded.height < 8 || padded.width < 24 {
        return;
    }

    let chunks = Layout::default()
        .direction(Direction::Vertical)
        .constraints([
            Constraint::Length(5), // Pinned 2-col summary + divider
            Constraint::Min(4),    // Scrollable paths / cgroup / cmdline
            Constraint::Length(2), // Pinned bottom action bar
        ])
        .split(padded);

    // 1. Pinned 2-column summary
    let io_total = match (d.total_io_read, d.total_io_write) {
        (Some(r), Some(w)) => format!("R {} / W {}", format_bytes(r), format_bytes(w)),
        _ => "N/A".to_string(),
    };

    let cols = Layout::default()
        .direction(Direction::Horizontal)
        .constraints([Constraint::Percentage(50), Constraint::Percentage(50)])
        .split(Rect {
            x: chunks[0].x,
            y: chunks[0].y,
            width: chunks[0].width,
            height: 4,
        });

    let left_summary = vec![
        summary_kv("User / PPID", &format!("{} / {}", d.user, d.ppid), t.muted, t.text),
        summary_kv("State / Thr", &format!("{} / {}", d.state, d.threads), t.muted, t.text),
        summary_kv(
            "Open FDs",
            &d.fd_count.map(|c| c.to_string()).unwrap_or_else(|| "N/A".into()),
            t.muted,
            t.text,
        ),
        summary_kv(
            "Total I/O",
            &io_total,
            t.muted,
            t.disk,
        ),
    ];
    let right_summary = vec![
        summary_kv("CPU", &format_pct(d.cpu_pct), t.muted, t.cpu),
        summary_kv(
            "Mem / Swap",
            &format!("{} / {}", format_bytes(d.memory_bytes), format_bytes(d.swap_bytes)),
            t.muted,
            t.memory,
        ),
        summary_kv(
            "Drive Rate",
            &format_rate_bytes(d.drive_bytes_per_sec),
            t.muted,
            t.disk,
        ),
        summary_kv(
            "GPU / VRAM",
            &format!("{} / {}", format_pct(d.gpu_pct), format_bytes(d.gpu_mem_bytes)),
            t.muted,
            t.gpu,
        ),
    ];

    f.render_widget(
        Paragraph::new(left_summary).style(Style::default().bg(t.surface)),
        cols[0],
    );
    f.render_widget(
        Paragraph::new(right_summary).style(Style::default().bg(t.surface)),
        cols[1],
    );

    f.render_widget(
        Paragraph::new(Line::from(Span::styled(
            "─".repeat(chunks[0].width as usize),
            Style::default().fg(t.grid),
        )))
        .style(Style::default().bg(t.surface)),
        Rect {
            x: chunks[0].x,
            y: chunks[0].y + 4,
            width: chunks[0].width,
            height: 1,
        },
    );

    // 2. Scrollable paths & command line with clean vertical headings
    let mut body_lines = Vec::new();
    push_section_block(&mut body_lines, "Executable", &d.exe_path, t.primary, t.text);
    push_section_block(&mut body_lines, "Working Directory", &d.cwd_path, t.primary, t.text);
    push_section_block(&mut body_lines, "Cgroup", &d.cgroup, t.primary, t.muted);
    push_section_block(&mut body_lines, "Command Line", &d.cmdline, t.primary, t.text);

    f.render_widget(
        Paragraph::new(body_lines)
            .wrap(Wrap { trim: false })
            .scroll((scroll, 0))
            .style(Style::default().bg(t.surface)),
        chunks[1],
    );

    // 3. Pinned footer actions
    let footer_lines = vec![
        Line::from(Span::styled(
            "─".repeat(chunks[2].width as usize),
            Style::default().fg(t.grid),
        )),
        Line::from(vec![
            Span::styled(format!("{} [t] Stop   ", icons.stop), Style::default().fg(t.text)),
            Span::styled(
                format!("{} [K] Force   ", icons.kill),
                Style::default().fg(t.error),
            ),
            Span::styled(
                format!("{} [s] Signal   ", icons.signal),
                Style::default().fg(t.tertiary),
            ),
            Span::styled("[j/k] Scroll   [Esc] Close", Style::default().fg(t.muted)),
        ]),
    ];
    f.render_widget(
        Paragraph::new(footer_lines).style(Style::default().bg(t.surface)),
        chunks[2],
    );
}

fn render_help(f: &mut Frame, app: &App, scroll: u16, area: Rect) {
    let t = &app.theme;
    let icons = app.icons();
    f.render_widget(Clear, area);

    let block = app
        .config
        .border_style
        .apply_to_block(Block::default().title(Span::styled(
            format!(" {} monitoringtui — Keybindings & Shortcuts ", icons.help),
            Style::default().fg(t.primary).add_modifier(Modifier::BOLD),
        )))
        .border_style(Style::default().fg(t.primary))
        .style(Style::default().bg(t.surface));
    let inner = block.inner(area);
    f.render_widget(block, area);

    let padded = Rect {
        x: inner.x.saturating_add(1),
        y: inner.y,
        width: inner.width.saturating_sub(2),
        height: inner.height,
    };
    if padded.height < 6 || padded.width < 24 {
        return;
    }

    let chunks = Layout::default()
        .direction(Direction::Vertical)
        .constraints([Constraint::Min(4), Constraint::Length(3)])
        .split(padded);

    let nav_items: &[(&str, &str)] = &[
        ("1 / 2 / Tab", "Switch Performance / Apps tab"),
        ("gt / gT", "Next / previous tab (Vim)"),
        ("j / k / ↑ / ↓", "Move selection down / up"),
        ("h / l / ← / →", "Collapse/Expand or focus sidebar"),
        ("gg / G", "Jump to top / bottom"),
        ("Ctrl+d / Ctrl+u", "Scroll half-page down / up"),
        ("zo / zc / za", "Open / close / toggle fold"),
        ("zM / zR", "Collapse all / expand all"),
    ];

    let apps_items: &[(&str, &str)] = &[
        ("/  then  n / N", "Filter list / next & prev match"),
        ("T", "Toggle Tree View <-> Flat View"),
        ("o / < / > / r", "Cycle sort column / reverse sort"),
        ("t", "Stop App or Process (SIGTERM)"),
        ("K / X", "Force Stop (SIGKILL)"),
        ("s", "Open btop-style Signal Picker"),
        ("Enter / i", "Open Process Details modal"),
        ("Esc", "Clear active search filter"),
    ];

    let perf_items: &[(&str, &str)] = &[
        ("b", "Toggle left Devices sidebar"),
        ("[ / ]", "Shrink / widen left sidebar"),
        ("{ / }", "Shrink / widen right sidebar"),
        ("0", "Reset sidebar widths to config"),
        ("v", "Toggle CPU Overall / Per-Core Grid"),
        ("p / + / -", "Pause / faster / slower sampling"),
    ];

    let theme_items: &[(&str, &str)] = &[
        ("c", "Open interactive Theme Picker"),
        ("R (Shift+R)", "Reload config.toml & theme.toml"),
        ("? / q / Ctrl+c", "Help / Quit application"),
    ];

    if chunks[0].width >= 88 {
        let cols = Layout::default()
            .direction(Direction::Horizontal)
            .constraints([Constraint::Percentage(50), Constraint::Percentage(50)])
            .split(chunks[0]);

        let mut left = Vec::new();
        push_help_section(
            &mut left,
            &format!("{} Navigation (Vim)", icons.help),
            nav_items,
            17,
            t.primary,
            t.surface_high,
            t.text,
        );
        left.push(Line::from(""));
        push_help_section(
            &mut left,
            &format!("{} Performance & Sampling", icons.perf),
            perf_items,
            17,
            t.secondary,
            t.surface_high,
            t.text,
        );

        let mut right = Vec::new();
        push_help_section(
            &mut right,
            &format!("{} Apps & Process Control", icons.apps),
            apps_items,
            17,
            t.tertiary,
            t.surface_high,
            t.text,
        );
        right.push(Line::from(""));
        push_help_section(
            &mut right,
            &format!("{} Theme & General", icons.theme),
            theme_items,
            17,
            t.warning,
            t.surface_high,
            t.text,
        );

        f.render_widget(
            Paragraph::new(left)
                .scroll((scroll, 0))
                .style(Style::default().bg(t.surface)),
            cols[0],
        );
        f.render_widget(
            Paragraph::new(right)
                .scroll((scroll, 0))
                .style(Style::default().bg(t.surface)),
            cols[1],
        );
    } else {
        let mut all = Vec::new();
        push_help_section(
            &mut all,
            &format!("{} Navigation (Vim)", icons.help),
            nav_items,
            17,
            t.primary,
            t.surface_high,
            t.text,
        );
        all.push(Line::from(""));
        push_help_section(
            &mut all,
            &format!("{} Apps & Process Control", icons.apps),
            apps_items,
            17,
            t.tertiary,
            t.surface_high,
            t.text,
        );
        all.push(Line::from(""));
        push_help_section(
            &mut all,
            &format!("{} Performance & Sampling", icons.perf),
            perf_items,
            17,
            t.secondary,
            t.surface_high,
            t.text,
        );
        all.push(Line::from(""));
        push_help_section(
            &mut all,
            &format!("{} Theme & General", icons.theme),
            theme_items,
            17,
            t.warning,
            t.surface_high,
            t.text,
        );
        f.render_widget(
            Paragraph::new(all)
                .scroll((scroll, 0))
                .style(Style::default().bg(t.surface)),
            chunks[0],
        );
    }

    let cfg_lbl = app
        .config_path
        .as_ref()
        .map(|p| p.display().to_string())
        .unwrap_or_else(|| "built-in defaults".to_string());
    let footer_lines = vec![
        Line::from(Span::styled(
            "─".repeat(chunks[1].width as usize),
            Style::default().fg(t.grid),
        )),
        Line::from(vec![
            Span::styled(format!("{} Theme: ", icons.theme), Style::default().fg(t.muted)),
            Span::styled(app.theme.source_label.clone(), Style::default().fg(t.primary)),
            Span::styled("   Config: ", Style::default().fg(t.muted)),
            Span::styled(
                truncate_ellipsis(&cfg_lbl, chunks[1].width.saturating_sub(40) as usize),
                Style::default().fg(t.text),
            ),
        ]),
        Line::from(Span::styled(
            "Press 'R' anytime to reload config.toml & theme.toml from disk (or drag sidebar borders with mouse).",
            Style::default().fg(t.muted),
        )),
    ];
    f.render_widget(
        Paragraph::new(footer_lines).style(Style::default().bg(t.surface)),
        chunks[1],
    );
}

fn render_theme_picker(
    f: &mut Frame,
    app: &App,
    items: &[String],
    selected: usize,
    area: Rect,
) {
    let t = &app.theme;
    let icons = app.icons();
    f.render_widget(Clear, area);

    let block = app
        .config
        .border_style
        .apply_to_block(Block::default().title(Span::styled(
            format!(" {} Theme Presets (Live Preview) ", icons.theme),
            Style::default().fg(t.primary).add_modifier(Modifier::BOLD),
        )))
        .border_style(Style::default().fg(t.primary))
        .style(Style::default().bg(t.surface));
    let inner = block.inner(area);
    f.render_widget(block, area);

    let padded = Rect {
        x: inner.x.saturating_add(1),
        y: inner.y,
        width: inner.width.saturating_sub(2),
        height: inner.height,
    };
    if padded.height < 5 {
        return;
    }

    let chunks = Layout::default()
        .direction(Direction::Vertical)
        .constraints([Constraint::Min(3), Constraint::Length(2)])
        .split(padded);

    let max_vis = chunks[0].height as usize;
    let start = if selected >= max_vis {
        selected + 1 - max_vis
    } else {
        0
    };
    let end = (start + max_vis).min(items.len());

    let mut lines = Vec::new();
    for (idx, item) in items.iter().enumerate().take(end).skip(start) {
        let is_sel = idx == selected;
        let resolved = Theme::from_preset(item).unwrap_or_else(|| t.clone());
        let row_bg = if is_sel { t.primary_container } else { t.surface };
        let row_fg = if is_sel { t.on_primary_container } else { t.text };
        let marker = if is_sel { icons.chevron_right } else { " " };
        let name = truncate_ellipsis(item, chunks[0].width.saturating_sub(18) as usize);

        lines.push(Line::from(vec![
            Span::styled(
                format!("{marker} {name:<24}"),
                Style::default()
                    .fg(row_fg)
                    .bg(row_bg)
                    .add_modifier(if is_sel { Modifier::BOLD } else { Modifier::empty() }),
            ),
            Span::styled(" ", Style::default().bg(row_bg)),
            Span::styled("██", Style::default().fg(resolved.primary).bg(row_bg)),
            Span::styled(" ", Style::default().bg(row_bg)),
            Span::styled("██", Style::default().fg(resolved.secondary).bg(row_bg)),
            Span::styled(" ", Style::default().bg(row_bg)),
            Span::styled("██", Style::default().fg(resolved.tertiary).bg(row_bg)),
            Span::styled(" ", Style::default().bg(row_bg)),
            Span::styled("██", Style::default().fg(resolved.warning).bg(row_bg)),
            Span::styled(" ", Style::default().bg(row_bg)),
            Span::styled("██", Style::default().fg(resolved.error).bg(row_bg)),
        ]));
    }

    f.render_widget(
        Paragraph::new(lines).style(Style::default().bg(t.surface)),
        chunks[0],
    );

    let footer = vec![
        Line::from(Span::styled(
            "─".repeat(chunks[1].width as usize),
            Style::default().fg(t.grid),
        )),
        Line::from(Span::styled(
            "j/k: Live Preview   Enter: Apply   Esc: Restore & Close",
            Style::default().fg(t.muted),
        )),
    ];
    f.render_widget(
        Paragraph::new(footer).style(Style::default().bg(t.surface)),
        chunks[1],
    );
}

fn summary_kv(label: &str, val: &str, muted: Color, val_color: Color) -> Line<'static> {
    Line::from(vec![
        Span::styled(format!("{label:<13} "), Style::default().fg(muted)),
        Span::styled(
            val.to_string(),
            Style::default().fg(val_color).add_modifier(Modifier::BOLD),
        ),
    ])
}

fn push_section_block(
    lines: &mut Vec<Line<'static>>,
    title: &str,
    content: &str,
    title_color: Color,
    body_color: Color,
) {
    lines.push(Line::from(Span::styled(
        title.to_string(),
        Style::default()
            .fg(title_color)
            .add_modifier(Modifier::BOLD),
    )));
    lines.push(Line::from(Span::styled(
        format!("  {content}"),
        Style::default().fg(body_color),
    )));
    lines.push(Line::from(""));
}

fn push_help_section(
    lines: &mut Vec<Line<'static>>,
    title: &str,
    items: &[(&str, &str)],
    key_col_w: usize,
    accent: Color,
    key_bg: Color,
    text_fg: Color,
) {
    lines.push(Line::from(Span::styled(
        title.to_string(),
        Style::default().fg(accent).add_modifier(Modifier::BOLD),
    )));
    for &(key, desc) in items {
        let badge = format!(" {key} ");
        let bw = badge.chars().count();
        let pad = key_col_w.saturating_sub(bw).max(2);
        lines.push(Line::from(vec![
            Span::styled(
                badge,
                Style::default()
                    .fg(accent)
                    .bg(key_bg)
                    .add_modifier(Modifier::BOLD),
            ),
            Span::raw(" ".repeat(pad)),
            Span::styled(desc.to_string(), Style::default().fg(text_fg)),
        ]));
    }
}

fn centered_rect(max_w: u16, max_h: u16, area: Rect) -> Rect {
    let w = max_w.min(area.width.saturating_sub(2)).max(20);
    let h = max_h.min(area.height.saturating_sub(2)).max(6);

    let v = Layout::default()
        .direction(Direction::Vertical)
        .constraints([
            Constraint::Length(area.height.saturating_sub(h) / 2),
            Constraint::Length(h),
            Constraint::Min(0),
        ])
        .split(area);

    let horiz = Layout::default()
        .direction(Direction::Horizontal)
        .constraints([
            Constraint::Length(area.width.saturating_sub(w) / 2),
            Constraint::Length(w),
            Constraint::Min(0),
        ])
        .split(v[1]);

    horiz[1]
}

use ratatui::Frame;
use ratatui::layout::{Constraint, Direction, Layout, Rect};
use ratatui::style::{Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::{Block, Cell, Paragraph, Row, Table};

use crate::app::{App, SortColumn};
use crate::ui::format::{format_bytes_compact, format_pct, format_rate_bytes, truncate_ellipsis};

pub fn render(f: &mut Frame, app: &mut App, area: Rect) {
    let t = &app.theme;
    let Some(snap) = app.snapshot.clone() else {
        let loading = Paragraph::new("Scanning running apps and processes…")
            .style(Style::default().fg(t.muted).bg(t.surface));
        f.render_widget(loading, area);
        return;
    };

    app.hit_map.apps_rows.clear();
    app.hit_map.apps_headers.clear();

    let chunks = Layout::default()
        .direction(Direction::Vertical)
        .constraints([Constraint::Length(3), Constraint::Min(5)])
        .split(area);

    render_header(f, app, &snap, chunks[0]);
    render_table(f, app, &snap, chunks[1]);
}

fn render_header(
    f: &mut Frame,
    app: &App,
    snap: &crate::metrics::TelemetrySnapshot,
    area: Rect,
) {
    let t = &app.theme;
    let icons = app.icons();

    let split = Layout::default()
        .direction(Direction::Horizontal)
        .constraints([Constraint::Min(28), Constraint::Length(64)])
        .split(area);

    let left_lines = vec![
        Line::from(vec![
            Span::styled(format!(" {} ", icons.apps), Style::default().fg(t.primary)),
            Span::styled(
                format!("{} Running Apps", snap.processes.running_apps_count),
                Style::default().fg(t.text).add_modifier(Modifier::BOLD),
            ),
        ]),
        Line::from(Span::styled(
            format!(
                " {} {} Running Processes • {}",
                icons.proc_item,
                snap.processes.total_processes,
                if app.apps.tree_mode { "Tree" } else { "Flat" }
            ),
            Style::default().fg(t.muted),
        )),
    ];
    f.render_widget(
        Paragraph::new(left_lines).style(Style::default().bg(t.background)),
        split[0],
    );

    let search_line = if app.apps.search_active {
        Line::from(vec![
            Span::styled(format!("{} Filter: ", icons.search), Style::default().fg(t.primary)),
            Span::styled(
                format!("{}_ ", app.apps.filter_query),
                Style::default().fg(t.text).bg(t.surface_high),
            ),
        ])
    } else if !app.apps.filter_query.is_empty() {
        Line::from(vec![
            Span::styled(format!("{} Filter: ", icons.search), Style::default().fg(t.primary)),
            Span::styled(
                format!("\"{}\" (Esc clear) ", app.apps.filter_query),
                Style::default().fg(t.text),
            ),
        ])
    } else {
        Line::from(Span::styled(
            format!("{} [/] Search  [T] Tree/Flat  [o/r] Sort ", icons.search),
            Style::default().fg(t.muted),
        ))
    };

    let actions_line = Line::from(vec![
        Span::styled("[zM] Collapse  ", Style::default().fg(t.muted)),
        Span::styled(
            format!("{} [t] Stop  ", icons.stop),
            Style::default().fg(t.text),
        ),
        Span::styled(
            format!("{} [K] Force  ", icons.kill),
            Style::default().fg(t.error),
        ),
        Span::styled(
            format!("{} [s] Signal  ", icons.signal),
            Style::default().fg(t.tertiary),
        ),
        Span::styled(
            format!("{} [i] Details ", icons.details),
            Style::default().fg(t.primary),
        ),
    ]);

    f.render_widget(
        Paragraph::new(vec![actions_line, search_line])
            .alignment(ratatui::layout::Alignment::Right)
            .style(Style::default().bg(t.background)),
        split[1],
    );
}

fn render_table(
    f: &mut Frame,
    app: &mut App,
    snap: &crate::metrics::TelemetrySnapshot,
    area: Rect,
) {
    let t = app.theme.clone();
    let icons = app.icons();
    let show_gpu = snap.has_gpu;

    let block = app
        .config
        .border_style
        .apply_to_block(Block::default())
        .border_style(Style::default().fg(t.border))
        .style(Style::default().bg(t.surface));
    let inner = block.inner(area);
    f.render_widget(block, area);

    if inner.height < 3 || inner.width < 20 {
        return;
    }

    let header_h = 2u16;
    let body_h = inner.height.saturating_sub(header_h) as usize;
    app.hit_map.apps_viewport_height = body_h.max(1);
    app.ensure_apps_selection_visible();

    let cpu_total_lbl = format_pct(snap.cpu.utilization_pct);
    let mem_total_lbl = format_pct(snap.memory.usage_pct);
    let swap_total_lbl = format_pct(snap.memory.swap_pct);
    let disk_peak_pct = snap
        .disks
        .iter()
        .map(|d| d.active_pct)
        .fold(0.0f64, f64::max);
    let disk_total_lbl = format_pct(disk_peak_pct);
    let gpu_peak_pct = snap
        .gpus
        .iter()
        .map(|g| g.utilization_pct)
        .fold(0.0f64, f64::max);
    let gpu_mem_pct = snap
        .gpus
        .iter()
        .map(|g| g.vram_pct)
        .fold(0.0f64, f64::max);

    let sort_arrow = |col: SortColumn| -> &'static str {
        if app.apps.sort_col == col {
            if app.apps.sort_desc { "▼" } else { "▲" }
        } else {
            ""
        }
    };

    let mut header_cols: Vec<(Constraint, SortColumn)> = vec![
        (Constraint::Min(22), SortColumn::Name),
        (Constraint::Length(7), SortColumn::Pid),
        (Constraint::Length(8), SortColumn::Cpu),
        (Constraint::Length(10), SortColumn::Memory),
        (Constraint::Length(10), SortColumn::Swap),
        (Constraint::Length(10), SortColumn::Drive),
    ];
    if show_gpu {
        header_cols.push((Constraint::Length(8), SortColumn::Gpu));
        header_cols.push((Constraint::Length(10), SortColumn::GpuMem));
    }

    let widths: Vec<Constraint> = header_cols.iter().map(|(c, _)| *c).collect();
    let header_area = Rect {
        x: inner.x,
        y: inner.y,
        width: inner.width,
        height: header_h,
    };
    let header_rects = Layout::default()
        .direction(Direction::Horizontal)
        .constraints(widths.clone())
        .spacing(1)
        .split(header_area);
    for (idx, (_, sort_col)) in header_cols.iter().enumerate() {
        if let Some(&r) = header_rects.get(idx) {
            app.hit_map.apps_headers.push((r, *sort_col));
        }
    }

    let mut header_cells = vec![
        Cell::from(vec![
            Line::from(format!("Name{}", sort_arrow(SortColumn::Name))),
            Line::from(""),
        ]),
        Cell::from(vec![
            Line::from(format!("{:>6}", format!("PID{}", sort_arrow(SortColumn::Pid)))),
            Line::from(""),
        ]),
        Cell::from(vec![
            Line::from(format!("{:>7}", format!("CPU{}", sort_arrow(SortColumn::Cpu)))),
            Line::from(Span::styled(
                format!("{cpu_total_lbl:>7}"),
                Style::default().fg(t.cpu),
            )),
        ]),
        Cell::from(vec![
            Line::from(format!("{:>9}", format!("Memory{}", sort_arrow(SortColumn::Memory)))),
            Line::from(Span::styled(
                format!("{mem_total_lbl:>9}"),
                Style::default().fg(t.memory),
            )),
        ]),
        Cell::from(vec![
            Line::from(format!("{:>9}", format!("Swap{}", sort_arrow(SortColumn::Swap)))),
            Line::from(Span::styled(
                format!("{swap_total_lbl:>9}"),
                Style::default().fg(t.tertiary),
            )),
        ]),
        Cell::from(vec![
            Line::from(format!("{:>9}", format!("Drive{}", sort_arrow(SortColumn::Drive)))),
            Line::from(Span::styled(
                format!("{disk_total_lbl:>9}"),
                Style::default().fg(t.disk),
            )),
        ]),
    ];

    if show_gpu {
        header_cells.push(Cell::from(vec![
            Line::from(format!("{:>7}", format!("GPU{}", sort_arrow(SortColumn::Gpu)))),
            Line::from(Span::styled(
                format!("{:>7}", format_pct(gpu_peak_pct)),
                Style::default().fg(t.gpu),
            )),
        ]));
        header_cells.push(Cell::from(vec![
            Line::from(format!("{:>9}", format!("GPU Mem{}", sort_arrow(SortColumn::GpuMem)))),
            Line::from(Span::styled(
                format!("{:>9}", format_pct(gpu_mem_pct)),
                Style::default().fg(t.gpu),
            )),
        ]));
    }

    let header = Row::new(header_cells).height(2).style(
        Style::default()
            .fg(t.muted)
            .bg(t.surface_high)
            .add_modifier(Modifier::BOLD),
    );

    let start = app.apps.scroll_offset;
    let end = (start + body_h).min(app.apps.rows.len());
    let name_col_w = inner.width.saturating_sub(if show_gpu { 69 } else { 50 }) as usize;

    let mut table_rows = Vec::with_capacity(end.saturating_sub(start));
    for (vis_idx, row_idx) in (start..end).enumerate() {
        let r = &app.apps.rows[row_idx];
        let is_selected = row_idx == app.apps.selected_idx;

        let row_rect = Rect {
            x: inner.x,
            y: inner.y + header_h + vis_idx as u16,
            width: inner.width,
            height: 1,
        };
        app.hit_map.apps_rows.push((row_rect, row_idx));

        let indent = "  ".repeat(r.depth as usize);
        let fold_icon = if r.has_children {
            if r.collapsed {
                icons.chevron_right
            } else {
                icons.chevron_down
            }
        } else if r.is_section {
            icons.chevron_down
        } else {
            " "
        };
        let kind_icon = if r.is_section {
            ""
        } else if r.depth == 1 && r.pid.is_none() {
            icons.app_item
        } else {
            icons.proc_item
        };
        let suffix = if !r.is_section && r.has_children && r.child_count > 1 {
            format!(" ({})", r.child_count)
        } else {
            String::new()
        };
        let raw_label = if kind_icon.is_empty() {
            format!("{indent}{fold_icon} {}{suffix}", r.name)
        } else {
            format!("{indent}{fold_icon} {kind_icon} {}{suffix}", r.name)
        };
        let label = truncate_ellipsis(&raw_label, name_col_w.max(10));

        let pid_str = r.pid.map(|p| format!("{p:>6}")).unwrap_or_default();
        let cpu_str = format!("{:>7}", format_pct(r.cpu_pct));
        let mem_str = format!("{:>9}", format_bytes_compact(r.memory_bytes));
        let swap_str = format!("{:>9}", format_bytes_compact(r.swap_bytes));
        let drv_str = format!("{:>9}", format_rate_bytes(r.drive_bytes_per_sec));

        let row_style = if is_selected {
            Style::default()
                .fg(t.on_primary_container)
                .bg(t.primary_container)
                .add_modifier(Modifier::BOLD)
        } else if r.is_section {
            Style::default()
                .fg(t.on_secondary_container)
                .bg(t.surface_high)
                .add_modifier(Modifier::BOLD)
        } else {
            Style::default().fg(t.text).bg(t.surface)
        };

        let cpu_style = if !is_selected && r.cpu_pct >= 50.0 {
            Style::default().fg(t.error)
        } else if !is_selected && r.cpu_pct >= 15.0 {
            Style::default().fg(t.warning)
        } else {
            row_style
        };

        let mut cells = vec![
            Cell::from(label),
            Cell::from(pid_str),
            Cell::from(Span::styled(cpu_str, cpu_style)),
            Cell::from(mem_str),
            Cell::from(swap_str),
            Cell::from(drv_str),
        ];

        if show_gpu {
            let gpu_style = if !is_selected && r.gpu_pct >= 70.0 {
                Style::default().fg(t.error)
            } else if !is_selected && r.gpu_pct >= 25.0 {
                Style::default().fg(t.warning)
            } else if !is_selected && r.gpu_pct > 0.0 {
                Style::default().fg(t.gpu)
            } else {
                row_style
            };
            let vram_style = if !is_selected && r.gpu_mem_bytes > 0 {
                Style::default().fg(t.gpu)
            } else {
                row_style
            };
            cells.push(Cell::from(Span::styled(
                format!("{:>7}", format_pct(r.gpu_pct)),
                gpu_style,
            )));
            cells.push(Cell::from(Span::styled(
                format!("{:>9}", format_bytes_compact(r.gpu_mem_bytes)),
                vram_style,
            )));
        }

        table_rows.push(Row::new(cells).height(1).style(row_style));
    }

    let table = Table::new(table_rows, widths)
        .header(header)
        .column_spacing(1);
    f.render_widget(table, inner);
}

use ratatui::Frame;
use ratatui::layout::{Constraint, Direction, Layout, Rect};
use ratatui::style::{Color, Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::{Block, Borders, Gauge, Paragraph};

use crate::app::{App, PerformanceFocus};
use crate::config::{RIGHT_SIDEBAR_MAX_WIDTH, RIGHT_SIDEBAR_MIN_WIDTH};
use crate::metrics::DeviceKind;
use crate::metrics::battery::BatterySnapshot;
use crate::metrics::cpu::CpuSnapshot;
use crate::metrics::disk::DiskSnapshot;
use crate::metrics::gpu::GpuSnapshot;
use crate::metrics::memory::MemorySnapshot;
use crate::metrics::network::{NetKind, NetworkSnapshot};
use crate::ui::format::{
    format_bytes, format_bytes_compact, format_duration_hm, format_pct, format_rate_bits,
    format_rate_bytes, format_uptime, truncate_ellipsis,
};
use crate::ui::widgets::area_chart::BrailleAreaChart;
use crate::ui::widgets::mem_bar::MemoryCompositionBar;

pub fn render(f: &mut Frame, app: &mut App, area: Rect) {
    let t = &app.theme;
    let Some(snap) = app.snapshot.clone() else {
        let loading = Paragraph::new("Collecting system telemetry…")
            .style(Style::default().fg(t.muted).bg(t.surface));
        f.render_widget(loading, area);
        return;
    };

    app.hit_map.device_cards.clear();
    app.hit_map.perf_body_rect = area;
    app.hit_map.left_divider_x = None;
    app.hit_map.right_divider_x = None;

    let main_area = if app.perf.sidebar_visible && area.width >= 68 {
        let max_left = area.width.saturating_sub(54).max(22);
        let sidebar_w = app.perf.left_sidebar_width.min(max_left).max(22);
        let chunks = Layout::default()
            .direction(Direction::Horizontal)
            .constraints([Constraint::Length(sidebar_w), Constraint::Min(32)])
            .split(area);
        app.hit_map.left_divider_x = Some(chunks[1].x);
        render_sidebar(f, app, &snap, chunks[0]);
        chunks[1]
    } else {
        area
    };

    let selected_kind = app
        .perf
        .devices
        .get(app.perf.selected_device)
        .copied()
        .unwrap_or(DeviceKind::Cpu);

    match selected_kind {
        DeviceKind::Cpu => render_cpu_detail(f, app, &snap.cpu, main_area),
        DeviceKind::Memory => render_memory_detail(f, app, &snap.memory, main_area),
        DeviceKind::Gpu(idx) => {
            if let Some(gpu) = snap.gpus.get(idx) {
                render_gpu_detail(f, app, gpu, main_area);
            }
        }
        DeviceKind::Disk(idx) => {
            if let Some(disk) = snap.disks.get(idx) {
                render_disk_detail(f, app, disk, main_area);
            }
        }
        DeviceKind::Network(idx) => {
            if let Some(net) = snap.networks.get(idx) {
                render_network_detail(f, app, net, main_area);
            }
        }
        DeviceKind::Battery(idx) => {
            if let Some(bat) = snap.batteries.get(idx) {
                render_battery_detail(f, app, bat, main_area);
            }
        }
    }
}

fn render_sidebar(
    f: &mut Frame,
    app: &mut App,
    snap: &crate::metrics::TelemetrySnapshot,
    area: Rect,
) {
    let t = app.theme.clone();
    let icons = app.icons();
    let border_style = app.config.border_style;

    let border_color = if app.perf.focus == PerformanceFocus::Sidebar {
        t.primary
    } else {
        t.border
    };

    let outer = border_style
        .apply_to_block(Block::default().title(Span::styled(
            " Devices ",
            Style::default().fg(t.text).add_modifier(Modifier::BOLD),
        )))
        .border_style(Style::default().fg(border_color))
        .style(Style::default().bg(t.surface));
    let inner = outer.inner(area);
    f.render_widget(outer, area);

    if inner.height < 3 || inner.width < 12 {
        return;
    }

    let dev_count = app.perf.devices.len();
    if dev_count == 0 {
        return;
    }

    const CARD_H: u16 = 3;
    let needs_scroll = (dev_count as u16) * CARD_H > inner.height;
    let avail_h = if needs_scroll && inner.height > CARD_H {
        inner.height - 1
    } else {
        inner.height
    };

    let visible_cards = ((avail_h / CARD_H).max(1) as usize).min(dev_count);
    app.hit_map.sidebar_viewport_cards = visible_cards;
    app.ensure_sidebar_selection_visible();

    let start = app
        .perf
        .sidebar_scroll
        .min(dev_count.saturating_sub(visible_cards));
    let end = (start + visible_cards).min(dev_count);
    app.perf.sidebar_scroll = start;

    let count_shown = end.saturating_sub(start) as u16;
    let gap: u16 =
        if !needs_scroll && count_shown > 1 && count_shown * CARD_H + (count_shown - 1) <= avail_h {
            1
        } else {
            0
        };

    let mut cur_y = inner.y;
    for dev_idx in start..end {
        let kind = app.perf.devices[dev_idx];
        let selected = dev_idx == app.perf.selected_device;
        let card_rect = Rect {
            x: inner.x,
            y: cur_y,
            width: inner.width,
            height: CARD_H,
        };
        cur_y = cur_y.saturating_add(CARD_H + gap);
        app.hit_map.device_cards.push((card_rect, dev_idx));

        let card_bg = if selected { t.surface_high } else { t.surface };
        f.render_widget(Block::default().style(Style::default().bg(card_bg)), card_rect);

        let accent_color = match kind {
            DeviceKind::Cpu => t.cpu,
            DeviceKind::Memory => t.memory,
            DeviceKind::Gpu(_) => t.gpu,
            DeviceKind::Disk(_) => t.disk,
            DeviceKind::Network(i) => snap
                .networks
                .get(i)
                .filter(|n| !n.is_up && n.operstate == "Unavailable")
                .map(|_| t.muted)
                .unwrap_or(t.network_rx),
            DeviceKind::Battery(_) => t.battery,
        };

        let marker_rect = Rect {
            x: card_rect.x,
            y: card_rect.y,
            width: 1,
            height: CARD_H,
        };
        let marker_char = if selected { "▌" } else { " " };
        let marker_lines: Vec<Line<'static>> = (0..CARD_H)
            .map(|_| {
                Line::from(Span::styled(
                    marker_char,
                    Style::default().fg(accent_color).bg(card_bg),
                ))
            })
            .collect();
        f.render_widget(
            Paragraph::new(marker_lines).style(Style::default().bg(card_bg)),
            marker_rect,
        );

        let mini_w: u16 = if card_rect.width >= 26 { 9 } else { 7 };
        let content_x = card_rect.x + 1;
        let content_w = card_rect.width.saturating_sub(1);
        if content_w < mini_w + 4 {
            continue;
        }

        let mini_rect = Rect {
            x: content_x,
            y: card_rect.y,
            width: mini_w,
            height: CARD_H,
        };

        let text_area = Rect {
            x: content_x + mini_w + 1,
            y: card_rect.y,
            width: content_w.saturating_sub(mini_w + 1),
            height: CARD_H,
        };
        let tw = text_area.width as usize;

        match kind {
            DeviceKind::Cpu => {
                let hist = snap.cpu.util_history.as_vec();
                f.render_widget(
                    BrailleAreaChart::new(&hist, t.cpu, t.cpu_fill)
                        .max_y(100.0)
                        .colors(t.grid, card_bg, t.muted)
                        .compact(true),
                    mini_rect,
                );
                let temp_suffix = snap
                    .cpu
                    .temp_celsius
                    .map(|c| format!(" ({c:.0}°C)"))
                    .unwrap_or_default();
                render_compact_card_text(
                    f,
                    text_area,
                    card_bg,
                    t.text,
                    &format!("{} CPU", icons.cpu),
                    &snap.cpu.static_info.model_name,
                    t.muted,
                    &format_pct(snap.cpu.utilization_pct),
                    t.cpu,
                    &temp_suffix,
                    t.warning,
                    tw,
                );
            }
            DeviceKind::Memory => {
                let hist = snap.memory.usage_history.as_vec();
                f.render_widget(
                    BrailleAreaChart::new(&hist, t.memory, t.memory_fill)
                        .max_y(100.0)
                        .colors(t.grid, card_bg, t.muted)
                        .compact(true),
                    mini_rect,
                );
                let sub = format!(
                    "{} / {}",
                    format_bytes_compact(snap.memory.in_use_bytes),
                    format_bytes_compact(snap.memory.total_bytes)
                );
                let swap_suffix = if snap.memory.swap_total_bytes > 0 {
                    format!(" (Swap {})", format_pct(snap.memory.swap_pct))
                } else {
                    String::new()
                };
                render_compact_card_text(
                    f,
                    text_area,
                    card_bg,
                    t.text,
                    &format!("{} Memory", icons.memory),
                    &sub,
                    t.muted,
                    &format_pct(snap.memory.usage_pct),
                    t.memory,
                    &swap_suffix,
                    t.tertiary,
                    tw,
                );
            }
            DeviceKind::Gpu(i) => {
                if let Some(gpu) = snap.gpus.get(i) {
                    let hist = gpu.util_history.as_vec();
                    f.render_widget(
                        BrailleAreaChart::new(&hist, t.gpu, t.gpu_fill)
                            .max_y(100.0)
                            .colors(t.grid, card_bg, t.muted)
                            .compact(true),
                        mini_rect,
                    );
                    let temp_suffix = gpu
                        .temp_celsius
                        .map(|c| format!(" ({c:.0}°C)"))
                        .unwrap_or_default();
                    render_compact_card_text(
                        f,
                        text_area,
                        card_bg,
                        t.text,
                        &format!("{} {}", icons.gpu, gpu.display_name),
                        &gpu.model,
                        t.muted,
                        &format_pct(gpu.utilization_pct),
                        t.gpu,
                        &temp_suffix,
                        t.warning,
                        tw,
                    );
                }
            }
            DeviceKind::Disk(i) => {
                if let Some(disk) = snap.disks.get(i) {
                    let hist = disk.active_history.as_vec();
                    f.render_widget(
                        BrailleAreaChart::new(&hist, t.disk, t.disk_fill)
                            .max_y(100.0)
                            .colors(t.grid, card_bg, t.muted)
                            .compact(true),
                        mini_rect,
                    );
                    let temp_suffix = disk
                        .temp_celsius
                        .map(|c| format!(" ({c:.0}°C)"))
                        .unwrap_or_default();
                    render_compact_card_text(
                        f,
                        text_area,
                        card_bg,
                        t.text,
                        &format!("{} {}", icons.disk, disk.display_name),
                        &disk.model,
                        t.muted,
                        &format_pct(disk.active_pct),
                        t.disk,
                        &temp_suffix,
                        t.warning,
                        tw,
                    );
                }
            }
            DeviceKind::Network(i) => {
                if let Some(net) = snap.networks.get(i) {
                    let rx = net.rx_history.as_vec();
                    let tx = net.tx_history.as_vec();
                    let peak = net
                        .rx_history
                        .max_val()
                        .max(net.tx_history.max_val())
                        .max(1024.0);
                    let unavailable = !net.is_up && net.operstate == "Unavailable";
                    let rx_col = if unavailable { t.muted } else { t.network_rx };
                    let tx_col = if unavailable { t.muted } else { t.network_tx };
                    let fill_col = if unavailable { card_bg } else { t.network_fill };
                    f.render_widget(
                        BrailleAreaChart::new(&rx, rx_col, fill_col)
                            .secondary(&tx, tx_col)
                            .max_y(peak)
                            .colors(t.grid, card_bg, t.muted)
                            .compact(true),
                        mini_rect,
                    );
                    let icon = match net.kind {
                        NetKind::Wireless => icons.net_wifi,
                        NetKind::Wired => icons.net_wired,
                        _ => icons.net_other,
                    };
                    let title_fg = if unavailable { t.muted } else { t.text };
                    if unavailable {
                        render_compact_card_text(
                            f,
                            text_area,
                            card_bg,
                            title_fg,
                            &format!("{icon} {}", net.display_name),
                            "Unavailable",
                            t.muted,
                            "",
                            t.muted,
                            "",
                            t.muted,
                            tw,
                        );
                    } else {
                        render_compact_card_text(
                            f,
                            text_area,
                            card_bg,
                            title_fg,
                            &format!("{icon} {}", net.display_name),
                            &format!("↑ {}", format_rate_bits(net.tx_bytes_per_sec)),
                            t.network_tx,
                            &format!("↓ {}", format_rate_bits(net.rx_bytes_per_sec)),
                            t.network_rx,
                            "",
                            t.muted,
                            tw,
                        );
                    }
                }
            }
            DeviceKind::Battery(i) => {
                if let Some(bat) = snap.batteries.get(i) {
                    let hist = bat.charge_history.as_vec();
                    f.render_widget(
                        BrailleAreaChart::new(&hist, t.battery, t.battery_fill)
                            .max_y(100.0)
                            .colors(t.grid, card_bg, t.muted)
                            .compact(true),
                        mini_rect,
                    );
                    let bat_icon = icons.battery_for_pct(bat.percentage);
                    let status_suffix = if bat.status.eq_ignore_ascii_case("Charging") {
                        " (Charging)"
                    } else {
                        ""
                    };
                    render_compact_card_text(
                        f,
                        text_area,
                        card_bg,
                        t.text,
                        &format!("{bat_icon} {}", bat.display_name),
                        &bat.model,
                        t.muted,
                        &format!("{:.0}%", bat.percentage),
                        t.battery,
                        status_suffix,
                        t.muted,
                        tw,
                    );
                }
            }
        }
    }

    if needs_scroll && inner.height > CARD_H {
        let above = start;
        let below = dev_count.saturating_sub(end);
        let hint = match (above > 0, below > 0) {
            (true, true) => format!("▲ {above} above  •  ▼ {below} below"),
            (true, false) => format!("▲ {above} more above"),
            (false, true) => format!("▼ {below} more below"),
            (false, false) => String::new(),
        };
        if !hint.is_empty() {
            let hint_rect = Rect {
                x: inner.x,
                y: inner.y + inner.height - 1,
                width: inner.width,
                height: 1,
            };
            f.render_widget(
                Paragraph::new(Span::styled(
                    truncate_ellipsis(&hint, inner.width as usize),
                    Style::default().fg(t.muted),
                ))
                .alignment(ratatui::layout::Alignment::Center)
                .style(Style::default().bg(t.surface)),
                hint_rect,
            );
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn render_compact_card_text(
    f: &mut Frame,
    area: Rect,
    bg: Color,
    title_fg: Color,
    title: &str,
    line2: &str,
    line2_fg: Color,
    metric: &str,
    metric_fg: Color,
    suffix: &str,
    suffix_fg: Color,
    width: usize,
) {
    let mut lines = vec![
        Line::from(Span::styled(
            truncate_ellipsis(title, width),
            Style::default().fg(title_fg).add_modifier(Modifier::BOLD),
        )),
        Line::from(Span::styled(
            truncate_ellipsis(line2, width),
            Style::default().fg(line2_fg),
        )),
    ];

    if metric.is_empty() && suffix.is_empty() {
        lines.push(Line::from(""));
    } else {
        let m = truncate_ellipsis(metric, width);
        let m_len = m.chars().count();
        let rem = width.saturating_sub(m_len);
        let mut spans = vec![Span::styled(
            m,
            Style::default().fg(metric_fg).add_modifier(Modifier::BOLD),
        )];
        if !suffix.is_empty() && rem >= 3 {
            spans.push(Span::styled(
                truncate_ellipsis(suffix, rem),
                Style::default().fg(suffix_fg),
            ));
        }
        lines.push(Line::from(spans));
    }

    f.render_widget(Paragraph::new(lines).style(Style::default().bg(bg)), area);
}

fn split_detail_header_body(
    f: &mut Frame,
    app: &mut App,
    icon: &str,
    title_left: &str,
    title_right: &str,
    accent: Color,
    area: Rect,
) -> (Rect, Rect) {
    let t = &app.theme;
    let chunks = Layout::default()
        .direction(Direction::Vertical)
        .constraints([Constraint::Length(3), Constraint::Min(6)])
        .split(area);

    f.render_widget(
        Block::default().style(Style::default().bg(t.background)),
        chunks[0],
    );

    let header_mid = Rect {
        x: chunks[0].x,
        y: chunks[0].y + 1,
        width: chunks[0].width,
        height: 1,
    };
    let header = Layout::default()
        .direction(Direction::Horizontal)
        .constraints([Constraint::Percentage(42), Constraint::Percentage(58)])
        .split(header_mid);

    f.render_widget(
        Paragraph::new(Line::from(vec![
            Span::styled(format!(" {icon} "), Style::default().fg(accent)),
            Span::styled(
                title_left.to_string(),
                Style::default().fg(t.text).add_modifier(Modifier::BOLD),
            ),
        ]))
        .style(Style::default().bg(t.background)),
        header[0],
    );

    let right_text = truncate_ellipsis(title_right, header[1].width.saturating_sub(2) as usize);
    f.render_widget(
        Paragraph::new(Line::from(Span::styled(
            format!("{right_text} "),
            Style::default().fg(t.muted),
        )))
        .alignment(ratatui::layout::Alignment::Right)
        .style(Style::default().bg(t.background)),
        header[1],
    );

    if chunks[1].width >= 64 {
        let max_right = chunks[1]
            .width
            .saturating_sub(32)
            .min((chunks[1].width * 45) / 100)
            .clamp(RIGHT_SIDEBAR_MIN_WIDTH, RIGHT_SIDEBAR_MAX_WIDTH);
        let right_w = app
            .perf
            .right_sidebar_width
            .clamp(RIGHT_SIDEBAR_MIN_WIDTH, max_right);
        let body = Layout::default()
            .direction(Direction::Horizontal)
            .constraints([Constraint::Min(32), Constraint::Length(right_w)])
            .split(chunks[1]);
        app.hit_map.right_divider_x = Some(body[1].x);
        (body[0], body[1])
    } else {
        let stats_h = 10u16.min(chunks[1].height / 2).max(7);
        let body = Layout::default()
            .direction(Direction::Vertical)
            .constraints([Constraint::Min(6), Constraint::Length(stats_h)])
            .split(chunks[1]);
        (body[0], body[1])
    }
}

fn render_cpu_detail(f: &mut Frame, app: &mut App, cpu: &CpuSnapshot, area: Rect) {
    let (charts_area, stats_area) = split_detail_header_body(
        f,
        app,
        app.icons().cpu,
        "CPU",
        &cpu.static_info.model_name,
        app.theme.cpu,
        area,
    );

    let t = &app.theme;
    let icons = app.icons();

    if app.perf.cpu_per_core && !cpu.per_core_pct.is_empty() {
        render_cpu_per_core_grid(f, app, cpu, charts_area);
    } else {
        let chart_block = app
            .config
            .border_style
            .apply_to_block(Block::default())
            .border_style(Style::default().fg(t.border))
            .style(Style::default().bg(t.surface));
        let chart_inner = chart_block.inner(charts_area);
        f.render_widget(chart_block, charts_area);

        if chart_inner.height >= 10 && cpu.temp_celsius.is_some() {
            let split = Layout::default()
                .direction(Direction::Vertical)
                .constraints([
                    Constraint::Percentage(62),
                    Constraint::Length(1),
                    Constraint::Percentage(38),
                ])
                .split(chart_inner);

            let util_data = cpu.util_history.as_vec();
            f.render_widget(
                BrailleAreaChart::new(&util_data, t.cpu, t.cpu_fill)
                    .title("Utilization over 1 minute")
                    .max_label("100%")
                    .max_y(100.0)
                    .show_grid(app.config.show_grid)
                    .colors(t.grid, t.surface, t.muted),
                split[0],
            );

            let temp_data = cpu.temp_history.as_vec();
            let temp_max = cpu.temp_history.max_val().max(85.0).ceil();
            let temp_lbl = format!("{temp_max:.0} °C");
            f.render_widget(
                BrailleAreaChart::new(&temp_data, t.cpu, t.cpu_fill)
                    .title("Temperature over 1 minute")
                    .max_label(&temp_lbl)
                    .max_y(temp_max)
                    .show_grid(app.config.show_grid)
                    .colors(t.grid, t.surface, t.muted),
                split[2],
            );
        } else if chart_inner.height >= 3 {
            let util_data = cpu.util_history.as_vec();
            f.render_widget(
                BrailleAreaChart::new(&util_data, t.cpu, t.cpu_fill)
                    .title("Utilization over 1 minute")
                    .max_label("100%")
                    .max_y(100.0)
                    .show_grid(app.config.show_grid)
                    .colors(t.grid, t.surface, t.muted),
                chart_inner,
            );
        }
    }

    let (hero_w, spec_w) = stats_column_widths(stats_area);
    let mut hero = Vec::new();
    push_hero_pair(
        &mut hero,
        "Utilization",
        &format_pct(cpu.utilization_pct),
        "Speed",
        &format!("{:.2} GHz", cpu.current_speed_ghz),
        hero_w,
        t.muted,
        t.cpu,
        t.text,
    );
    hero.push(Line::from(""));
    push_hero_pair(
        &mut hero,
        &format!("{} Power Draw", icons.power),
        &cpu.power_draw_watts
            .map(|w| format!("{w:.1} W"))
            .unwrap_or_else(|| "N/A".to_string()),
        &format!("{} Temperature", icons.temp),
        &cpu.temp_celsius
            .map(|c| format!("{c:.0} °C"))
            .unwrap_or_else(|| "N/A".to_string()),
        hero_w,
        t.muted,
        t.text,
        t.warning,
    );
    hero.push(Line::from(""));
    push_hero_triple(
        &mut hero,
        "Processes",
        &cpu.processes_total.to_string(),
        "Threads",
        &cpu.threads_total.to_string(),
        "Handles",
        &cpu.open_fds.to_string(),
        hero_w,
        t.muted,
        t.text,
    );
    hero.push(Line::from(""));
    push_hero_single(
        &mut hero,
        &format!("{} Up time", icons.uptime),
        &format_uptime(cpu.uptime_secs),
        t.muted,
        t.text,
    );

    let mut specs = vec![
        (
            "Base Speed",
            cpu.static_info
                .base_speed_ghz
                .map(|g| format!("{g:.2} GHz"))
                .unwrap_or_else(|| "N/A".into()),
        ),
        ("Sockets", cpu.static_info.sockets.to_string()),
        ("Physical cores", cpu.static_info.physical_cores.to_string()),
        ("Logical CPUs", cpu.static_info.logical_cpus.to_string()),
        ("Virtualization", cpu.static_info.virtualization.clone()),
        (
            "Virtual machine",
            if cpu.static_info.is_vm { "Yes" } else { "No" }.to_string(),
        ),
    ];
    if cpu.static_info.l1_cache_bytes > 0 {
        specs.push(("L1 cache", format_bytes(cpu.static_info.l1_cache_bytes)));
    }
    if cpu.static_info.l2_cache_bytes > 0 {
        specs.push(("L2 cache", format_bytes(cpu.static_info.l2_cache_bytes)));
    }
    if cpu.static_info.l3_cache_bytes > 0 {
        specs.push(("L3 cache", format_bytes(cpu.static_info.l3_cache_bytes)));
    }
    specs.push(("Cpufreq driver", cpu.static_info.cpufreq_driver.clone()));
    specs.push(("Governor", cpu.static_info.cpufreq_governor.clone()));
    specs.push(("Power pref", cpu.static_info.power_preference.clone()));

    let spec_lines: Vec<Line<'static>> = specs
        .into_iter()
        .map(|(k, v)| spec_row(k, &v, spec_w, t.muted, t.text))
        .collect();

    render_stats_panel(f, app, hero, spec_lines, stats_area);
}

fn render_cpu_per_core_grid(f: &mut Frame, app: &App, cpu: &CpuSnapshot, area: Rect) {
    let t = &app.theme;
    let count = cpu.per_core_pct.len();
    let cols = if count <= 4 {
        2
    } else if count <= 12 {
        3
    } else {
        4
    };
    let rows = count.div_ceil(cols);
    if rows == 0 || area.height < 4 {
        return;
    }

    let is_borderless = app.config.border_style == crate::config::BorderKind::None;
    let row_constraints = vec![Constraint::Ratio(1, rows as u32); rows];
    let row_rects = Layout::default()
        .direction(Direction::Vertical)
        .constraints(row_constraints)
        .spacing(0)
        .split(area);

    for r in 0..rows {
        let col_constraints = vec![Constraint::Ratio(1, cols as u32); cols];
        let col_rects = Layout::default()
            .direction(Direction::Horizontal)
            .constraints(col_constraints)
            .spacing(if is_borderless { 1 } else { 0 })
            .split(row_rects[r]);
        for c in 0..cols {
            let idx = r * cols + c;
            if idx >= count {
                break;
            }
            let pct = cpu.per_core_pct[idx];
            let hist = cpu
                .per_core_history
                .get(idx)
                .map(|rb| rb.as_vec())
                .unwrap_or_default();
            let pct_lbl = format_pct(pct);
            let pct_color = if pct >= 85.0 {
                t.error
            } else if pct >= 60.0 {
                t.warning
            } else {
                t.cpu
            };

            if is_borderless {
                let title = format!("CPU {idx}");
                f.render_widget(
                    BrailleAreaChart::new(&hist, t.cpu, t.cpu_fill)
                        .title(&title)
                        .max_label(&pct_lbl)
                        .max_y(100.0)
                        .show_grid(app.config.show_grid)
                        .colors(t.grid, t.surface, t.muted),
                    col_rects[c],
                );
            } else {
                let card = app
                    .config
                    .border_style
                    .apply_to_block(
                        Block::default()
                            .title_top(Line::from(Span::styled(
                                format!(" CPU {idx} "),
                                Style::default().fg(t.text).add_modifier(Modifier::BOLD),
                            )))
                            .title_top(
                                Line::from(Span::styled(
                                    format!(" {pct_lbl} "),
                                    Style::default()
                                        .fg(pct_color)
                                        .add_modifier(Modifier::BOLD),
                                ))
                                .right_aligned(),
                            ),
                    )
                    .border_style(Style::default().fg(t.border))
                    .style(Style::default().bg(t.surface));
                let card_inner = card.inner(col_rects[c]);
                f.render_widget(card, col_rects[c]);

                if card_inner.width >= 2 && card_inner.height >= 2 {
                    f.render_widget(
                        BrailleAreaChart::new(&hist, t.cpu, t.cpu_fill)
                            .max_y(100.0)
                            .show_grid(app.config.show_grid)
                            .colors(t.grid, t.surface, t.muted)
                            .compact(card_inner.height < 3),
                        card_inner,
                    );
                }
            }
        }
    }
}

fn render_memory_detail(f: &mut Frame, app: &mut App, mem: &MemorySnapshot, area: Rect) {
    let total_lbl = format!("{} RAM", format_bytes(mem.total_bytes));
    let (charts_area, stats_area) = split_detail_header_body(
        f,
        app,
        app.icons().memory,
        "Memory",
        &total_lbl,
        app.theme.memory,
        area,
    );

    let t = &app.theme;
    let block = app
        .config
        .border_style
        .apply_to_block(Block::default())
        .border_style(Style::default().fg(t.border))
        .style(Style::default().bg(t.surface));
    let inner = block.inner(charts_area);
    f.render_widget(block, charts_area);

    let hist = mem.usage_history.as_vec();
    if inner.height >= 12 {
        let chunks = Layout::default()
            .direction(Direction::Vertical)
            .constraints([
                Constraint::Min(6),
                Constraint::Length(1),
                Constraint::Length(2),
                Constraint::Length(2),
            ])
            .split(inner);

        f.render_widget(
            BrailleAreaChart::new(&hist, t.memory, t.memory_fill)
                .title("Memory usage over 1 minute")
                .max_label(&format_bytes(mem.total_bytes))
                .max_y(100.0)
                .show_grid(app.config.show_grid)
                .colors(t.grid, t.surface, t.muted),
            chunks[0],
        );

        f.render_widget(
            Paragraph::new(Span::styled("Memory composition", Style::default().fg(t.muted)))
                .style(Style::default().bg(t.surface)),
            chunks[1],
        );

        f.render_widget(
            MemoryCompositionBar {
                total_bytes: mem.total_bytes,
                in_use_bytes: mem.in_use_bytes,
                buffers_bytes: mem.buffers_bytes,
                cached_bytes: mem.cached_bytes,
                in_use_color: t.memory,
                buffers_color: t.tertiary,
                cached_color: t.secondary,
                free_color: t.surface_high,
                text_color: t.text,
                muted_color: t.muted,
                bg_color: t.surface,
            },
            chunks[2],
        );

        render_swap_gauge(f, mem, t.muted, t.tertiary, t.surface_high, t.surface, chunks[3]);
    } else if inner.height >= 6 {
        let chunks = Layout::default()
            .direction(Direction::Vertical)
            .constraints([Constraint::Min(3), Constraint::Length(2), Constraint::Length(2)])
            .split(inner);

        f.render_widget(
            BrailleAreaChart::new(&hist, t.memory, t.memory_fill)
                .title("Memory usage over 1 minute")
                .max_label(&format_bytes(mem.total_bytes))
                .max_y(100.0)
                .show_grid(app.config.show_grid)
                .colors(t.grid, t.surface, t.muted),
            chunks[0],
        );

        f.render_widget(
            MemoryCompositionBar {
                total_bytes: mem.total_bytes,
                in_use_bytes: mem.in_use_bytes,
                buffers_bytes: mem.buffers_bytes,
                cached_bytes: mem.cached_bytes,
                in_use_color: t.memory,
                buffers_color: t.tertiary,
                cached_color: t.secondary,
                free_color: t.surface_high,
                text_color: t.text,
                muted_color: t.muted,
                bg_color: t.surface,
            },
            chunks[1],
        );

        render_swap_gauge(f, mem, t.muted, t.tertiary, t.surface_high, t.surface, chunks[2]);
    } else if inner.height >= 3 {
        f.render_widget(
            BrailleAreaChart::new(&hist, t.memory, t.memory_fill)
                .title("Memory usage over 1 minute")
                .max_label(&format_bytes(mem.total_bytes))
                .max_y(100.0)
                .show_grid(app.config.show_grid)
                .colors(t.grid, t.surface, t.muted),
            inner,
        );
    }

    let (hero_w, spec_w) = stats_column_widths(stats_area);
    let mut hero = Vec::new();
    push_hero_pair(
        &mut hero,
        "In use",
        &format_bytes(mem.in_use_bytes),
        "Available",
        &format_bytes(mem.available_bytes),
        hero_w,
        t.muted,
        t.memory,
        t.text,
    );
    hero.push(Line::from(""));
    push_hero_pair(
        &mut hero,
        "Committed",
        &format_bytes(mem.committed_bytes),
        "Cached",
        &format_bytes(mem.cached_bytes),
        hero_w,
        t.muted,
        t.text,
        t.secondary,
    );
    hero.push(Line::from(""));
    push_hero_pair(
        &mut hero,
        "Swap used",
        &format_bytes(mem.swap_used_bytes),
        "Swap total",
        &format_bytes(mem.swap_total_bytes),
        hero_w,
        t.muted,
        t.tertiary,
        t.text,
    );

    let spec_lines = vec![
        spec_row("Buffers", &format_bytes(mem.buffers_bytes), spec_w, t.muted, t.text),
        spec_row("Reclaimable", &format_bytes(mem.reclaimable_bytes), spec_w, t.muted, t.text),
        spec_row("Shared (Shmem)", &format_bytes(mem.shmem_bytes), spec_w, t.muted, t.text),
        spec_row("Kernel Slab", &format_bytes(mem.slab_bytes), spec_w, t.muted, t.text),
        spec_row("Page Tables", &format_bytes(mem.page_tables_bytes), spec_w, t.muted, t.text),
        spec_row("Dirty", &format_bytes(mem.dirty_bytes), spec_w, t.muted, t.text),
    ];

    render_stats_panel(f, app, hero, spec_lines, stats_area);
}

fn render_swap_gauge(
    f: &mut Frame,
    mem: &MemorySnapshot,
    muted: Color,
    tertiary: Color,
    surface_high: Color,
    surface: Color,
    area: Rect,
) {
    let swap_label = if mem.swap_total_bytes > 0 {
        format!(
            "Swap: {} / {} ({})",
            format_bytes(mem.swap_used_bytes),
            format_bytes(mem.swap_total_bytes),
            format_pct(mem.swap_pct)
        )
    } else {
        "Swap: Disabled".to_string()
    };
    let swap_gauge = Gauge::default()
        .block(
            Block::default()
                .title(Span::styled(swap_label, Style::default().fg(muted)))
                .borders(Borders::NONE)
                .style(Style::default().bg(surface)),
        )
        .gauge_style(Style::default().fg(tertiary).bg(surface_high))
        .percent(mem.swap_pct.round().clamp(0.0, 100.0) as u16);
    f.render_widget(swap_gauge, area);
}

fn render_gpu_detail(f: &mut Frame, app: &mut App, gpu: &GpuSnapshot, area: Rect) {
    let (charts_area, stats_area) = split_detail_header_body(
        f,
        app,
        app.icons().gpu,
        &gpu.display_name,
        &gpu.model,
        app.theme.gpu,
        area,
    );

    let t = &app.theme;
    let icons = app.icons();
    let block = app
        .config
        .border_style
        .apply_to_block(Block::default())
        .border_style(Style::default().fg(t.border))
        .style(Style::default().bg(t.surface));
    let inner = block.inner(charts_area);
    f.render_widget(block, charts_area);

    let util_hist = gpu.util_history.as_vec();
    if inner.height >= 10 {
        let split = Layout::default()
            .direction(Direction::Vertical)
            .constraints([
                Constraint::Percentage(55),
                Constraint::Length(1),
                Constraint::Percentage(45),
            ])
            .split(inner);

        f.render_widget(
            BrailleAreaChart::new(&util_hist, t.gpu, t.gpu_fill)
                .title("GPU Utilization over 1 minute")
                .max_label("100%")
                .max_y(100.0)
                .show_grid(app.config.show_grid)
                .colors(t.grid, t.surface, t.muted),
            split[0],
        );

        let vram_hist = gpu.vram_history.as_vec();
        let vram_max_lbl = if gpu.vram_total_bytes > 0 {
            format_bytes(gpu.vram_total_bytes)
        } else {
            "100%".to_string()
        };
        f.render_widget(
            BrailleAreaChart::new(&vram_hist, t.gpu, t.gpu_fill)
                .title("VRAM Usage over 1 minute")
                .max_label(&vram_max_lbl)
                .max_y(100.0)
                .show_grid(app.config.show_grid)
                .colors(t.grid, t.surface, t.muted),
            split[2],
        );
    } else if inner.height >= 3 {
        f.render_widget(
            BrailleAreaChart::new(&util_hist, t.gpu, t.gpu_fill)
                .title("GPU Utilization over 1 minute")
                .max_label("100%")
                .max_y(100.0)
                .show_grid(app.config.show_grid)
                .colors(t.grid, t.surface, t.muted),
            inner,
        );
    }

    let (hero_w, spec_w) = stats_column_widths(stats_area);
    let mut hero = Vec::new();
    push_hero_pair(
        &mut hero,
        "Utilization",
        &format_pct(gpu.utilization_pct),
        &format!("{} Temperature", icons.temp),
        &gpu.temp_celsius
            .map(|c| format!("{c:.0} °C"))
            .unwrap_or_else(|| "N/A".into()),
        hero_w,
        t.muted,
        t.gpu,
        t.warning,
    );
    hero.push(Line::from(""));
    push_hero_single(
        &mut hero,
        "VRAM Used",
        &format!(
            "{} / {}",
            format_bytes(gpu.vram_used_bytes),
            format_bytes(gpu.vram_total_bytes)
        ),
        t.muted,
        t.text,
    );
    hero.push(Line::from(""));
    push_hero_single(
        &mut hero,
        &format!("{} Power Draw", icons.power),
        &gpu.power_draw_watts
            .map(|w| format!("{w:.1} W"))
            .unwrap_or_else(|| "N/A".into()),
        t.muted,
        t.text,
    );

    let spec_lines = vec![
        spec_row("Vendor", &gpu.vendor, spec_w, t.muted, t.text),
        spec_row("Driver", &gpu.driver_version, spec_w, t.muted, t.text),
        spec_row(
            "Core Clock",
            &gpu.core_clock_mhz
                .map(|m| format!("{m} MHz"))
                .unwrap_or_else(|| "N/A".into()),
            spec_w,
            t.muted,
            t.text,
        ),
        spec_row(
            "Mem Clock",
            &gpu.mem_clock_mhz
                .map(|m| format!("{m} MHz"))
                .unwrap_or_else(|| "N/A".into()),
            spec_w,
            t.muted,
            t.text,
        ),
    ];

    render_stats_panel(f, app, hero, spec_lines, stats_area);
}

fn render_disk_detail(f: &mut Frame, app: &mut App, disk: &DiskSnapshot, area: Rect) {
    let (charts_area, stats_area) = split_detail_header_body(
        f,
        app,
        app.icons().disk,
        &disk.display_name,
        &disk.model,
        app.theme.disk,
        area,
    );

    let t = &app.theme;
    let icons = app.icons();
    let block = app
        .config
        .border_style
        .apply_to_block(Block::default())
        .border_style(Style::default().fg(t.border))
        .style(Style::default().bg(t.surface));
    let inner = block.inner(charts_area);
    f.render_widget(block, charts_area);

    let active_hist = disk.active_history.as_vec();
    if inner.height >= 10 {
        let split = Layout::default()
            .direction(Direction::Vertical)
            .constraints([
                Constraint::Percentage(55),
                Constraint::Length(1),
                Constraint::Percentage(45),
            ])
            .split(inner);

        f.render_widget(
            BrailleAreaChart::new(&active_hist, t.disk, t.disk_fill)
                .title("Active time over 1 minute")
                .max_label("100%")
                .max_y(100.0)
                .show_grid(app.config.show_grid)
                .colors(t.grid, t.surface, t.muted),
            split[0],
        );

        let read_hist = disk.read_history.as_vec();
        let write_hist = disk.write_history.as_vec();
        let peak = disk
            .read_history
            .max_val()
            .max(disk.write_history.max_val())
            .max(1024.0 * 1024.0);
        let max_lbl = format_rate_bytes(peak);
        f.render_widget(
            BrailleAreaChart::new(&read_hist, t.disk, t.disk_fill)
                .secondary(&write_hist, t.tertiary)
                .title("Read / Write transfer rate")
                .max_label(&max_lbl)
                .max_y(peak)
                .show_grid(app.config.show_grid)
                .colors(t.grid, t.surface, t.muted),
            split[2],
        );
    } else if inner.height >= 3 {
        f.render_widget(
            BrailleAreaChart::new(&active_hist, t.disk, t.disk_fill)
                .title("Active time over 1 minute")
                .max_label("100%")
                .max_y(100.0)
                .show_grid(app.config.show_grid)
                .colors(t.grid, t.surface, t.muted),
            inner,
        );
    }

    let mounts = if disk.mount_points.is_empty() {
        "Unmounted".to_string()
    } else {
        disk.mount_points.join(", ")
    };

    let (hero_w, spec_w) = stats_column_widths(stats_area);
    let mut hero = Vec::new();
    push_hero_pair(
        &mut hero,
        "Active time",
        &format_pct(disk.active_pct),
        &format!("{} Temperature", icons.temp),
        &disk
            .temp_celsius
            .map(|c| format!("{c:.0} °C"))
            .unwrap_or_else(|| "N/A".into()),
        hero_w,
        t.muted,
        t.disk,
        t.warning,
    );
    hero.push(Line::from(""));
    push_hero_pair(
        &mut hero,
        "Read speed",
        &format_rate_bytes(disk.read_bytes_per_sec),
        "Write speed",
        &format_rate_bytes(disk.write_bytes_per_sec),
        hero_w,
        t.muted,
        t.disk,
        t.tertiary,
    );

    let spec_lines = vec![
        spec_row("Device", &disk.dev_name, spec_w, t.muted, t.text),
        spec_row("Type", disk.kind.as_str(), spec_w, t.muted, t.text),
        spec_row("Capacity", &format_bytes(disk.capacity_bytes), spec_w, t.muted, t.text),
        spec_row("Total Read", &format_bytes(disk.total_read_bytes), spec_w, t.muted, t.text),
        spec_row("Total Written", &format_bytes(disk.total_written_bytes), spec_w, t.muted, t.text),
        spec_row("Mounts", &mounts, spec_w, t.muted, t.text),
    ];

    render_stats_panel(f, app, hero, spec_lines, stats_area);
}

fn render_network_detail(f: &mut Frame, app: &mut App, net: &NetworkSnapshot, area: Rect) {
    let icons = app.icons();
    let icon = match net.kind {
        NetKind::Wireless => icons.net_wifi,
        NetKind::Wired => icons.net_wired,
        _ => icons.net_other,
    };
    let (charts_area, stats_area) = split_detail_header_body(
        f,
        app,
        icon,
        &net.display_name,
        &net.operstate,
        app.theme.network_tx,
        area,
    );

    let t = &app.theme;
    let block = app
        .config
        .border_style
        .apply_to_block(Block::default())
        .border_style(Style::default().fg(t.border))
        .style(Style::default().bg(t.surface));
    let inner = block.inner(charts_area);
    f.render_widget(block, charts_area);

    let rx_hist = net.rx_history.as_vec();
    let tx_hist = net.tx_history.as_vec();
    let peak = net
        .rx_history
        .max_val()
        .max(net.tx_history.max_val())
        .max(12_500.0);
    let max_lbl = format_rate_bits(peak);

    if inner.height >= 3 {
        f.render_widget(
            BrailleAreaChart::new(&rx_hist, t.network_rx, t.network_fill)
                .secondary(&tx_hist, t.network_tx)
                .title("Throughput over 1 minute (Rx / Tx)")
                .max_label(&max_lbl)
                .max_y(peak)
                .show_grid(app.config.show_grid)
                .colors(t.grid, t.surface, t.muted),
            inner,
        );
    }

    let ipv4 = if net.ipv4_addrs.is_empty() {
        "N/A".to_string()
    } else {
        net.ipv4_addrs.join(", ")
    };
    let ipv6 = if net.ipv6_addrs.is_empty() {
        "N/A".to_string()
    } else {
        net.ipv6_addrs[0].clone()
    };

    let (hero_w, spec_w) = stats_column_widths(stats_area);
    let mut hero = Vec::new();
    push_hero_pair(
        &mut hero,
        "Receive",
        &format_rate_bits(net.rx_bytes_per_sec),
        "Send",
        &format_rate_bits(net.tx_bytes_per_sec),
        hero_w,
        t.muted,
        t.network_rx,
        t.network_tx,
    );
    hero.push(Line::from(""));
    push_hero_pair(
        &mut hero,
        "Total Rx",
        &format_bytes(net.total_rx_bytes),
        "Total Tx",
        &format_bytes(net.total_tx_bytes),
        hero_w,
        t.muted,
        t.text,
        t.text,
    );

    let spec_lines = vec![
        spec_row("Interface", &net.iface, spec_w, t.muted, t.text),
        spec_row("Type", net.kind.as_str(), spec_w, t.muted, t.text),
        spec_row("State", &net.operstate, spec_w, t.muted, t.text),
        spec_row(
            "Link Speed",
            &net.link_speed_mbps
                .map(|m| format!("{m} Mbps"))
                .unwrap_or_else(|| "N/A".into()),
            spec_w,
            t.muted,
            t.text,
        ),
        spec_row("MAC", &net.mac_address, spec_w, t.muted, t.text),
        spec_row("IPv4", &ipv4, spec_w, t.muted, t.text),
        spec_row("IPv6", &ipv6, spec_w, t.muted, t.text),
    ];

    render_stats_panel(f, app, hero, spec_lines, stats_area);
}

fn render_battery_detail(f: &mut Frame, app: &mut App, bat: &BatterySnapshot, area: Rect) {
    let icon = app.icons().battery_for_pct(bat.percentage);
    let (charts_area, stats_area) = split_detail_header_body(
        f,
        app,
        icon,
        &bat.display_name,
        &bat.header_model,
        app.theme.battery,
        area,
    );

    let t = &app.theme;
    let block = app
        .config
        .border_style
        .apply_to_block(Block::default())
        .border_style(Style::default().fg(t.border))
        .style(Style::default().bg(t.surface));
    let inner = block.inner(charts_area);
    f.render_widget(block, charts_area);

    let power_title = if bat.status.eq_ignore_ascii_case("Discharging") {
        "Power Output over 1 minute"
    } else {
        "Power Input over 1 minute"
    };
    let power_hist = bat.power_history.as_vec();
    let peak_w = bat.power_history.max_val();
    let power_max_lbl = format!("{peak_w:.2} W");
    let charge_hist = bat.charge_history.as_vec();

    if inner.height >= 10 {
        let split = Layout::default()
            .direction(Direction::Vertical)
            .constraints([
                Constraint::Percentage(50),
                Constraint::Length(1),
                Constraint::Percentage(50),
            ])
            .split(inner);

        f.render_widget(
            BrailleAreaChart::new(&power_hist, t.battery, t.battery_fill)
                .title(power_title)
                .max_label(&power_max_lbl)
                .max_y(peak_w.max(1.0))
                .show_grid(app.config.show_grid)
                .colors(t.grid, t.surface, t.muted),
            split[0],
        );

        f.render_widget(
            BrailleAreaChart::new(&charge_hist, t.battery, t.battery_fill)
                .title("Battery Charge over 1 minute")
                .max_label("100%")
                .max_y(100.0)
                .show_grid(app.config.show_grid)
                .colors(t.grid, t.surface, t.muted),
            split[2],
        );
    } else if inner.height >= 6 {
        let split = Layout::default()
            .direction(Direction::Vertical)
            .constraints([Constraint::Percentage(50), Constraint::Percentage(50)])
            .split(inner);

        f.render_widget(
            BrailleAreaChart::new(&power_hist, t.battery, t.battery_fill)
                .title(power_title)
                .max_label(&power_max_lbl)
                .max_y(peak_w.max(1.0))
                .show_grid(app.config.show_grid)
                .colors(t.grid, t.surface, t.muted),
            split[0],
        );

        f.render_widget(
            BrailleAreaChart::new(&charge_hist, t.battery, t.battery_fill)
                .title("Battery Charge over 1 minute")
                .max_label("100%")
                .max_y(100.0)
                .show_grid(app.config.show_grid)
                .colors(t.grid, t.surface, t.muted),
            split[1],
        );
    } else if inner.height >= 3 {
        f.render_widget(
            BrailleAreaChart::new(&charge_hist, t.battery, t.battery_fill)
                .title("Battery Charge over 1 minute")
                .max_label("100%")
                .max_y(100.0)
                .show_grid(app.config.show_grid)
                .colors(t.grid, t.surface, t.muted),
            inner,
        );
    }

    let pct_color = if bat.percentage <= 15.0 {
        t.error
    } else if bat.percentage <= 30.0 {
        t.warning
    } else {
        t.battery
    };

    let (hero_w, spec_w) = stats_column_widths(stats_area);
    let mut hero = Vec::new();
    push_hero_pair(
        &mut hero,
        "Percentage",
        &format_pct(bat.percentage),
        "Energy",
        &bat.energy_wh
            .map(|w| format!("{w:.1} Wh"))
            .unwrap_or_else(|| "N/A".into()),
        hero_w,
        t.muted,
        pct_color,
        t.text,
    );
    hero.push(Line::from(""));
    push_hero_pair(
        &mut hero,
        "Voltage",
        &bat.voltage_v
            .map(|v| format!("{v:.1} V"))
            .unwrap_or_else(|| "N/A".into()),
        "Power",
        &format!("{:.2} W", bat.power_watts),
        hero_w,
        t.muted,
        t.text,
        t.text,
    );
    hero.push(Line::from(""));
    push_hero_pair(
        &mut hero,
        "State",
        &bat.status,
        "Charge Cycles",
        &bat.cycle_count
            .map(|c| c.to_string())
            .unwrap_or_else(|| "N/A".into()),
        hero_w,
        t.muted,
        t.text,
        t.text,
    );

    let mut spec_lines = vec![
        spec_row(
            "Serial",
            bat.serial.as_deref().unwrap_or("N/A"),
            spec_w,
            t.muted,
            t.text,
        ),
        spec_row("Type", &bat.supply_type, spec_w, t.muted, t.text),
        spec_row(
            "Powering System",
            if bat.powering_system { "Yes" } else { "No" },
            spec_w,
            t.muted,
            t.text,
        ),
        spec_row("Technology", &bat.technology, spec_w, t.muted, t.text),
        spec_row(
            "Capacity",
            &bat.health_pct
                .map(|h| format!("{h:.0}%"))
                .unwrap_or_else(|| "N/A".into()),
            spec_w,
            t.muted,
            t.text,
        ),
        spec_row(
            "Energy Full",
            &bat.energy_full_wh
                .map(|w| format!("{w:.1} Wh"))
                .unwrap_or_else(|| "N/A".into()),
            spec_w,
            t.muted,
            t.text,
        ),
        spec_row(
            "Energy Full (design)",
            &bat.energy_full_design_wh
                .map(|w| format!("{w:.1} Wh"))
                .unwrap_or_else(|| "N/A".into()),
            spec_w,
            t.muted,
            t.text,
        ),
        spec_row(
            "Voltage min (design)",
            &bat.voltage_min_design_v
                .map(|v| format!("{v:.1} V"))
                .unwrap_or_else(|| "N/A".into()),
            spec_w,
            t.muted,
            t.text,
        ),
        spec_row(
            "Charge Threshold",
            bat.charge_threshold.as_deref().unwrap_or("N/A"),
            spec_w,
            t.muted,
            t.text,
        ),
    ];
    if let Some(secs) = bat.time_remaining_secs {
        spec_lines.push(spec_row(
            "Est. Time",
            &format_duration_hm(secs),
            spec_w,
            t.muted,
            t.text,
        ));
    }

    render_stats_panel(f, app, hero, spec_lines, stats_area);
}

fn stats_column_widths(stats_area: Rect) -> (usize, usize) {
    let inner_w = stats_area.width.saturating_sub(4) as usize;
    if stats_area.width >= 56 && stats_area.height <= 14 {
        let avail = inner_w.saturating_sub(3);
        let left = (avail * 48 / 100).max(16);
        let right = avail.saturating_sub(left).max(16);
        (left, right)
    } else {
        (inner_w.max(16), inner_w.max(16))
    }
}

fn render_stats_panel(
    f: &mut Frame,
    app: &App,
    mut hero_lines: Vec<Line<'static>>,
    spec_lines: Vec<Line<'static>>,
    area: Rect,
) {
    let t = &app.theme;
    let block = app
        .config
        .border_style
        .apply_to_block(Block::default())
        .border_style(Style::default().fg(t.border))
        .style(Style::default().bg(t.surface));
    let inner = block.inner(area);
    f.render_widget(block, area);

    let padded = Rect {
        x: inner.x.saturating_add(1),
        y: inner.y,
        width: inner.width.saturating_sub(2),
        height: inner.height,
    };
    if padded.width < 12 || padded.height < 2 {
        return;
    }

    let stacked_needed = hero_lines.len() + 1 + spec_lines.len();
    if area.height <= 14 && padded.width >= 52 && (padded.height as usize) < stacked_needed {
        // Wide & short bottom panel: render Hero Metrics on Left and Hardware Specs on Right!
        let avail = (padded.width as usize).saturating_sub(3);
        let left_w = ((avail * 48 / 100).max(16)) as u16;
        let cols = Layout::default()
            .direction(Direction::Horizontal)
            .constraints([
                Constraint::Length(left_w),
                Constraint::Length(3),
                Constraint::Min(16),
            ])
            .split(padded);

        if hero_lines.len() > padded.height as usize {
            hero_lines.retain(|l| !l.spans.is_empty());
        }

        f.render_widget(
            Paragraph::new(hero_lines).style(Style::default().bg(t.surface)),
            cols[0],
        );

        let div_lines: Vec<Line<'static>> = (0..cols[1].height)
            .map(|_| Line::from(Span::styled(" │ ", Style::default().fg(t.grid))))
            .collect();
        f.render_widget(
            Paragraph::new(div_lines).style(Style::default().bg(t.surface)),
            cols[1],
        );

        f.render_widget(
            Paragraph::new(spec_lines).style(Style::default().bg(t.surface)),
            cols[2],
        );
        return;
    }

    if stacked_needed > padded.height as usize {
        hero_lines.retain(|l| !l.spans.is_empty());
    }

    let mut combined = hero_lines;
    combined.push(divider_line(padded.width as usize, t.grid));
    combined.extend(spec_lines);

    f.render_widget(
        Paragraph::new(combined).style(Style::default().bg(t.surface)),
        padded,
    );
}

#[allow(clippy::too_many_arguments)]
fn push_hero_pair(
    lines: &mut Vec<Line<'static>>,
    l1: &str,
    v1: &str,
    l2: &str,
    v2: &str,
    width: usize,
    muted: Color,
    fg1: Color,
    fg2: Color,
) {
    let col = (width / 2).max(12);
    lines.push(Line::from(vec![
        Span::styled(format!("{l1:<col$}"), Style::default().fg(muted)),
        Span::styled(l2.to_string(), Style::default().fg(muted)),
    ]));
    lines.push(Line::from(vec![
        Span::styled(
            format!("{v1:<col$}"),
            Style::default().fg(fg1).add_modifier(Modifier::BOLD),
        ),
        Span::styled(
            v2.to_string(),
            Style::default().fg(fg2).add_modifier(Modifier::BOLD),
        ),
    ]));
}

#[allow(clippy::too_many_arguments)]
fn push_hero_triple(
    lines: &mut Vec<Line<'static>>,
    l1: &str,
    v1: &str,
    l2: &str,
    v2: &str,
    l3: &str,
    v3: &str,
    width: usize,
    muted: Color,
    fg: Color,
) {
    let col = (width / 3).max(9);
    lines.push(Line::from(vec![
        Span::styled(format!("{l1:<col$}"), Style::default().fg(muted)),
        Span::styled(format!("{l2:<col$}"), Style::default().fg(muted)),
        Span::styled(l3.to_string(), Style::default().fg(muted)),
    ]));
    lines.push(Line::from(vec![
        Span::styled(
            format!("{v1:<col$}"),
            Style::default().fg(fg).add_modifier(Modifier::BOLD),
        ),
        Span::styled(
            format!("{v2:<col$}"),
            Style::default().fg(fg).add_modifier(Modifier::BOLD),
        ),
        Span::styled(
            v3.to_string(),
            Style::default().fg(fg).add_modifier(Modifier::BOLD),
        ),
    ]));
}

fn push_hero_single(
    lines: &mut Vec<Line<'static>>,
    label: &str,
    value: &str,
    muted: Color,
    fg: Color,
) {
    lines.push(Line::from(Span::styled(
        label.to_string(),
        Style::default().fg(muted),
    )));
    lines.push(Line::from(Span::styled(
        value.to_string(),
        Style::default().fg(fg).add_modifier(Modifier::BOLD),
    )));
}

fn divider_line(width: usize, color: Color) -> Line<'static> {
    Line::from(Span::styled(
        "─".repeat(width.max(8)),
        Style::default().fg(color),
    ))
}

fn spec_row(label: &str, value: &str, width: usize, muted: Color, fg: Color) -> Line<'static> {
    let label_str = format!("{label}:");
    let lw = label_str.chars().count();
    let max_vw = width.saturating_sub(lw + 2).max(6);
    let val_str = truncate_ellipsis(value, max_vw);
    let vw = val_str.chars().count();
    let gap = width.saturating_sub(lw + vw).max(1);

    Line::from(vec![
        Span::styled(label_str, Style::default().fg(muted)),
        Span::raw(" ".repeat(gap)),
        Span::styled(val_str, Style::default().fg(fg)),
    ])
}

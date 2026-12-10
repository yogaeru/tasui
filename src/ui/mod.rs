pub mod apps;
pub mod format;
pub mod icons;
pub mod modals;
pub mod performance;
pub mod widgets;

use ratatui::Frame;
use ratatui::layout::{Alignment, Constraint, Direction, Layout, Rect};
use ratatui::style::{Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::{Block, Paragraph};

use crate::app::{ActiveTab, App, VimPending};

pub const MIN_TERMINAL_WIDTH: u16 = 90;
pub const MIN_TERMINAL_HEIGHT: u16 = 24;

pub fn render(f: &mut Frame, app: &mut App) {
    let area = f.area();
    let t = &app.theme;

    // Paint root background
    f.render_widget(Block::default().style(Style::default().bg(t.background)), area);

    // Built-in Minimum Terminal Size Gate
    if area.width < MIN_TERMINAL_WIDTH || area.height < MIN_TERMINAL_HEIGHT {
        render_min_size_gate(f, app, area);
        return;
    }

    let layout = Layout::default()
        .direction(Direction::Vertical)
        .constraints([
            Constraint::Length(1),
            Constraint::Min(8),
            Constraint::Length(1),
        ])
        .split(area);

    render_top_bar(f, app, layout[0]);

    match app.tab {
        ActiveTab::Performance => performance::render(f, app, layout[1]),
        ActiveTab::Apps => apps::render(f, app, layout[1]),
    }

    render_footer(f, app, layout[2]);
    modals::render(f, app, area);
}

fn render_min_size_gate(f: &mut Frame, app: &App, area: Rect) {
    let t = &app.theme;
    let icons = app.icons();

    if area.width < 36 || area.height < 8 {
        let msg = format!(
            "{} Too small ({}x{} < {}x{})",
            icons.warn, area.width, area.height, MIN_TERMINAL_WIDTH, MIN_TERMINAL_HEIGHT
        );
        f.render_widget(
            Paragraph::new(Span::styled(
                msg,
                Style::default().fg(t.warning).add_modifier(Modifier::BOLD),
            ))
            .alignment(Alignment::Center)
            .style(Style::default().bg(t.background)),
            area,
        );
        return;
    }

    let box_w = 54u16.min(area.width.saturating_sub(2));
    let box_h = 9u16.min(area.height.saturating_sub(2));
    let v = Layout::default()
        .direction(Direction::Vertical)
        .constraints([
            Constraint::Length(area.height.saturating_sub(box_h) / 2),
            Constraint::Length(box_h),
            Constraint::Min(0),
        ])
        .split(area);
    let h = Layout::default()
        .direction(Direction::Horizontal)
        .constraints([
            Constraint::Length(area.width.saturating_sub(box_w) / 2),
            Constraint::Length(box_w),
            Constraint::Min(0),
        ])
        .split(v[1]);

    let block = app
        .config
        .border_style
        .apply_to_block(Block::default().title(Span::styled(
            format!(" {} Terminal Too Small ", icons.warn),
            Style::default().fg(t.warning).add_modifier(Modifier::BOLD),
        )))
        .border_style(Style::default().fg(t.warning))
        .style(Style::default().bg(t.surface));
    let inner = block.inner(h[1]);
    f.render_widget(block, h[1]);

    let w_color = if area.width < MIN_TERMINAL_WIDTH {
        t.error
    } else {
        t.secondary
    };
    let h_color = if area.height < MIN_TERMINAL_HEIGHT {
        t.error
    } else {
        t.secondary
    };

    let lines = vec![
        Line::from(""),
        Line::from(vec![
            Span::styled("Current:  ", Style::default().fg(t.muted)),
            Span::styled(
                format!("{}w", area.width),
                Style::default().fg(w_color).add_modifier(Modifier::BOLD),
            ),
            Span::styled(" × ", Style::default().fg(t.muted)),
            Span::styled(
                format!("{}h", area.height),
                Style::default().fg(h_color).add_modifier(Modifier::BOLD),
            ),
        ]),
        Line::from(vec![
            Span::styled("Minimum:  ", Style::default().fg(t.muted)),
            Span::styled(
                format!("{MIN_TERMINAL_WIDTH}w × {MIN_TERMINAL_HEIGHT}h"),
                Style::default().fg(t.text).add_modifier(Modifier::BOLD),
            ),
        ]),
        Line::from(""),
        Line::from(Span::styled(
            "Resize your terminal window to continue",
            Style::default().fg(t.muted),
        )),
        Line::from(Span::styled(
            "Press q or Ctrl+c to quit",
            Style::default().fg(t.primary),
        )),
    ];

    f.render_widget(
        Paragraph::new(lines)
            .alignment(Alignment::Center)
            .style(Style::default().bg(t.surface)),
        inner,
    );
}

fn render_top_bar(f: &mut Frame, app: &mut App, area: Rect) {
    let t = &app.theme;
    let icons = app.icons();
    let split = Layout::default()
        .direction(Direction::Horizontal)
        .constraints([
            Constraint::Length(20),
            Constraint::Min(28),
            Constraint::Length(24),
        ])
        .split(area);

    app.hit_map.sidebar_toggle = split[0];
    app.hit_map.pause_toggle = split[2];

    let left_label = if app.tab == ActiveTab::Performance {
        if app.perf.sidebar_visible {
            format!(" {} [b] Sidebar {}", icons.sidebar, icons.chevron_down)
        } else {
            format!(" {} [b] Sidebar {}", icons.sidebar, icons.chevron_right)
        }
    } else {
        format!(" {} tasui", icons.perf)
    };
    f.render_widget(
        Paragraph::new(Span::styled(left_label, Style::default().fg(t.muted)))
            .style(Style::default().bg(t.surface_dim)),
        split[0],
    );

    let perf_style = if app.tab == ActiveTab::Performance {
        Style::default()
            .fg(t.on_primary_container)
            .bg(t.primary_container)
            .add_modifier(Modifier::BOLD)
    } else {
        Style::default().fg(t.muted).bg(t.surface_dim)
    };
    let apps_style = if app.tab == ActiveTab::Apps {
        Style::default()
            .fg(t.on_primary_container)
            .bg(t.primary_container)
            .add_modifier(Modifier::BOLD)
    } else {
        Style::default().fg(t.muted).bg(t.surface_dim)
    };

    let perf_txt = format!(" {} 1: Performance ", icons.perf);
    let apps_txt = format!(" {} 2: Apps ", icons.apps);
    let pw = perf_txt.chars().count() as u16;
    let aw = apps_txt.chars().count() as u16;
    let total_tab_w = pw + 2 + aw;
    let tab_x = split[1].x + split[1].width.saturating_sub(total_tab_w) / 2;

    app.hit_map.tab_perf = Rect {
        x: tab_x,
        y: split[1].y,
        width: pw,
        height: 1,
    };
    app.hit_map.tab_apps = Rect {
        x: tab_x + pw + 2,
        y: split[1].y,
        width: aw,
        height: 1,
    };

    let tabs_line = Line::from(vec![
        Span::styled(perf_txt, perf_style),
        Span::styled("  ", Style::default().bg(t.surface_dim)),
        Span::styled(apps_txt, apps_style),
    ]);
    f.render_widget(
        Paragraph::new(tabs_line)
            .alignment(Alignment::Center)
            .style(Style::default().bg(t.surface_dim)),
        split[1],
    );

    let status_txt = if app.paused {
        format!(
            " {} [p] PAUSED  {:.1}s ",
            icons.pause,
            app.interval_ms as f64 / 1000.0
        )
    } else {
        format!(
            " {} [p] Live    {:.1}s ",
            icons.play,
            app.interval_ms as f64 / 1000.0
        )
    };
    let status_fg = if app.paused { t.warning } else { t.secondary };
    f.render_widget(
        Paragraph::new(Span::styled(status_txt, Style::default().fg(status_fg)))
            .alignment(Alignment::Right)
            .style(Style::default().bg(t.surface_dim)),
        split[2],
    );
}

fn render_footer(f: &mut Frame, app: &App, area: Rect) {
    let t = &app.theme;
    let icons = app.icons();
    if let Some(toast) = &app.toast {
        let style = if toast.is_error {
            Style::default()
                .fg(t.on_error_container)
                .bg(t.error_container)
                .add_modifier(Modifier::BOLD)
        } else {
            Style::default()
                .fg(t.on_secondary_container)
                .bg(t.secondary_container)
                .add_modifier(Modifier::BOLD)
        };
        f.render_widget(
            Paragraph::new(format!(" {}", toast.message)).style(style),
            area,
        );
        return;
    }

    let pending_hint = match app.pending {
        VimPending::None => "",
        VimPending::G => "[g..] ",
        VimPending::Z => "[z..] ",
    };

    let text = match app.tab {
        ActiveTab::Performance => format!(
            " {pending_hint}j/k:Device  v:Per-Core  b:Sidebar  +/-:Rate  p:Pause  {} c:Theme  R:Reload  ?:Help  q:Quit",
            icons.theme
        ),
        ActiveTab::Apps => format!(
            " {pending_hint}j/k:Move  h/l:Fold  /:Search  o/r:Sort  t:Stop  K:Kill  s:Signal  Enter:Details  {} c:Theme  ?:Help",
            icons.theme
        ),
    };

    f.render_widget(
        Paragraph::new(Span::styled(text, Style::default().fg(t.muted)))
            .style(Style::default().bg(t.surface_dim)),
        area,
    );
}

#[cfg(test)]
mod tests {
    use super::*;
    use ratatui::Terminal;
    use ratatui::backend::TestBackend;

    use crate::config::{BorderKind, Config};
    use crate::metrics::battery::BatterySnapshot;
    use crate::metrics::cpu::{CpuSnapshot, CpuStaticInfo};
    use crate::metrics::disk::{DiskKind, DiskSnapshot};
    use crate::metrics::gpu::GpuSnapshot;
    use crate::metrics::memory::MemorySnapshot;
    use crate::metrics::network::{NetKind, NetworkSnapshot};
    use crate::metrics::process::{AppGroup, ProcessEntry, ProcessSnapshot};
    use crate::metrics::{DeviceKind, RingBuffer, TelemetrySnapshot};
    use crate::theme::Theme;

    fn sample_snapshot() -> TelemetrySnapshot {
        let mut cpu_hist = RingBuffer::new(60);
        let mut temp_hist = RingBuffer::new(60);
        for i in 0..30 {
            cpu_hist.push((i as f64 * 2.5) % 100.0);
            temp_hist.push(55.0 + (i as f64 % 15.0));
        }

        let mut mem_hist = RingBuffer::new(60);
        mem_hist.push(44.0);

        let mut disk_hist = RingBuffer::new(60);
        disk_hist.push(12.0);

        let mut net_rx = RingBuffer::new(60);
        net_rx.push(87_000.0);
        let mut net_tx = RingBuffer::new(60);
        net_tx.push(29_000.0);

        let proc_entry = ProcessEntry {
            pid: 17531,
            ppid: 17414,
            name: "Helium Browser".into(),
            comm: "helium".into(),
            cmdline: "/opt/helium-browser-bin/helium --type=renderer --crashpad-handler-pid=17403 --enable-crash-reporter=,Arch Linux --ozone-platform=wayland --lang=en-US --num-raster-threads=4 --shared-files=v8_context_snapshot_data:100".into(),
            state: 'S',
            uid: 1000,
            threads: 29,
            cpu_pct: 1.5,
            memory_bytes: 382 * 1024 * 1024,
            swap_bytes: 54 * 1024 * 1024,
            drive_bytes_per_sec: 32_768.0,
            gpu_pct: 21.0,
            gpu_mem_bytes: 120 * 1024 * 1024,
            cgroup: "0::/user.slice/user-1000.slice/user@1000.service/app.slice/app-umbriel-1630-1.scope".into(),
        };

        TelemetrySnapshot {
            cpu: CpuSnapshot {
                static_info: CpuStaticInfo {
                    model_name: "12th Gen Intel Core i5-12450HX".into(),
                    base_speed_ghz: Some(2.4),
                    sockets: 1,
                    physical_cores: 8,
                    logical_cpus: 12,
                    virtualization: "KVM / Intel VT-x".into(),
                    is_vm: false,
                    l1_cache_bytes: 704 * 1024,
                    l2_cache_bytes: 7 * 1024 * 1024,
                    l3_cache_bytes: 12 * 1024 * 1024,
                    cpufreq_driver: "intel_pstate".into(),
                    cpufreq_governor: "powersave".into(),
                    power_preference: "performance".into(),
                },
                utilization_pct: 5.0,
                per_core_pct: vec![5.0; 12],
                current_speed_ghz: 4.31,
                power_draw_watts: Some(19.6),
                temp_celsius: Some(68.0),
                uptime_secs: 7933,
                processes_total: 427,
                threads_total: 1725,
                open_fds: 15390,
                util_history: cpu_hist.clone(),
                temp_history: temp_hist,
                per_core_history: vec![cpu_hist; 12],
                total_cpu_ticks_delta: 1000,
            },
            memory: MemorySnapshot {
                total_bytes: 16 * 1024 * 1024 * 1024,
                available_bytes: 9 * 1024 * 1024 * 1024,
                in_use_bytes: 7 * 1024 * 1024 * 1024,
                buffers_bytes: 512 * 1024 * 1024,
                cached_bytes: 5 * 1024 * 1024 * 1024,
                reclaimable_bytes: 256 * 1024 * 1024,
                shmem_bytes: 128 * 1024 * 1024,
                committed_bytes: 10 * 1024 * 1024 * 1024,
                dirty_bytes: 4 * 1024 * 1024,
                page_tables_bytes: 32 * 1024 * 1024,
                slab_bytes: 256 * 1024 * 1024,
                swap_total_bytes: 8 * 1024 * 1024 * 1024,
                swap_used_bytes: 2400 * 1024 * 1024,
                usage_pct: 44.0,
                swap_pct: 30.0,
                usage_history: mem_hist.clone(),
                swap_history: mem_hist,
            },
            gpus: vec![GpuSnapshot {
                display_name: "GPU 0".into(),
                model: "NVIDIA GeForce RTX 3050".into(),
                vendor: "NVIDIA".into(),
                driver_version: "565.57".into(),
                utilization_pct: 21.0,
                vram_used_bytes: 1200 * 1024 * 1024,
                vram_total_bytes: 4096 * 1024 * 1024,
                vram_pct: 40.0,
                temp_celsius: Some(54.0),
                power_draw_watts: Some(25.0),
                core_clock_mhz: Some(1500),
                mem_clock_mhz: Some(6000),
                util_history: disk_hist.clone(),
                vram_history: disk_hist.clone(),
            }],
            disks: vec![DiskSnapshot {
                dev_name: "nvme0n1".into(),
                display_name: "NVMe 0 (nvme0n1)".into(),
                model: "ZHITAI Ti600 1TB".into(),
                kind: DiskKind::Nvme,
                capacity_bytes: 1000 * 1024 * 1024 * 1024,
                active_pct: 1.0,
                read_bytes_per_sec: 1024.0,
                write_bytes_per_sec: 2048.0,
                total_read_bytes: 10 * 1024 * 1024 * 1024,
                total_written_bytes: 20 * 1024 * 1024 * 1024,
                temp_celsius: Some(44.0),
                mount_points: vec!["/".into()],
                active_history: disk_hist.clone(),
                read_history: disk_hist.clone(),
                write_history: disk_hist,
            }],
            networks: vec![NetworkSnapshot {
                iface: "wlan0".into(),
                display_name: "Wireless (wlan0)".into(),
                kind: NetKind::Wireless,
                operstate: "Connected".into(),
                is_up: true,
                link_speed_mbps: Some(866),
                mac_address: "aa:bb:cc:dd:ee:ff".into(),
                ipv4_addrs: vec!["192.168.1.50".into()],
                ipv6_addrs: vec!["fe80::1".into()],
                rx_bytes_per_sec: 87_000.0,
                tx_bytes_per_sec: 29_000.0,
                total_rx_bytes: 1_000_000,
                total_tx_bytes: 500_000,
                rx_history: net_rx,
                tx_history: net_tx,
            }],
            batteries: vec![BatterySnapshot {
                sys_name: "BAT1".into(),
                display_name: "Battery".into(),
                manufacturer: "BYD".into(),
                model: "L23B4PK4".into(),
                header_model: "BYD L23B4PK4".into(),
                serial: Some("1367".into()),
                supply_type: "Battery".into(),
                powering_system: true,
                technology: "Lithium Polymer".into(),
                status: "Not charging".into(),
                percentage: 77.0,
                health_pct: Some(97.1),
                energy_wh: Some(45.1),
                energy_full_wh: Some(58.3),
                energy_full_design_wh: Some(60.0),
                voltage_v: Some(16.1),
                voltage_min_design_v: Some(15.4),
                power_watts: 0.0,
                cycle_count: Some(145),
                charge_threshold: Some("Firmware".into()),
                time_remaining_secs: None,
                power_history: {
                    let mut rb = RingBuffer::new(60);
                    rb.push(0.0);
                    rb
                },
                charge_history: {
                    let mut rb = RingBuffer::new(60);
                    rb.push(77.0);
                    rb
                },
            }],
            processes: ProcessSnapshot {
                total_processes: 413,
                running_apps_count: 1,
                apps: vec![AppGroup {
                    id: "helium".into(),
                    name: "Helium Browser".into(),
                    root_pids: vec![17531],
                    all_pids: vec![17531],
                    children: vec![proc_entry.clone()],
                    cpu_pct: 1.5,
                    memory_bytes: 382 * 1024 * 1024,
                    swap_bytes: 54 * 1024 * 1024,
                    drive_bytes_per_sec: 32_768.0,
                    gpu_pct: 21.0,
                    gpu_mem_bytes: 120 * 1024 * 1024,
                }],
                process_tree: vec![],
                flat_processes: vec![proc_entry],
            },
            has_gpu: true,
        }
    }

    #[test]
    fn min_size_gate_renders_gracefully() {
        for (w, h) in [(20u16, 5u16), (80, 22)] {
            let backend = TestBackend::new(w, h);
            let mut terminal = Terminal::new(backend).unwrap();
            let mut app = App::new(
                Config::default(),
                None,
                Theme::default_dark(),
                None,
                ActiveTab::Performance,
                1000,
                None,
            );
            terminal.draw(|f| render(f, &mut app)).unwrap();
            let buf = terminal.backend().buffer().clone();
            let flat: String = buf.content().iter().map(|c| c.symbol()).collect();
            if w >= 36 {
                assert!(flat.contains("Terminal Too Small"));
            } else {
                assert!(flat.contains("Too small"));
            }
        }
    }

    #[test]
    fn small_window_gpu_and_disk_charts_and_specs_visible() {
        for (w, h) in [(94u16, 24u16), (104, 26)] {
            let backend = TestBackend::new(w, h);
            let mut terminal = Terminal::new(backend).unwrap();
            let mut app = App::new(
                Config::default(),
                None,
                Theme::default_dark(),
                None,
                ActiveTab::Performance,
                1000,
                None,
            );
            app.apply_snapshot(sample_snapshot());

            // GPU view (device index 2): must show chart title, Braille dots, AND all specs
            app.perf.selected_device = 2;
            terminal.draw(|f| render(f, &mut app)).unwrap();
            let buf = terminal.backend().buffer().clone();
            let flat: String = buf.content().iter().map(|c| c.symbol()).collect();
            assert!(flat.contains("GPU Utilization"), "missing GPU chart title at {w}x{h}");
            assert!(flat.contains("NVIDIA"), "missing GPU Vendor spec at {w}x{h}");
            assert!(flat.contains("Driver"), "missing GPU Driver spec at {w}x{h}");
            assert!(flat.contains("Core Clock"), "missing GPU Core Clock spec at {w}x{h}");
            assert!(flat.contains("Mem Clock"), "missing GPU Mem Clock spec at {w}x{h}");

            // Disk view (device index 3): must show chart title AND specs
            app.perf.selected_device = 3;
            terminal.draw(|f| render(f, &mut app)).unwrap();
            let buf = terminal.backend().buffer().clone();
            let flat: String = buf.content().iter().map(|c| c.symbol()).collect();
            assert!(flat.contains("Active time"), "missing Disk chart title at {w}x{h}");
            assert!(flat.contains("Capacity"), "missing Disk Capacity spec at {w}x{h}");
            assert!(flat.contains("Mounts"), "missing Disk Mounts spec at {w}x{h}");

            // Battery view (device index 5): must show chart title AND key battery specs
            app.perf.selected_device = 5;
            terminal.draw(|f| render(f, &mut app)).unwrap();
            let buf = terminal.backend().buffer().clone();
            let flat: String = buf.content().iter().map(|c| c.symbol()).collect();
            assert!(flat.contains("Battery Charge"), "missing Battery chart title at {w}x{h}");
            assert!(flat.contains("BYD L23B4PK4"), "missing Battery model at {w}x{h}");
            assert!(flat.contains("77%"), "missing Battery percentage at {w}x{h}");
            assert!(flat.contains("45.1 Wh"), "missing Battery energy at {w}x{h}");
            assert!(flat.contains("16.1 V"), "missing Battery voltage at {w}x{h}");
            assert!(flat.contains("Lithium Polymer"), "missing Battery technology at {w}x{h}");
        }
    }

    #[test]
    fn render_smoke_all_tabs_presets_borders_and_modals() {
        for border in [
            BorderKind::Rounded,
            BorderKind::Plain,
            BorderKind::Double,
            BorderKind::Thick,
            BorderKind::None,
        ] {
            for (w, h) in [(100u16, 30u16), (140, 40), (180, 50)] {
                let cfg = Config {
                    border_style: border,
                    ..Default::default()
                };
                let theme = Theme::from_preset("catppuccin-mocha").unwrap();
                let backend = TestBackend::new(w, h);
                let mut terminal = Terminal::new(backend).unwrap();
                let mut app = App::new(cfg, None, theme, None, ActiveTab::Performance, 1000, None);
                app.apply_snapshot(sample_snapshot());

                assert!(!app.perf.devices.iter().any(|d| matches!(d, DeviceKind::Gpu(99))));

                for dev_idx in 0..app.perf.devices.len() {
                    app.perf.selected_device = dev_idx;
                    terminal.draw(|f| render(f, &mut app)).unwrap();
                }

                // Check left sidebar column layout: CPU card must not include GHz or bullet-joined temp
                app.perf.selected_device = 0;
                terminal.draw(|f| render(f, &mut app)).unwrap();
                let sb_buf = terminal.backend().buffer().clone();
                let sb_w = app.perf.left_sidebar_width;
                let mut sb_text = String::new();
                for y in 0..sb_buf.area.height {
                    for x in 0..sb_w.min(sb_buf.area.width) {
                        sb_text.push_str(sb_buf.cell((x, y)).unwrap().symbol());
                    }
                    sb_text.push('\n');
                }
                assert!(!sb_text.contains("4.31 GHz"));
                assert!(!sb_text.contains("• 68°C"));
                assert!(sb_text.contains("68°C"));

                app.perf.selected_device = 0;
                app.perf.cpu_per_core = true;
                terminal.draw(|f| render(f, &mut app)).unwrap();
                let per_core_buf = terminal.backend().buffer().clone();
                let per_core_flat: String = per_core_buf.content().iter().map(|c| c.symbol()).collect();
                assert!(per_core_flat.contains("CPU 0"));
                assert!(per_core_flat.contains("CPU 1"));
                assert!(!per_core_flat.contains("%CPU"));

                app.switch_tab(ActiveTab::Apps);
                terminal.draw(|f| render(f, &mut app)).unwrap();
                let apps_buf = terminal.backend().buffer().clone();
                let apps_flat: String = apps_buf.content().iter().map(|c| c.symbol()).collect();
                assert!(apps_flat.contains("GPU"));
                assert!(apps_flat.contains("GPU Mem"));
                assert!(!app.hit_map.apps_headers.is_empty());

                app.apps.selected_idx = 1;
                app.open_kill_confirm(libc::SIGTERM, "SIGTERM");
                terminal.draw(|f| render(f, &mut app)).unwrap();

                app.open_signal_picker();
                terminal.draw(|f| render(f, &mut app)).unwrap();

                app.open_details_modal();
                terminal.draw(|f| render(f, &mut app)).unwrap();

                app.open_theme_picker();
                terminal.draw(|f| render(f, &mut app)).unwrap();

                app.modal = crate::app::ModalState::Help { scroll: 0 };
                terminal.draw(|f| render(f, &mut app)).unwrap();
            }
        }
    }

    #[test]
    fn uniform_sidebar_cards_and_gapless_per_core_grid() {
        let mut snap = sample_snapshot();
        // Add extra network interfaces so we have 10 devices total -> all 10 fit in compact sidebar at 140x42
        for idx in 1..=4 {
            snap.networks.push(NetworkSnapshot {
                iface: format!("eth{idx}"),
                display_name: format!("Wired (eth{idx})"),
                kind: NetKind::Wired,
                operstate: if idx % 2 == 0 { "Unavailable" } else { "Connected" }.into(),
                is_up: idx % 2 != 0,
                link_speed_mbps: None,
                mac_address: "00:11:22:33:44:55".into(),
                ipv4_addrs: vec![],
                ipv6_addrs: vec![],
                rx_bytes_per_sec: 0.0,
                tx_bytes_per_sec: 0.0,
                total_rx_bytes: 0,
                total_tx_bytes: 0,
                rx_history: RingBuffer::new(60),
                tx_history: RingBuffer::new(60),
            });
        }

        let backend = TestBackend::new(140, 42);
        let mut terminal = Terminal::new(backend).unwrap();
        let mut app = App::new(
            Config::default(),
            None,
            Theme::default_dark(),
            None,
            ActiveTab::Performance,
            1000,
            None,
        );
        app.apply_snapshot(snap.clone());
        app.perf.cpu_per_core = true;
        terminal.draw(|f| render(f, &mut app)).unwrap();

        // Compact 3-row cards fit all 10 devices simultaneously at 140x42
        assert_eq!(app.hit_map.device_cards.len(), 10);
        assert!(app.hit_map.device_cards.iter().all(|(r, _)| r.height == 3));

        // Add 6 more network interfaces (16 devices total) -> sidebar scrolls cleanly with uniform 3-row cards
        for idx in 5..=10 {
            snap.networks.push(NetworkSnapshot {
                iface: format!("eth{idx}"),
                display_name: format!("Wired (eth{idx})"),
                kind: NetKind::Wired,
                operstate: "Unavailable".into(),
                is_up: false,
                link_speed_mbps: None,
                mac_address: "00:11:22:33:44:55".into(),
                ipv4_addrs: vec![],
                ipv6_addrs: vec![],
                rx_bytes_per_sec: 0.0,
                tx_bytes_per_sec: 0.0,
                total_rx_bytes: 0,
                total_tx_bytes: 0,
                rx_history: RingBuffer::new(60),
                tx_history: RingBuffer::new(60),
            });
        }
        app.apply_snapshot(snap);
        terminal.draw(|f| render(f, &mut app)).unwrap();

        // Every rendered sidebar card must have identical height (3) and uniform spacing
        let first_h = app.hit_map.device_cards[0].0.height;
        assert_eq!(first_h, 3);
        assert!(app.hit_map.device_cards.iter().all(|(r, _)| r.height == first_h));
        if app.hit_map.device_cards.len() >= 3 {
            let gap0 = app.hit_map.device_cards[1].0.y
                - (app.hit_map.device_cards[0].0.y + app.hit_map.device_cards[0].0.height);
            let gap1 = app.hit_map.device_cards[2].0.y
                - (app.hit_map.device_cards[1].0.y + app.hit_map.device_cards[1].0.height);
            assert_eq!(gap0, gap1);
        }

        let buf = terminal.backend().buffer().clone();
        let flat: String = buf.content().iter().map(|c| c.symbol()).collect();
        assert!(flat.contains("more below"));

        // Verify bordered CPU per-core cards sit flush with zero horizontal/vertical gap
        let sb_w = app.perf.left_sidebar_width;
        let mut cpu0_y = None;
        let mut cpu3_y = None;
        for y in 0..buf.area.height {
            let row_str: String = (sb_w..buf.area.width)
                .map(|x| buf.cell((x, y)).unwrap().symbol())
                .collect();
            if row_str.contains("CPU 0") {
                cpu0_y = Some(y);
            }
            if row_str.contains("CPU 3") {
                cpu3_y = Some(y);
            }
        }
        let y0 = cpu0_y.expect("CPU 0 found");
        let y3 = cpu3_y.expect("CPU 3 found");
        // The row immediately above CPU 3 top border must be CPU 0's bottom border (╰), not a blank gap
        let above_cpu3: String = (sb_w..sb_w + 20)
            .map(|x| buf.cell((x, y3 - 1)).unwrap().symbol())
            .collect();
        assert!(
            above_cpu3.contains('╰') || above_cpu3.contains('─'),
            "expected flush border above CPU 3 at y={}, got '{above_cpu3}' (y0={y0})",
            y3 - 1
        );
    }

    #[test]
    fn transparent_background_clears_all_panel_surfaces() {
        let cfg = Config {
            transparent_background: true,
            ..Default::default()
        };
        let (theme, warn) = Theme::resolve(Some("kanagawa"), cfg.transparent_background);
        assert!(warn.is_none());

        let backend = TestBackend::new(120, 36);
        let mut terminal = Terminal::new(backend).unwrap();
        let mut app = App::new(cfg, None, theme, None, ActiveTab::Performance, 1000, None);
        app.apply_snapshot(sample_snapshot());

        terminal.draw(|f| render(f, &mut app)).unwrap();
        let buf = terminal.backend().buffer().clone();

        // Unselected sidebar card interior (device 1)
        let card1 = app.hit_map.device_cards[1].0;
        assert_eq!(
            buf.cell((card1.x + 2, card1.y + 1)).unwrap().bg,
            ratatui::style::Color::Reset
        );
        // Main chart area interior
        assert_eq!(
            buf.cell((50, 10)).unwrap().bg,
            ratatui::style::Color::Reset
        );
        // Right stats panel interior
        assert_eq!(
            buf.cell((100, 10)).unwrap().bg,
            ratatui::style::Color::Reset
        );

        // Apps tab table body
        app.switch_tab(ActiveTab::Apps);
        terminal.draw(|f| render(f, &mut app)).unwrap();
        let apps_buf = terminal.backend().buffer().clone();
        assert_eq!(
            apps_buf.cell((40, 20)).unwrap().bg,
            ratatui::style::Color::Reset
        );
    }
}

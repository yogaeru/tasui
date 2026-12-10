use crossterm::event::{KeyCode, KeyEvent, KeyModifiers, MouseButton, MouseEvent, MouseEventKind};
use ratatui::layout::Rect;

use crate::app::{ActiveTab, App, DragTarget, ModalState, PerformanceFocus, SIGNAL_CHOICES, VimPending};
use crate::config::{RIGHT_SIDEBAR_MAX_WIDTH, RIGHT_SIDEBAR_MIN_WIDTH};

pub fn handle_key(app: &mut App, key: KeyEvent) {
    // Global quit shortcut
    if key.modifiers.contains(KeyModifiers::CONTROL) && key.code == KeyCode::Char('c') {
        app.should_quit = true;
        return;
    }

    if !matches!(app.modal, ModalState::None) {
        handle_modal_key(app, key);
        return;
    }

    if app.tab == ActiveTab::Apps && app.apps.search_active {
        handle_search_key(app, key);
        return;
    }

    handle_normal_key(app, key);
}

fn handle_modal_key(app: &mut App, key: KeyEvent) {
    match app.modal.clone() {
        ModalState::None => {}
        ModalState::ConfirmKill {
            target_name,
            pids,
            signal,
            signal_name,
        } => match key.code {
            KeyCode::Char('y') | KeyCode::Char('Y') | KeyCode::Enter => {
                app.modal = ModalState::None;
                app.execute_signal(&target_name, &pids, signal, signal_name);
            }
            KeyCode::Char('n') | KeyCode::Char('N') | KeyCode::Esc | KeyCode::Char('q') => {
                app.modal = ModalState::None;
            }
            _ => {}
        },
        ModalState::SignalPicker {
            target_name,
            pids,
            mut selected,
        } => match key.code {
            KeyCode::Char('j') | KeyCode::Down => {
                selected = (selected + 1).min(SIGNAL_CHOICES.len() - 1);
                if let ModalState::SignalPicker { selected: s, .. } = &mut app.modal {
                    *s = selected;
                }
            }
            KeyCode::Char('k') | KeyCode::Up => {
                selected = selected.saturating_sub(1);
                if let ModalState::SignalPicker { selected: s, .. } = &mut app.modal {
                    *s = selected;
                }
            }
            KeyCode::Enter | KeyCode::Char(' ') => {
                let (sig_name, sig, _) = SIGNAL_CHOICES[selected];
                app.modal = ModalState::None;
                app.execute_signal(&target_name, &pids, sig, sig_name);
            }
            KeyCode::Char(c @ '1'..='6') => {
                let idx = (c as usize) - ('1' as usize);
                let (sig_name, sig, _) = SIGNAL_CHOICES[idx];
                app.modal = ModalState::None;
                app.execute_signal(&target_name, &pids, sig, sig_name);
            }
            KeyCode::Esc | KeyCode::Char('q') | KeyCode::Char('s') => {
                app.modal = ModalState::None;
            }
            _ => {}
        },
        ModalState::ProcessDetails { scroll, .. } => {
            if key.modifiers.contains(KeyModifiers::CONTROL) {
                match key.code {
                    KeyCode::Char('d') => {
                        set_details_scroll(app, scroll.saturating_add(6));
                        return;
                    }
                    KeyCode::Char('u') => {
                        set_details_scroll(app, scroll.saturating_sub(6));
                        return;
                    }
                    _ => {}
                }
            }
            match key.code {
                KeyCode::Esc | KeyCode::Char('q') | KeyCode::Enter | KeyCode::Char('i') => {
                    app.modal = ModalState::None;
                }
                KeyCode::Char('j') | KeyCode::Down => {
                    set_details_scroll(app, scroll.saturating_add(1));
                }
                KeyCode::Char('k') | KeyCode::Up => {
                    set_details_scroll(app, scroll.saturating_sub(1));
                }
                KeyCode::PageDown => set_details_scroll(app, scroll.saturating_add(6)),
                KeyCode::PageUp => set_details_scroll(app, scroll.saturating_sub(6)),
                KeyCode::Char('g') => set_details_scroll(app, 0),
                KeyCode::Char('G') => set_details_scroll(app, 200),
                KeyCode::Char('t') => {
                    app.modal = ModalState::None;
                    app.open_kill_confirm(libc::SIGTERM, "SIGTERM");
                }
                KeyCode::Char('K') | KeyCode::Char('X') => {
                    app.modal = ModalState::None;
                    app.open_kill_confirm(libc::SIGKILL, "SIGKILL");
                }
                KeyCode::Char('s') => {
                    app.modal = ModalState::None;
                    app.open_signal_picker();
                }
                _ => {}
            }
        }
        ModalState::Help { scroll } => {
            if key.modifiers.contains(KeyModifiers::CONTROL) {
                match key.code {
                    KeyCode::Char('d') => {
                        set_help_scroll(app, scroll.saturating_add(6));
                        return;
                    }
                    KeyCode::Char('u') => {
                        set_help_scroll(app, scroll.saturating_sub(6));
                        return;
                    }
                    _ => {}
                }
            }
            match key.code {
                KeyCode::Esc | KeyCode::Char('q') | KeyCode::Char('?') | KeyCode::Enter => {
                    app.modal = ModalState::None;
                }
                KeyCode::Char('j') | KeyCode::Down => {
                    set_help_scroll(app, scroll.saturating_add(1));
                }
                KeyCode::Char('k') | KeyCode::Up => {
                    set_help_scroll(app, scroll.saturating_sub(1));
                }
                KeyCode::PageDown => set_help_scroll(app, scroll.saturating_add(6)),
                KeyCode::PageUp => set_help_scroll(app, scroll.saturating_sub(6)),
                KeyCode::Char('g') => set_help_scroll(app, 0),
                KeyCode::Char('G') => set_help_scroll(app, 200),
                _ => {}
            }
        }
        ModalState::ThemePicker {
            items,
            mut selected,
            original_theme,
        } => match key.code {
            KeyCode::Char('j') | KeyCode::Down => {
                if !items.is_empty() {
                    selected = (selected + 1).min(items.len() - 1);
                    let spec = items[selected].clone();
                    if let ModalState::ThemePicker { selected: s, .. } = &mut app.modal {
                        *s = selected;
                    }
                    app.preview_theme_spec(&spec);
                }
            }
            KeyCode::Char('k') | KeyCode::Up => {
                selected = selected.saturating_sub(1);
                if let Some(spec) = items.get(selected).cloned() {
                    if let ModalState::ThemePicker { selected: s, .. } = &mut app.modal {
                        *s = selected;
                    }
                    app.preview_theme_spec(&spec);
                }
            }
            KeyCode::Char('g') => {
                if let Some(spec) = items.first().cloned() {
                    if let ModalState::ThemePicker { selected: s, .. } = &mut app.modal {
                        *s = 0;
                    }
                    app.preview_theme_spec(&spec);
                }
            }
            KeyCode::Char('G') => {
                if !items.is_empty() {
                    let last = items.len() - 1;
                    let spec = items[last].clone();
                    if let ModalState::ThemePicker { selected: s, .. } = &mut app.modal {
                        *s = last;
                    }
                    app.preview_theme_spec(&spec);
                }
            }
            KeyCode::Enter | KeyCode::Char(' ') => {
                if let Some(spec) = items.get(selected).cloned() {
                    app.theme_override = Some(spec.clone());
                    app.preview_theme_spec(&spec);
                    app.modal = ModalState::None;
                    app.set_toast(format!("Theme applied: {spec}"), false);
                } else {
                    app.modal = ModalState::None;
                }
            }
            KeyCode::Esc | KeyCode::Char('q') | KeyCode::Char('c') => {
                app.theme = *original_theme;
                app.modal = ModalState::None;
            }
            _ => {}
        },
    }
}

fn set_details_scroll(app: &mut App, val: u16) {
    if let ModalState::ProcessDetails { scroll, .. } = &mut app.modal {
        *scroll = val;
    }
}

fn set_help_scroll(app: &mut App, val: u16) {
    if let ModalState::Help { scroll } = &mut app.modal {
        *scroll = val;
    }
}

fn handle_search_key(app: &mut App, key: KeyEvent) {
    match key.code {
        KeyCode::Enter => {
            app.apps.search_active = false;
        }
        KeyCode::Esc => {
            app.apps.search_active = false;
            app.apps.filter_query.clear();
            app.rebuild_apps_rows();
        }
        KeyCode::Backspace => {
            app.apps.filter_query.pop();
            app.rebuild_apps_rows();
        }
        KeyCode::Char(c) if !key.modifiers.contains(KeyModifiers::CONTROL) => {
            app.apps.filter_query.push(c);
            app.rebuild_apps_rows();
        }
        _ => {}
    }
}

fn handle_normal_key(app: &mut App, key: KeyEvent) {
    // Handle multi-key Vim sequences first
    match app.pending {
        VimPending::G => {
            app.pending = VimPending::None;
            match key.code {
                KeyCode::Char('g') => {
                    app.jump_top();
                    return;
                }
                KeyCode::Char('t') => {
                    let next = match app.tab {
                        ActiveTab::Performance => ActiveTab::Apps,
                        ActiveTab::Apps => ActiveTab::Performance,
                    };
                    app.switch_tab(next);
                    return;
                }
                KeyCode::Char('T') => {
                    let prev = match app.tab {
                        ActiveTab::Performance => ActiveTab::Apps,
                        ActiveTab::Apps => ActiveTab::Performance,
                    };
                    app.switch_tab(prev);
                    return;
                }
                _ => {}
            }
        }
        VimPending::Z => {
            app.pending = VimPending::None;
            match key.code {
                KeyCode::Char('o') => {
                    app.set_fold(Some(false));
                    return;
                }
                KeyCode::Char('c') => {
                    app.set_fold(Some(true));
                    return;
                }
                KeyCode::Char('a') => {
                    app.set_fold(None);
                    return;
                }
                KeyCode::Char('M') => {
                    app.fold_all(true);
                    return;
                }
                KeyCode::Char('R') => {
                    app.fold_all(false);
                    return;
                }
                _ => {}
            }
        }
        VimPending::None => {}
    }

    // Half-page Vim motions (Ctrl+d / Ctrl+u)
    if key.modifiers.contains(KeyModifiers::CONTROL) {
        match key.code {
            KeyCode::Char('d') => {
                app.move_selection(10);
                return;
            }
            KeyCode::Char('u') => {
                app.move_selection(-10);
                return;
            }
            _ => {}
        }
    }

    match key.code {
        KeyCode::Char('g') => app.pending = VimPending::G,
        KeyCode::Char('z') => app.pending = VimPending::Z,
        KeyCode::Char('q') => app.should_quit = true,
        KeyCode::Char('?') => app.modal = ModalState::Help { scroll: 0 },
        KeyCode::Char('c') => app.open_theme_picker(),
        KeyCode::Char('1') => app.switch_tab(ActiveTab::Performance),
        KeyCode::Char('2') => app.switch_tab(ActiveTab::Apps),
        KeyCode::Tab => {
            let next = match app.tab {
                ActiveTab::Performance => ActiveTab::Apps,
                ActiveTab::Apps => ActiveTab::Performance,
            };
            app.switch_tab(next);
        }
        KeyCode::Char('j') | KeyCode::Down => app.move_selection(1),
        KeyCode::Char('k') | KeyCode::Up => app.move_selection(-1),
        KeyCode::PageDown => app.move_selection(10),
        KeyCode::PageUp => app.move_selection(-10),
        KeyCode::Char('G') => app.jump_bottom(),
        KeyCode::Char('h') | KeyCode::Left => match app.tab {
            ActiveTab::Performance => app.perf.focus = PerformanceFocus::Sidebar,
            ActiveTab::Apps => app.set_fold(Some(true)),
        },
        KeyCode::Char('l') | KeyCode::Right => match app.tab {
            ActiveTab::Performance => app.perf.focus = PerformanceFocus::Main,
            ActiveTab::Apps => app.set_fold(Some(false)),
        },
        KeyCode::Char(' ') => {
            if app.tab == ActiveTab::Apps {
                app.set_fold(None);
            }
        }
        KeyCode::Char('/') => {
            if app.tab != ActiveTab::Apps {
                app.switch_tab(ActiveTab::Apps);
            }
            app.apps.search_active = true;
        }
        KeyCode::Char('n') => app.jump_match(true),
        KeyCode::Char('N') => app.jump_match(false),
        KeyCode::Esc => {
            if app.tab == ActiveTab::Apps && !app.apps.filter_query.is_empty() {
                app.apps.filter_query.clear();
                app.rebuild_apps_rows();
            }
        }
        KeyCode::Char('b') => {
            if app.tab == ActiveTab::Performance {
                app.perf.sidebar_visible = !app.perf.sidebar_visible;
            }
        }
        KeyCode::Char('v') => {
            if app.tab == ActiveTab::Performance {
                app.perf.cpu_per_core = !app.perf.cpu_per_core;
            }
        }
        KeyCode::Char('T') => {
            if app.tab == ActiveTab::Apps {
                app.apps.tree_mode = !app.apps.tree_mode;
                app.rebuild_apps_rows();
            }
        }
        KeyCode::Char('o') | KeyCode::Char('>') => {
            if app.tab == ActiveTab::Apps {
                let has_gpu = app.snapshot.as_ref().is_some_and(|s| s.has_gpu);
                app.apps.sort_col = app.apps.sort_col.next(has_gpu);
                app.rebuild_apps_rows();
            }
        }
        KeyCode::Char('<') => {
            if app.tab == ActiveTab::Apps {
                let has_gpu = app.snapshot.as_ref().is_some_and(|s| s.has_gpu);
                app.apps.sort_col = app.apps.sort_col.prev(has_gpu);
                app.rebuild_apps_rows();
            }
        }
        KeyCode::Char('r') => {
            if app.tab == ActiveTab::Apps {
                app.apps.sort_desc = !app.apps.sort_desc;
                app.rebuild_apps_rows();
            }
        }
        KeyCode::Char('t') => {
            if app.tab == ActiveTab::Apps {
                app.open_kill_confirm(libc::SIGTERM, "SIGTERM");
            }
        }
        KeyCode::Char('K') | KeyCode::Char('X') => {
            if app.tab == ActiveTab::Apps {
                app.open_kill_confirm(libc::SIGKILL, "SIGKILL");
            }
        }
        KeyCode::Char('s') => {
            if app.tab == ActiveTab::Apps {
                app.open_signal_picker();
            }
        }
        KeyCode::Enter | KeyCode::Char('i') => {
            if app.tab == ActiveTab::Apps {
                app.open_details_modal();
            }
        }
        KeyCode::Char('R') => app.reload_config_and_theme(None),
        KeyCode::Char('[') => {
            if app.tab == ActiveTab::Performance {
                app.resize_left_sidebar(-2);
            }
        }
        KeyCode::Char(']') => {
            if app.tab == ActiveTab::Performance {
                app.resize_left_sidebar(2);
            }
        }
        KeyCode::Char('{') => {
            if app.tab == ActiveTab::Performance {
                app.resize_right_sidebar(-2);
            }
        }
        KeyCode::Char('}') => {
            if app.tab == ActiveTab::Performance {
                app.resize_right_sidebar(2);
            }
        }
        KeyCode::Char('0') => {
            if app.tab == ActiveTab::Performance {
                app.reset_sidebar_widths();
            }
        }
        KeyCode::Char('p') => app.toggle_pause(),
        KeyCode::Char('+') | KeyCode::Char('=') => app.adjust_interval(-250),
        KeyCode::Char('-') => app.adjust_interval(250),
        _ => {}
    }
}

pub fn handle_mouse(app: &mut App, mouse: MouseEvent) {
    if !matches!(app.modal, ModalState::None) {
        match mouse.kind {
            MouseEventKind::ScrollDown => match &mut app.modal {
                ModalState::ProcessDetails { scroll, .. } => *scroll = scroll.saturating_add(2),
                ModalState::Help { scroll } => *scroll = scroll.saturating_add(2),
                _ => {}
            },
            MouseEventKind::ScrollUp => match &mut app.modal {
                ModalState::ProcessDetails { scroll, .. } => *scroll = scroll.saturating_sub(2),
                ModalState::Help { scroll } => *scroll = scroll.saturating_sub(2),
                _ => {}
            },
            _ => {}
        }
        return;
    }

    match mouse.kind {
        MouseEventKind::Down(MouseButton::Left) => {
            let col = mouse.column;
            let row = mouse.row;
            if rect_contains(app.hit_map.tab_perf, col, row) {
                app.switch_tab(ActiveTab::Performance);
                return;
            }
            if rect_contains(app.hit_map.tab_apps, col, row) {
                app.switch_tab(ActiveTab::Apps);
                return;
            }
            if rect_contains(app.hit_map.sidebar_toggle, col, row)
                && app.tab == ActiveTab::Performance
            {
                app.perf.sidebar_visible = !app.perf.sidebar_visible;
                return;
            }
            if rect_contains(app.hit_map.pause_toggle, col, row) {
                app.toggle_pause();
                return;
            }

            if app.tab == ActiveTab::Performance {
                let body = app.hit_map.perf_body_rect;
                if row >= body.y && row < body.y.saturating_add(body.height) {
                    if let Some(lx) = app.hit_map.left_divider_x
                        && col.abs_diff(lx) <= 1
                    {
                        app.perf.dragging = DragTarget::LeftSidebar;
                        return;
                    }
                    if let Some(rx) = app.hit_map.right_divider_x
                        && col.abs_diff(rx) <= 1
                    {
                        app.perf.dragging = DragTarget::RightSidebar;
                        return;
                    }
                }
                for &(r, idx) in &app.hit_map.device_cards {
                    if rect_contains(r, col, row) {
                        app.perf.selected_device = idx;
                        return;
                    }
                }
            } else if app.tab == ActiveTab::Apps {
                for &(r, sort_col) in &app.hit_map.apps_headers {
                    if rect_contains(r, col, row) {
                        app.set_sort_column(sort_col);
                        return;
                    }
                }
                for &(r, idx) in &app.hit_map.apps_rows {
                    if rect_contains(r, col, row) {
                        if app.apps.selected_idx == idx {
                            app.set_fold(None);
                        } else {
                            app.apps.selected_idx = idx;
                        }
                        return;
                    }
                }
            }
        }
        MouseEventKind::Drag(MouseButton::Left) => {
            if app.tab == ActiveTab::Performance {
                let body = app.hit_map.perf_body_rect;
                match app.perf.dragging {
                    DragTarget::LeftSidebar => {
                        let next = mouse.column.saturating_sub(body.x).clamp(22, 56);
                        app.perf.left_sidebar_width = next;
                    }
                    DragTarget::RightSidebar => {
                        let body_right = body.x.saturating_add(body.width);
                        let next = body_right
                            .saturating_sub(mouse.column)
                            .clamp(RIGHT_SIDEBAR_MIN_WIDTH, RIGHT_SIDEBAR_MAX_WIDTH);
                        app.perf.right_sidebar_width = next;
                    }
                    DragTarget::None => {}
                }
            }
        }
        MouseEventKind::Up(MouseButton::Left) => {
            app.perf.dragging = DragTarget::None;
        }
        MouseEventKind::ScrollDown => {
            let step = if app.tab == ActiveTab::Apps { 3 } else { 1 };
            app.move_selection(step);
        }
        MouseEventKind::ScrollUp => {
            let step = if app.tab == ActiveTab::Apps { -3 } else { -1 };
            app.move_selection(step);
        }
        _ => {}
    }
}

fn rect_contains(r: Rect, x: u16, y: u16) -> bool {
    x >= r.x && x < r.x.saturating_add(r.width) && y >= r.y && y < r.y.saturating_add(r.height)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::Config;
    use crate::metrics::cpu::{CpuSnapshot, CpuStaticInfo};
    use crate::metrics::memory::MemorySnapshot;
    use crate::metrics::process::{AppGroup, ProcessEntry, ProcessSnapshot};
    use crate::metrics::{RingBuffer, TelemetrySnapshot};
    use crate::theme::Theme;

    fn key(code: KeyCode) -> KeyEvent {
        KeyEvent::new(code, KeyModifiers::NONE)
    }

    fn ctrl_key(code: KeyCode) -> KeyEvent {
        KeyEvent::new(code, KeyModifiers::CONTROL)
    }

    fn make_test_app() -> App {
        let mut app = App::new(
            Config::default(),
            None,
            Theme::default_dark(),
            None,
            ActiveTab::Performance,
            1000,
            None,
        );
        let p1 = ProcessEntry {
            pid: 100,
            ppid: 1,
            name: "Discord".into(),
            comm: "Discord".into(),
            cmdline: "/usr/bin/discord".into(),
            state: 'S',
            uid: 1000,
            threads: 4,
            cpu_pct: 5.0,
            memory_bytes: 500_000_000,
            swap_bytes: 0,
            drive_bytes_per_sec: 0.0,
            gpu_pct: 0.0,
            gpu_mem_bytes: 50_000_000,
            cgroup: String::new(),
        };
        let p2 = ProcessEntry {
            pid: 101,
            ppid: 100,
            name: "Discord".into(),
            comm: "Discord".into(),
            cmdline: "/usr/bin/discord --type=renderer".into(),
            state: 'S',
            uid: 1000,
            threads: 2,
            cpu_pct: 2.0,
            memory_bytes: 300_000_000,
            swap_bytes: 0,
            drive_bytes_per_sec: 0.0,
            gpu_pct: 12.0,
            gpu_mem_bytes: 150_000_000,
            cgroup: String::new(),
        };
        app.apply_snapshot(TelemetrySnapshot {
            cpu: CpuSnapshot {
                static_info: CpuStaticInfo::default(),
                utilization_pct: 10.0,
                per_core_pct: vec![10.0; 4],
                current_speed_ghz: 3.0,
                power_draw_watts: None,
                temp_celsius: None,
                uptime_secs: 100,
                processes_total: 2,
                threads_total: 6,
                open_fds: 100,
                util_history: RingBuffer::new(60),
                temp_history: RingBuffer::new(60),
                per_core_history: vec![],
                total_cpu_ticks_delta: 100,
            },
            memory: MemorySnapshot {
                total_bytes: 1024,
                available_bytes: 512,
                in_use_bytes: 512,
                buffers_bytes: 0,
                cached_bytes: 0,
                reclaimable_bytes: 0,
                shmem_bytes: 0,
                committed_bytes: 0,
                dirty_bytes: 0,
                page_tables_bytes: 0,
                slab_bytes: 0,
                swap_total_bytes: 0,
                swap_used_bytes: 0,
                usage_pct: 50.0,
                swap_pct: 0.0,
                usage_history: RingBuffer::new(60),
                swap_history: RingBuffer::new(60),
            },
            gpus: vec![],
            disks: vec![],
            networks: vec![],
            batteries: vec![],
            processes: ProcessSnapshot {
                total_processes: 2,
                running_apps_count: 1,
                apps: vec![AppGroup {
                    id: "discord".into(),
                    name: "Discord".into(),
                    root_pids: vec![100],
                    all_pids: vec![100, 101],
                    children: vec![p1.clone(), p2.clone()],
                    cpu_pct: 7.0,
                    memory_bytes: 800_000_000,
                    swap_bytes: 0,
                    drive_bytes_per_sec: 0.0,
                    gpu_pct: 12.0,
                    gpu_mem_bytes: 200_000_000,
                }],
                process_tree: vec![],
                flat_processes: vec![p1, p2],
            },
            has_gpu: true,
        });
        app
    }

    #[test]
    fn vim_motions_tab_switch_folding_search_and_kill_modals() {
        let mut app = make_test_app();
        assert_eq!(app.tab, ActiveTab::Performance);

        // gt switches tab
        handle_key(&mut app, key(KeyCode::Char('g')));
        handle_key(&mut app, key(KeyCode::Char('t')));
        assert_eq!(app.tab, ActiveTab::Apps);

        // Move down to Discord row (row 0 = Apps section, row 1 = Discord)
        handle_key(&mut app, key(KeyCode::Char('j')));
        assert_eq!(app.apps.selected_idx, 1);

        // Expand Discord with 'l' -> reveals 2 child rows
        let count_collapsed = app.apps.rows.len();
        handle_key(&mut app, key(KeyCode::Char('l')));
        assert!(app.apps.rows.len() > count_collapsed);

        // Collapse all with zM
        handle_key(&mut app, key(KeyCode::Char('z')));
        handle_key(&mut app, key(KeyCode::Char('M')));
        assert_eq!(app.apps.rows.len(), count_collapsed);

        // Jump bottom with G, then top with gg
        handle_key(&mut app, key(KeyCode::Char('G')));
        assert_eq!(app.apps.selected_idx, app.apps.rows.len() - 1);
        handle_key(&mut app, key(KeyCode::Char('g')));
        handle_key(&mut app, key(KeyCode::Char('g')));
        assert_eq!(app.apps.selected_idx, 0);

        // Ctrl+d moves down
        handle_key(&mut app, ctrl_key(KeyCode::Char('d')));
        assert_eq!(app.apps.selected_idx, app.apps.rows.len() - 1);

        // Select Discord (row 1) and test 't', 'K', 's' modals
        app.apps.selected_idx = 1;
        handle_key(&mut app, key(KeyCode::Char('t')));
        assert!(matches!(
            app.modal,
            ModalState::ConfirmKill { signal: libc::SIGTERM, .. }
        ));
        handle_key(&mut app, key(KeyCode::Esc));
        assert!(matches!(app.modal, ModalState::None));

        handle_key(&mut app, key(KeyCode::Char('K')));
        assert!(matches!(
            app.modal,
            ModalState::ConfirmKill { signal: libc::SIGKILL, .. }
        ));
        handle_key(&mut app, key(KeyCode::Char('n')));

        handle_key(&mut app, key(KeyCode::Char('s')));
        assert!(matches!(app.modal, ModalState::SignalPicker { .. }));
        handle_key(&mut app, key(KeyCode::Esc));

        // Search '/'
        handle_key(&mut app, key(KeyCode::Char('/')));
        assert!(app.apps.search_active);
        handle_key(&mut app, key(KeyCode::Char('d')));
        handle_key(&mut app, key(KeyCode::Char('i')));
        handle_key(&mut app, key(KeyCode::Char('s')));
        handle_key(&mut app, key(KeyCode::Enter));
        assert!(!app.apps.search_active);
        assert_eq!(app.apps.filter_query, "dis");

        // ThemePicker live preview & cancel restores original
        handle_key(&mut app, key(KeyCode::Char('c')));
        assert!(matches!(app.modal, ModalState::ThemePicker { .. }));
        handle_key(&mut app, key(KeyCode::Char('j')));
        assert_eq!(app.theme.preset_id.as_deref(), Some("catppuccin-mocha"));
        handle_key(&mut app, key(KeyCode::Esc));
        assert_eq!(app.theme.preset_id.as_deref(), Some("kanagawa"));

        // Dynamic sidebar resize keys on Performance tab
        handle_key(&mut app, key(KeyCode::Char('1')));
        assert_eq!(app.tab, ActiveTab::Performance);
        let orig_l = app.perf.left_sidebar_width;
        let orig_r = app.perf.right_sidebar_width;
        handle_key(&mut app, key(KeyCode::Char(']')));
        assert_eq!(app.perf.left_sidebar_width, orig_l + 2);
        handle_key(&mut app, key(KeyCode::Char('[')));
        assert_eq!(app.perf.left_sidebar_width, orig_l);
        handle_key(&mut app, key(KeyCode::Char('}')));
        assert_eq!(app.perf.right_sidebar_width, orig_r + 2);
        for _ in 0..20 {
            handle_key(&mut app, key(KeyCode::Char('}')));
        }
        assert_eq!(app.perf.right_sidebar_width, RIGHT_SIDEBAR_MAX_WIDTH);
        handle_key(&mut app, key(KeyCode::Char('0')));
        assert_eq!(app.perf.right_sidebar_width, orig_r);
        handle_key(&mut app, key(KeyCode::Char('}')));
        handle_key(&mut app, key(KeyCode::Char('{')));
        assert_eq!(app.perf.right_sidebar_width, orig_r);
        handle_key(&mut app, key(KeyCode::Char(']')));
        handle_key(&mut app, key(KeyCode::Char('0')));
        assert_eq!(app.perf.left_sidebar_width, orig_l);

        // GPU sort column cycling and clickable header sorting
        handle_key(&mut app, key(KeyCode::Char('2')));
        assert_eq!(app.apps.sort_col, crate::app::SortColumn::Cpu);
        for _ in 0..4 {
            handle_key(&mut app, key(KeyCode::Char('o')));
        }
        assert_eq!(app.apps.sort_col, crate::app::SortColumn::Gpu);
        handle_key(&mut app, key(KeyCode::Char('o')));
        assert_eq!(app.apps.sort_col, crate::app::SortColumn::GpuMem);
        handle_key(&mut app, key(KeyCode::Char('<')));
        assert_eq!(app.apps.sort_col, crate::app::SortColumn::Gpu);

        app.hit_map
            .apps_headers
            .push((Rect::new(50, 3, 10, 2), crate::app::SortColumn::GpuMem));
        handle_mouse(
            &mut app,
            MouseEvent {
                kind: MouseEventKind::Down(MouseButton::Left),
                column: 52,
                row: 3,
                modifiers: KeyModifiers::NONE,
            },
        );
        assert_eq!(app.apps.sort_col, crate::app::SortColumn::GpuMem);
        assert!(app.apps.sort_desc);
        handle_mouse(
            &mut app,
            MouseEvent {
                kind: MouseEventKind::Down(MouseButton::Left),
                column: 52,
                row: 3,
                modifiers: KeyModifiers::NONE,
            },
        );
        assert!(!app.apps.sort_desc);
    }
}

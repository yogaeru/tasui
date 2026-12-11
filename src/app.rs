use std::collections::HashSet;
use std::path::PathBuf;
use std::sync::mpsc;
use std::time::{Duration, Instant};

use ratatui::layout::Rect;

use crate::config::{Config, RIGHT_SIDEBAR_MAX_WIDTH, RIGHT_SIDEBAR_MIN_WIDTH};
use crate::metrics::process::{
    AppGroup, ProcessDetails, ProcessEntry, ProcessNode, load_process_details, send_signal,
};
use crate::metrics::{CollectorCommand, DeviceKind, TelemetrySnapshot};
use crate::theme::Theme;
use crate::ui::icons::Icons;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ActiveTab {
    Performance,
    Apps,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PerformanceFocus {
    Sidebar,
    Main,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SortColumn {
    Name,
    Pid,
    Cpu,
    Memory,
    Swap,
    Drive,
    Gpu,
    GpuMem,
}

impl SortColumn {
    pub fn next(self, has_gpu: bool) -> Self {
        match self {
            SortColumn::Name => SortColumn::Pid,
            SortColumn::Pid => SortColumn::Cpu,
            SortColumn::Cpu => SortColumn::Memory,
            SortColumn::Memory => SortColumn::Swap,
            SortColumn::Swap => SortColumn::Drive,
            SortColumn::Drive => {
                if has_gpu {
                    SortColumn::Gpu
                } else {
                    SortColumn::Name
                }
            }
            SortColumn::Gpu => SortColumn::GpuMem,
            SortColumn::GpuMem => SortColumn::Name,
        }
    }

    pub fn prev(self, has_gpu: bool) -> Self {
        match self {
            SortColumn::Name => {
                if has_gpu {
                    SortColumn::GpuMem
                } else {
                    SortColumn::Drive
                }
            }
            SortColumn::Pid => SortColumn::Name,
            SortColumn::Cpu => SortColumn::Pid,
            SortColumn::Memory => SortColumn::Cpu,
            SortColumn::Swap => SortColumn::Memory,
            SortColumn::Drive => SortColumn::Swap,
            SortColumn::Gpu => SortColumn::Drive,
            SortColumn::GpuMem => SortColumn::Gpu,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum AppsRowKey {
    SectionApps,
    SectionProcesses,
    App(String),
    Proc(u32),
}

#[derive(Debug, Clone)]
pub struct AppsVisibleRow {
    pub key: AppsRowKey,
    pub depth: u8,
    pub is_section: bool,
    pub has_children: bool,
    pub collapsed: bool,
    pub name: String,
    pub child_count: usize,
    pub pid: Option<u32>,
    pub all_pids: Vec<u32>,
    pub cpu_pct: f64,
    pub memory_bytes: u64,
    pub swap_bytes: u64,
    pub drive_bytes_per_sec: f64,
    pub gpu_pct: f64,
    pub gpu_mem_bytes: u64,
    pub primary_entry: Option<ProcessEntry>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum DragTarget {
    #[default]
    None,
    LeftSidebar,
    RightSidebar,
}

#[derive(Debug, Clone)]
pub struct PerformanceState {
    pub devices: Vec<DeviceKind>,
    pub selected_device: usize,
    pub sidebar_scroll: usize,
    pub sidebar_visible: bool,
    pub left_sidebar_width: u16,
    pub right_sidebar_width: u16,
    pub dragging: DragTarget,
    pub cpu_per_core: bool,
    pub focus: PerformanceFocus,
}

impl Default for PerformanceState {
    fn default() -> Self {
        Self {
            devices: vec![DeviceKind::Cpu, DeviceKind::Memory],
            selected_device: 0,
            sidebar_scroll: 0,
            sidebar_visible: true,
            left_sidebar_width: 32,
            right_sidebar_width: 34,
            dragging: DragTarget::None,
            cpu_per_core: false,
            focus: PerformanceFocus::Sidebar,
        }
    }
}

#[derive(Debug, Clone)]
pub struct AppsState {
    pub rows: Vec<AppsVisibleRow>,
    pub collapsed: HashSet<AppsRowKey>,
    pub tree_mode: bool,
    pub sort_col: SortColumn,
    pub sort_desc: bool,
    pub selected_idx: usize,
    pub scroll_offset: usize,
    pub filter_query: String,
    pub search_active: bool,
    pub initialized_folds: bool,
}

impl Default for AppsState {
    fn default() -> Self {
        Self {
            rows: Vec::new(),
            collapsed: HashSet::new(),
            tree_mode: true,
            sort_col: SortColumn::Cpu,
            sort_desc: true,
            selected_idx: 0,
            scroll_offset: 0,
            filter_query: String::new(),
            search_active: false,
            initialized_folds: false,
        }
    }
}

pub const SIGNAL_CHOICES: [(&str, libc::c_int, &str); 6] = [
    ("SIGTERM (15)", libc::SIGTERM, "Graceful stop"),
    ("SIGKILL (9)", libc::SIGKILL, "Force immediate kill"),
    ("SIGINT (2)", libc::SIGINT, "Interrupt process"),
    ("SIGHUP (1)", libc::SIGHUP, "Hangup / reload"),
    ("SIGSTOP (19)", libc::SIGSTOP, "Pause execution"),
    ("SIGCONT (18)", libc::SIGCONT, "Resume execution"),
];

#[derive(Debug, Clone)]
pub enum ModalState {
    None,
    ConfirmKill {
        target_name: String,
        pids: Vec<u32>,
        signal: libc::c_int,
        signal_name: &'static str,
    },
    SignalPicker {
        target_name: String,
        pids: Vec<u32>,
        selected: usize,
    },
    ProcessDetails {
        details: Box<ProcessDetails>,
        scroll: u16,
    },
    Help {
        scroll: u16,
    },
    ThemePicker {
        items: Vec<String>,
        selected: usize,
        original_theme: Box<Theme>,
    },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum VimPending {
    None,
    G,
    Z,
}

#[derive(Debug, Clone)]
pub struct Toast {
    pub message: String,
    pub is_error: bool,
    pub expires_at: Instant,
}

#[derive(Debug, Default, Clone)]
pub struct UiHitMap {
    pub tab_perf: Rect,
    pub tab_apps: Rect,
    pub sidebar_toggle: Rect,
    pub pause_toggle: Rect,
    pub perf_body_rect: Rect,
    pub left_divider_x: Option<u16>,
    pub right_divider_x: Option<u16>,
    pub device_cards: Vec<(Rect, usize)>,
    pub apps_rows: Vec<(Rect, usize)>,
    pub apps_headers: Vec<(Rect, SortColumn)>,
    pub apps_viewport_height: usize,
    pub sidebar_viewport_cards: usize,
}

pub struct App {
    pub config: Config,
    pub config_path: Option<PathBuf>,
    pub theme: Theme,
    pub theme_override: Option<String>,
    pub tab: ActiveTab,
    pub perf: PerformanceState,
    pub apps: AppsState,
    pub modal: ModalState,
    pub pending: VimPending,
    pub toast: Option<Toast>,
    pub snapshot: Option<TelemetrySnapshot>,
    pub interval_ms: u64,
    pub paused: bool,
    pub should_quit: bool,
    pub hit_map: UiHitMap,
    collector_tx: Option<mpsc::Sender<CollectorCommand>>,
}

impl App {
    pub fn new(
        config: Config,
        config_path: Option<PathBuf>,
        theme: Theme,
        theme_override: Option<String>,
        initial_tab: ActiveTab,
        interval_ms: u64,
        collector_tx: Option<mpsc::Sender<CollectorCommand>>,
    ) -> Self {
        let perf = PerformanceState {
            sidebar_visible: config.show_sidebar,
            left_sidebar_width: config.left_sidebar_width,
            right_sidebar_width: config.right_sidebar_width,
            ..Default::default()
        };
        Self {
            config,
            config_path,
            theme,
            theme_override,
            tab: initial_tab,
            perf,
            apps: AppsState::default(),
            modal: ModalState::None,
            pending: VimPending::None,
            toast: None,
            snapshot: None,
            interval_ms,
            paused: false,
            should_quit: false,
            hit_map: UiHitMap::default(),
            collector_tx,
        }
    }

    pub fn icons(&self) -> Icons {
        Icons::for_config(self.config.icons)
    }

    pub fn set_toast(&mut self, message: impl Into<String>, is_error: bool) {
        self.toast = Some(Toast {
            message: message.into(),
            is_error,
            expires_at: Instant::now() + Duration::from_secs(3),
        });
    }

    pub fn expire_toast(&mut self) {
        if let Some(t) = &self.toast
            && Instant::now() >= t.expires_at
        {
            self.toast = None;
        }
    }

    pub fn switch_tab(&mut self, tab: ActiveTab) {
        if self.tab == tab {
            return;
        }
        self.tab = tab;
        self.pending = VimPending::None;
        if let Some(tx) = &self.collector_tx {
            let _ = tx.send(CollectorCommand::SetScanProcesses(tab == ActiveTab::Apps));
        }
    }

    pub fn toggle_pause(&mut self) {
        self.paused = !self.paused;
        if let Some(tx) = &self.collector_tx {
            let _ = tx.send(CollectorCommand::SetPaused(self.paused));
        }
        self.set_toast(
            if self.paused {
                "Monitoring paused"
            } else {
                "Monitoring resumed"
            },
            false,
        );
    }

    pub fn adjust_interval(&mut self, delta_ms: i64) {
        let next = (self.interval_ms as i64 + delta_ms).clamp(250, 10_000) as u64;
        if next != self.interval_ms {
            self.interval_ms = next;
            if let Some(tx) = &self.collector_tx {
                let _ = tx.send(CollectorCommand::SetInterval(Duration::from_millis(next)));
            }
            self.set_toast(format!("Refresh rate: {:.2}s", next as f64 / 1000.0), false);
        }
    }

    pub fn reload_config_and_theme(&mut self, explicit_theme: Option<String>) {
        let (new_cfg, resolved_cfg_path, cfg_warn) =
            Config::load_or_default(self.config_path.as_deref());
        self.config = new_cfg;
        if resolved_cfg_path.is_some() {
            self.config_path = resolved_cfg_path;
        }

        if let Some(spec) = explicit_theme {
            self.theme_override = Some(spec);
        }

        let spec = self
            .theme_override
            .clone()
            .unwrap_or_else(|| self.config.theme.clone());
        let (new_theme, theme_warn) =
            Theme::resolve(Some(&spec), self.config.transparent_background);

        if let Some(err) = cfg_warn.or(theme_warn) {
            self.set_toast(err, true);
            return;
        }

        self.theme = new_theme;
        self.perf.left_sidebar_width = self.config.left_sidebar_width;
        self.perf.right_sidebar_width = self.config.right_sidebar_width;
        if let Some(tx) = &self.collector_tx {
            let _ = tx.send(CollectorCommand::SetProcessMemoryMode(
                self.config.process_memory_mode,
            ));
        }
        self.set_toast(format!("Reloaded ({})", self.theme.source_label), false);
    }

    pub fn resize_left_sidebar(&mut self, delta: i16) {
        let next = (self.perf.left_sidebar_width as i16 + delta).clamp(22, 56) as u16;
        if next != self.perf.left_sidebar_width {
            self.perf.left_sidebar_width = next;
            self.set_toast(format!("Left sidebar: {next} cols"), false);
        }
    }

    pub fn resize_right_sidebar(&mut self, delta: i16) {
        let next = (self.perf.right_sidebar_width as i16 + delta)
            .clamp(RIGHT_SIDEBAR_MIN_WIDTH as i16, RIGHT_SIDEBAR_MAX_WIDTH as i16) as u16;
        if next != self.perf.right_sidebar_width {
            self.perf.right_sidebar_width = next;
            self.set_toast(format!("Right sidebar: {next} cols"), false);
        }
    }

    pub fn reset_sidebar_widths(&mut self) {
        self.perf.left_sidebar_width = self.config.left_sidebar_width;
        self.perf.right_sidebar_width = self.config.right_sidebar_width;
        self.set_toast(
            format!(
                "Sidebars reset ({} / {} cols)",
                self.perf.left_sidebar_width, self.perf.right_sidebar_width
            ),
            false,
        );
    }

    pub fn open_theme_picker(&mut self) {
        let mut items: Vec<String> = Theme::preset_names()
            .iter()
            .map(|s| (*s).to_string())
            .collect();
        if let Some(p) = Theme::resolve_default_path() {
            items.push(p.display().to_string());
        }
        let selected = self
            .theme
            .preset_id
            .as_ref()
            .and_then(|pid| items.iter().position(|it| it == pid))
            .unwrap_or(0);
        self.modal = ModalState::ThemePicker {
            items,
            selected,
            original_theme: Box::new(self.theme.clone()),
        };
    }

    pub fn preview_theme_spec(&mut self, spec: &str) {
        let (theme, warn) = Theme::resolve(Some(spec), self.config.transparent_background);
        if warn.is_none() {
            self.theme = theme;
        }
    }

    pub fn apply_snapshot(&mut self, snap: TelemetrySnapshot) {
        // Build ordered device list (NO Fan!)
        let mut devices = vec![DeviceKind::Cpu, DeviceKind::Memory];
        for i in 0..snap.gpus.len() {
            devices.push(DeviceKind::Gpu(i));
        }
        for i in 0..snap.disks.len() {
            devices.push(DeviceKind::Disk(i));
        }
        for i in 0..snap.networks.len() {
            devices.push(DeviceKind::Network(i));
        }
        for i in 0..snap.batteries.len() {
            devices.push(DeviceKind::Battery(i));
        }
        self.perf.devices = devices;
        if self.perf.selected_device >= self.perf.devices.len() {
            self.perf.selected_device = 0;
        }

        // Collapse individual App groups by default on first snapshot (just like Mission Center screenshot!)
        if !self.apps.initialized_folds && !snap.processes.apps.is_empty() {
            for app in &snap.processes.apps {
                self.apps
                    .collapsed
                    .insert(AppsRowKey::App(app.id.clone()));
            }
            self.apps.initialized_folds = true;
        }

        self.snapshot = Some(snap);
        self.rebuild_apps_rows();
    }

    pub fn rebuild_apps_rows(&mut self) {
        let Some(snap) = &self.snapshot else {
            self.apps.rows.clear();
            return;
        };

        let selected_key = self
            .apps
            .rows
            .get(self.apps.selected_idx)
            .map(|r| r.key.clone());

        let query = self.apps.filter_query.trim().to_ascii_lowercase();
        let has_query = !query.is_empty();

        let mut rows = Vec::new();
        let procs = &snap.processes;

        if self.apps.tree_mode {
            // Section 1: Apps
            let mut apps_sorted: Vec<&AppGroup> = procs.apps.iter().collect();
            sort_app_groups(&mut apps_sorted, self.apps.sort_col, self.apps.sort_desc);

            let filtered_apps: Vec<&AppGroup> = if has_query {
                apps_sorted
                    .into_iter()
                    .filter(|g| {
                        g.name.to_ascii_lowercase().contains(&query)
                            || g.children.iter().any(|c| matches_query(c, &query))
                    })
                    .collect()
            } else {
                apps_sorted
            };

            let apps_sec_collapsed =
                !has_query && self.apps.collapsed.contains(&AppsRowKey::SectionApps);
            let total_apps_mem: u64 = procs.apps.iter().map(|a| a.memory_bytes).sum();
            let total_apps_swap: u64 = procs.apps.iter().map(|a| a.swap_bytes).sum();
            let total_apps_drive: f64 = procs.apps.iter().map(|a| a.drive_bytes_per_sec).sum();

            rows.push(AppsVisibleRow {
                key: AppsRowKey::SectionApps,
                depth: 0,
                is_section: true,
                has_children: !filtered_apps.is_empty(),
                collapsed: apps_sec_collapsed,
                name: format!("Apps ({})", filtered_apps.len()),
                child_count: filtered_apps.len(),
                pid: None,
                all_pids: Vec::new(),
                cpu_pct: procs.apps.iter().map(|a| a.cpu_pct).sum::<f64>().clamp(0.0, 100.0),
                memory_bytes: total_apps_mem,
                swap_bytes: total_apps_swap,
                drive_bytes_per_sec: total_apps_drive,
                gpu_pct: procs.apps.iter().map(|a| a.gpu_pct).sum::<f64>().clamp(0.0, 100.0),
                gpu_mem_bytes: procs.apps.iter().map(|a| a.gpu_mem_bytes).sum(),
                primary_entry: None,
            });

            if !apps_sec_collapsed {
                for app in filtered_apps {
                    let key = AppsRowKey::App(app.id.clone());
                    let is_collapsed = !has_query && self.apps.collapsed.contains(&key);
                    let primary = app.children.first().cloned();
                    rows.push(AppsVisibleRow {
                        key: key.clone(),
                        depth: 1,
                        is_section: false,
                        has_children: app.children.len() > 1,
                        collapsed: is_collapsed,
                        name: app.name.clone(),
                        child_count: app.children.len(),
                        pid: if app.children.len() == 1 {
                            Some(app.children[0].pid)
                        } else {
                            None
                        },
                        all_pids: app.all_pids.clone(),
                        cpu_pct: app.cpu_pct,
                        memory_bytes: app.memory_bytes,
                        swap_bytes: app.swap_bytes,
                        drive_bytes_per_sec: app.drive_bytes_per_sec,
                        gpu_pct: app.gpu_pct,
                        gpu_mem_bytes: app.gpu_mem_bytes,
                        primary_entry: primary,
                    });

                    if !is_collapsed && app.children.len() > 1 {
                        let mut kids: Vec<&ProcessEntry> = app.children.iter().collect();
                        sort_proc_entries(&mut kids, self.apps.sort_col, self.apps.sort_desc);
                        for kid in kids {
                            if has_query
                                && !app.name.to_ascii_lowercase().contains(&query)
                                && !matches_query(kid, &query)
                            {
                                continue;
                            }
                            rows.push(row_from_proc_entry(kid, 2, false, false));
                        }
                    }
                }
            }

            // Section 2: Processes
            let procs_sec_collapsed = !has_query
                && self
                    .apps
                    .collapsed
                    .contains(&AppsRowKey::SectionProcesses);

            let mut proc_nodes: Vec<&ProcessNode> = procs.process_tree.iter().collect();
            sort_proc_nodes(&mut proc_nodes, self.apps.sort_col, self.apps.sort_desc);

            let filtered_nodes: Vec<&ProcessNode> = if has_query {
                proc_nodes
                    .into_iter()
                    .filter(|n| node_matches_query(n, &query))
                    .collect()
            } else {
                proc_nodes
            };

            let unclaimed_count: usize = procs.process_tree.iter().map(count_node_procs).sum();
            rows.push(AppsVisibleRow {
                key: AppsRowKey::SectionProcesses,
                depth: 0,
                is_section: true,
                has_children: !filtered_nodes.is_empty(),
                collapsed: procs_sec_collapsed,
                name: format!("Processes ({unclaimed_count})"),
                child_count: unclaimed_count,
                pid: None,
                all_pids: Vec::new(),
                cpu_pct: procs.process_tree.iter().map(sum_node_cpu).sum::<f64>().clamp(0.0, 100.0),
                memory_bytes: procs.process_tree.iter().map(sum_node_mem).sum(),
                swap_bytes: procs.process_tree.iter().map(sum_node_swap).sum(),
                drive_bytes_per_sec: procs.process_tree.iter().map(sum_node_drive).sum(),
                gpu_pct: procs
                    .process_tree
                    .iter()
                    .map(sum_node_gpu_pct)
                    .sum::<f64>()
                    .clamp(0.0, 100.0),
                gpu_mem_bytes: procs.process_tree.iter().map(sum_node_gpu_mem).sum(),
                primary_entry: None,
            });

            if !procs_sec_collapsed {
                for node in filtered_nodes {
                    append_process_node_rows(
                        node,
                        1,
                        &self.apps.collapsed,
                        &query,
                        self.apps.sort_col,
                        self.apps.sort_desc,
                        &mut rows,
                    );
                }
            }
        } else {
            // Flat view
            let mut flat: Vec<&ProcessEntry> = procs
                .flat_processes
                .iter()
                .filter(|p| !has_query || matches_query(p, &query))
                .collect();
            sort_proc_entries(&mut flat, self.apps.sort_col, self.apps.sort_desc);
            for p in flat {
                rows.push(row_from_proc_entry(p, 0, false, false));
            }
        }

        self.apps.rows = rows;

        // Preserve selection by row key
        if let Some(key) = selected_key
            && let Some(pos) = self.apps.rows.iter().position(|r| r.key == key)
        {
            self.apps.selected_idx = pos;
        }
        if self.apps.rows.is_empty() {
            self.apps.selected_idx = 0;
            self.apps.scroll_offset = 0;
        } else {
            self.apps.selected_idx = self.apps.selected_idx.min(self.apps.rows.len() - 1);
            self.ensure_apps_selection_visible();
        }
    }

    pub fn ensure_apps_selection_visible(&mut self) {
        let vh = self.hit_map.apps_viewport_height.max(1);
        if self.apps.selected_idx < self.apps.scroll_offset {
            self.apps.scroll_offset = self.apps.selected_idx;
        } else if self.apps.selected_idx >= self.apps.scroll_offset + vh {
            self.apps.scroll_offset = self.apps.selected_idx + 1 - vh;
        }
    }

    pub fn ensure_sidebar_selection_visible(&mut self) {
        let vc = self.hit_map.sidebar_viewport_cards.max(1);
        if self.perf.selected_device < self.perf.sidebar_scroll {
            self.perf.sidebar_scroll = self.perf.selected_device;
        } else if self.perf.selected_device >= self.perf.sidebar_scroll + vc {
            self.perf.sidebar_scroll = self.perf.selected_device + 1 - vc;
        }
    }

    pub fn move_selection(&mut self, delta: isize) {
        match self.tab {
            ActiveTab::Performance => {
                if self.perf.devices.is_empty() {
                    return;
                }
                let len = self.perf.devices.len() as isize;
                let next = (self.perf.selected_device as isize + delta).clamp(0, len - 1) as usize;
                self.perf.selected_device = next;
                self.ensure_sidebar_selection_visible();
            }
            ActiveTab::Apps => {
                if self.apps.rows.is_empty() {
                    return;
                }
                let len = self.apps.rows.len() as isize;
                let next = (self.apps.selected_idx as isize + delta).clamp(0, len - 1) as usize;
                self.apps.selected_idx = next;
                self.ensure_apps_selection_visible();
            }
        }
    }

    pub fn jump_top(&mut self) {
        match self.tab {
            ActiveTab::Performance => {
                self.perf.selected_device = 0;
                self.ensure_sidebar_selection_visible();
            }
            ActiveTab::Apps => {
                self.apps.selected_idx = 0;
                self.ensure_apps_selection_visible();
            }
        }
    }

    pub fn jump_bottom(&mut self) {
        match self.tab {
            ActiveTab::Performance => {
                if !self.perf.devices.is_empty() {
                    self.perf.selected_device = self.perf.devices.len() - 1;
                    self.ensure_sidebar_selection_visible();
                }
            }
            ActiveTab::Apps => {
                if !self.apps.rows.is_empty() {
                    self.apps.selected_idx = self.apps.rows.len() - 1;
                    self.ensure_apps_selection_visible();
                }
            }
        }
    }

    pub fn set_fold(&mut self, collapse: Option<bool>) {
        if self.tab != ActiveTab::Apps {
            return;
        }
        let Some(row) = self.apps.rows.get(self.apps.selected_idx).cloned() else {
            return;
        };
        if !row.has_children {
            // If collapsing a child without children, jump up to its parent section/app
            if collapse == Some(true) && row.depth > 0 {
                let target_depth = row.depth - 1;
                for idx in (0..self.apps.selected_idx).rev() {
                    if self.apps.rows[idx].depth <= target_depth {
                        self.apps.selected_idx = idx;
                        self.ensure_apps_selection_visible();
                        break;
                    }
                }
            }
            return;
        }

        let should_collapse = match collapse {
            Some(c) => c,
            None => !self.apps.collapsed.contains(&row.key),
        };
        if should_collapse {
            self.apps.collapsed.insert(row.key);
        } else {
            self.apps.collapsed.remove(&row.key);
        }
        self.rebuild_apps_rows();
    }

    pub fn fold_all(&mut self, collapse: bool) {
        if self.tab != ActiveTab::Apps {
            return;
        }
        if collapse {
            if let Some(snap) = &self.snapshot {
                for app in &snap.processes.apps {
                    self.apps.collapsed.insert(AppsRowKey::App(app.id.clone()));
                }
                for node in &snap.processes.process_tree {
                    if !node.children.is_empty() {
                        self.apps
                            .collapsed
                            .insert(AppsRowKey::Proc(node.entry.pid));
                    }
                }
            }
        } else {
            self.apps.collapsed.clear();
        }
        self.rebuild_apps_rows();
    }

    pub fn open_kill_confirm(&mut self, signal: libc::c_int, signal_name: &'static str) {
        let Some((name, pids)) = self.selected_target_pids() else {
            self.set_toast("Select an App or Process first", true);
            return;
        };
        self.modal = ModalState::ConfirmKill {
            target_name: name,
            pids,
            signal,
            signal_name,
        };
    }

    pub fn open_signal_picker(&mut self) {
        let Some((name, pids)) = self.selected_target_pids() else {
            self.set_toast("Select an App or Process first", true);
            return;
        };
        self.modal = ModalState::SignalPicker {
            target_name: name,
            pids,
            selected: 0,
        };
    }

    pub fn set_sort_column(&mut self, col: SortColumn) {
        if self.apps.sort_col == col {
            self.apps.sort_desc = !self.apps.sort_desc;
        } else {
            self.apps.sort_col = col;
            self.apps.sort_desc = !matches!(col, SortColumn::Name | SortColumn::Pid);
        }
        self.rebuild_apps_rows();
    }

    pub fn open_details_modal(&mut self) {
        if self.tab != ActiveTab::Apps {
            return;
        }
        let Some(row) = self.apps.rows.get(self.apps.selected_idx) else {
            return;
        };
        let Some(entry) = &row.primary_entry else {
            self.set_toast("Select a specific App or Process row", true);
            return;
        };
        let mut details = load_process_details(entry);
        if row.pid.is_none() {
            details.name = format!("{} ({} PIDs)", row.name, row.all_pids.len());
            details.cpu_pct = row.cpu_pct;
            details.memory_bytes = row.memory_bytes;
            details.swap_bytes = row.swap_bytes;
            details.drive_bytes_per_sec = row.drive_bytes_per_sec;
            details.gpu_pct = row.gpu_pct;
            details.gpu_mem_bytes = row.gpu_mem_bytes;
        }
        self.modal = ModalState::ProcessDetails {
            details: Box::new(details),
            scroll: 0,
        };
    }

    pub fn selected_target_pids(&self) -> Option<(String, Vec<u32>)> {
        if self.tab != ActiveTab::Apps {
            return None;
        }
        let row = self.apps.rows.get(self.apps.selected_idx)?;
        if row.is_section || row.all_pids.is_empty() {
            return None;
        }
        Some((row.name.clone(), row.all_pids.clone()))
    }

    pub fn execute_signal(&mut self, target_name: &str, pids: &[u32], sig: libc::c_int, sig_name: &str) {
        let res = send_signal(pids, sig);
        if res.succeeded > 0 {
            let extra = if res.perm_denied > 0 {
                format!(" ({} EPERM)", res.perm_denied)
            } else {
                String::new()
            };
            self.set_toast(
                format!(
                    "Sent {sig_name} to {target_name} ({} PID{}){extra}",
                    res.succeeded,
                    if res.succeeded == 1 { "" } else { "s" }
                ),
                false,
            );
            if let Some(tx) = &self.collector_tx {
                let _ = tx.send(CollectorCommand::ForceRefresh);
            }
        } else if res.perm_denied > 0 {
            self.set_toast(
                format!("Permission denied sending {sig_name} to {target_name} (try sudo)"),
                true,
            );
        } else if res.skipped_protected > 0 {
            self.set_toast("Protected PID (PID 1 / self) cannot be signalled", true);
        } else {
            self.set_toast(format!("{target_name} already exited"), false);
        }
    }

    pub fn jump_match(&mut self, forward: bool) {
        if self.tab != ActiveTab::Apps || self.apps.rows.is_empty() {
            return;
        }
        let q = self.apps.filter_query.trim().to_ascii_lowercase();
        if q.is_empty() {
            return;
        }
        let len = self.apps.rows.len();
        for offset in 1..=len {
            let idx = if forward {
                (self.apps.selected_idx + offset) % len
            } else {
                (self.apps.selected_idx + len - (offset % len)) % len
            };
            let row = &self.apps.rows[idx];
            if !row.is_section && row.name.to_ascii_lowercase().contains(&q) {
                self.apps.selected_idx = idx;
                self.ensure_apps_selection_visible();
                return;
            }
        }
    }
}

fn row_from_proc_entry(
    e: &ProcessEntry,
    depth: u8,
    has_children: bool,
    collapsed: bool,
) -> AppsVisibleRow {
    AppsVisibleRow {
        key: AppsRowKey::Proc(e.pid),
        depth,
        is_section: false,
        has_children,
        collapsed,
        name: e.name.clone(),
        child_count: 1,
        pid: Some(e.pid),
        all_pids: vec![e.pid],
        cpu_pct: e.cpu_pct,
        memory_bytes: e.memory_bytes,
        swap_bytes: e.swap_bytes,
        drive_bytes_per_sec: e.drive_bytes_per_sec,
        gpu_pct: e.gpu_pct,
        gpu_mem_bytes: e.gpu_mem_bytes,
        primary_entry: Some(e.clone()),
    }
}

fn append_process_node_rows(
    node: &ProcessNode,
    depth: u8,
    collapsed_set: &HashSet<AppsRowKey>,
    query: &str,
    sort_col: SortColumn,
    sort_desc: bool,
    out: &mut Vec<AppsVisibleRow>,
) {
    let key = AppsRowKey::Proc(node.entry.pid);
    let has_query = !query.is_empty();
    let is_collapsed = !has_query && collapsed_set.contains(&key);
    let has_kids = !node.children.is_empty();
    let mut row = row_from_proc_entry(&node.entry, depth, has_kids, is_collapsed);
    row.all_pids = collect_node_pids(node);
    if has_kids && is_collapsed {
        row.cpu_pct = sum_node_cpu(node).clamp(0.0, 100.0);
        row.memory_bytes = sum_node_mem(node);
        row.swap_bytes = sum_node_swap(node);
        row.drive_bytes_per_sec = sum_node_drive(node);
        row.gpu_pct = sum_node_gpu_pct(node).clamp(0.0, 100.0);
        row.gpu_mem_bytes = sum_node_gpu_mem(node);
    }
    out.push(row);

    if !is_collapsed && has_kids {
        let mut kids: Vec<&ProcessNode> = node.children.iter().collect();
        sort_proc_nodes(&mut kids, sort_col, sort_desc);
        for kid in kids {
            if !has_query || node_matches_query(kid, query) {
                append_process_node_rows(
                    kid,
                    depth.saturating_add(1).min(6),
                    collapsed_set,
                    query,
                    sort_col,
                    sort_desc,
                    out,
                );
            }
        }
    }
}

fn collect_node_pids(node: &ProcessNode) -> Vec<u32> {
    let mut out = vec![node.entry.pid];
    for c in &node.children {
        out.extend(collect_node_pids(c));
    }
    out
}

fn matches_query(e: &ProcessEntry, query: &str) -> bool {
    e.name.to_ascii_lowercase().contains(query)
        || e.comm.to_ascii_lowercase().contains(query)
        || e.cmdline.to_ascii_lowercase().contains(query)
        || e.pid.to_string().contains(query)
}

fn node_matches_query(n: &ProcessNode, query: &str) -> bool {
    matches_query(&n.entry, query) || n.children.iter().any(|c| node_matches_query(c, query))
}

fn count_node_procs(n: &ProcessNode) -> usize {
    1 + n.children.iter().map(count_node_procs).sum::<usize>()
}

fn sum_node_cpu(n: &ProcessNode) -> f64 {
    n.entry.cpu_pct + n.children.iter().map(sum_node_cpu).sum::<f64>()
}

fn sum_node_mem(n: &ProcessNode) -> u64 {
    n.entry.memory_bytes + n.children.iter().map(sum_node_mem).sum::<u64>()
}

fn sum_node_swap(n: &ProcessNode) -> u64 {
    n.entry.swap_bytes + n.children.iter().map(sum_node_swap).sum::<u64>()
}

fn sum_node_drive(n: &ProcessNode) -> f64 {
    n.entry.drive_bytes_per_sec + n.children.iter().map(sum_node_drive).sum::<f64>()
}

fn sum_node_gpu_pct(n: &ProcessNode) -> f64 {
    n.entry.gpu_pct + n.children.iter().map(sum_node_gpu_pct).sum::<f64>()
}

fn sum_node_gpu_mem(n: &ProcessNode) -> u64 {
    n.entry
        .gpu_mem_bytes
        .saturating_add(n.children.iter().map(sum_node_gpu_mem).sum())
}

fn sort_app_groups(items: &mut [&AppGroup], col: SortColumn, desc: bool) {
    items.sort_by(|a, b| {
        let ord = match col {
            SortColumn::Name => a.name.to_ascii_lowercase().cmp(&b.name.to_ascii_lowercase()),
            SortColumn::Pid => a.root_pids.first().cmp(&b.root_pids.first()),
            SortColumn::Cpu => a.cpu_pct.total_cmp(&b.cpu_pct),
            SortColumn::Memory => a.memory_bytes.cmp(&b.memory_bytes),
            SortColumn::Swap => a.swap_bytes.cmp(&b.swap_bytes),
            SortColumn::Drive => a.drive_bytes_per_sec.total_cmp(&b.drive_bytes_per_sec),
            SortColumn::Gpu => a
                .gpu_pct
                .total_cmp(&b.gpu_pct)
                .then_with(|| a.gpu_mem_bytes.cmp(&b.gpu_mem_bytes))
                .then_with(|| a.cpu_pct.total_cmp(&b.cpu_pct)),
            SortColumn::GpuMem => a
                .gpu_mem_bytes
                .cmp(&b.gpu_mem_bytes)
                .then_with(|| a.gpu_pct.total_cmp(&b.gpu_pct))
                .then_with(|| a.memory_bytes.cmp(&b.memory_bytes)),
        };
        if desc { ord.reverse() } else { ord }
    });
}

fn sort_proc_entries(items: &mut [&ProcessEntry], col: SortColumn, desc: bool) {
    items.sort_by(|a, b| {
        let ord = match col {
            SortColumn::Name => a.name.to_ascii_lowercase().cmp(&b.name.to_ascii_lowercase()),
            SortColumn::Pid => a.pid.cmp(&b.pid),
            SortColumn::Cpu => a.cpu_pct.total_cmp(&b.cpu_pct),
            SortColumn::Memory => a.memory_bytes.cmp(&b.memory_bytes),
            SortColumn::Swap => a.swap_bytes.cmp(&b.swap_bytes),
            SortColumn::Drive => a.drive_bytes_per_sec.total_cmp(&b.drive_bytes_per_sec),
            SortColumn::Gpu => a
                .gpu_pct
                .total_cmp(&b.gpu_pct)
                .then_with(|| a.gpu_mem_bytes.cmp(&b.gpu_mem_bytes))
                .then_with(|| a.cpu_pct.total_cmp(&b.cpu_pct)),
            SortColumn::GpuMem => a
                .gpu_mem_bytes
                .cmp(&b.gpu_mem_bytes)
                .then_with(|| a.gpu_pct.total_cmp(&b.gpu_pct))
                .then_with(|| a.memory_bytes.cmp(&b.memory_bytes)),
        };
        if desc { ord.reverse() } else { ord }
    });
}

fn sort_proc_nodes(items: &mut [&ProcessNode], col: SortColumn, desc: bool) {
    items.sort_by(|a, b| {
        let ord = match col {
            SortColumn::Name => a
                .entry
                .name
                .to_ascii_lowercase()
                .cmp(&b.entry.name.to_ascii_lowercase()),
            SortColumn::Pid => a.entry.pid.cmp(&b.entry.pid),
            SortColumn::Cpu => sum_node_cpu(a).total_cmp(&sum_node_cpu(b)),
            SortColumn::Memory => sum_node_mem(a).cmp(&sum_node_mem(b)),
            SortColumn::Swap => sum_node_swap(a).cmp(&sum_node_swap(b)),
            SortColumn::Drive => sum_node_drive(a).total_cmp(&sum_node_drive(b)),
            SortColumn::Gpu => sum_node_gpu_pct(a)
                .total_cmp(&sum_node_gpu_pct(b))
                .then_with(|| sum_node_gpu_mem(a).cmp(&sum_node_gpu_mem(b)))
                .then_with(|| sum_node_cpu(a).total_cmp(&sum_node_cpu(b))),
            SortColumn::GpuMem => sum_node_gpu_mem(a)
                .cmp(&sum_node_gpu_mem(b))
                .then_with(|| sum_node_gpu_pct(a).total_cmp(&sum_node_gpu_pct(b)))
                .then_with(|| sum_node_mem(a).cmp(&sum_node_mem(b))),
        };
        if desc { ord.reverse() } else { ord }
    });
}

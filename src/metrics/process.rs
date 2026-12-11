use std::collections::{HashMap, HashSet};
use std::env;
use std::ffi::CStr;
use std::fs;
use std::path::{Path, PathBuf};
use std::time::Instant;

use crate::config::ProcessMemoryMode;
use crate::metrics::gpu::ProcessGpuUsage;

#[derive(Debug, Clone)]
pub struct ProcessEntry {
    pub pid: u32,
    pub ppid: u32,
    pub name: String,
    pub comm: String,
    pub cmdline: String,
    pub state: char,
    pub uid: u32,
    pub threads: u32,
    pub cpu_pct: f64,
    pub memory_bytes: u64,
    pub swap_bytes: u64,
    pub drive_bytes_per_sec: f64,
    pub gpu_pct: f64,
    pub gpu_mem_bytes: u64,
    pub cgroup: String,
}

#[derive(Debug, Clone)]
pub struct AppGroup {
    pub id: String,
    pub name: String,
    pub root_pids: Vec<u32>,
    pub all_pids: Vec<u32>,
    pub children: Vec<ProcessEntry>,
    pub cpu_pct: f64,
    pub memory_bytes: u64,
    pub swap_bytes: u64,
    pub drive_bytes_per_sec: f64,
    pub gpu_pct: f64,
    pub gpu_mem_bytes: u64,
}

#[derive(Debug, Clone)]
pub struct ProcessNode {
    pub entry: ProcessEntry,
    pub children: Vec<ProcessNode>,
}

#[derive(Debug, Clone, Default)]
pub struct ProcessSnapshot {
    pub total_processes: usize,
    pub running_apps_count: usize,
    pub apps: Vec<AppGroup>,
    pub process_tree: Vec<ProcessNode>,
    pub flat_processes: Vec<ProcessEntry>,
}

#[derive(Debug, Clone)]
pub struct ProcessDetails {
    pub pid: u32,
    pub ppid: u32,
    pub name: String,
    pub user: String,
    pub state: String,
    pub threads: u32,
    pub fd_count: Option<usize>,
    pub cpu_pct: f64,
    pub memory_bytes: u64,
    pub swap_bytes: u64,
    pub drive_bytes_per_sec: f64,
    pub total_io_read: Option<u64>,
    pub total_io_write: Option<u64>,
    pub gpu_pct: f64,
    pub gpu_mem_bytes: u64,
    pub exe_path: String,
    pub cwd_path: String,
    pub cmdline: String,
    pub cgroup: String,
}

#[derive(Debug, Clone, Copy, Default)]
pub struct SignalResult {
    pub succeeded: usize,
    pub perm_denied: usize,
    pub not_found: usize,
    pub skipped_protected: usize,
}

#[derive(Debug, Clone)]
pub struct DesktopIndex {
    by_exec: HashMap<String, String>,
    by_stem: HashMap<String, String>,
}

impl DesktopIndex {
    pub fn load() -> Self {
        let mut dirs = vec![
            PathBuf::from("/usr/share/applications"),
            PathBuf::from("/usr/local/share/applications"),
            PathBuf::from("/var/lib/flatpak/exports/share/applications"),
        ];
        if let Ok(home) = env::var("HOME") {
            let h = PathBuf::from(home);
            dirs.push(h.join(".local/share/applications"));
            dirs.push(h.join(".local/share/flatpak/exports/share/applications"));
        }

        let mut by_exec = HashMap::new();
        let mut by_stem = HashMap::new();

        for dir in dirs {
            let Ok(entries) = fs::read_dir(dir) else {
                continue;
            };
            for entry in entries.flatten() {
                let path = entry.path();
                if path.extension().and_then(|s| s.to_str()) != Some("desktop") {
                    continue;
                }
                if let Ok(content) = fs::read_to_string(&path)
                    && let Some(parsed) = parse_desktop_entry(&content)
                {
                    if parsed.no_display {
                        continue;
                    }
                    if let Some(stem) = path.file_stem().and_then(|s| s.to_str()) {
                        by_stem
                            .entry(stem.to_ascii_lowercase())
                            .or_insert_with(|| parsed.name.clone());
                        if let Some((_, tail)) = stem.rsplit_once('.')
                            && tail.len() >= 3
                        {
                            by_stem
                                .entry(tail.to_ascii_lowercase())
                                .or_insert_with(|| parsed.name.clone());
                        }
                    }
                    if let Some(exec_bin) = parsed.exec_bin {
                        by_exec
                            .entry(exec_bin.to_ascii_lowercase())
                            .or_insert_with(|| parsed.name.clone());
                    }
                    if let Some(wm) = parsed.startup_wm_class {
                        by_stem
                            .entry(wm.to_ascii_lowercase())
                            .or_insert_with(|| parsed.name.clone());
                    }
                }
            }
        }

        Self { by_exec, by_stem }
    }

    pub fn match_process(&self, comm: &str, cmdline: &str, cgroup: &str) -> Option<String> {
        // 1. Check systemd/flatpak cgroup app scope, e.g. app-gnome-firefox-123.scope or app-flatpak-com.discordapp.Discord-1.scope
        if let Some(scope_name) = extract_app_scope_name(cgroup) {
            if let Some(name) = self.by_stem.get(&scope_name.to_ascii_lowercase()) {
                return Some(name.clone());
            }
            for (stem, app_name) in &self.by_stem {
                if scope_name.to_ascii_lowercase().contains(stem) && stem.len() >= 4 {
                    return Some(app_name.clone());
                }
            }
        }

        // 2. Check executable basename from cmdline[0]
        if let Some(first_arg) = cmdline.split_whitespace().next()
            && let Some(bin) = Path::new(first_arg).file_name().and_then(|s| s.to_str())
        {
            let key = bin.to_ascii_lowercase();
            if let Some(name) = self.lookup_key(&key) {
                return Some(name.clone());
            }
            if let Some(stripped) = strip_launcher_suffix(&key)
                && let Some(name) = self.lookup_key(stripped)
            {
                return Some(name.clone());
            }
        }

        // 3. Fallback to comm
        let comm_low = comm.to_ascii_lowercase();
        if let Some(name) = self.lookup_key(&comm_low) {
            return Some(name.clone());
        }
        if let Some(stripped) = strip_launcher_suffix(&comm_low)
            && let Some(name) = self.lookup_key(stripped)
        {
            return Some(name.clone());
        }

        None
    }

    fn lookup_key(&self, key: &str) -> Option<&String> {
        self.by_exec.get(key).or_else(|| self.by_stem.get(key))
    }
}

fn strip_launcher_suffix(name: &str) -> Option<&str> {
    for suffix in [
        "-editor", "-bin", "-wrapped", "-desktop", "-app", "-client",
    ] {
        if let Some(stem) = name.strip_suffix(suffix)
            && stem.len() >= 3
        {
            return Some(stem);
        }
    }
    None
}

pub struct ParsedDesktop {
    pub name: String,
    pub exec_bin: Option<String>,
    startup_wm_class: Option<String>,
    no_display: bool,
}

pub fn parse_desktop_entry(content: &str) -> Option<ParsedDesktop> {
    let mut in_main_section = false;
    let mut name: Option<String> = None;
    let mut exec_bin: Option<String> = None;
    let mut startup_wm_class: Option<String> = None;
    let mut no_display = false;
    let mut is_app = false;

    for raw in content.lines() {
        let line = raw.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        if line.starts_with('[') && line.ends_with(']') {
            in_main_section = line == "[Desktop Entry]";
            continue;
        }
        if !in_main_section {
            continue;
        }
        let Some((k, v)) = line.split_once('=') else {
            continue;
        };
        match k.trim() {
            "Type" => is_app = v.trim() == "Application",
            "Name" if name.is_none() => name = Some(v.trim().to_string()),
            "NoDisplay" => no_display = v.trim().eq_ignore_ascii_case("true"),
            "StartupWMClass" => startup_wm_class = Some(v.trim().to_string()),
            "Exec" if exec_bin.is_none() => {
                exec_bin = extract_exec_binary(v.trim());
            }
            _ => {}
        }
    }

    if !is_app {
        return None;
    }
    Some(ParsedDesktop {
        name: name?,
        exec_bin,
        startup_wm_class,
        no_display,
    })
}

fn extract_exec_binary(exec_line: &str) -> Option<String> {
    let mut parts = exec_line.split_whitespace();
    let mut first = parts.next()?.trim_matches('"').trim_matches('\'');
    if first == "env" {
        for p in parts {
            if !p.contains('=') && !p.starts_with('-') {
                first = p.trim_matches('"').trim_matches('\'');
                break;
            }
        }
    }
    Path::new(first)
        .file_name()
        .and_then(|s| s.to_str())
        .filter(|s| !s.is_empty() && !matches!(*s, "sh" | "bash" | "python" | "python3"))
        .map(|s| s.to_string())
}

fn extract_app_scope_name(cgroup: &str) -> Option<String> {
    for seg in cgroup.split('/') {
        if let Some(rest) = seg.strip_prefix("app-")
            && rest.ends_with(".scope")
        {
            let inner = rest.trim_end_matches(".scope");
            // Strip trailing -<pid> or -<uuid>
            if let Some(last_dash) = inner.rfind('-') {
                let tail = &inner[last_dash + 1..];
                if tail.chars().all(|c| c.is_ascii_hexdigit()) {
                    return Some(inner[..last_dash].to_string());
                }
            }
            return Some(inner.to_string());
        }
    }
    None
}

#[derive(Debug, Clone, Copy, Default)]
struct PrevProcSample {
    cpu_ticks: u64,
    io_bytes: u64,
}

pub struct ProcessCollector {
    desktop_index: DesktopIndex,
    prev_samples: HashMap<u32, PrevProcSample>,
    prev_time: Option<Instant>,
    page_size: u64,
    self_uid: u32,
}

impl ProcessCollector {
    pub fn new() -> Self {
        // SAFETY: `sysconf(_SC_PAGESIZE)` and `getuid()` are thread-safe POSIX queries.
        let (page_size, self_uid) = unsafe {
            let ps = libc::sysconf(libc::_SC_PAGESIZE);
            let uid = libc::getuid();
            (if ps > 0 { ps as u64 } else { 4096 }, uid)
        };

        Self {
            desktop_index: DesktopIndex::load(),
            prev_samples: HashMap::new(),
            prev_time: None,
            page_size,
            self_uid,
        }
    }

    pub fn sample(
        &mut self,
        total_cpu_ticks_delta: u64,
        pid_gpu_map: &HashMap<u32, ProcessGpuUsage>,
        mem_mode: ProcessMemoryMode,
    ) -> ProcessSnapshot {
        let now = Instant::now();
        let dt_secs = self
            .prev_time
            .map(|t| now.duration_since(t).as_secs_f64())
            .unwrap_or(0.0);
        self.prev_time = Some(now);

        let mut new_prev = HashMap::new();
        let mut entries = Vec::new();

        let Ok(proc_dir) = fs::read_dir("/proc") else {
            return ProcessSnapshot::default();
        };

        for dir_entry in proc_dir.flatten() {
            let fname = dir_entry.file_name();
            let fname_str = fname.to_string_lossy();
            let Ok(pid) = fname_str.parse::<u32>() else {
                continue;
            };

            let pdir = dir_entry.path();
            let Ok(stat_str) = fs::read_to_string(pdir.join("stat")) else {
                continue;
            };
            let Some(stat) = parse_proc_pid_stat(&stat_str) else {
                continue;
            };

            let status_str = fs::read_to_string(pdir.join("status")).unwrap_or_default();
            let status = parse_proc_pid_status(&status_str);

            let cmdline = read_cmdline(&pdir.join("cmdline"));
            let cgroup = fs::read_to_string(pdir.join("cgroup"))
                .ok()
                .and_then(|s| s.lines().next().map(|l| l.to_string()))
                .unwrap_or_default();

            let io_bytes = read_proc_io_total(&pdir.join("io")).unwrap_or(0);
            let cpu_ticks = stat.utime.saturating_add(stat.stime);
            new_prev.insert(pid, PrevProcSample { cpu_ticks, io_bytes });

            let prev = self.prev_samples.get(&pid).copied();
            let cpu_pct = if let Some(p) = prev
                && total_cpu_ticks_delta > 0
            {
                let d_ticks = cpu_ticks.saturating_sub(p.cpu_ticks);
                ((d_ticks as f64 / total_cpu_ticks_delta as f64) * 100.0).clamp(0.0, 100.0)
            } else {
                0.0
            };

            let drive_bytes_per_sec = if let Some(p) = prev
                && dt_secs > 0.05
            {
                io_bytes.saturating_sub(p.io_bytes) as f64 / dt_secs
            } else {
                0.0
            };

            let smaps = if stat.rss_pages > 0 && (status.uid == self.self_uid || self.self_uid == 0)
            {
                fs::read_to_string(pdir.join("smaps_rollup"))
                    .ok()
                    .map(|s| parse_proc_pid_smaps_rollup(&s))
            } else {
                None
            };

            let memory_bytes = select_process_memory_bytes(
                mem_mode,
                smaps.as_ref(),
                &status,
                stat.rss_pages,
                self.page_size,
            );

            let swap_bytes = smaps
                .as_ref()
                .and_then(|s| s.swap_pss_bytes)
                .unwrap_or(status.vm_swap_bytes);

            let display_name = if !cmdline.is_empty() {
                if let Some(app_name) = self
                    .desktop_index
                    .match_process(&stat.comm, &cmdline, &cgroup)
                {
                    app_name
                } else {
                    stat.comm.clone()
                }
            } else {
                stat.comm.clone()
            };

            let gpu = pid_gpu_map.get(&pid).copied().unwrap_or_default();

            entries.push(ProcessEntry {
                pid,
                ppid: stat.ppid,
                name: display_name,
                comm: stat.comm,
                cmdline,
                state: stat.state,
                uid: status.uid,
                threads: status.threads.max(stat.num_threads),
                cpu_pct,
                memory_bytes,
                swap_bytes,
                drive_bytes_per_sec,
                gpu_pct: gpu.gpu_pct.clamp(0.0, 100.0),
                gpu_mem_bytes: gpu.vram_bytes,
                cgroup,
            });
        }

        self.prev_samples = new_prev;
        build_process_snapshot(entries, &self.desktop_index, self.self_uid)
    }
}

#[derive(Debug, Clone)]
pub struct ParsedPidStat {
    #[cfg_attr(not(test), allow(dead_code))]
    pub pid: u32,
    pub comm: String,
    pub state: char,
    pub ppid: u32,
    pub num_threads: u32,
    pub utime: u64,
    pub stime: u64,
    pub rss_pages: u64,
}

/// Safely parse `/proc/<pid>/stat` using `find('(')` and `rfind(')')` because `comm`
/// may contain spaces and parentheses.
pub fn parse_proc_pid_stat(content: &str) -> Option<ParsedPidStat> {
    let lparen = content.find('(')?;
    let rparen = content.rfind(')')?;
    if rparen <= lparen {
        return None;
    }

    let pid = content[..lparen].trim().parse::<u32>().ok()?;
    let comm = content[lparen + 1..rparen].to_string();
    let after = content.get(rparen + 2..)?;
    let fields: Vec<&str> = after.split_whitespace().collect();
    // fields[0] is state (field 3 in proc(5) manpage)
    if fields.len() < 22 {
        return None;
    }

    let state = fields[0].chars().next().unwrap_or('?');
    let ppid = fields[1].parse::<u32>().unwrap_or(0);
    let utime = fields[11].parse::<u64>().unwrap_or(0);
    let stime = fields[12].parse::<u64>().unwrap_or(0);
    let num_threads = fields[17].parse::<u32>().unwrap_or(1);
    let rss_pages = fields[21].parse::<u64>().unwrap_or(0);

    Some(ParsedPidStat {
        pid,
        comm,
        state,
        ppid,
        num_threads,
        utime,
        stime,
        rss_pages,
    })
}

#[derive(Debug, Default)]
pub struct ParsedPidStatus {
    pub uid: u32,
    pub threads: u32,
    pub vm_rss_bytes: u64,
    pub rss_anon_bytes: Option<u64>,
    pub rss_shmem_bytes: Option<u64>,
    pub vm_swap_bytes: u64,
}

impl ParsedPidStatus {
    /// Non-reclaimable resident memory (`RssAnon + RssShmem`), excluding file-backed page cache (`RssFile`).
    pub fn in_use_bytes(&self) -> Option<u64> {
        if self.rss_anon_bytes.is_some() || self.rss_shmem_bytes.is_some() {
            Some(
                self.rss_anon_bytes
                    .unwrap_or(0)
                    .saturating_add(self.rss_shmem_bytes.unwrap_or(0)),
            )
        } else {
            None
        }
    }
}

pub fn parse_proc_pid_status(content: &str) -> ParsedPidStatus {
    let mut out = ParsedPidStatus::default();
    for line in content.lines() {
        let Some((k, v)) = line.split_once(':') else {
            continue;
        };
        match k.trim() {
            "Uid" => {
                out.uid = v
                    .split_whitespace()
                    .next()
                    .and_then(|s| s.parse().ok())
                    .unwrap_or(0);
            }
            "Threads" => {
                out.threads = v.trim().parse().unwrap_or(0);
            }
            "VmRSS" => {
                let kib = v
                    .split_whitespace()
                    .next()
                    .and_then(|s| s.parse::<u64>().ok())
                    .unwrap_or(0);
                out.vm_rss_bytes = kib.saturating_mul(1024);
            }
            "RssAnon" => {
                if let Some(kib) = v.split_whitespace().next().and_then(|s| s.parse::<u64>().ok()) {
                    out.rss_anon_bytes = Some(kib.saturating_mul(1024));
                }
            }
            "RssShmem" => {
                if let Some(kib) = v.split_whitespace().next().and_then(|s| s.parse::<u64>().ok()) {
                    out.rss_shmem_bytes = Some(kib.saturating_mul(1024));
                }
            }
            "VmSwap" => {
                let kib = v
                    .split_whitespace()
                    .next()
                    .and_then(|s| s.parse::<u64>().ok())
                    .unwrap_or(0);
                out.vm_swap_bytes = kib.saturating_mul(1024);
            }
            _ => {}
        }
    }
    out
}

#[derive(Debug, Default, PartialEq, Eq)]
pub struct ParsedSmapsRollup {
    pub pss_bytes: Option<u64>,
    pub pss_anon_bytes: Option<u64>,
    pub pss_shmem_bytes: Option<u64>,
    pub swap_pss_bytes: Option<u64>,
}

impl ParsedSmapsRollup {
    /// Proportional non-reclaimable memory (`Pss_Anon + Pss_Shmem`), excluding file-backed page cache (`Pss_File`).
    pub fn in_use_bytes(&self) -> Option<u64> {
        if self.pss_anon_bytes.is_some() || self.pss_shmem_bytes.is_some() {
            Some(
                self.pss_anon_bytes
                    .unwrap_or(0)
                    .saturating_add(self.pss_shmem_bytes.unwrap_or(0)),
            )
        } else {
            None
        }
    }
}

/// Parse `/proc/<pid>/smaps_rollup` to extract proportional memory (`Pss`, `Pss_Anon`, `Pss_Shmem`)
/// and proportional swap (`SwapPss`), avoiding double-counting shared pages and excluding reclaimable file cache.
pub fn parse_proc_pid_smaps_rollup(content: &str) -> ParsedSmapsRollup {
    let mut out = ParsedSmapsRollup::default();
    for line in content.lines() {
        let Some((k, v)) = line.split_once(':') else {
            continue;
        };
        match k.trim() {
            "Pss" => {
                if let Some(kib) = v.split_whitespace().next().and_then(|s| s.parse::<u64>().ok()) {
                    out.pss_bytes = Some(kib.saturating_mul(1024));
                }
            }
            "Pss_Anon" => {
                if let Some(kib) = v.split_whitespace().next().and_then(|s| s.parse::<u64>().ok()) {
                    out.pss_anon_bytes = Some(kib.saturating_mul(1024));
                }
            }
            "Pss_Shmem" => {
                if let Some(kib) = v.split_whitespace().next().and_then(|s| s.parse::<u64>().ok()) {
                    out.pss_shmem_bytes = Some(kib.saturating_mul(1024));
                }
            }
            "SwapPss" => {
                if let Some(kib) = v.split_whitespace().next().and_then(|s| s.parse::<u64>().ok()) {
                    out.swap_pss_bytes = Some(kib.saturating_mul(1024));
                }
            }
            _ => {}
        }
    }
    out
}

pub fn select_process_memory_bytes(
    mode: ProcessMemoryMode,
    smaps: Option<&ParsedSmapsRollup>,
    status: &ParsedPidStatus,
    rss_pages: u64,
    page_size: u64,
) -> u64 {
    match mode {
        ProcessMemoryMode::Pss => {
            if let Some(pss) = smaps.and_then(|s| s.pss_bytes) {
                pss
            } else if status.vm_rss_bytes > 0 {
                status.vm_rss_bytes
            } else {
                rss_pages.saturating_mul(page_size)
            }
        }
        ProcessMemoryMode::PssAnon => {
            if let Some(pss_in_use) = smaps.and_then(|s| s.in_use_bytes()) {
                pss_in_use
            } else if let Some(status_in_use) = status.in_use_bytes() {
                status_in_use
            } else if let Some(pss) = smaps.and_then(|s| s.pss_bytes) {
                pss
            } else if status.vm_rss_bytes > 0 {
                status.vm_rss_bytes
            } else {
                rss_pages.saturating_mul(page_size)
            }
        }
    }
}

fn read_cmdline(path: &Path) -> String {
    let Ok(bytes) = fs::read(path) else {
        return String::new();
    };
    if bytes.is_empty() {
        return String::new();
    }
    let parts: Vec<String> = bytes
        .split(|&b| b == 0)
        .filter(|s| !s.is_empty())
        .map(|s| String::from_utf8_lossy(s).to_string())
        .collect();
    parts.join(" ")
}

fn read_proc_io_total(path: &Path) -> Option<u64> {
    let (r, w) = read_proc_io_rw(path)?;
    Some(r.saturating_add(w))
}

fn read_proc_io_rw(path: &Path) -> Option<(u64, u64)> {
    let content = fs::read_to_string(path).ok()?;
    let mut r = 0u64;
    let mut w = 0u64;
    for line in content.lines() {
        if let Some(rest) = line.strip_prefix("read_bytes:") {
            r = rest.trim().parse().unwrap_or(0);
        } else if let Some(rest) = line.strip_prefix("write_bytes:") {
            w = rest.trim().parse().unwrap_or(0);
        }
    }
    Some((r, w))
}

/// Group processes into `Apps` (desktop/GUI/user applications + all descendants) and `Processes` tree.
pub fn build_process_snapshot(
    entries: Vec<ProcessEntry>,
    desktop_index: &DesktopIndex,
    self_uid: u32,
) -> ProcessSnapshot {
    let total_processes = entries.len();
    let mut by_pid: HashMap<u32, ProcessEntry> = HashMap::with_capacity(entries.len());
    let mut children_map: HashMap<u32, Vec<u32>> = HashMap::new();

    for e in &entries {
        by_pid.insert(e.pid, e.clone());
        children_map.entry(e.ppid).or_default().push(e.pid);
    }

    // Identify direct App roots
    let mut matched_app_name: HashMap<u32, String> = HashMap::new();
    for e in &entries {
        if e.pid <= 2 || e.cmdline.is_empty() {
            continue;
        }
        // Only classify user-space / desktop-matched processes (ignore kernel/system daemons unless desktop-matched under user uid or app scope)
        let in_app_scope = e.cgroup.contains("/app-") || e.cgroup.contains("flatpak-");
        if let Some(app_name) = desktop_index.match_process(&e.comm, &e.cmdline, &e.cgroup)
            && (e.uid == self_uid || in_app_scope || self_uid == 0)
        {
            matched_app_name.insert(e.pid, app_name);
        }
    }

    // Top-level app roots: processes matched to an app whose ancestors are NOT matched to the same app
    let mut app_groups_map: HashMap<String, Vec<u32>> = HashMap::new();
    for (&pid, app_name) in &matched_app_name {
        let mut cur = by_pid.get(&pid).map(|e| e.ppid).unwrap_or(0);
        let mut ancestor_same_app = false;
        let mut guard = 0;
        while cur > 1 && guard < 32 {
            if matched_app_name.get(&cur) == Some(app_name) {
                ancestor_same_app = true;
                break;
            }
            cur = by_pid.get(&cur).map(|e| e.ppid).unwrap_or(0);
            guard += 1;
        }
        if !ancestor_same_app {
            app_groups_map
                .entry(app_name.clone())
                .or_default()
                .push(pid);
        }
    }

    // Collect all descendants for each App group and mark claimed PIDs
    let mut claimed_pids: HashSet<u32> = HashSet::new();
    let mut apps = Vec::new();

    for (app_name, root_pids) in app_groups_map {
        let mut group_pids = Vec::new();
        let mut seen = HashSet::new();
        let mut stack = root_pids.clone();

        while let Some(p) = stack.pop() {
            if !seen.insert(p) {
                continue;
            }
            group_pids.push(p);
            claimed_pids.insert(p);
            if let Some(kids) = children_map.get(&p) {
                for &kid in kids {
                    // Don't steal a descendant root belonging to a DIFFERENT matched app
                    if let Some(kid_app) = matched_app_name.get(&kid)
                        && kid_app != &app_name
                    {
                        continue;
                    }
                    stack.push(kid);
                }
            }
        }

        let mut children = Vec::with_capacity(group_pids.len());
        let mut cpu_pct = 0.0;
        let mut memory_bytes = 0u64;
        let mut swap_bytes = 0u64;
        let mut drive_bps = 0.0;
        let mut gpu_pct = 0.0;
        let mut gpu_mem = 0u64;

        for &pid in &group_pids {
            if let Some(proc_entry) = by_pid.get(&pid) {
                cpu_pct += proc_entry.cpu_pct;
                memory_bytes = memory_bytes.saturating_add(proc_entry.memory_bytes);
                swap_bytes = swap_bytes.saturating_add(proc_entry.swap_bytes);
                drive_bps += proc_entry.drive_bytes_per_sec;
                gpu_pct += proc_entry.gpu_pct;
                gpu_mem = gpu_mem.saturating_add(proc_entry.gpu_mem_bytes);
                children.push(proc_entry.clone());
            }
        }

        children.sort_by(|a, b| {
            b.cpu_pct
                .total_cmp(&a.cpu_pct)
                .then_with(|| b.memory_bytes.cmp(&a.memory_bytes))
        });

        apps.push(AppGroup {
            id: app_name.to_ascii_lowercase(),
            name: app_name,
            root_pids,
            all_pids: group_pids,
            children,
            cpu_pct: cpu_pct.clamp(0.0, 100.0),
            memory_bytes,
            swap_bytes,
            drive_bytes_per_sec: drive_bps,
            gpu_pct: gpu_pct.clamp(0.0, 100.0),
            gpu_mem_bytes: gpu_mem,
        });
    }

    apps.sort_by(|a, b| {
        b.cpu_pct
            .total_cmp(&a.cpu_pct)
            .then_with(|| b.memory_bytes.cmp(&a.memory_bytes))
    });

    // Build tree for remaining unclaimed processes
    let unclaimed: Vec<ProcessEntry> = entries
        .iter()
        .filter(|e| !claimed_pids.contains(&e.pid))
        .cloned()
        .collect();
    let unclaimed_pids: HashSet<u32> = unclaimed.iter().map(|e| e.pid).collect();

    let mut proc_roots: Vec<u32> = unclaimed
        .iter()
        .filter(|e| e.ppid == 0 || !unclaimed_pids.contains(&e.ppid))
        .map(|e| e.pid)
        .collect();
    proc_roots.sort_unstable();

    let mut visited_tree = HashSet::new();
    let mut process_tree = Vec::new();
    for root in proc_roots {
        if let Some(node) =
            build_process_node(root, &by_pid, &children_map, &unclaimed_pids, &mut visited_tree)
        {
            process_tree.push(node);
        }
    }

    ProcessSnapshot {
        total_processes,
        running_apps_count: apps.len(),
        apps,
        process_tree,
        flat_processes: entries,
    }
}

fn build_process_node(
    pid: u32,
    by_pid: &HashMap<u32, ProcessEntry>,
    children_map: &HashMap<u32, Vec<u32>>,
    allowed: &HashSet<u32>,
    visited: &mut HashSet<u32>,
) -> Option<ProcessNode> {
    if !allowed.contains(&pid) || !visited.insert(pid) {
        return None;
    }
    let entry = by_pid.get(&pid)?.clone();
    let mut children = Vec::new();
    if let Some(kids) = children_map.get(&pid) {
        for &kid in kids {
            if let Some(child_node) = build_process_node(kid, by_pid, children_map, allowed, visited)
            {
                children.push(child_node);
            }
        }
    }
    Some(ProcessNode { entry, children })
}

pub fn load_process_details(entry: &ProcessEntry) -> ProcessDetails {
    let pdir = PathBuf::from("/proc").join(entry.pid.to_string());
    let exe_path = fs::read_link(pdir.join("exe"))
        .map(|p| p.display().to_string())
        .unwrap_or_else(|_| "Permission denied / N/A".to_string());
    let cwd_path = fs::read_link(pdir.join("cwd"))
        .map(|p| p.display().to_string())
        .unwrap_or_else(|_| "Permission denied / N/A".to_string());
    let fd_count = fs::read_dir(pdir.join("fd")).ok().map(|it| it.count());
    let io_rw = read_proc_io_rw(&pdir.join("io"));
    let user = lookup_username(entry.uid).unwrap_or_else(|| entry.uid.to_string());

    let state = match entry.state {
        'R' => "Running (R)".to_string(),
        'S' => "Sleeping (S)".to_string(),
        'D' => "Disk Sleep (D)".to_string(),
        'Z' => "Zombie (Z)".to_string(),
        'T' | 't' => "Stopped (T)".to_string(),
        'I' => "Idle (I)".to_string(),
        other => format!("Unknown ({other})"),
    };

    ProcessDetails {
        pid: entry.pid,
        ppid: entry.ppid,
        name: entry.name.clone(),
        user,
        state,
        threads: entry.threads,
        fd_count,
        cpu_pct: entry.cpu_pct,
        memory_bytes: entry.memory_bytes,
        swap_bytes: entry.swap_bytes,
        drive_bytes_per_sec: entry.drive_bytes_per_sec,
        total_io_read: io_rw.map(|x| x.0),
        total_io_write: io_rw.map(|x| x.1),
        gpu_pct: entry.gpu_pct,
        gpu_mem_bytes: entry.gpu_mem_bytes,
        exe_path,
        cwd_path,
        cmdline: if entry.cmdline.is_empty() {
            format!("[{}]", entry.comm)
        } else {
            entry.cmdline.clone()
        },
        cgroup: if entry.cgroup.is_empty() {
            "N/A".to_string()
        } else {
            entry.cgroup.clone()
        },
    }
}

fn lookup_username(uid: u32) -> Option<String> {
    // SAFETY: `getpwuid` returns a pointer to static libc storage; we immediately copy the string.
    // While not strictly reentrant across threads, this runs only on the UI thread on user action.
    unsafe {
        let pw = libc::getpwuid(uid);
        if pw.is_null() || (*pw).pw_name.is_null() {
            return None;
        }
        Some(CStr::from_ptr((*pw).pw_name).to_string_lossy().to_string())
    }
}

/// Safely send a POSIX signal to one or more PIDs, protecting PID 1 and self PID.
pub fn send_signal(pids: &[u32], sig: libc::c_int) -> SignalResult {
    let self_pid = std::process::id();
    let mut res = SignalResult::default();

    for &pid in pids {
        if pid <= 1 || pid == self_pid {
            res.skipped_protected += 1;
            continue;
        }
        // SAFETY: `libc::kill` is safe for valid positive PIDs and standard signals.
        let rc = unsafe { libc::kill(pid as libc::pid_t, sig) };
        if rc == 0 {
            res.succeeded += 1;
        } else {
            let err = std::io::Error::last_os_error().raw_os_error().unwrap_or(0);
            match err {
                libc::EPERM => res.perm_denied += 1,
                libc::ESRCH => res.not_found += 1,
                _ => res.perm_denied += 1,
            }
        }
    }
    res
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_stat_handles_spaces_and_parens_in_comm() {
        let line = "12345 (Web (Content) Worker) S 999 123 123 0 -1 4194304 100 0 0 0 250 50 0 0 20 0 12 0 123456 999999 2048 18446744073709551615 0 0 0 0 0 0 0 0 0 0 0 0 17 3 0 0 0 0 0";
        let st = parse_proc_pid_stat(line).expect("parsed stat");
        assert_eq!(st.pid, 12345);
        assert_eq!(st.comm, "Web (Content) Worker");
        assert_eq!(st.state, 'S');
        assert_eq!(st.ppid, 999);
        assert_eq!(st.utime, 250);
        assert_eq!(st.stime, 50);
        assert_eq!(st.num_threads, 12);
        assert_eq!(st.rss_pages, 2048);
    }

    #[test]
    fn parse_status_extracts_memory_and_uid() {
        let st = "\
Name:\tdiscord
Uid:\t1000\t1000\t1000\t1000
Threads:\t24
VmRSS:\t  512000 kB
RssAnon:\t  300000 kB
RssFile:\t  200000 kB
RssShmem:\t   12000 kB
VmSwap:\t   10240 kB
";
        let parsed = parse_proc_pid_status(st);
        assert_eq!(parsed.uid, 1000);
        assert_eq!(parsed.threads, 24);
        assert_eq!(parsed.vm_rss_bytes, 512_000 * 1024);
        assert_eq!(parsed.in_use_bytes(), Some(312_000 * 1024));
        assert_eq!(parsed.vm_swap_bytes, 10_240 * 1024);
    }

    #[test]
    fn parse_desktop_and_group_app_descendants() {
        let desktop = "\
[Desktop Entry]
Type=Application
Name=Discord
Exec=/usr/bin/discord --start-minimized
StartupWMClass=discord
";
        let parsed = parse_desktop_entry(desktop).expect("desktop");
        assert_eq!(parsed.name, "Discord");
        assert_eq!(parsed.exec_bin.as_deref(), Some("discord"));

        let mut by_exec = HashMap::new();
        by_exec.insert("discord".to_string(), "Discord".to_string());
        let index = DesktopIndex {
            by_exec,
            by_stem: HashMap::new(),
        };

        let entries = vec![
            ProcessEntry {
                pid: 100,
                ppid: 1,
                name: "Discord".into(),
                comm: "Discord".into(),
                cmdline: "/usr/bin/discord".into(),
                state: 'S',
                uid: 1000,
                threads: 4,
                cpu_pct: 1.5,
                memory_bytes: 200_000_000,
                swap_bytes: 10_000_000,
                drive_bytes_per_sec: 1024.0,
                gpu_pct: 0.0,
                gpu_mem_bytes: 50_000_000,
                cgroup: String::new(),
            },
            ProcessEntry {
                pid: 101,
                ppid: 100,
                name: "Discord".into(),
                comm: "Discord Helper".into(),
                cmdline: "/usr/lib/discord/Discord --type=renderer".into(),
                state: 'S',
                uid: 1000,
                threads: 8,
                cpu_pct: 2.5,
                memory_bytes: 300_000_000,
                swap_bytes: 5_000_000,
                drive_bytes_per_sec: 2048.0,
                gpu_pct: 12.5,
                gpu_mem_bytes: 120_000_000,
                cgroup: String::new(),
            },
            ProcessEntry {
                pid: 50,
                ppid: 1,
                name: "systemd-udevd".into(),
                comm: "systemd-udevd".into(),
                cmdline: "/usr/lib/systemd/systemd-udevd".into(),
                state: 'S',
                uid: 0,
                threads: 1,
                cpu_pct: 0.1,
                memory_bytes: 10_000_000,
                swap_bytes: 0,
                drive_bytes_per_sec: 0.0,
                gpu_pct: 0.0,
                gpu_mem_bytes: 0,
                cgroup: String::new(),
            },
        ];

        let snap = build_process_snapshot(entries, &index, 1000);
        assert_eq!(snap.running_apps_count, 1);
        assert_eq!(snap.apps[0].name, "Discord");
        assert_eq!(snap.apps[0].all_pids.len(), 2);
        assert!((snap.apps[0].cpu_pct - 4.0).abs() < 0.01);
        assert_eq!(snap.apps[0].memory_bytes, 500_000_000);
        assert!((snap.apps[0].gpu_pct - 12.5).abs() < 0.01);
        assert_eq!(snap.apps[0].gpu_mem_bytes, 170_000_000);
        assert_eq!(snap.process_tree.len(), 1);
        assert_eq!(snap.process_tree[0].entry.comm, "systemd-udevd");
    }

    #[test]
    fn desktop_index_matches_reverse_dns_and_launcher_suffix() {
        let mut by_stem = HashMap::new();
        // Simulates /usr/share/applications/dev.zed.Zed.desktop tail indexing
        by_stem.insert("dev.zed.zed".to_string(), "Zed".to_string());
        by_stem.insert("zed".to_string(), "Zed".to_string());
        let mut by_exec = HashMap::new();
        by_exec.insert("zeditor".to_string(), "Zed".to_string());

        let index = DesktopIndex { by_exec, by_stem };
        assert_eq!(
            index.match_process("zed-editor", "/usr/lib/zed/zed-editor --socket", ""),
            Some("Zed".to_string())
        );
    }

    #[test]
    fn parse_smaps_rollup_extracts_pss_and_swap_pss() {
        let content = "\
5618691d4000-7ffefdd66000 ---p 00000000 00:00 0                          [rollup]
Rss:              256000 kB
Pss:              102400 kB
Pss_Anon:          60000 kB
Pss_File:          38400 kB
Pss_Shmem:          4000 kB
Shared_Clean:     153600 kB
Swap:               8192 kB
SwapPss:            4096 kB
";
        let parsed = parse_proc_pid_smaps_rollup(content);
        assert_eq!(parsed.pss_bytes, Some(102_400 * 1024));
        assert_eq!(parsed.in_use_bytes(), Some(64_000 * 1024));
        assert_eq!(parsed.swap_pss_bytes, Some(4_096 * 1024));

        let status = ParsedPidStatus {
            uid: 1000,
            threads: 4,
            vm_rss_bytes: 256_000 * 1024,
            rss_anon_bytes: Some(60_000 * 1024),
            rss_shmem_bytes: Some(4_000 * 1024),
            vm_swap_bytes: 8_192 * 1024,
        };
        assert_eq!(
            select_process_memory_bytes(ProcessMemoryMode::Pss, Some(&parsed), &status, 0, 4096),
            102_400 * 1024
        );
        assert_eq!(
            select_process_memory_bytes(ProcessMemoryMode::PssAnon, Some(&parsed), &status, 0, 4096),
            64_000 * 1024
        );
        assert_eq!(
            select_process_memory_bytes(ProcessMemoryMode::Pss, None, &status, 0, 4096),
            256_000 * 1024
        );
        assert_eq!(
            select_process_memory_bytes(ProcessMemoryMode::PssAnon, None, &status, 0, 4096),
            64_000 * 1024
        );
    }
}

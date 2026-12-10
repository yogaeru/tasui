use std::collections::HashSet;
use std::fs;
use std::path::{Path, PathBuf};
use std::time::Instant;

use super::RingBuffer;

#[derive(Debug, Clone, Default)]
pub struct CpuStaticInfo {
    pub model_name: String,
    pub base_speed_ghz: Option<f64>,
    pub sockets: usize,
    pub physical_cores: usize,
    pub logical_cpus: usize,
    pub virtualization: String,
    pub is_vm: bool,
    pub l1_cache_bytes: u64,
    pub l2_cache_bytes: u64,
    pub l3_cache_bytes: u64,
    pub cpufreq_driver: String,
    pub cpufreq_governor: String,
    pub power_preference: String,
}

#[derive(Debug, Clone)]
pub struct CpuSnapshot {
    pub static_info: CpuStaticInfo,
    pub utilization_pct: f64,
    pub per_core_pct: Vec<f64>,
    pub current_speed_ghz: f64,
    pub power_draw_watts: Option<f64>,
    pub temp_celsius: Option<f64>,
    pub uptime_secs: u64,
    pub processes_total: usize,
    pub threads_total: usize,
    pub open_fds: u64,
    pub util_history: RingBuffer,
    pub temp_history: RingBuffer,
    pub per_core_history: Vec<RingBuffer>,
    pub total_cpu_ticks_delta: u64,
}

#[derive(Debug, Clone, Copy, Default)]
pub struct CpuTimes {
    idle: u64,
    total: u64,
}

pub struct CpuCollector {
    static_info: CpuStaticInfo,
    prev_total: CpuTimes,
    prev_cores: Vec<CpuTimes>,
    util_history: RingBuffer,
    temp_history: RingBuffer,
    per_core_history: Vec<RingBuffer>,
    temp_sensor_path: Option<PathBuf>,
    rapl_energy_path: Option<PathBuf>,
    rapl_max_path: Option<PathBuf>,
    prev_energy_uj: Option<u64>,
    prev_energy_time: Option<Instant>,
}

impl CpuCollector {
    pub fn new() -> Self {
        let static_info = load_cpu_static_info();
        let (prev_total, prev_cores) = read_proc_stat_times().unwrap_or_default();
        let num_cores = prev_cores.len().max(static_info.logical_cpus).max(1);
        let temp_sensor_path = find_cpu_temp_sensor();
        let (rapl_energy_path, rapl_max_path) = find_rapl_paths();
        let prev_energy_uj = rapl_energy_path.as_deref().and_then(read_u64_file);
        let prev_energy_time = prev_energy_uj.map(|_| Instant::now());

        Self {
            static_info,
            prev_total,
            prev_cores,
            util_history: RingBuffer::new(60),
            temp_history: RingBuffer::new(60),
            per_core_history: (0..num_cores).map(|_| RingBuffer::new(60)).collect(),
            temp_sensor_path,
            rapl_energy_path,
            rapl_max_path,
            prev_energy_uj,
            prev_energy_time,
        }
    }

    pub fn sample(&mut self, process_count_override: Option<usize>) -> CpuSnapshot {
        let (curr_total, curr_cores) = read_proc_stat_times().unwrap_or_default();

        let total_delta = curr_total.total.saturating_sub(self.prev_total.total);
        let utilization_pct = calc_cpu_pct(self.prev_total, curr_total);
        self.prev_total = curr_total;

        if self.per_core_history.len() < curr_cores.len() {
            self.per_core_history
                .resize_with(curr_cores.len(), || RingBuffer::new(60));
        }
        let mut per_core_pct = Vec::with_capacity(curr_cores.len());
        for (idx, curr) in curr_cores.iter().enumerate() {
            let prev = self.prev_cores.get(idx).copied().unwrap_or_default();
            let pct = calc_cpu_pct(prev, *curr);
            per_core_pct.push(pct);
            if let Some(hist) = self.per_core_history.get_mut(idx) {
                hist.push(pct);
            }
        }
        if !curr_cores.is_empty() {
            self.prev_cores = curr_cores;
        }

        self.util_history.push(utilization_pct);

        let temp_celsius = self
            .temp_sensor_path
            .as_deref()
            .and_then(read_u64_file)
            .map(|milli| milli as f64 / 1000.0);
        if let Some(t) = temp_celsius {
            self.temp_history.push(t);
        }

        let power_draw_watts = self.sample_power_watts();
        let current_speed_ghz = read_current_freq_ghz(self.static_info.logical_cpus)
            .or(self.static_info.base_speed_ghz)
            .unwrap_or(0.0);
        let uptime_secs = read_uptime_secs();
        let open_fds = read_open_fds();
        let (proc_count_est, threads_total) = read_procs_and_threads();

        CpuSnapshot {
            static_info: self.static_info.clone(),
            utilization_pct,
            per_core_pct,
            current_speed_ghz,
            power_draw_watts,
            temp_celsius,
            uptime_secs,
            processes_total: process_count_override.unwrap_or(proc_count_est),
            threads_total,
            open_fds,
            util_history: self.util_history.clone(),
            temp_history: self.temp_history.clone(),
            per_core_history: self.per_core_history.clone(),
            total_cpu_ticks_delta: total_delta,
        }
    }

    fn sample_power_watts(&mut self) -> Option<f64> {
        let energy_path = self.rapl_energy_path.as_deref()?;
        let curr_uj = read_u64_file(energy_path)?;
        let now = Instant::now();

        let watts = if let (Some(prev_uj), Some(prev_time)) =
            (self.prev_energy_uj, self.prev_energy_time)
        {
            let dt = now.duration_since(prev_time).as_secs_f64();
            if dt > 0.05 {
                let delta_uj = if curr_uj >= prev_uj {
                    curr_uj - prev_uj
                } else if let Some(max_uj) = self.rapl_max_path.as_deref().and_then(read_u64_file)
                {
                    max_uj.saturating_sub(prev_uj) + curr_uj
                } else {
                    0
                };
                Some((delta_uj as f64 / 1_000_000.0) / dt)
            } else {
                None
            }
        } else {
            None
        };

        self.prev_energy_uj = Some(curr_uj);
        self.prev_energy_time = Some(now);
        watts
    }
}

fn calc_cpu_pct(prev: CpuTimes, curr: CpuTimes) -> f64 {
    let total_delta = curr.total.saturating_sub(prev.total);
    let idle_delta = curr.idle.saturating_sub(prev.idle);
    if total_delta == 0 {
        return 0.0;
    }
    let busy = total_delta.saturating_sub(idle_delta);
    ((busy as f64 / total_delta as f64) * 100.0).clamp(0.0, 100.0)
}

fn read_proc_stat_times() -> Option<(CpuTimes, Vec<CpuTimes>)> {
    let content = fs::read_to_string("/proc/stat").ok()?;
    Some(parse_proc_stat(&content))
}

pub fn parse_proc_stat(content: &str) -> (CpuTimes, Vec<CpuTimes>) {
    let mut total = CpuTimes::default();
    let mut cores = Vec::new();

    for line in content.lines() {
        let mut parts = line.split_whitespace();
        let Some(label) = parts.next() else {
            continue;
        };
        if label == "cpu" {
            total = parse_cpu_fields(parts);
        } else if let Some(rest) = label.strip_prefix("cpu")
            && !rest.is_empty()
            && rest.chars().all(|c| c.is_ascii_digit())
        {
            cores.push(parse_cpu_fields(parts));
        }
    }

    (total, cores)
}

fn parse_cpu_fields<'a>(mut parts: impl Iterator<Item = &'a str>) -> CpuTimes {
    let user = parts.next().and_then(|s| s.parse::<u64>().ok()).unwrap_or(0);
    let nice = parts.next().and_then(|s| s.parse::<u64>().ok()).unwrap_or(0);
    let system = parts.next().and_then(|s| s.parse::<u64>().ok()).unwrap_or(0);
    let idle = parts.next().and_then(|s| s.parse::<u64>().ok()).unwrap_or(0);
    let iowait = parts.next().and_then(|s| s.parse::<u64>().ok()).unwrap_or(0);
    let irq = parts.next().and_then(|s| s.parse::<u64>().ok()).unwrap_or(0);
    let softirq = parts.next().and_then(|s| s.parse::<u64>().ok()).unwrap_or(0);
    let steal = parts.next().and_then(|s| s.parse::<u64>().ok()).unwrap_or(0);

    let idle_all = idle.saturating_add(iowait);
    let non_idle = user + nice + system + irq + softirq + steal;
    CpuTimes {
        idle: idle_all,
        total: idle_all + non_idle,
    }
}

pub fn load_cpu_static_info() -> CpuStaticInfo {
    let cpuinfo = fs::read_to_string("/proc/cpuinfo").unwrap_or_default();
    let mut info = parse_cpuinfo_static(&cpuinfo);

    if let Some(base_khz) = read_u64_file(Path::new(
        "/sys/devices/system/cpu/cpu0/cpufreq/base_frequency",
    )) {
        info.base_speed_ghz = Some(base_khz as f64 / 1_000_000.0);
    } else if let Some(max_khz) = read_u64_file(Path::new(
        "/sys/devices/system/cpu/cpu0/cpufreq/cpuinfo_max_freq",
    )) {
        info.base_speed_ghz = Some(max_khz as f64 / 1_000_000.0);
    }

    let (l1, l2, l3) = read_cache_sizes();
    info.l1_cache_bytes = l1;
    info.l2_cache_bytes = l2;
    info.l3_cache_bytes = l3;

    info.cpufreq_driver =
        read_trimmed("/sys/devices/system/cpu/cpu0/cpufreq/scaling_driver")
            .unwrap_or_else(|| "N/A".to_string());
    info.cpufreq_governor =
        read_trimmed("/sys/devices/system/cpu/cpu0/cpufreq/scaling_governor")
            .unwrap_or_else(|| "N/A".to_string());
    info.power_preference =
        read_trimmed("/sys/devices/system/cpu/cpu0/cpufreq/energy_performance_preference")
            .unwrap_or_else(|| "N/A".to_string());

    if Path::new("/dev/kvm").exists() && info.virtualization == "Supported" {
        info.virtualization = "KVM / Hardware".to_string();
    }

    info
}

pub fn parse_cpuinfo_static(content: &str) -> CpuStaticInfo {
    let mut model_name = String::new();
    let mut logical_cpus = 0usize;
    let mut sockets = HashSet::new();
    let mut core_pairs = HashSet::new();
    let mut cur_phys = 0usize;
    let mut cur_core = 0usize;
    let mut cpu_cores_field = 0usize;
    let mut has_vmx = false;
    let mut has_svm = false;
    let mut is_vm = false;

    for line in content.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() {
            core_pairs.insert((cur_phys, cur_core));
            continue;
        }
        let Some((key, val)) = trimmed.split_once(':') else {
            continue;
        };
        let key = key.trim();
        let val = val.trim();
        match key {
            "processor" => logical_cpus += 1,
            "model name" if model_name.is_empty() => model_name = val.to_string(),
            "physical id" => {
                cur_phys = val.parse().unwrap_or(0);
                sockets.insert(cur_phys);
            }
            "core id" => cur_core = val.parse().unwrap_or(0),
            "cpu cores" if cpu_cores_field == 0 => {
                cpu_cores_field = val.parse().unwrap_or(0);
            }
            "flags" => {
                for flag in val.split_whitespace() {
                    match flag {
                        "vmx" => has_vmx = true,
                        "svm" => has_svm = true,
                        "hypervisor" => is_vm = true,
                        _ => {}
                    }
                }
            }
            _ => {}
        }
    }
    if logical_cpus > 0 {
        core_pairs.insert((cur_phys, cur_core));
    }

    let socket_count = sockets.len().max(1);
    let physical_cores = if !core_pairs.is_empty() {
        core_pairs.len()
    } else if cpu_cores_field > 0 {
        cpu_cores_field * socket_count
    } else {
        logical_cpus.max(1)
    };

    let virtualization = if has_vmx {
        "KVM / Intel VT-x".to_string()
    } else if has_svm {
        "KVM / AMD-V".to_string()
    } else {
        "Disabled / N/A".to_string()
    };

    CpuStaticInfo {
        model_name: if model_name.is_empty() {
            "Unknown Linux CPU".to_string()
        } else {
            model_name
        },
        base_speed_ghz: None,
        sockets: socket_count,
        physical_cores,
        logical_cpus: logical_cpus.max(1),
        virtualization,
        is_vm,
        ..Default::default()
    }
}

fn read_cache_sizes() -> (u64, u64, u64) {
    let mut seen = HashSet::new();
    let mut l1 = 0u64;
    let mut l2 = 0u64;
    let mut l3 = 0u64;

    let Ok(cpu_entries) = fs::read_dir("/sys/devices/system/cpu") else {
        return (0, 0, 0);
    };

    for entry in cpu_entries.flatten() {
        let name = entry.file_name();
        let name_str = name.to_string_lossy();
        let Some(rest) = name_str.strip_prefix("cpu") else {
            continue;
        };
        if rest.is_empty() || !rest.chars().all(|c| c.is_ascii_digit()) {
            continue;
        }
        let cache_dir = entry.path().join("cache");
        let Ok(indices) = fs::read_dir(&cache_dir) else {
            continue;
        };
        for idx_entry in indices.flatten() {
            let idx_path = idx_entry.path();
            let Some(level) = read_trimmed_path(&idx_path.join("level"))
                .and_then(|s| s.parse::<u8>().ok())
            else {
                continue;
            };
            let cache_type =
                read_trimmed_path(&idx_path.join("type")).unwrap_or_else(|| "Unified".into());
            let shared_map =
                read_trimmed_path(&idx_path.join("shared_cpu_list")).unwrap_or_default();
            let Some(size_str) = read_trimmed_path(&idx_path.join("size")) else {
                continue;
            };
            let Some(bytes) = parse_cache_size(&size_str) else {
                continue;
            };
            if seen.insert((level, cache_type, shared_map)) {
                match level {
                    1 => l1 += bytes,
                    2 => l2 += bytes,
                    3 => l3 += bytes,
                    _ => {}
                }
            }
        }
    }

    (l1, l2, l3)
}

pub fn parse_cache_size(s: &str) -> Option<u64> {
    let t = s.trim();
    if let Some(num) = t.strip_suffix('K') {
        num.parse::<u64>().ok().map(|v| v * 1024)
    } else if let Some(num) = t.strip_suffix('M') {
        num.parse::<u64>().ok().map(|v| v * 1024 * 1024)
    } else if let Some(num) = t.strip_suffix('G') {
        num.parse::<u64>().ok().map(|v| v * 1024 * 1024 * 1024)
    } else {
        t.parse::<u64>().ok()
    }
}

fn find_cpu_temp_sensor() -> Option<PathBuf> {
    let entries = fs::read_dir("/sys/class/hwmon").ok()?;
    let mut coretemp_fallback: Option<PathBuf> = None;
    let mut acpitz_fallback: Option<PathBuf> = None;

    for entry in entries.flatten() {
        let dir = entry.path();
        let name = read_trimmed_path(&dir.join("name")).unwrap_or_default();
        if matches!(name.as_str(), "coretemp" | "k10temp" | "zenpower" | "cpu_thermal") {
            let Ok(files) = fs::read_dir(&dir) else {
                continue;
            };
            let mut inputs: Vec<PathBuf> = files
                .flatten()
                .map(|f| f.path())
                .filter(|p| {
                    p.file_name()
                        .and_then(|n| n.to_str())
                        .is_some_and(|n| n.starts_with("temp") && n.ends_with("_input"))
                })
                .collect();
            inputs.sort();
            for input in &inputs {
                let label_path = PathBuf::from(
                    input
                        .to_string_lossy()
                        .replace("_input", "_label"),
                );
                let label = read_trimmed_path(&label_path).unwrap_or_default();
                if label.contains("Package") || label.contains("Tctl") || label.contains("Tdie") {
                    return Some(input.clone());
                }
            }
            if coretemp_fallback.is_none() {
                coretemp_fallback = inputs.into_iter().next();
            }
        } else if name == "acpitz" && acpitz_fallback.is_none() {
            let candidate = dir.join("temp1_input");
            if candidate.exists() {
                acpitz_fallback = Some(candidate);
            }
        }
    }

    coretemp_fallback.or(acpitz_fallback)
}

fn find_rapl_paths() -> (Option<PathBuf>, Option<PathBuf>) {
    let base = Path::new("/sys/class/powercap/intel-rapl:0");
    let energy = base.join("energy_uj");
    if read_u64_file(&energy).is_some() {
        let max = base.join("max_energy_range_uj");
        return (Some(energy), max.exists().then_some(max));
    }
    (None, None)
}

fn read_current_freq_ghz(logical_cpus: usize) -> Option<f64> {
    let mut sum_khz = 0u64;
    let mut count = 0u64;
    for idx in 0..logical_cpus {
        let path = format!("/sys/devices/system/cpu/cpu{idx}/cpufreq/scaling_cur_freq");
        if let Some(khz) = read_u64_file(Path::new(&path)) {
            sum_khz += khz;
            count += 1;
        }
    }
    if count > 0 {
        return Some((sum_khz as f64 / count as f64) / 1_000_000.0);
    }

    // Fallback: /proc/cpuinfo cpu MHz
    let cpuinfo = fs::read_to_string("/proc/cpuinfo").ok()?;
    let mut sum_mhz = 0.0f64;
    let mut mhz_count = 0usize;
    for line in cpuinfo.lines() {
        if let Some(rest) = line.strip_prefix("cpu MHz")
            && let Some((_, val)) = rest.split_once(':')
            && let Ok(mhz) = val.trim().parse::<f64>()
        {
            sum_mhz += mhz;
            mhz_count += 1;
        }
    }
    (mhz_count > 0).then(|| (sum_mhz / mhz_count as f64) / 1000.0)
}

fn read_uptime_secs() -> u64 {
    fs::read_to_string("/proc/uptime")
        .ok()
        .and_then(|s| s.split_whitespace().next().and_then(|v| v.parse::<f64>().ok()))
        .map(|v| v.max(0.0) as u64)
        .unwrap_or(0)
}

fn read_open_fds() -> u64 {
    fs::read_to_string("/proc/sys/fs/file-nr")
        .ok()
        .and_then(|s| s.split_whitespace().next().and_then(|v| v.parse::<u64>().ok()))
        .unwrap_or(0)
}

fn read_procs_and_threads() -> (usize, usize) {
    let mut procs = 0usize;
    let mut threads = 0usize;
    if let Ok(entries) = fs::read_dir("/proc") {
        for entry in entries.flatten() {
            let name = entry.file_name();
            let s = name.to_string_lossy();
            if !s.is_empty() && s.bytes().all(|b| b.is_ascii_digit()) {
                procs += 1;
                if let Ok(stat) = fs::read_to_string(entry.path().join("stat"))
                    && let Some(rparen) = stat.rfind(')')
                    && let Some(after) = stat.get(rparen + 2..)
                    && let Some(nt) = after.split_whitespace().nth(17)
                    && let Ok(n) = nt.parse::<usize>()
                {
                    threads += n;
                }
            }
        }
    }
    (procs, threads.max(procs))
}

fn read_u64_file(path: &Path) -> Option<u64> {
    fs::read_to_string(path).ok()?.trim().parse::<u64>().ok()
}

fn read_trimmed(path: &str) -> Option<String> {
    read_trimmed_path(Path::new(path))
}

fn read_trimmed_path(path: &Path) -> Option<String> {
    let s = fs::read_to_string(path).ok()?;
    let trimmed = s.trim();
    (!trimmed.is_empty()).then(|| trimmed.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_proc_stat_deltas() {
        let s1 = "cpu  100 0 50 850 0 0 0 0 0 0\ncpu0 50 0 25 425 0 0 0 0 0 0\ncpu1 50 0 25 425 0 0 0 0 0 0\nintr 10\n";
        let s2 = "cpu  150 0 75 975 0 0 0 0 0 0\ncpu0 90 0 35 475 0 0 0 0 0 0\ncpu1 60 0 40 500 0 0 0 0 0 0\n";
        let (t1, c1) = parse_proc_stat(s1);
        let (t2, c2) = parse_proc_stat(s2);
        assert_eq!(c1.len(), 2);
        assert_eq!(c2.len(), 2);
        // Total delta: busy 75, idle 125, total 200 -> 37.5%
        let pct = calc_cpu_pct(t1, t2);
        assert!((pct - 37.5).abs() < 0.01);
        // Core 0: busy +50, idle +50 -> 50%
        assert!((calc_cpu_pct(c1[0], c2[0]) - 50.0).abs() < 0.01);
    }

    #[test]
    fn parse_cpuinfo_and_cache() {
        let fixture = "\
processor\t: 0
model name\t: 12th Gen Intel(R) Core(TM) i5-12450HX
physical id\t: 0
core id\t\t: 0
cpu cores\t: 8
flags\t\t: fpu vme vmx sse

processor\t: 1
model name\t: 12th Gen Intel(R) Core(TM) i5-12450HX
physical id\t: 0
core id\t\t: 0
cpu cores\t: 8
flags\t\t: fpu vme vmx sse

processor\t: 2
model name\t: 12th Gen Intel(R) Core(TM) i5-12450HX
physical id\t: 0
core id\t\t: 1
cpu cores\t: 8
flags\t\t: fpu vme vmx sse
";
        let info = parse_cpuinfo_static(fixture);
        assert_eq!(info.model_name, "12th Gen Intel(R) Core(TM) i5-12450HX");
        assert_eq!(info.sockets, 1);
        assert_eq!(info.physical_cores, 2);
        assert_eq!(info.logical_cpus, 3);
        assert!(info.virtualization.contains("Intel VT-x"));
        assert!(!info.is_vm);
        assert_eq!(parse_cache_size("32K"), Some(32 * 1024));
        assert_eq!(parse_cache_size("12M"), Some(12 * 1024 * 1024));
    }
}

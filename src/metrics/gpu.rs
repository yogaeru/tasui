use std::collections::{HashMap, HashSet};
use std::fs;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

#[cfg(feature = "nvidia")]
use std::time::{SystemTime, UNIX_EPOCH};

use super::RingBuffer;

#[derive(Debug, Clone)]
pub struct GpuSnapshot {
    pub display_name: String,
    pub model: String,
    pub vendor: String,
    pub driver_version: String,
    pub utilization_pct: f64,
    pub vram_used_bytes: u64,
    pub vram_total_bytes: u64,
    pub vram_pct: f64,
    pub temp_celsius: Option<f64>,
    pub power_draw_watts: Option<f64>,
    pub core_clock_mhz: Option<u32>,
    pub mem_clock_mhz: Option<u32>,
    pub util_history: RingBuffer,
    pub vram_history: RingBuffer,
}

#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct ProcessGpuUsage {
    pub gpu_pct: f64,
    pub vram_bytes: u64,
}

struct DrmGpu {
    card_name: String,
    vendor_name: String,
    model_name: String,
    device_dir: PathBuf,
    hwmon_temp: Option<PathBuf>,
    util_history: RingBuffer,
    vram_history: RingBuffer,
    temp_history: RingBuffer,
}

pub struct GpuMonitor {
    #[cfg(feature = "nvidia")]
    nvml: Option<nvml_wrapper::Nvml>,
    #[cfg(feature = "nvidia")]
    nvml_histories: Vec<(RingBuffer, RingBuffer, RingBuffer)>,
    #[cfg(feature = "nvidia")]
    nvml_last_max_ts: Vec<u64>,
    drm_gpus: Vec<DrmGpu>,
    drm_fdinfo_prev: HashMap<u32, u64>,
    drm_fdinfo_prev_time: Option<Instant>,
}

impl GpuMonitor {
    pub fn new() -> Self {
        #[cfg(feature = "nvidia")]
        let (nvml, nvml_count) = match nvml_wrapper::Nvml::init() {
            Ok(n) => {
                let count = n.device_count().unwrap_or(0) as usize;
                (Some(n), count)
            }
            Err(_) => (None, 0),
        };

        #[cfg(feature = "nvidia")]
        let nvml_active = nvml.is_some() && nvml_count > 0;
        #[cfg(not(feature = "nvidia"))]
        let nvml_active = false;

        let drm_gpus = discover_drm_gpus(nvml_active);

        Self {
            #[cfg(feature = "nvidia")]
            nvml,
            #[cfg(feature = "nvidia")]
            nvml_histories: (0..nvml_count)
                .map(|_| (RingBuffer::new(60), RingBuffer::new(60), RingBuffer::new(60)))
                .collect(),
            #[cfg(feature = "nvidia")]
            nvml_last_max_ts: vec![0; nvml_count],
            drm_gpus,
            drm_fdinfo_prev: HashMap::new(),
            drm_fdinfo_prev_time: None,
        }
    }

    pub fn sample(
        &mut self,
        collect_per_pid: bool,
        interval: Duration,
    ) -> (Vec<GpuSnapshot>, HashMap<u32, ProcessGpuUsage>) {
        let mut gpus = Vec::new();
        let mut pid_map: HashMap<u32, ProcessGpuUsage> = HashMap::new();

        #[cfg(feature = "nvidia")]
        if let Some(nvml) = &self.nvml {
            let driver = nvml
                .sys_driver_version()
                .unwrap_or_else(|_| "NVIDIA".to_string());
            let count = nvml.device_count().unwrap_or(0) as usize;
            if self.nvml_histories.len() < count {
                self.nvml_histories.resize_with(count, || {
                    (RingBuffer::new(60), RingBuffer::new(60), RingBuffer::new(60))
                });
                self.nvml_last_max_ts.resize(count, 0);
            }

            let now_us = SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .map(|d| d.as_micros() as u64)
                .unwrap_or(0);

            for idx in 0..count {
                let Ok(dev) = nvml.device_by_index(idx as u32) else {
                    continue;
                };
                let model = dev.name().unwrap_or_else(|_| format!("NVIDIA GPU {idx}"));
                let util = dev.utilization_rates().ok();
                let utilization_pct = util.as_ref().map(|u| u.gpu as f64).unwrap_or(0.0);
                let mem = dev.memory_info().ok();
                let (vram_used_bytes, vram_total_bytes) =
                    mem.map(|m| (m.used, m.total)).unwrap_or((0, 0));
                let vram_pct = if vram_total_bytes > 0 {
                    (vram_used_bytes as f64 / vram_total_bytes as f64 * 100.0).clamp(0.0, 100.0)
                } else {
                    0.0
                };
                let temp_celsius = dev
                    .temperature(nvml_wrapper::enum_wrappers::device::TemperatureSensor::Gpu)
                    .ok()
                    .map(|t| t as f64);
                let power_draw_watts = dev.power_usage().ok().map(|mw| mw as f64 / 1000.0);
                let core_clock_mhz = dev
                    .clock_info(nvml_wrapper::enum_wrappers::device::Clock::Graphics)
                    .ok();
                let mem_clock_mhz = dev
                    .clock_info(nvml_wrapper::enum_wrappers::device::Clock::Memory)
                    .ok();

                let hist = &mut self.nvml_histories[idx];
                hist.0.push(utilization_pct);
                hist.1.push(vram_pct);
                if let Some(t) = temp_celsius {
                    hist.2.push(t);
                }

                let gpu_idx = gpus.len();
                gpus.push(GpuSnapshot {
                    display_name: format!("GPU {gpu_idx}"),
                    model,
                    vendor: "NVIDIA".to_string(),
                    driver_version: driver.clone(),
                    utilization_pct,
                    vram_used_bytes,
                    vram_total_bytes,
                    vram_pct,
                    temp_celsius,
                    power_draw_watts,
                    core_clock_mhz,
                    mem_clock_mhz,
                    util_history: hist.0.clone(),
                    vram_history: hist.1.clone(),
                });

                if collect_per_pid {
                    let mut gpu_pids: HashMap<u32, ProcessGpuUsage> = HashMap::new();

                    if let Ok(procs) = dev.running_graphics_processes() {
                        for p in procs {
                            if let nvml_wrapper::enums::device::UsedGpuMemory::Used(b) =
                                p.used_gpu_memory
                                && b < u64::MAX
                            {
                                let entry = gpu_pids.entry(p.pid).or_default();
                                entry.vram_bytes = entry.vram_bytes.max(b);
                            }
                        }
                    }

                    if let Ok(procs) = dev.running_compute_processes() {
                        for p in procs {
                            if let nvml_wrapper::enums::device::UsedGpuMemory::Used(b) =
                                p.used_gpu_memory
                                && b < u64::MAX
                            {
                                let entry = gpu_pids.entry(p.pid).or_default();
                                entry.vram_bytes = entry.vram_bytes.max(b);
                            }
                        }
                    }

                    let since_ts =
                        compute_nvml_lookback_ts(now_us, self.nvml_last_max_ts[idx], interval);
                    let samples_res = match dev.process_utilization_stats(Some(since_ts)) {
                        Err(nvml_wrapper::error::NvmlError::InsufficientSize(_)) => {
                            dev.process_utilization_stats(Some(since_ts))
                        }
                        other => other,
                    };

                    if let Ok(samples) = samples_res {
                        for s in samples {
                            if s.pid == 0 {
                                continue;
                            }
                            self.nvml_last_max_ts[idx] =
                                self.nvml_last_max_ts[idx].max(s.timestamp);
                            let util_pct = sanitize_nvml_pct(s.sm_util)
                                .max(sanitize_nvml_pct(s.enc_util))
                                .max(sanitize_nvml_pct(s.dec_util));
                            let entry = gpu_pids.entry(s.pid).or_default();
                            entry.gpu_pct = entry.gpu_pct.max(util_pct);
                        }
                    }

                    for (pid, usage) in gpu_pids {
                        let entry = pid_map.entry(pid).or_default();
                        entry.vram_bytes = entry.vram_bytes.saturating_add(usage.vram_bytes);
                        entry.gpu_pct = (entry.gpu_pct + usage.gpu_pct).clamp(0.0, 100.0);
                    }
                }
            }
        }
        #[cfg(not(feature = "nvidia"))]
        let _ = interval;

        for drm in &mut self.drm_gpus {
            let util = read_u64(&drm.device_dir.join("gpu_busy_percent"))
                .map(|v| (v as f64).clamp(0.0, 100.0))
                .unwrap_or(0.0);
            let vram_used = read_u64(&drm.device_dir.join("mem_info_vram_used")).unwrap_or(0);
            let vram_total = read_u64(&drm.device_dir.join("mem_info_vram_total")).unwrap_or(0);
            let vram_pct = if vram_total > 0 {
                (vram_used as f64 / vram_total as f64 * 100.0).clamp(0.0, 100.0)
            } else {
                0.0
            };
            let temp = drm
                .hwmon_temp
                .as_deref()
                .and_then(read_u64)
                .map(|m| m as f64 / 1000.0);

            drm.util_history.push(util);
            drm.vram_history.push(vram_pct);
            if let Some(t) = temp {
                drm.temp_history.push(t);
            }

            let gpu_idx = gpus.len();
            gpus.push(GpuSnapshot {
                display_name: format!("GPU {gpu_idx} ({})", drm.card_name),
                model: drm.model_name.clone(),
                vendor: drm.vendor_name.clone(),
                driver_version: "DRM sysfs".to_string(),
                utilization_pct: util,
                vram_used_bytes: vram_used,
                vram_total_bytes: vram_total,
                vram_pct,
                temp_celsius: temp,
                power_draw_watts: None,
                core_clock_mhz: None,
                mem_clock_mhz: None,
                util_history: drm.util_history.clone(),
                vram_history: drm.vram_history.clone(),
            });
        }

        if collect_per_pid && !self.drm_gpus.is_empty() {
            self.sample_drm_fdinfo(&mut pid_map);
        }

        (gpus, pid_map)
    }

    fn sample_drm_fdinfo(&mut self, pid_map: &mut HashMap<u32, ProcessGpuUsage>) {
        let now = Instant::now();
        let dt_ns = self
            .drm_fdinfo_prev_time
            .map(|t| now.duration_since(t).as_secs_f64() * 1_000_000_000.0)
            .unwrap_or(0.0);
        self.drm_fdinfo_prev_time = Some(now);

        let Ok(proc_dir) = fs::read_dir("/proc") else {
            return;
        };

        let mut new_prev: HashMap<u32, u64> = HashMap::new();

        for proc_entry in proc_dir.flatten() {
            let fname = proc_entry.file_name();
            let Ok(pid) = fname.to_string_lossy().parse::<u32>() else {
                continue;
            };
            let fdinfo_dir = proc_entry.path().join("fdinfo");
            let Ok(fd_entries) = fs::read_dir(fdinfo_dir) else {
                continue;
            };

            let mut seen_clients: HashSet<u64> = HashSet::new();
            let mut total_engine_ns = 0u64;
            let mut total_vram_bytes = 0u64;
            let mut found_drm = false;

            for fd_entry in fd_entries.flatten() {
                let Ok(content) = fs::read_to_string(fd_entry.path()) else {
                    continue;
                };
                let Some(parsed) = parse_drm_fdinfo(&content) else {
                    continue;
                };
                if let Some(cid) = parsed.client_id
                    && !seen_clients.insert(cid)
                {
                    continue;
                }
                found_drm = true;
                total_engine_ns = total_engine_ns.saturating_add(parsed.engine_ns);
                total_vram_bytes = total_vram_bytes.saturating_add(parsed.vram_bytes);
            }

            if !found_drm {
                continue;
            }

            new_prev.insert(pid, total_engine_ns);
            let gpu_pct = if dt_ns > 1_000_000.0
                && let Some(&prev_ns) = self.drm_fdinfo_prev.get(&pid)
            {
                let delta_ns = total_engine_ns.saturating_sub(prev_ns) as f64;
                ((delta_ns / dt_ns) * 100.0).clamp(0.0, 100.0)
            } else {
                0.0
            };

            if total_vram_bytes > 0 || gpu_pct > 0.0 {
                let entry = pid_map.entry(pid).or_default();
                entry.vram_bytes = entry.vram_bytes.saturating_add(total_vram_bytes);
                entry.gpu_pct = (entry.gpu_pct + gpu_pct).clamp(0.0, 100.0);
            }
        }

        self.drm_fdinfo_prev = new_prev;
    }
}

#[cfg(any(feature = "nvidia", test))]
fn sanitize_nvml_pct(val: u32) -> f64 {
    if val <= 100 { val as f64 } else { 0.0 }
}

#[cfg(any(feature = "nvidia", test))]
fn compute_nvml_lookback_ts(now_us: u64, last_max_ts: u64, interval: Duration) -> u64 {
    let window_us = (interval.as_micros() as u64)
        .saturating_mul(2)
        .saturating_add(500_000)
        .clamp(2_000_000, 5_000_000);
    let anchor = now_us.max(last_max_ts);
    anchor.saturating_sub(window_us)
}

#[derive(Debug, Default, PartialEq, Eq)]
struct ParsedDrmFdinfo {
    client_id: Option<u64>,
    engine_ns: u64,
    vram_bytes: u64,
}

fn parse_drm_fdinfo(content: &str) -> Option<ParsedDrmFdinfo> {
    let mut is_drm = false;
    let mut out = ParsedDrmFdinfo::default();
    let mut resident_vram = 0u64;
    let mut memory_vram = 0u64;
    let mut total_vram = 0u64;
    let mut fallback_resident = 0u64;

    for line in content.lines() {
        let Some((k, v)) = line.split_once(':') else {
            continue;
        };
        let key = k.trim();
        let val = v.trim();
        if key == "drm-driver" {
            is_drm = true;
        } else if key == "drm-client-id" {
            is_drm = true;
            out.client_id = val.parse::<u64>().ok();
        } else if key.starts_with("drm-engine-") {
            is_drm = true;
            if let Some(ns_str) = val.strip_suffix("ns")
                && let Ok(ns) = ns_str.trim().parse::<u64>()
            {
                out.engine_ns = out.engine_ns.saturating_add(ns);
            }
        } else if key == "drm-resident-vram" {
            is_drm = true;
            if let Some(b) = parse_size_with_unit(val) {
                resident_vram = resident_vram.saturating_add(b);
            }
        } else if key == "drm-memory-vram" {
            is_drm = true;
            if let Some(b) = parse_size_with_unit(val) {
                memory_vram = memory_vram.saturating_add(b);
            }
        } else if key == "drm-total-vram" {
            is_drm = true;
            if let Some(b) = parse_size_with_unit(val) {
                total_vram = total_vram.saturating_add(b);
            }
        } else if key == "drm-resident-memory" {
            is_drm = true;
            if let Some(b) = parse_size_with_unit(val) {
                fallback_resident = fallback_resident.saturating_add(b);
            }
        }
    }

    if !is_drm {
        return None;
    }
    out.vram_bytes = if resident_vram > 0 {
        resident_vram
    } else if memory_vram > 0 {
        memory_vram
    } else if total_vram > 0 {
        total_vram
    } else {
        fallback_resident
    };
    Some(out)
}

fn parse_size_with_unit(val: &str) -> Option<u64> {
    let mut parts = val.split_whitespace();
    let num = parts.next()?.parse::<u64>().ok()?;
    let unit = parts.next().unwrap_or("B").to_ascii_lowercase();
    let mult = match unit.as_str() {
        "b" => 1,
        "kib" | "kb" | "k" => 1024,
        "mib" | "mb" | "m" => 1024 * 1024,
        "gib" | "gb" | "g" => 1024 * 1024 * 1024,
        _ => 1,
    };
    Some(num.saturating_mul(mult))
}

fn discover_drm_gpus(skip_nvidia: bool) -> Vec<DrmGpu> {
    let mut out = Vec::new();
    let Ok(entries) = fs::read_dir("/sys/class/drm") else {
        return out;
    };
    let mut cards: Vec<_> = entries
        .flatten()
        .filter(|e| {
            let n = e.file_name().to_string_lossy().to_string();
            n.starts_with("card") && n[4..].chars().all(|c| c.is_ascii_digit())
        })
        .collect();
    cards.sort_by_key(|e| e.file_name());

    for entry in cards {
        let card_name = entry.file_name().to_string_lossy().to_string();
        let dev_dir = entry.path().join("device");
        let vendor_id = fs::read_to_string(dev_dir.join("vendor"))
            .ok()
            .map(|s| s.trim().to_ascii_lowercase())
            .unwrap_or_default();

        if skip_nvidia && vendor_id == "0x10de" {
            continue;
        }
        let has_drm_metrics = dev_dir.join("gpu_busy_percent").exists()
            || dev_dir.join("mem_info_vram_total").exists();
        if !has_drm_metrics {
            continue;
        }

        let vendor_name = match vendor_id.as_str() {
            "0x1002" => "AMD".to_string(),
            "0x8086" => "Intel".to_string(),
            "0x10de" => "NVIDIA".to_string(),
            _ => "GPU".to_string(),
        };
        let dev_id = fs::read_to_string(dev_dir.join("device"))
            .ok()
            .map(|s| s.trim().to_string())
            .unwrap_or_default();
        let model_name = format!("{vendor_name} Graphics ({dev_id})");

        let hwmon_temp = find_drm_hwmon_temp(&dev_dir);
        out.push(DrmGpu {
            card_name,
            vendor_name,
            model_name,
            device_dir: dev_dir,
            hwmon_temp,
            util_history: RingBuffer::new(60),
            vram_history: RingBuffer::new(60),
            temp_history: RingBuffer::new(60),
        });
    }
    out
}

fn find_drm_hwmon_temp(dev_dir: &Path) -> Option<PathBuf> {
    let hwmon = dev_dir.join("hwmon");
    let entries = fs::read_dir(hwmon).ok()?;
    for e in entries.flatten() {
        let p = e.path().join("temp1_input");
        if p.exists() {
            return Some(p);
        }
    }
    None
}

fn read_u64(path: &Path) -> Option<u64> {
    fs::read_to_string(path).ok()?.trim().parse::<u64>().ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sanitize_nvml_pct_handles_sentinels() {
        assert_eq!(sanitize_nvml_pct(0), 0.0);
        assert_eq!(sanitize_nvml_pct(42), 42.0);
        assert_eq!(sanitize_nvml_pct(100), 100.0);
        assert_eq!(sanitize_nvml_pct(101), 0.0);
        assert_eq!(sanitize_nvml_pct(u32::MAX), 0.0);
    }

    #[test]
    fn compute_nvml_lookback_ts_clamps_window_and_anchor() {
        let now = 1_700_000_000_000_000u64;
        assert_eq!(
            compute_nvml_lookback_ts(now, 0, Duration::from_secs(1)),
            now - 2_500_000
        );
        // Very short interval clamps to 2.0s minimum lookback
        assert_eq!(
            compute_nvml_lookback_ts(now, 0, Duration::from_millis(250)),
            now - 2_000_000
        );
        // Large interval clamps to 5.0s maximum lookback
        assert_eq!(
            compute_nvml_lookback_ts(now, 0, Duration::from_secs(10)),
            now - 5_000_000
        );
        // Clock skew: last_max_ts ahead of now anchors lookback to last_max_ts
        let ahead = now + 10_000_000;
        assert_eq!(
            compute_nvml_lookback_ts(now, ahead, Duration::from_secs(1)),
            ahead - 2_500_000
        );
    }

    #[test]
    fn parse_drm_fdinfo_extracts_engines_and_vram() {
        let sample = "\
pos:\t0
flags:\t02000002
mnt_id:\t27
drm-driver:\tamdgpu
drm-client-id:\t42
drm-engine-gfx:\t123456789 ns
drm-engine-compute:\t1000 ns
drm-memory-vram:\t128 MiB
drm-resident-memory:\t512 MiB
";
        let parsed = parse_drm_fdinfo(sample).expect("drm fdinfo");
        assert_eq!(parsed.client_id, Some(42));
        assert_eq!(parsed.engine_ns, 123_457_789);
        assert_eq!(parsed.vram_bytes, 128 * 1024 * 1024);

        let intel_sample = "\
drm-driver:\ti915
drm-client-id:\t7
drm-engine-render:\t5000000 ns
drm-resident-memory:\t4096 KiB
";
        let parsed_intel = parse_drm_fdinfo(intel_sample).expect("intel drm fdinfo");
        assert_eq!(parsed_intel.client_id, Some(7));
        assert_eq!(parsed_intel.engine_ns, 5_000_000);
        assert_eq!(parsed_intel.vram_bytes, 4096 * 1024);

        let multi_vram_sample = "\
drm-driver:\tamdgpu
drm-client-id:\t9
drm-resident-vram:\t64 MiB
drm-memory-vram:\t64 MiB
drm-total-vram:\t128 MiB
";
        let parsed_multi = parse_drm_fdinfo(multi_vram_sample).expect("multi vram drm fdinfo");
        assert_eq!(parsed_multi.vram_bytes, 64 * 1024 * 1024);
    }

    #[test]
    fn live_gpu_per_pid_smoke() {
        let mut mon = GpuMonitor::new();
        let (gpus, pid_map) = mon.sample(true, Duration::from_secs(1));
        eprintln!(
            "live_gpu_per_pid_smoke: gpus={}, pid_entries={}",
            gpus.len(),
            pid_map.len()
        );
        for (pid, usage) in pid_map.iter().take(15) {
            eprintln!(
                "  pid={pid}: gpu_pct={:.1}%, vram_bytes={}",
                usage.gpu_pct, usage.vram_bytes
            );
        }
        if !gpus.is_empty() {
            // Confirm no NaN/sentinel leaked into gpu_pct
            for usage in pid_map.values() {
                assert!(usage.gpu_pct.is_finite() && (0.0..=100.0).contains(&usage.gpu_pct));
            }
        }
    }
}

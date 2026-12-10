use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};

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

#[derive(Debug, Clone, Copy, Default)]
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
    nvml_last_ts: Vec<Option<u64>>,
    drm_gpus: Vec<DrmGpu>,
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
            nvml_last_ts: vec![None; nvml_count],
            drm_gpus,
        }
    }

    pub fn sample(&mut self, collect_per_pid: bool) -> (Vec<GpuSnapshot>, HashMap<u32, ProcessGpuUsage>) {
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
                self.nvml_last_ts.resize(count, None);
            }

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
                    if let Ok(procs) = dev.running_graphics_processes() {
                        for p in procs {
                            let vram = match p.used_gpu_memory {
                                nvml_wrapper::enums::device::UsedGpuMemory::Used(b) => b,
                                _ => 0,
                            };
                            let entry = pid_map.entry(p.pid).or_default();
                            entry.vram_bytes = entry.vram_bytes.max(vram);
                        }
                    }
                    if let Ok(procs) = dev.running_compute_processes() {
                        for p in procs {
                            let vram = match p.used_gpu_memory {
                                nvml_wrapper::enums::device::UsedGpuMemory::Used(b) => b,
                                _ => 0,
                            };
                            let entry = pid_map.entry(p.pid).or_default();
                            entry.vram_bytes = entry.vram_bytes.max(vram);
                        }
                    }
                    if let Ok(samples) = dev.process_utilization_stats(self.nvml_last_ts[idx]) {
                        let mut max_ts = self.nvml_last_ts[idx].unwrap_or(0);
                        for s in samples {
                            max_ts = max_ts.max(s.timestamp);
                            let entry = pid_map.entry(s.pid).or_default();
                            entry.gpu_pct = entry.gpu_pct.max(s.sm_util as f64);
                        }
                        if max_ts > 0 {
                            self.nvml_last_ts[idx] = Some(max_ts);
                        }
                    }
                }
            }
        }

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

        let _ = collect_per_pid;
        (gpus, pid_map)
    }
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
        // Require at least one metric file so dummy/headless cards aren't shown empty unless vendor is AMD/Intel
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

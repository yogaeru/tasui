use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::time::Instant;

use super::RingBuffer;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DiskKind {
    Nvme,
    Ssd,
    Hdd,
}

impl DiskKind {
    pub fn as_str(self) -> &'static str {
        match self {
            DiskKind::Nvme => "NVMe",
            DiskKind::Ssd => "SSD",
            DiskKind::Hdd => "HDD",
        }
    }
}

#[derive(Debug, Clone)]
pub struct DiskSnapshot {
    pub dev_name: String,
    pub display_name: String,
    pub model: String,
    pub kind: DiskKind,
    pub capacity_bytes: u64,
    pub active_pct: f64,
    pub read_bytes_per_sec: f64,
    pub write_bytes_per_sec: f64,
    pub total_read_bytes: u64,
    pub total_written_bytes: u64,
    pub temp_celsius: Option<f64>,
    pub mount_points: Vec<String>,
    pub active_history: RingBuffer,
    pub read_history: RingBuffer,
    pub write_history: RingBuffer,
}

#[derive(Debug, Clone, Copy, Default)]
pub struct DiskStatRaw {
    pub sectors_read: u64,
    pub sectors_written: u64,
    pub io_ticks_ms: u64,
}

struct TrackedDisk {
    dev_name: String,
    display_name: String,
    model: String,
    kind: DiskKind,
    capacity_bytes: u64,
    temp_sensor: Option<PathBuf>,
    prev_raw: Option<DiskStatRaw>,
    prev_time: Option<Instant>,
    active_history: RingBuffer,
    read_history: RingBuffer,
    write_history: RingBuffer,
}

pub struct DiskCollector {
    disks: Vec<TrackedDisk>,
}

impl DiskCollector {
    pub fn new() -> Self {
        let mut names = discover_physical_block_devices();
        names.sort();

        let mut nvme_idx = 0usize;
        let mut sata_idx = 0usize;
        let mut disks = Vec::new();

        for dev_name in names {
            let sys_dir = PathBuf::from("/sys/block").join(&dev_name);
            let model = fs::read_to_string(sys_dir.join("device/model"))
                .ok()
                .map(|s| s.trim().to_string())
                .filter(|s| !s.is_empty())
                .unwrap_or_else(|| dev_name.clone());

            let sectors = fs::read_to_string(sys_dir.join("size"))
                .ok()
                .and_then(|s| s.trim().parse::<u64>().ok())
                .unwrap_or(0);
            let capacity_bytes = sectors.saturating_mul(512);

            let rotational = fs::read_to_string(sys_dir.join("queue/rotational"))
                .ok()
                .and_then(|s| s.trim().parse::<u8>().ok())
                .unwrap_or(0);

            let kind = if dev_name.starts_with("nvme") {
                DiskKind::Nvme
            } else if rotational == 1 {
                DiskKind::Hdd
            } else {
                DiskKind::Ssd
            };

            let display_name = match kind {
                DiskKind::Nvme => {
                    let label = format!("NVMe {nvme_idx} ({dev_name})");
                    nvme_idx += 1;
                    label
                }
                DiskKind::Ssd => {
                    let label = format!("SSD {sata_idx} ({dev_name})");
                    sata_idx += 1;
                    label
                }
                DiskKind::Hdd => {
                    let label = format!("HDD {sata_idx} ({dev_name})");
                    sata_idx += 1;
                    label
                }
            };

            let temp_sensor = find_disk_temp_sensor(&sys_dir);

            disks.push(TrackedDisk {
                dev_name,
                display_name,
                model,
                kind,
                capacity_bytes,
                temp_sensor,
                prev_raw: None,
                prev_time: None,
                active_history: RingBuffer::new(60),
                read_history: RingBuffer::new(60),
                write_history: RingBuffer::new(60),
            });
        }

        Self { disks }
    }

    pub fn sample(&mut self) -> Vec<DiskSnapshot> {
        let diskstats_str = fs::read_to_string("/proc/diskstats").unwrap_or_default();
        let stats_map = parse_diskstats(&diskstats_str);
        let mounts_str = fs::read_to_string("/proc/mounts").unwrap_or_default();
        let mounts_map = parse_mounts_by_disk(&mounts_str);
        let now = Instant::now();

        let mut snapshots = Vec::with_capacity(self.disks.len());
        for disk in &mut self.disks {
            let raw = stats_map.get(&disk.dev_name).copied().unwrap_or_default();
            let (active_pct, read_bps, write_bps) =
                if let (Some(prev), Some(prev_t)) = (disk.prev_raw, disk.prev_time) {
                    let dt_secs = now.duration_since(prev_t).as_secs_f64();
                    let dt_ms = dt_secs * 1000.0;
                    if dt_secs > 0.05 {
                        let d_read = raw.sectors_read.saturating_sub(prev.sectors_read) * 512;
                        let d_write = raw.sectors_written.saturating_sub(prev.sectors_written) * 512;
                        let d_io_ms = raw.io_ticks_ms.saturating_sub(prev.io_ticks_ms);
                        (
                            (d_io_ms as f64 / dt_ms * 100.0).clamp(0.0, 100.0),
                            d_read as f64 / dt_secs,
                            d_write as f64 / dt_secs,
                        )
                    } else {
                        (0.0, 0.0, 0.0)
                    }
                } else {
                    (0.0, 0.0, 0.0)
                };

            disk.prev_raw = Some(raw);
            disk.prev_time = Some(now);
            disk.active_history.push(active_pct);
            disk.read_history.push(read_bps);
            disk.write_history.push(write_bps);

            let temp_celsius = disk
                .temp_sensor
                .as_deref()
                .and_then(|p| fs::read_to_string(p).ok())
                .and_then(|s| s.trim().parse::<u64>().ok())
                .map(|m| m as f64 / 1000.0);

            snapshots.push(DiskSnapshot {
                dev_name: disk.dev_name.clone(),
                display_name: disk.display_name.clone(),
                model: disk.model.clone(),
                kind: disk.kind,
                capacity_bytes: disk.capacity_bytes,
                active_pct,
                read_bytes_per_sec: read_bps,
                write_bytes_per_sec: write_bps,
                total_read_bytes: raw.sectors_read.saturating_mul(512),
                total_written_bytes: raw.sectors_written.saturating_mul(512),
                temp_celsius,
                mount_points: mounts_map.get(&disk.dev_name).cloned().unwrap_or_default(),
                active_history: disk.active_history.clone(),
                read_history: disk.read_history.clone(),
                write_history: disk.write_history.clone(),
            });
        }

        snapshots
    }
}

fn discover_physical_block_devices() -> Vec<String> {
    let mut out = Vec::new();
    let Ok(entries) = fs::read_dir("/sys/block") else {
        return out;
    };
    for entry in entries.flatten() {
        let name = entry.file_name().to_string_lossy().to_string();
        if name.starts_with("loop")
            || name.starts_with("ram")
            || name.starts_with("zram")
            || name.starts_with("sr")
            || name.starts_with("fd")
            || name.starts_with("dm-")
        {
            continue;
        }
        // Must have a hardware device backing or be nvme/sd/vd/mmcblk
        if entry.path().join("device").exists()
            || name.starts_with("nvme")
            || name.starts_with("sd")
            || name.starts_with("vd")
            || name.starts_with("mmcblk")
        {
            out.push(name);
        }
    }
    out
}

fn find_disk_temp_sensor(sys_block_dir: &Path) -> Option<PathBuf> {
    let hwmon_root = sys_block_dir.join("device/hwmon");
    if let Ok(entries) = fs::read_dir(&hwmon_root) {
        for entry in entries.flatten() {
            let candidate = entry.path().join("temp1_input");
            if candidate.exists() {
                return Some(candidate);
            }
        }
    }
    let dev_dir = sys_block_dir.join("device");
    if let Ok(entries) = fs::read_dir(&dev_dir) {
        for entry in entries.flatten() {
            let name = entry.file_name().to_string_lossy().to_string();
            if name.starts_with("hwmon") {
                let candidate = entry.path().join("temp1_input");
                if candidate.exists() {
                    return Some(candidate);
                }
            }
        }
    }
    None
}

pub fn parse_diskstats(content: &str) -> HashMap<String, DiskStatRaw> {
    let mut map = HashMap::new();
    for line in content.lines() {
        let cols: Vec<&str> = line.split_whitespace().collect();
        if cols.len() < 13 {
            continue;
        }
        let name = cols[2].to_string();
        let sectors_read = cols[5].parse::<u64>().unwrap_or(0);
        let sectors_written = cols[9].parse::<u64>().unwrap_or(0);
        let io_ticks_ms = cols[12].parse::<u64>().unwrap_or(0);
        map.insert(
            name,
            DiskStatRaw {
                sectors_read,
                sectors_written,
                io_ticks_ms,
            },
        );
    }
    map
}

pub fn parse_mounts_by_disk(content: &str) -> HashMap<String, Vec<String>> {
    let mut map: HashMap<String, Vec<String>> = HashMap::new();
    for line in content.lines() {
        let mut parts = line.split_whitespace();
        let Some(dev) = parts.next() else { continue };
        let Some(mount_point) = parts.next() else {
            continue;
        };
        let Some(short) = dev.strip_prefix("/dev/") else {
            continue;
        };
        let base_dev = if short.starts_with("nvme") || short.starts_with("mmcblk") {
            // nvme0n1p2 -> nvme0n1
            if let Some(p_idx) = short.rfind('p')
                && short[p_idx + 1..].chars().all(|c| c.is_ascii_digit())
            {
                &short[..p_idx]
            } else {
                short
            }
        } else {
            short.trim_end_matches(|c: char| c.is_ascii_digit())
        };
        let entry = map.entry(base_dev.to_string()).or_default();
        let mp = mount_point.replace("\\040", " ");
        if !entry.contains(&mp) {
            entry.push(mp);
        }
    }
    map
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_diskstats_and_mounts_fixtures() {
        let ds = " 259       0 nvme0n1 100 0 8000 10 200 0 16000 20 0 500 30\n";
        let parsed = parse_diskstats(ds);
        let nvme = parsed.get("nvme0n1").expect("nvme0n1 present");
        assert_eq!(nvme.sectors_read, 8000);
        assert_eq!(nvme.sectors_written, 16000);
        assert_eq!(nvme.io_ticks_ms, 500);

        let mounts = "/dev/nvme0n1p2 / ext4 rw 0 0\n/dev/nvme0n1p1 /boot vfat rw 0 0\n/dev/sda1 /mnt/data ext4 rw 0 0\n";
        let m = parse_mounts_by_disk(mounts);
        assert_eq!(m.get("nvme0n1").unwrap(), &vec!["/", "/boot"]);
        assert_eq!(m.get("sda").unwrap(), &vec!["/mnt/data"]);
    }
}

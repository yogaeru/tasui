use std::fs;
use std::path::{Path, PathBuf};

use super::RingBuffer;

#[derive(Debug, Clone)]
pub struct BatterySnapshot {
    #[allow(dead_code)]
    pub sys_name: String,
    pub display_name: String,
    #[allow(dead_code)]
    pub manufacturer: String,
    pub model: String,
    pub header_model: String,
    pub serial: Option<String>,
    pub supply_type: String,
    pub powering_system: bool,
    pub technology: String,
    pub status: String,
    pub percentage: f64,
    pub health_pct: Option<f64>,
    pub energy_wh: Option<f64>,
    pub energy_full_wh: Option<f64>,
    pub energy_full_design_wh: Option<f64>,
    pub voltage_v: Option<f64>,
    pub voltage_min_design_v: Option<f64>,
    pub power_watts: f64,
    pub cycle_count: Option<u64>,
    pub charge_threshold: Option<String>,
    pub time_remaining_secs: Option<u64>,
    pub power_history: RingBuffer,
    pub charge_history: RingBuffer,
}

struct TrackedBattery {
    sys_name: String,
    display_name: String,
    sys_dir: PathBuf,
    power_history: RingBuffer,
    charge_history: RingBuffer,
}

pub struct BatteryCollector {
    batteries: Vec<TrackedBattery>,
}

impl BatteryCollector {
    pub fn new() -> Self {
        let mut dirs = discover_system_batteries(Path::new("/sys/class/power_supply"));
        dirs.sort_by(|a, b| a.0.cmp(&b.0));

        let total = dirs.len();
        let batteries = dirs
            .into_iter()
            .enumerate()
            .map(|(idx, (sys_name, sys_dir))| {
                let display_name = if total == 1 {
                    "Battery".to_string()
                } else {
                    format!("Battery {idx} ({sys_name})")
                };
                TrackedBattery {
                    sys_name,
                    display_name,
                    sys_dir,
                    power_history: RingBuffer::new(60),
                    charge_history: RingBuffer::new(60),
                }
            })
            .collect();

        Self { batteries }
    }

    pub fn sample(&mut self) -> Vec<BatterySnapshot> {
        let mut out = Vec::with_capacity(self.batteries.len());
        for bat in &mut self.batteries {
            let mut snap = read_battery_dir(&bat.sys_dir, &bat.sys_name, &bat.display_name);
            bat.power_history.push(snap.power_watts);
            bat.charge_history.push(snap.percentage);
            snap.power_history = bat.power_history.clone();
            snap.charge_history = bat.charge_history.clone();
            out.push(snap);
        }
        out
    }
}

fn discover_system_batteries(root: &Path) -> Vec<(String, PathBuf)> {
    let mut out = Vec::new();
    let Ok(entries) = fs::read_dir(root) else {
        return out;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        let sys_name = entry.file_name().to_string_lossy().to_string();
        let supply_type = read_trimmed(&path.join("type")).unwrap_or_default();
        if !supply_type.eq_ignore_ascii_case("Battery") {
            continue;
        }
        if let Some(scope) = read_trimmed(&path.join("scope"))
            && scope.eq_ignore_ascii_case("Device")
        {
            continue;
        }
        if let Some(present) = read_trimmed(&path.join("present"))
            && present == "0"
        {
            continue;
        }
        out.push((sys_name, path));
    }
    out
}

pub fn read_battery_dir(dir: &Path, sys_name: &str, display_name: &str) -> BatterySnapshot {
    let manufacturer = read_trimmed(&dir.join("manufacturer")).unwrap_or_default();
    let raw_model = read_trimmed(&dir.join("model_name")).unwrap_or_default();
    let model = if raw_model.is_empty() {
        sys_name.to_string()
    } else {
        raw_model
    };
    let header_model = if !manufacturer.is_empty() && !model.is_empty() {
        if model
            .to_ascii_lowercase()
            .starts_with(&manufacturer.to_ascii_lowercase())
        {
            model.clone()
        } else {
            format!("{manufacturer} {model}")
        }
    } else if !manufacturer.is_empty() {
        manufacturer.clone()
    } else {
        model.clone()
    };

    let serial = read_trimmed(&dir.join("serial_number")).filter(|s| !s.is_empty());
    let supply_type = read_trimmed(&dir.join("type")).unwrap_or_else(|| "Battery".to_string());
    let powering_system = !matches!(
        read_trimmed(&dir.join("scope")).as_deref(),
        Some(s) if s.eq_ignore_ascii_case("Device")
    );
    let technology = map_technology(read_trimmed(&dir.join("technology")).as_deref().unwrap_or(""));
    let status = read_trimmed(&dir.join("status")).unwrap_or_else(|| "Unknown".to_string());

    let voltage_v = read_u64(&dir.join("voltage_now")).map(|u| u as f64 / 1_000_000.0);
    let voltage_min_design_v =
        read_u64(&dir.join("voltage_min_design")).map(|u| u as f64 / 1_000_000.0);

    let ref_voltage_for_full = voltage_min_design_v.or(voltage_v);
    let ref_voltage_for_now = voltage_v.or(voltage_min_design_v);

    let energy_wh = read_u64(&dir.join("energy_now"))
        .map(|u| u as f64 / 1_000_000.0)
        .or_else(|| {
            let charge_ah = read_u64(&dir.join("charge_now"))? as f64 / 1_000_000.0;
            ref_voltage_for_now.map(|v| charge_ah * v)
        });

    let energy_full_wh = read_u64(&dir.join("energy_full"))
        .map(|u| u as f64 / 1_000_000.0)
        .or_else(|| {
            let charge_full_ah = read_u64(&dir.join("charge_full"))? as f64 / 1_000_000.0;
            ref_voltage_for_full.map(|v| charge_full_ah * v)
        });

    let energy_full_design_wh = read_u64(&dir.join("energy_full_design"))
        .map(|u| u as f64 / 1_000_000.0)
        .or_else(|| {
            let charge_design_ah =
                read_u64(&dir.join("charge_full_design"))? as f64 / 1_000_000.0;
            ref_voltage_for_full.map(|v| charge_design_ah * v)
        });

    let percentage = read_f64(&dir.join("capacity"))
        .or_else(|| {
            let now = energy_wh?;
            let full = energy_full_wh?;
            (full > 0.0).then_some(now / full * 100.0)
        })
        .unwrap_or(0.0)
        .clamp(0.0, 100.0);

    let health_pct = match (energy_full_wh, energy_full_design_wh) {
        (Some(full), Some(design)) if design > 0.0 => Some((full / design * 100.0).clamp(0.0, 100.0)),
        _ => match (
            read_u64(&dir.join("charge_full")),
            read_u64(&dir.join("charge_full_design")),
        ) {
            (Some(full), Some(design)) if design > 0 => {
                Some((full as f64 / design as f64 * 100.0).clamp(0.0, 100.0))
            }
            _ => None,
        },
    };

    let power_watts = read_i64(&dir.join("power_now"))
        .map(|u| (u as f64 / 1_000_000.0).abs())
        .or_else(|| {
            let amps = read_i64(&dir.join("current_now"))? as f64 / 1_000_000.0;
            voltage_v.map(|v| amps.abs() * v)
        })
        .unwrap_or(0.0);

    let cycle_count = read_u64(&dir.join("cycle_count"));
    let charge_threshold = parse_charge_threshold(dir);

    let time_remaining_secs = if power_watts > 0.1 {
        if status.eq_ignore_ascii_case("Discharging") {
            energy_wh.map(|e| ((e / power_watts) * 3600.0).round() as u64)
        } else if status.eq_ignore_ascii_case("Charging") {
            match (energy_full_wh, energy_wh) {
                (Some(full), Some(now)) if full > now => {
                    Some((((full - now) / power_watts) * 3600.0).round() as u64)
                }
                _ => None,
            }
        } else {
            None
        }
    } else {
        None
    };

    BatterySnapshot {
        sys_name: sys_name.to_string(),
        display_name: display_name.to_string(),
        manufacturer,
        model,
        header_model,
        serial,
        supply_type,
        powering_system,
        technology,
        status,
        percentage,
        health_pct,
        energy_wh,
        energy_full_wh,
        energy_full_design_wh,
        voltage_v,
        voltage_min_design_v,
        power_watts,
        cycle_count,
        charge_threshold,
        time_remaining_secs,
        power_history: RingBuffer::new(60),
        charge_history: RingBuffer::new(60),
    }
}

pub fn parse_charge_threshold(dir: &Path) -> Option<String> {
    let end_thresh = read_u64(&dir.join("charge_control_end_threshold"))
        .or_else(|| read_u64(&dir.join("charge_stop_threshold")));
    if let Some(end) = end_thresh {
        let start_thresh = read_u64(&dir.join("charge_control_start_threshold"));
        if let Some(start) = start_thresh
            && start > 0
            && start < end
        {
            return Some(format!("{start}%–{end}%"));
        }
        return Some(format!("{end}%"));
    }

    let charge_types = read_trimmed(&dir.join("charge_types"))?;
    let start = charge_types.find('[')?;
    let rest = &charge_types[start + 1..];
    let end = rest.find(']')?;
    let active = rest[..end].trim();
    match active {
        "Long_Life" | "Custom" | "Adaptive" | "Bypass" => Some("Firmware".to_string()),
        "Standard" | "Fast" | "Trickle" => Some("None".to_string()),
        "" => None,
        other => Some(other.replace('_', " ")),
    }
}

fn map_technology(raw: &str) -> String {
    match raw.trim() {
        "Li-poly" => "Lithium Polymer".to_string(),
        "Li-ion" => "Lithium Ion".to_string(),
        "NiMH" => "Nickel Metal Hydride".to_string(),
        "NiCd" => "Nickel Cadmium".to_string(),
        "LiFe" => "Lithium Iron Phosphate".to_string(),
        "PbAc" => "Lead Acid".to_string(),
        "" => "Unknown".to_string(),
        other => other.to_string(),
    }
}

fn read_trimmed(path: &Path) -> Option<String> {
    fs::read_to_string(path).ok().map(|s| s.trim().to_string())
}

fn read_u64(path: &Path) -> Option<u64> {
    read_trimmed(path)?.parse::<u64>().ok()
}

fn read_i64(path: &Path) -> Option<i64> {
    read_trimmed(path)?.parse::<i64>().ok()
}

fn read_f64(path: &Path) -> Option<f64> {
    read_trimmed(path)?.parse::<f64>().ok()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{SystemTime, UNIX_EPOCH};

    fn make_temp_dir(label: &str) -> PathBuf {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let dir = std::env::temp_dir().join(format!("tasui_bat_test_{label}_{nanos}"));
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn parse_energy_based_battery_fixture() {
        let dir = make_temp_dir("energy");
        fs::write(dir.join("type"), "Battery\n").unwrap();
        fs::write(dir.join("present"), "1\n").unwrap();
        fs::write(dir.join("manufacturer"), "BYD\n").unwrap();
        fs::write(dir.join("model_name"), "L23B4PK4\n").unwrap();
        fs::write(dir.join("serial_number"), "1367\n").unwrap();
        fs::write(dir.join("technology"), "Li-poly\n").unwrap();
        fs::write(dir.join("status"), "Not charging\n").unwrap();
        fs::write(dir.join("capacity"), "77\n").unwrap();
        fs::write(dir.join("cycle_count"), "145\n").unwrap();
        fs::write(dir.join("energy_now"), "45080000\n").unwrap();
        fs::write(dir.join("energy_full"), "58270000\n").unwrap();
        fs::write(dir.join("energy_full_design"), "60000000\n").unwrap();
        fs::write(dir.join("voltage_now"), "16128000\n").unwrap();
        fs::write(dir.join("voltage_min_design"), "15440000\n").unwrap();
        fs::write(dir.join("power_now"), "0\n").unwrap();
        fs::write(dir.join("charge_types"), "Fast Standard [Long_Life]\n").unwrap();

        let snap = read_battery_dir(&dir, "BAT1", "Battery");
        assert_eq!(snap.header_model, "BYD L23B4PK4");
        assert_eq!(snap.model, "L23B4PK4");
        assert_eq!(snap.serial.as_deref(), Some("1367"));
        assert_eq!(snap.technology, "Lithium Polymer");
        assert_eq!(snap.status, "Not charging");
        assert_eq!(snap.percentage, 77.0);
        assert_eq!(snap.cycle_count, Some(145));
        assert!((snap.energy_wh.unwrap() - 45.08).abs() < 0.01);
        assert!((snap.energy_full_wh.unwrap() - 58.27).abs() < 0.01);
        assert!((snap.energy_full_design_wh.unwrap() - 60.0).abs() < 0.01);
        assert!((snap.voltage_v.unwrap() - 16.128).abs() < 0.01);
        assert!((snap.voltage_min_design_v.unwrap() - 15.44).abs() < 0.01);
        assert!((snap.health_pct.unwrap() - 97.1166).abs() < 0.05);
        assert_eq!(snap.power_watts, 0.0);
        assert_eq!(snap.charge_threshold.as_deref(), Some("Firmware"));
        assert_eq!(snap.time_remaining_secs, None);
        assert!(snap.powering_system);

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn parse_charge_based_battery_fixture() {
        let dir = make_temp_dir("charge");
        fs::write(dir.join("type"), "Battery\n").unwrap();
        fs::write(dir.join("present"), "1\n").unwrap();
        fs::write(dir.join("manufacturer"), "SMP\n").unwrap();
        fs::write(dir.join("model_name"), "SMP 01AV421\n").unwrap();
        fs::write(dir.join("technology"), "Li-ion\n").unwrap();
        fs::write(dir.join("status"), "Discharging\n").unwrap();
        fs::write(dir.join("charge_now"), "2000000\n").unwrap();
        fs::write(dir.join("charge_full"), "4000000\n").unwrap();
        fs::write(dir.join("charge_full_design"), "4400000\n").unwrap();
        fs::write(dir.join("voltage_now"), "12000000\n").unwrap();
        fs::write(dir.join("voltage_min_design"), "11400000\n").unwrap();
        fs::write(dir.join("current_now"), "-1000000\n").unwrap();
        fs::write(dir.join("charge_control_start_threshold"), "40\n").unwrap();
        fs::write(dir.join("charge_control_end_threshold"), "80\n").unwrap();

        let snap = read_battery_dir(&dir, "BAT0", "Battery");
        assert_eq!(snap.header_model, "SMP 01AV421");
        assert_eq!(snap.technology, "Lithium Ion");
        assert!((snap.energy_wh.unwrap() - 24.0).abs() < 0.01);
        assert!((snap.energy_full_wh.unwrap() - 45.6).abs() < 0.01);
        assert!((snap.energy_full_design_wh.unwrap() - 50.16).abs() < 0.01);
        assert!((snap.power_watts - 12.0).abs() < 0.01);
        assert!((snap.health_pct.unwrap() - (4.0 / 4.4 * 100.0)).abs() < 0.1);
        assert_eq!(snap.charge_threshold.as_deref(), Some("40%–80%"));
        assert_eq!(snap.time_remaining_secs, Some(7200));

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn live_power_supply_smoke() {
        let mut collector = BatteryCollector::new();
        let snaps = collector.sample();
        for s in &snaps {
            assert!(!s.sys_name.is_empty());
            assert!(s.percentage >= 0.0 && s.percentage <= 100.0);
        }
    }
}

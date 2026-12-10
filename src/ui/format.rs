pub fn format_bytes(bytes: u64) -> String {
    const KIB: f64 = 1024.0;
    const MIB: f64 = KIB * 1024.0;
    const GIB: f64 = MIB * 1024.0;
    const TIB: f64 = GIB * 1024.0;

    let b = bytes as f64;
    if b >= TIB {
        format!("{:.2} TiB", b / TIB)
    } else if b >= GIB {
        format!("{:.2} GiB", b / GIB)
    } else if b >= MIB {
        if b >= 100.0 * MIB {
            format!("{:.0} MiB", b / MIB)
        } else {
            format!("{:.1} MiB", b / MIB)
        }
    } else if b >= KIB {
        format!("{:.0} KiB", b / KIB)
    } else {
        format!("{bytes} B")
    }
}

pub fn format_bytes_compact(bytes: u64) -> String {
    const KIB: f64 = 1024.0;
    const MIB: f64 = KIB * 1024.0;
    const GIB: f64 = MIB * 1024.0;

    let b = bytes as f64;
    if b >= GIB {
        format!("{:.2} GiB", b / GIB)
    } else if b >= MIB {
        if b >= 100.0 * MIB {
            format!("{:.0} MiB", b / MIB)
        } else {
            format!("{:.1} MiB", b / MIB)
        }
    } else if b >= KIB {
        format!("{:.0} KiB", b / KIB)
    } else {
        format!("{bytes} B")
    }
}

pub fn format_rate_bytes(bps: f64) -> String {
    const KIB: f64 = 1024.0;
    const MIB: f64 = KIB * 1024.0;
    const GIB: f64 = MIB * 1024.0;

    let v = bps.max(0.0);
    if v >= GIB {
        format!("{:.1} GiB/s", v / GIB)
    } else if v >= MIB {
        format!("{:.1} MiB/s", v / MIB)
    } else if v >= KIB {
        format!("{:.0} KiB/s", v / KIB)
    } else {
        format!("{:.0} B/s", v)
    }
}

pub fn format_rate_bits(bytes_per_sec: f64) -> String {
    let bits = (bytes_per_sec.max(0.0)) * 8.0;
    if bits >= 1_000_000_000.0 {
        format!("{:.2} Gbps", bits / 1_000_000_000.0)
    } else if bits >= 1_000_000.0 {
        format!("{:.1} Mbps", bits / 1_000_000.0)
    } else if bits >= 1_000.0 {
        format!("{:.0} Kbps", bits / 1_000.0)
    } else {
        format!("{:.0} bps", bits)
    }
}

pub fn format_uptime(secs: u64) -> String {
    let days = secs / 86400;
    let hours = (secs % 86400) / 3600;
    let mins = (secs % 3600) / 60;
    let s = secs % 60;
    format!("{days:02}:{hours:02}:{mins:02}:{s:02}")
}

pub fn format_duration_hm(secs: u64) -> String {
    let hours = secs / 3600;
    let mins = (secs % 3600) / 60;
    if hours > 0 {
        format!("{hours}h {mins}m")
    } else if mins > 0 {
        format!("{mins}m")
    } else {
        "< 1m".to_string()
    }
}

pub fn format_pct(pct: f64) -> String {
    if pct >= 99.95 {
        "100%".to_string()
    } else if pct >= 10.0 || pct == 0.0 {
        format!("{pct:.0}%")
    } else {
        format!("{pct:.1}%")
    }
}

pub fn truncate_ellipsis(s: &str, max_chars: usize) -> String {
    if max_chars == 0 {
        return String::new();
    }
    let count = s.chars().count();
    if count <= max_chars {
        return s.to_string();
    }
    if max_chars <= 1 {
        return "…".to_string();
    }
    let mut out: String = s.chars().take(max_chars - 1).collect();
    out.push('…');
    out
}

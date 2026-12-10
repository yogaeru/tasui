use std::fs;

use super::RingBuffer;

#[derive(Debug, Clone)]
pub struct MemorySnapshot {
    pub total_bytes: u64,
    pub available_bytes: u64,
    pub in_use_bytes: u64,
    pub buffers_bytes: u64,
    pub cached_bytes: u64,
    pub reclaimable_bytes: u64,
    pub shmem_bytes: u64,
    pub committed_bytes: u64,
    pub dirty_bytes: u64,
    pub page_tables_bytes: u64,
    pub slab_bytes: u64,
    pub swap_total_bytes: u64,
    pub swap_used_bytes: u64,
    pub usage_pct: f64,
    pub swap_pct: f64,
    pub usage_history: RingBuffer,
    pub swap_history: RingBuffer,
}

pub struct MemoryCollector {
    usage_history: RingBuffer,
    swap_history: RingBuffer,
}

impl MemoryCollector {
    pub fn new() -> Self {
        Self {
            usage_history: RingBuffer::new(60),
            swap_history: RingBuffer::new(60),
        }
    }

    pub fn sample(&mut self) -> MemorySnapshot {
        let content = fs::read_to_string("/proc/meminfo").unwrap_or_default();
        let mut snap = parse_meminfo(&content);
        self.usage_history.push(snap.usage_pct);
        self.swap_history.push(snap.swap_pct);
        snap.usage_history = self.usage_history.clone();
        snap.swap_history = self.swap_history.clone();
        snap
    }
}

pub fn parse_meminfo(content: &str) -> MemorySnapshot {
    let mut total = 0u64;
    let mut free = 0u64;
    let mut available = 0u64;
    let mut buffers = 0u64;
    let mut cached = 0u64;
    let mut reclaimable = 0u64;
    let mut shmem = 0u64;
    let mut swap_total = 0u64;
    let mut swap_free = 0u64;
    let mut committed = 0u64;
    let mut dirty = 0u64;
    let mut page_tables = 0u64;
    let mut slab = 0u64;

    for line in content.lines() {
        let Some((key, rest)) = line.split_once(':') else {
            continue;
        };
        let kib = rest
            .split_whitespace()
            .next()
            .and_then(|v| v.parse::<u64>().ok())
            .unwrap_or(0);
        let bytes = kib.saturating_mul(1024);

        match key.trim() {
            "MemTotal" => total = bytes,
            "MemFree" => free = bytes,
            "MemAvailable" => available = bytes,
            "Buffers" => buffers = bytes,
            "Cached" => cached = bytes,
            "SReclaimable" => reclaimable = bytes,
            "Shmem" => shmem = bytes,
            "SwapTotal" => swap_total = bytes,
            "SwapFree" => swap_free = bytes,
            "Committed_AS" => committed = bytes,
            "Dirty" => dirty = bytes,
            "PageTables" => page_tables = bytes,
            "Slab" => slab = bytes,
            _ => {}
        }
    }

    if available == 0 && total > 0 {
        available = free.saturating_add(buffers).saturating_add(cached);
    }

    let in_use = total.saturating_sub(available);
    let effective_cached = cached.saturating_add(reclaimable).saturating_sub(shmem);
    let swap_used = swap_total.saturating_sub(swap_free);
    let usage_pct = if total > 0 {
        (in_use as f64 / total as f64 * 100.0).clamp(0.0, 100.0)
    } else {
        0.0
    };
    let swap_pct = if swap_total > 0 {
        (swap_used as f64 / swap_total as f64 * 100.0).clamp(0.0, 100.0)
    } else {
        0.0
    };

    MemorySnapshot {
        total_bytes: total,
        available_bytes: available,
        in_use_bytes: in_use,
        buffers_bytes: buffers,
        cached_bytes: effective_cached,
        reclaimable_bytes: reclaimable,
        shmem_bytes: shmem,
        committed_bytes: committed,
        dirty_bytes: dirty,
        page_tables_bytes: page_tables,
        slab_bytes: slab,
        swap_total_bytes: swap_total,
        swap_used_bytes: swap_used,
        usage_pct,
        swap_pct,
        usage_history: RingBuffer::new(60),
        swap_history: RingBuffer::new(60),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_meminfo_composition() {
        let fixture = "\
MemTotal:       16000000 kB
MemFree:         2000000 kB
MemAvailable:    9000000 kB
Buffers:          500000 kB
Cached:          6000000 kB
SwapTotal:       8000000 kB
SwapFree:        5600000 kB
SReclaimable:     500000 kB
Shmem:            300000 kB
Committed_AS:   12000000 kB
Dirty:             12000 kB
PageTables:        80000 kB
Slab:             800000 kB
";
        let m = parse_meminfo(fixture);
        assert_eq!(m.total_bytes, 16_000_000 * 1024);
        assert_eq!(m.in_use_bytes, 7_000_000 * 1024);
        assert_eq!(m.swap_used_bytes, 2_400_000 * 1024);
        assert!((m.usage_pct - 43.75).abs() < 0.01);
        assert!((m.swap_pct - 30.0).abs() < 0.01);
        assert_eq!(m.cached_bytes, (6_000_000 + 500_000 - 300_000) * 1024);
    }
}

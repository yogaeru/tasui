use std::collections::HashMap;
use std::ffi::CStr;
use std::fs;
use std::path::Path;
use std::time::Instant;

use super::RingBuffer;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NetKind {
    Wired,
    Wireless,
    Bridge,
    Other,
}

impl NetKind {
    pub fn as_str(self) -> &'static str {
        match self {
            NetKind::Wired => "Wired",
            NetKind::Wireless => "Wireless",
            NetKind::Bridge => "Bridge",
            NetKind::Other => "Other",
        }
    }
}

#[derive(Debug, Clone)]
pub struct NetworkSnapshot {
    pub iface: String,
    pub display_name: String,
    pub kind: NetKind,
    pub operstate: String,
    pub is_up: bool,
    pub link_speed_mbps: Option<u64>,
    pub mac_address: String,
    pub ipv4_addrs: Vec<String>,
    pub ipv6_addrs: Vec<String>,
    pub rx_bytes_per_sec: f64,
    pub tx_bytes_per_sec: f64,
    pub total_rx_bytes: u64,
    pub total_tx_bytes: u64,
    pub rx_history: RingBuffer,
    pub tx_history: RingBuffer,
}

#[derive(Debug, Clone, Copy, Default)]
pub struct NetDevRaw {
    pub rx_bytes: u64,
    pub tx_bytes: u64,
}

struct TrackedNet {
    iface: String,
    kind: NetKind,
    mac_address: String,
    prev_raw: Option<NetDevRaw>,
    prev_time: Option<Instant>,
    rx_history: RingBuffer,
    tx_history: RingBuffer,
}

pub struct NetworkCollector {
    interfaces: Vec<TrackedNet>,
}

impl NetworkCollector {
    pub fn new() -> Self {
        let mut names = discover_interfaces();
        names.sort();
        let interfaces = names
            .into_iter()
            .map(|iface| {
                let path = Path::new("/sys/class/net").join(&iface);
                let kind = classify_interface(&path);
                let mac_address = fs::read_to_string(path.join("address"))
                    .ok()
                    .map(|s| s.trim().to_string())
                    .filter(|s| !s.is_empty())
                    .unwrap_or_else(|| "N/A".to_string());
                TrackedNet {
                    iface,
                    kind,
                    mac_address,
                    prev_raw: None,
                    prev_time: None,
                    rx_history: RingBuffer::new(60),
                    tx_history: RingBuffer::new(60),
                }
            })
            .collect();

        Self { interfaces }
    }

    pub fn sample(&mut self) -> Vec<NetworkSnapshot> {
        let net_dev = fs::read_to_string("/proc/net/dev").unwrap_or_default();
        let raw_map = parse_proc_net_dev(&net_dev);
        let addr_map = collect_interface_ips();
        let now = Instant::now();

        let mut snapshots = Vec::with_capacity(self.interfaces.len());
        for net in &mut self.interfaces {
            let raw = raw_map.get(&net.iface).copied().unwrap_or_default();
            let (rx_bps, tx_bps) =
                if let (Some(prev), Some(prev_t)) = (net.prev_raw, net.prev_time) {
                    let dt = now.duration_since(prev_t).as_secs_f64();
                    if dt > 0.05 {
                        (
                            raw.rx_bytes.saturating_sub(prev.rx_bytes) as f64 / dt,
                            raw.tx_bytes.saturating_sub(prev.tx_bytes) as f64 / dt,
                        )
                    } else {
                        (0.0, 0.0)
                    }
                } else {
                    (0.0, 0.0)
                };

            net.prev_raw = Some(raw);
            net.prev_time = Some(now);
            net.rx_history.push(rx_bps);
            net.tx_history.push(tx_bps);

            let sys_dir = Path::new("/sys/class/net").join(&net.iface);
            let operstate_raw = fs::read_to_string(sys_dir.join("operstate"))
                .ok()
                .map(|s| s.trim().to_string())
                .unwrap_or_else(|| "unknown".to_string());

            let (ipv4_addrs, ipv6_addrs) = addr_map.get(&net.iface).cloned().unwrap_or_default();
            let is_up = operstate_raw == "up"
                || (operstate_raw == "unknown" && (!ipv4_addrs.is_empty() || !ipv6_addrs.is_empty()));
            let operstate = if operstate_raw == "down" {
                "Unavailable".to_string()
            } else if is_up {
                "Connected".to_string()
            } else {
                operstate_raw
            };

            let link_speed_mbps = fs::read_to_string(sys_dir.join("speed"))
                .ok()
                .and_then(|s| s.trim().parse::<i64>().ok())
                .and_then(|v| (v > 0).then_some(v as u64));

            let display_name = format!("{} ({})", net.kind.as_str(), net.iface);

            snapshots.push(NetworkSnapshot {
                iface: net.iface.clone(),
                display_name,
                kind: net.kind,
                operstate,
                is_up,
                link_speed_mbps,
                mac_address: net.mac_address.clone(),
                ipv4_addrs,
                ipv6_addrs,
                rx_bytes_per_sec: rx_bps,
                tx_bytes_per_sec: tx_bps,
                total_rx_bytes: raw.rx_bytes,
                total_tx_bytes: raw.tx_bytes,
                rx_history: net.rx_history.clone(),
                tx_history: net.tx_history.clone(),
            });
        }

        snapshots
    }
}

fn discover_interfaces() -> Vec<String> {
    let mut out = Vec::new();
    let Ok(entries) = fs::read_dir("/sys/class/net") else {
        return out;
    };
    for entry in entries.flatten() {
        let name = entry.file_name().to_string_lossy().to_string();
        if name == "lo" {
            continue;
        }
        out.push(name);
    }
    out
}

fn classify_interface(sys_dir: &Path) -> NetKind {
    if sys_dir.join("wireless").exists() {
        return NetKind::Wireless;
    }
    if let Ok(uevent) = fs::read_to_string(sys_dir.join("uevent"))
        && uevent.lines().any(|l| l == "DEVTYPE=wlan")
    {
        return NetKind::Wireless;
    }
    if sys_dir.join("bridge").exists() {
        return NetKind::Bridge;
    }
    if sys_dir.join("device").exists() {
        return NetKind::Wired;
    }
    NetKind::Other
}

pub fn parse_proc_net_dev(content: &str) -> HashMap<String, NetDevRaw> {
    let mut map = HashMap::new();
    for line in content.lines().skip(2) {
        let Some((iface, rest)) = line.split_once(':') else {
            continue;
        };
        let cols: Vec<&str> = rest.split_whitespace().collect();
        if cols.len() < 9 {
            continue;
        }
        let rx_bytes = cols[0].parse::<u64>().unwrap_or(0);
        let tx_bytes = cols[8].parse::<u64>().unwrap_or(0);
        map.insert(
            iface.trim().to_string(),
            NetDevRaw { rx_bytes, tx_bytes },
        );
    }
    map
}

fn collect_interface_ips() -> HashMap<String, (Vec<String>, Vec<String>)> {
    let mut result: HashMap<String, (Vec<String>, Vec<String>)> = HashMap::new();
    let mut ifap: *mut libc::ifaddrs = std::ptr::null_mut();

    // SAFETY: `getifaddrs` initializes `ifap` on success; we always call `freeifaddrs` before return.
    let rc = unsafe { libc::getifaddrs(&mut ifap) };
    if rc != 0 || ifap.is_null() {
        return result;
    }

    let mut cur = ifap;
    while !cur.is_null() {
        // SAFETY: `cur` is a valid non-null node in the linked list returned by `getifaddrs`.
        let ifa = unsafe { &*cur };
        if !ifa.ifa_name.is_null() && !ifa.ifa_addr.is_null() {
            // SAFETY: `ifa_name` is a valid NUL-terminated C string.
            let name = unsafe { CStr::from_ptr(ifa.ifa_name) }
                .to_string_lossy()
                .to_string();
            // SAFETY: `ifa_addr` is non-null and points to a `sockaddr`.
            let family = unsafe { (*ifa.ifa_addr).sa_family as libc::c_int };
            let mut host = [0i8; libc::NI_MAXHOST as usize];
            let salen = match family {
                libc::AF_INET => std::mem::size_of::<libc::sockaddr_in>() as libc::socklen_t,
                libc::AF_INET6 => std::mem::size_of::<libc::sockaddr_in6>() as libc::socklen_t,
                _ => 0,
            };
            if salen > 0 {
                // SAFETY: `getnameinfo` writes a NUL-terminated numeric IP string into `host`.
                let gni = unsafe {
                    libc::getnameinfo(
                        ifa.ifa_addr,
                        salen,
                        host.as_mut_ptr(),
                        host.len() as libc::socklen_t,
                        std::ptr::null_mut(),
                        0,
                        libc::NI_NUMERICHOST,
                    )
                };
                if gni == 0 {
                    // SAFETY: `host` contains a valid NUL-terminated string after `getnameinfo` == 0.
                    let ip_raw = unsafe { CStr::from_ptr(host.as_ptr()) }
                        .to_string_lossy()
                        .to_string();
                    let ip = ip_raw
                        .split('%')
                        .next()
                        .unwrap_or(&ip_raw)
                        .to_string();
                    let entry = result.entry(name).or_default();
                    if family == libc::AF_INET {
                        if !entry.0.contains(&ip) {
                            entry.0.push(ip);
                        }
                    } else if !entry.1.contains(&ip) {
                        entry.1.push(ip);
                    }
                }
            }
        }
        cur = ifa.ifa_next;
    }

    // SAFETY: `ifap` was returned by `getifaddrs` and has not been freed yet.
    unsafe { libc::freeifaddrs(ifap) };
    result
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_proc_net_dev_fixture() {
        let fixture = "\
Inter-|   Receive                                                |  Transmit
 face |bytes    packets errs drop fifo frame compressed multicast|bytes    packets errs drop fifo colls carrier compressed
    lo: 123456 100 0 0 0 0 0 0 123456 100 0 0 0 0 0 0
 wlan0: 987654321 1000 0 0 0 0 0 0 123456789 500 0 0 0 0 0 0
";
        let map = parse_proc_net_dev(fixture);
        let wlan = map.get("wlan0").expect("wlan0 parsed");
        assert_eq!(wlan.rx_bytes, 987_654_321);
        assert_eq!(wlan.tx_bytes, 123_456_789);
    }
}

pub mod battery;
pub mod cpu;
pub mod disk;
pub mod gpu;
pub mod memory;
pub mod network;
pub mod process;

use std::collections::VecDeque;
use std::sync::mpsc;
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use crate::config::ProcessMemoryMode;
use battery::{BatteryCollector, BatterySnapshot};
use cpu::{CpuCollector, CpuSnapshot};
use disk::{DiskCollector, DiskSnapshot};
use gpu::{GpuMonitor, GpuSnapshot};
use memory::{MemoryCollector, MemorySnapshot};
use network::{NetworkCollector, NetworkSnapshot};
use process::{ProcessCollector, ProcessSnapshot};

/// Fixed-capacity ring buffer for 60-second history charts.
#[derive(Debug, Clone)]
pub struct RingBuffer {
    buf: VecDeque<f64>,
    capacity: usize,
}

impl RingBuffer {
    pub fn new(capacity: usize) -> Self {
        let cap = capacity.max(1);
        Self {
            buf: VecDeque::with_capacity(cap),
            capacity: cap,
        }
    }

    pub fn push(&mut self, value: f64) {
        if self.buf.len() >= self.capacity {
            self.buf.pop_front();
        }
        self.buf.push_back(value);
    }

    pub fn as_vec(&self) -> Vec<f64> {
        self.buf.iter().copied().collect()
    }

    pub fn max_val(&self) -> f64 {
        self.buf.iter().copied().fold(0.0f64, f64::max)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DeviceKind {
    Cpu,
    Memory,
    Gpu(usize),
    Disk(usize),
    Network(usize),
    Battery(usize),
}

#[derive(Debug, Clone)]
pub struct TelemetrySnapshot {
    pub cpu: CpuSnapshot,
    pub memory: MemorySnapshot,
    pub gpus: Vec<GpuSnapshot>,
    pub disks: Vec<DiskSnapshot>,
    pub networks: Vec<NetworkSnapshot>,
    pub batteries: Vec<BatterySnapshot>,
    pub processes: ProcessSnapshot,
    pub has_gpu: bool,
}

#[derive(Debug, Clone)]
pub enum CollectorCommand {
    SetInterval(Duration),
    SetPaused(bool),
    SetScanProcesses(bool),
    SetProcessMemoryMode(ProcessMemoryMode),
    ForceRefresh,
    Shutdown,
}

pub fn spawn_collector(
    initial_interval: Duration,
    initial_scan_processes: bool,
    initial_process_memory_mode: ProcessMemoryMode,
    tx: mpsc::Sender<TelemetrySnapshot>,
) -> (mpsc::Sender<CollectorCommand>, JoinHandle<()>) {
    let (cmd_tx, cmd_rx) = mpsc::channel();

    let handle = thread::Builder::new()
        .name("metrics-collector".into())
        .spawn(move || {
            let mut cpu = CpuCollector::new();
            let mut mem = MemoryCollector::new();
            let mut disk = DiskCollector::new();
            let mut net = NetworkCollector::new();
            let mut gpu = GpuMonitor::new();
            let mut battery = BatteryCollector::new();
            let mut proc_col = ProcessCollector::new();

            let mut interval = initial_interval;
            let mut paused = false;
            let mut scan_processes = initial_scan_processes;
            let mut process_memory_mode = initial_process_memory_mode;
            let mut last_proc_snapshot = ProcessSnapshot::default();
            let mut first_tick = true;

            // Small warm-up delay so initial delta CPU% / Net / Disk isn't purely 0.0
            thread::sleep(Duration::from_millis(120));

            loop {
                let tick_start = Instant::now();

                if !paused || first_tick {
                    let do_procs = scan_processes || first_tick;
                    let (gpus, pid_gpu_map) = gpu.sample(do_procs, interval);
                    let has_gpu = !gpus.is_empty();
                    let mem_snap = mem.sample();
                    let disks_snap = disk.sample();
                    let nets_snap = net.sample();
                    let batteries_snap = battery.sample();
                    let cpu_raw = cpu.sample(None);

                    if do_procs {
                        last_proc_snapshot = proc_col.sample(
                            cpu_raw.total_cpu_ticks_delta,
                            &pid_gpu_map,
                            process_memory_mode,
                        );
                    }

                    let mut cpu_snap = cpu_raw;
                    if last_proc_snapshot.total_processes > 0 {
                        cpu_snap.processes_total = last_proc_snapshot.total_processes;
                    }

                    let snapshot = TelemetrySnapshot {
                        cpu: cpu_snap,
                        memory: mem_snap,
                        gpus,
                        disks: disks_snap,
                        networks: nets_snap,
                        batteries: batteries_snap,
                        processes: last_proc_snapshot.clone(),
                        has_gpu,
                    };

                    if tx.send(snapshot).is_err() {
                        break;
                    }
                    first_tick = false;
                }

                // Wait until next tick or wake immediately on command
                let elapsed = tick_start.elapsed();
                let mut remaining = interval.saturating_sub(elapsed);

                loop {
                    let wait = remaining.min(Duration::from_millis(50));
                    match cmd_rx.recv_timeout(wait) {
                        Ok(CollectorCommand::Shutdown) => return,
                        Ok(CollectorCommand::SetInterval(d)) => {
                            interval = d;
                            remaining = interval.saturating_sub(tick_start.elapsed());
                        }
                        Ok(CollectorCommand::SetPaused(p)) => paused = p,
                        Ok(CollectorCommand::SetScanProcesses(s)) => {
                            let turned_on = !scan_processes && s;
                            scan_processes = s;
                            if turned_on {
                                break;
                            }
                        }
                        Ok(CollectorCommand::SetProcessMemoryMode(m)) => {
                            if process_memory_mode != m {
                                process_memory_mode = m;
                                first_tick = true;
                                break;
                            }
                        }
                        Ok(CollectorCommand::ForceRefresh) => {
                            first_tick = true;
                            break;
                        }
                        Err(mpsc::RecvTimeoutError::Timeout) => {
                            if tick_start.elapsed() >= interval {
                                break;
                            }
                            remaining = interval.saturating_sub(tick_start.elapsed());
                        }
                        Err(mpsc::RecvTimeoutError::Disconnected) => return,
                    }
                }
            }
        })
        .expect("spawn metrics collector thread");

    (cmd_tx, handle)
}

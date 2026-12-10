# Architecture — `monitoringtui`

This document describes the internal architecture, threading model, Linux telemetry pipeline, rendering engine, theming/configuration system, and input state machine of `monitoringtui`.

---

## 1. Design Goals

1. **Lightweight & Self-Contained**: Only four runtime crates (`ratatui`, `crossterm`, `libc`, and optional `nvml-wrapper`), no async runtime (`tokio`), and zero subprocess spawning on polling ticks.
2. **Non-Blocking UI**: All `/proc`, `/sys`, and NVML reads run on a dedicated background `std::thread`, while the main thread focuses on ~30 FPS event polling and rendering.
3. **Mission Center & Task Manager Fidelity**: Two tabs (`Performance` and `Apps`), live 60-sample Braille area charts, grouped desktop Applications vs. Process trees, and `btop`-style process signal controls with Vim-first keybindings.
4. **Unified TOML Customization**: Pure TOML configuration (`config.toml`) and single-source 11-token Material You themes (`theme.toml`) with zero-dependency parsers.

---

## 2. High-Level Data Flow

```mermaid
flowchart LR
    subgraph Kernel["Linux Kernel & Hardware Interfaces"]
        PROC["/proc/stat, meminfo, diskstats,\nnet/dev, mounts, uptime, <pid>/*"]
        SYS["/sys/class/{hwmon,powercap,drm,net}\n/sys/block, /sys/devices/system/cpu"]
        DESK[".desktop files\n(indexed once at startup)"]
        NVML["libnvidia-ml.so.1 (optional)"]
    end

    subgraph Collector["Background Thread (metrics-collector)"]
        CACHE["Startup Caches\n(CPU specs, block devs, .desktop index)"]
        RING["Fixed RingBuffers (60 samples)\nCPU, Mem, GPU, Disk, Net"]
        GROUP["App & Process Grouper\n(.desktop + cgroup + PPID tree)"]
    end

    subgraph MainThread["Main Thread (Event & Render Loop)"]
        APP["App State\n(ActiveTab, PerformanceState,\nAppsState, ModalState, VimPending)"]
        INPUT["Input Handler\n(Vim motions, Kill modals, Mouse)"]
        UI["Ratatui Renderer\n(BrailleAreaChart, Size Gate,\nResponsive Panels)"]
    end

    PROC --> RING
    SYS --> RING
    NVML --> RING
    PROC --> GROUP
    DESK --> CACHE
    CACHE --> GROUP
    Collector -- "mpsc::Sender<TelemetrySnapshot>" --> APP
    APP -- "mpsc::Sender<CollectorCommand>" --> Collector
    INPUT --> APP
    INPUT -- "libc::kill(pid, sig)" --> Kernel
    APP --> UI
```

---

## 3. Module Map

| Module | Responsibility |
|---|---|
| `src/main.rs` | CLI parsing, `TerminalGuard` RAII terminal restoration, panic hook, thread wiring, main loop |
| `src/config.rs` | Pure TOML parser for `config.toml` (`BorderKind`, icons, sidebar widths, grid, interval) |
| `src/theme.rs` | Single-source 11-token Material You TOML parser, color derivation, 10 built-in presets (Kanagawa default) |
| `src/app.rs` | Central `App` state, tree row flattening/folding/sorting, sidebar resizing, signal execution |
| `src/input.rs` | Modal/Search/Normal key dispatch, 2-key Vim sequences, mouse clicks & border drag |
| `src/metrics/mod.rs` | `RingBuffer` (60 samples), `TelemetrySnapshot`, `CollectorCommand`, collector thread loop |
| `src/metrics/cpu.rs` | `/proc/stat`, `/proc/cpuinfo`, `cpufreq`, `cache`, `hwmon` temp, `intel-rapl` power draw |
| `src/metrics/memory.rs` | `/proc/meminfo` parsing (In Use, Buffers, Cached, Slab, PageTables, Swap) |
| `src/metrics/disk.rs` | Physical `/sys/block` discovery, `/proc/diskstats` deltas, NVMe `hwmon` temp, `/proc/mounts` |
| `src/metrics/network.rs` | `/sys/class/net` classification, `/proc/net/dev` deltas, IPv4/IPv6 via `libc::getifaddrs` |
| `src/metrics/gpu.rs` | Dynamic NVIDIA NVML (including per-PID GPU/VRAM) + AMD/Intel DRM sysfs fallback |
| `src/metrics/process.rs` | `.desktop` indexer, `/proc/<pid>/*` parser, Apps vs. Processes tree, `send_signal` |
| `src/ui/mod.rs` | Root layout, built-in `90×24` minimum size gate, top/footer bars, `TestBackend` tests |
| `src/ui/icons.rs` | JetBrainsMono Nerd Font glyphs with plain ASCII/Unicode fallback |
| `src/ui/format.rs` | Human-readable byte, bit/s, byte/s, uptime, percentage, and truncation helpers |
| `src/ui/performance.rs` | `Devices` sidebar, detail views, responsive 2-column stats/specs layout |
| `src/ui/apps.rs` | Collapsible `Apps` & `Processes` table with header totals, sort indicators, and clickable column headers |
| `src/ui/modals.rs` | `ConfirmKill`, `SignalPicker`, scrollable `ProcessDetails` & `Help`, `ThemePicker` |
| `src/ui/widgets/area_chart.rs` | Custom 2×4 Unicode Braille area chart (`BrailleAreaChart`) with grid & dual-series |
| `src/ui/widgets/mem_bar.rs` | Segmented horizontal `MemoryCompositionBar` |

---

## 4. Threading & Telemetry Pipeline

### Background Collector (`src/metrics/mod.rs`)
- Runs on a single named OS thread (`metrics-collector`) communicating over two `std::sync::mpsc` channels:
  - `TelemetrySnapshot` (`collector -> main`): latest sampled metrics and process snapshot. On the main loop, queued snapshots are drained to keep only the newest frame.
  - `CollectorCommand` (`main -> collector`): `SetInterval(Duration)`, `SetPaused(bool)`, `SetScanProcesses(bool)`, `ForceRefresh`, and `Shutdown`.
- **Lazy Process Scanning**:
  - Hardware time-series (`CPU`, `Memory`, `GPU`, `Disk`, `Network`) are sampled every tick into fixed-capacity `RingBuffer`s (60 samples = 1 minute at 1s interval) so histories stay continuous when switching tabs.
  - Full `/proc/<pid>/*` scanning runs on startup (`first_tick`) and whenever `scan_processes` is `true` (when the `Apps` tab is active) or triggered by `ForceRefresh` (e.g., right after sending a signal).

### Kernel & Hardware Collectors
- **CPU (`src/metrics/cpu.rs`)**:
  - Static info cached once at startup (`model_name`, sockets, physical cores, logical CPUs, virtualization flags, L1/L2/L3 cache sizes from `/sys/devices/system/cpu/cpu*/cache`, `cpufreq` driver/governor/EPP).
  - Live utilization computed from `/proc/stat` total and per-core deltas; temperature auto-detected from `coretemp`, `k10temp`, `zenpower`, `cpu_thermal`, or `acpitz` in `/sys/class/hwmon`; power draw computed from `/sys/class/powercap/intel-rapl:0/energy_uj` with `max_energy_range_uj` wrap-around handling.
- **Memory (`src/metrics/memory.rs`)**:
  - Parses `/proc/meminfo` and derives `In Use = MemTotal - MemAvailable` and `Effective Cached = Cached + SReclaimable - Shmem`.
- **Disk (`src/metrics/disk.rs`)**:
  - Filters out virtual block devices (`loop*`, `ram*`, `zram*`, `sr*`, `fd*`, `dm-*`) and classifies `NVMe`, `SSD`, or `HDD` via `queue/rotational`.
  - Computes active time percentage from `io_ticks_ms` deltas in `/proc/diskstats` and maps partition mounts from `/proc/mounts`.
- **Network (`src/metrics/network.rs`)**:
  - Classifies non-loopback interfaces as `Wireless`, `Wired`, `Bridge`, or `Other` (VPN/tunnels).
  - Computes Rx/Tx byte rates from `/proc/net/dev` and resolves IPv4/IPv6 addresses directly via `libc::getifaddrs` + `libc::getnameinfo`.
- **GPU (`src/metrics/gpu.rs`)**:
  - Attempts `nvml_wrapper::Nvml::init()` (dynamically loading `libnvidia-ml.so.1` when the `nvidia` feature is enabled) for device-level GPU utilization, VRAM, temperature, power draw, clocks, and per-PID graphics/compute VRAM + sliding-window SM/Enc/Dec/Mem utilization (`process_utilization_stats` with lookback window & sentinel filtering).
  - Falls back to `/sys/class/drm/card*/device` (`gpu_busy_percent`, `mem_info_vram_*`, `hwmon`) for AMD/Intel GPUs (skipping NVIDIA DRM nodes if NVML already handles them), plus `/proc/<pid>/fdinfo/*` DRM engine-time deltas and VRAM when DRM GPUs are active.
- **Apps & Processes (`src/metrics/process.rs`)**:
  - Indexes `.desktop` files once at startup (`/usr/share/applications`, `/usr/local/share/applications`, `~/.local/share/applications`, and Flatpak exports), including reverse-DNS stem tails and launcher suffix fallbacks.
  - Parses `/proc/<pid>/stat` safely via `find('(')` and `rfind(')')` to tolerate spaces and parentheses in `comm`, alongside `status`, `cmdline`, `cgroup`, and optional `io` (gracefully handling `EACCES`).
  - Groups desktop-matched / app-scope processes and all their PPID descendants into `AppGroup` entries (aggregating CPU%, Memory, Swap, Drive I/O, GPU%, and GPU Memory), while placing remaining processes into a parent-child `ProcessNode` tree sorted by full subtree totals.
  - `send_signal` wraps `libc::kill`, protecting PID `<= 1` and `std::process::id()`, and reporting succeeded / `EPERM` / `ESRCH` counts.

---

## 5. UI Rendering & Responsive Layout

### Built-in Minimum Terminal Size Gate (`src/ui/mod.rs`)
- Enforces `MIN_TERMINAL_WIDTH = 90` and `MIN_TERMINAL_HEIGHT = 24` directly in `ui::render`.
- If the terminal is smaller than `90×24`, a centered warning card (`Terminal Too Small`) shows current vs. minimum dimensions (or a single-line compact fallback below `36×8`).

### Custom Widgets
- **`BrailleAreaChart` (`src/ui/widgets/area_chart.rs`)**: Maps each terminal cell to a 2×4 Unicode Braille grid (`U+2800`..`U+28FF`), right-aligning up to 60 samples, drawing optional background gridlines (`│`, `─`, `┼`), solid/interpolated stroke dots, dithered area fill beneath the curve, and optional secondary series (`Network Rx/Tx`, `Disk Read/Write`). Also supports a `compact(true)` mode for `Devices` sidebar thumbnails.
- **`MemoryCompositionBar` (`src/ui/widgets/mem_bar.rs`)**: Renders a proportional horizontal bar (`In Use`, `Buffers`, `Cached`, `Free`) with an inline legend.

### Responsive Performance Views & Dynamic Sidebars (`src/ui/performance.rs`)
- **Left Sidebar (`Devices`)**: Width starts from `config.left_sidebar_width` (`36` default, clamped `22..=56`) and adjusts dynamically via `[` / `]` or mouse border drag.
- **Detail Area**: Uses a 2-column horizontal split (`Charts | Right Stats`) whenever remaining width `>= 64` columns (with `right_sidebar_width` clamped `26..=60` and resizable via `{` / `}` or mouse drag), falling back to a vertical split on narrower panes.
- **Small-Window Chart & Stats Guarantees**:
  - `render_gpu_detail`, `render_disk_detail`, and `render_memory_detail` include compact height branches (`inner.height >= 3`) so the primary utilization/active chart always renders even in short vertical splits.
  - `render_stats_panel` accepts `hero_lines` and `spec_lines` separately: when stacked horizontally in a wide-but-short pane (`width >= 52` and height smaller than combined lines), it switches to a 2-column side-by-side layout (`Hero Metrics │ Hardware Specs`) and compacts blank spacers when tight so no hardware specs are clipped.

---

## 6. Configuration & Material You Theming

Both configuration and themes use pure TOML parsed without external TOML/JSON crate dependencies:
- **`Config` (`src/config.rs`)**: Loaded from `--config <path>` or `$XDG_CONFIG_HOME/monitoringtui/config.toml` (`~/.config/monitoringtui/config.toml`). Controls `theme`, `border_style` (`BorderKind`), `icons` (`Icons::nerd()` vs `Icons::plain()`), `transparent_background`, `show_grid`, `left_sidebar_width`, `right_sidebar_width`, `show_sidebar`, `interval_ms`, and `default_tab`.
- **`Theme` (`src/theme.rs`)**: Single-source **11-token** Material You schema (`background`, `surface`, `surface_high`, `text`, `muted`, `border`, `primary`, `secondary`, `tertiary`, `warning`, `error`) with MD3 aliases (`on_surface`, `on_surface_variant`, `outline`, `surface_container`, etc.). All container tones, contrast foregrounds, grid lines, and per-device chart colors are derived automatically via RGB blending. Includes 10 built-in presets (`kanagawa` default, `catppuccin-mocha`, `catppuccin-macchiato`, `nord`, `dracula`, `tokyo-night`, `gruvbox`, `rose-pine`, `everforest`, `one-dark`), interactive live-preview `ThemePicker` (`c`), and instant reload (`R`).

---

## 7. Input State Machine & Terminal Safety

- **Dispatch Priority (`src/input.rs`)**:
  1. Global `Ctrl+c` (immediate quit)
  2. Active `ModalState` (`ConfirmKill`, `SignalPicker`, scrollable `ProcessDetails` & `Help`, live-preview `ThemePicker`)
  3. Active `AppsState::search_active` (`/filter` text entry)
  4. Normal mode with `VimPending` (`None | G | Z`) handling 2-key sequences (`gg`, `gt`, `gT`, `zo`, `zc`, `za`, `zM`, `zR`)
  5. Mouse clicks, scroll wheel (including modal scrolling), and left/right sidebar border drag (`UiHitMap`)
- **Terminal Restoration (`src/main.rs`)**:
  - `TerminalGuard` enables raw mode, alternate screen, and mouse capture on initialization, and guarantees cleanup in `Drop`.
  - A custom panic hook restores the terminal before printing panic diagnostics.

---

## 8. Verification

Automated checks live alongside the modules they test and run with `cargo test`:
- **TOML Config & Theme Tests** (`src/config.rs`, `src/theme.rs`): clamping, border styles, transparent reset, MD3 aliases, all 11 presets, invalid hex error paths.
- **Linux Parser & Grouping Tests** (`src/metrics/*.rs`): `/proc/stat` deltas, `/proc/cpuinfo` & cache parsing, `/proc/meminfo` composition, `/proc/diskstats` & `/proc/mounts`, `/proc/net/dev`, `/proc/<pid>/stat` (spaces/parens in `comm`), `/proc/<pid>/status`, `.desktop` parsing, and `AppGroup` descendant aggregation.
- **Input State Machine Tests** (`src/input.rs`): Vim motions, folding, search, kill/signal modals, live-preview `ThemePicker`, and `[`/`]`/`{`/`}`/`0` sidebar resizing.
- **UI Snapshot Smoke & Regression Tests** (`src/ui/mod.rs` with `ratatui::backend::TestBackend`): built-in `90×24` size gate (`20×5`, `80×22`), small-window GPU & Disk chart/spec visibility (`94×24`, `104×26`), and full rendering across `100×30`, `140×40`, `180×50`, all 5 `BorderKind` variants, presets, and all modals.

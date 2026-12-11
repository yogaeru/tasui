# tasui

A lightweight Linux system monitor TUI written in **Rust + Ratatui**, inspired by **Windows Task Manager** and **Linux Mission Center**.

`tasui` reads telemetry directly from `/proc`, `/sys`, `libc`, and optional NVIDIA NVML without spawning background polling subprocesses—keeping overhead minimal while delivering smooth 1-minute Braille area charts, grouped App/Process management, Vim navigation, `btop`-style signal controls, and TOML-based theming.



## Table of Contents

- [Preview](#preview)
- [Features](#features)
- [Requirements](#requirements)
- [Installation](#installation)
  - [NVIDIA GPU Users (Default)](#nvidia-gpu-users-default)
  - [Non-NVIDIA Users (AMD / Intel / CPU-only)](#non-nvidia-users-amd--intel--cpu-only)
  - [Build from Source](#build-from-source)
- [Usage & CLI Options](#usage--cli-options)
- [Keybindings](#keybindings)
- [Configuration (`config.toml`)](#configuration-configtoml)
- [Theming](#theming)
- [Project Structure](#project-structure)
- [License](#license)

---

## Preview

| Performance | Apps |
|---|---|
| ![tasui Performance view](assets/performance.webp) | ![tasui Apps view](assets/apps.webp) |

---

## Features

- **Performance Tab (`1`)** — Compact `Devices` sidebar with live Braille mini-graphs and 1-minute area charts for **CPU** (plus Per-Core Grid `v`), **Memory** (segmented composition bar & Swap), **GPU** (NVIDIA NVML + AMD/Intel DRM), **Drives** (NVMe/SSD/HDD I/O & temps), **Network** (Rx/Tx, IPs, link speed), and **Battery** (power, charge, health, cycles).
- **Apps Tab (`2`)** — Groups desktop apps (`.desktop` / cgroup scopes) separately from background `Processes`, with proportional memory accounting (`PSS` / `PSS Anon+Shmem`), live search (`/`), Tree ↔ Flat toggle (`T`), and sortable columns (including `GPU` & `GPU Mem` when available).
- **Vim Navigation & `btop`-Style Control** — Vim motions (`h/j/k/l`, `gg`/`G`, `Ctrl+d`/`Ctrl+u`, `zo`/`zc`/`za`/`zM`/`zR`, `gt`/`gT`), mouse click/scroll/drag, quick kill (`t` `SIGTERM`, `K`/`X` `SIGKILL`), Signal Picker (`s`), and Process Details (`Enter`/`i`).
- **Dynamic Layout & Transparent Themes** — Live-resizable sidebars (`[`/`]`, `{`/`}`, `0` reset, or mouse drag), `90×24` minimum size gate, unified `config.toml`, 10 built-in presets with live preview (`c`), `R` reload, and true terminal transparency (`transparent_background = true`).

---

## Requirements

- **OS**: Linux (`/proc`, `/sys`)
- **Toolchain**: Rust (`edition = "2024"`, `cargo`)
- **Optional (NVIDIA GPUs)**: NVIDIA driver (`libnvidia-ml.so.1`) — only needed if building with the default `nvidia` feature
- **Recommended Font**: **JetBrainsMono Nerd Font** (enabled by default; set `icons = false` in `config.toml` for plain Unicode/ASCII fallback)

---

## Installation

Make sure `~/.cargo/bin` (or `$CARGO_HOME/bin`) is in your `PATH`.

### NVIDIA GPU Users (Default)

The default build enables the `nvidia` feature (`nvml-wrapper`) for full NVIDIA GPU & per-PID VRAM telemetry alongside AMD/Intel DRM support:

```bash
cargo install --git https://github.com/yogaeru/tasui.git
```

### Non-NVIDIA Users (AMD / Intel / CPU-only)

If you do **not** have an NVIDIA GPU (or don't want to link against NVML), disable default features with `--no-default-features`. AMD/Intel GPU monitoring via DRM sysfs still works out of the box:

```bash
cargo install --git https://github.com/yogaeru/tasui.git --no-default-features
```

### Build from Source

```bash
git clone https://github.com/yogaeru/tasui.git
cd tasui

# With NVIDIA NVML support (default):
cargo install --path .

# Without NVIDIA NVML support (AMD / Intel / CPU-only):
cargo install --path . --no-default-features
```

To uninstall later:

```bash
cargo uninstall tasui
```

---

## Usage & CLI Options

```bash
tasui [OPTIONS]
```

| Option | Description |
|---|---|
| `-i, --interval <MS>` | Sampling interval in milliseconds (`250..10000`, default `1000`) |
| `-t, --tab <perf\|apps>` | Initial tab (`perf` or `apps`, default `perf`) |
| `-c, --config <PATH>` | Path to custom `config.toml` |
| `--theme <PRESET\|PATH>` | Built-in preset name or path to a `theme.toml` file |
| `--list-themes` | List all built-in theme presets and exit |
| `--init-config [PATH]` | Write commented `config.toml` template to `~/.config/tasui/config.toml` (or `PATH`) |
| `--init-theme [PATH]` | Write 11-token `theme.toml` template to `~/.config/tasui/theme.toml` (or `PATH`) |
| `-h, --help` | Print help information |
| `-V, --version` | Print version |

---

## Keybindings

### Navigation (Vim)

| Key | Action |
|---|---|
| `1` / `2` / `Tab` / `gt` / `gT` | Switch between `Performance` and `Apps` tabs |
| `j` / `k` (or `↓` / `↑`) | Move selection down / up |
| `h` / `l` (or `←` / `→`) | Collapse / expand node (`Apps`) or focus sidebar/main (`Performance`) |
| `gg` / `G` | Jump to top / bottom |
| `Ctrl+d` / `Ctrl+u` | Scroll half-page down / up |
| `zo` / `zc` / `za` / `zM` / `zR` | Open / close / toggle / collapse all / expand all folds |

### Apps & Process Control (`btop`-style)

| Key | Action |
|---|---|
| `/` then `n` / `N` | Live filter Apps & Processes / jump to next & previous match |
| `Esc` | Clear active filter |
| `T` | Toggle `Apps` Tree View ↔ Flat View |
| `o` / `>` / `<` and `r` | Cycle sort column / reverse sort order |
| `t` | Stop selected App or Process (`SIGTERM`, with confirmation) |
| `K` *(Shift+K)* or `X` | Force kill selected App or Process (`SIGKILL`, with confirmation) |
| `s` | Open Signal Picker (`SIGTERM`, `SIGKILL`, `SIGINT`, `SIGHUP`, `SIGSTOP`, `SIGCONT`) |
| `Enter` / `i` | Open scrollable Process Details modal |

### Performance, Layout & Theme

| Key | Action |
|---|---|
| `b` | Toggle left `Devices` sidebar |
| `[` / `]` | Shrink / widen left sidebar (or drag border with mouse) |
| `{` / `}` | Shrink / widen right stats sidebar (or drag border with mouse) |
| `0` | Reset sidebar widths to `config.toml` defaults |
| `v` | Toggle CPU Overall ↔ Per-Core Grid view |
| `p` / `+` / `-` | Pause/resume telemetry / adjust sampling interval |
| `c` | Open interactive **Theme Picker** with live preview |
| `R` *(Shift+R)* | Reload `config.toml` and `theme.toml` from disk |
| `?` / `q` / `Ctrl+c` | Toggle Help modal / Quit |

---

## Configuration (`config.toml`)

Generate the default config file with:

```bash
tasui --init-config
```

Default location: `$XDG_CONFIG_HOME/tasui/config.toml` (or `~/.config/tasui/config.toml`). See [examples/config.toml](examples/config.toml):

```toml
[appearance]
theme = "kanagawa"              # preset name or path to theme.toml
border_style = "rounded"        # "rounded" | "plain" | "double" | "thick" | "none"
icons = true                    # JetBrainsMono Nerd Font glyphs
transparent_background = false  # inherit terminal background & panel surfaces (Color::Reset)
show_grid = true                # subtle grid lines inside 1-minute charts

[layout]
left_sidebar_width = 32         # 22..56 cols
right_sidebar_width = 34        # 26..36 cols
show_sidebar = true

[behavior]
interval_ms = 1000              # 250..10000 ms
default_tab = "performance"     # "performance" | "apps"
process_memory_mode = "pss"     # "pss" (full PSS) | "pss-anon" (strict Anon+Shmem)
```

#### Process Memory Modes (`process_memory_mode`)

- **`"pss"`** *(default)* — Reads full **Proportional Set Size (`Pss`)** and **`SwapPss`** from `/proc/<pid>/smaps_rollup` (falling back to `VmRSS` / `VmSwap` when unreadable). Prevents double-counting shared pages across multi-process apps (browsers, Electron, Steam) while keeping binary/library footprint included.
- **`"pss-anon"`** — Reads **`Pss_Anon + Pss_Shmem`** (falling back to `RssAnon + RssShmem`), excluding reclaimable file-backed cache (`Pss_File`) so the sum of all processes never exceeds system `In use`.

Press `R` inside `tasui` after editing `config.toml` to apply changes live without restarting.

---

## Theming

Themes are stored in `~/.config/tasui/theme.toml`. Generate a starter file with:

```bash
tasui --init-theme
```

The theme file uses 11 semantic color tokens; see [examples/theme.toml](examples/theme.toml) for the Kanagawa defaults. You can also select one of the built-in presets with the Theme Picker (`c`) or `tasui --theme <name>`. Run `tasui --list-themes` to see available presets. After editing the theme file, press `R` in the app to reload it.

For generated palettes, [examples/matugen-theme.toml](examples/matugen-theme.toml) provides a Matugen-compatible template.

---

## Project Structure

```text
src/
├── main.rs            # CLI parsing, terminal setup, event/render loop
├── config.rs          # TOML appearance & layout config loader
├── theme.rs           # TOML theme parser & built-in presets
├── app.rs             # Application state, tree folding/sorting, modal state
├── input.rs           # Vim motions, btop kill flows, theme picker, mouse drag/click
├── metrics/
│   ├── mod.rs         # Background collector thread & 60-sample RingBuffer
│   ├── cpu.rs         # /proc/stat, cpufreq, hwmon temps, intel-rapl power draw
│   ├── memory.rs      # /proc/meminfo & swap/composition breakdown
│   ├── disk.rs        # /sys/block, /proc/diskstats, NVMe hwmon temps, mounts
│   ├── network.rs     # /sys/class/net, /proc/net/dev, libc::getifaddrs IPs
│   ├── gpu.rs         # Optional NVIDIA NVML & AMD/Intel DRM sysfs + per-PID GPU/VRAM
│   ├── battery.rs     # /sys/class/power_supply energy/charge, health & thresholds
│   └── process.rs     # .desktop/cgroup App grouping, process tree, safe libc::kill
└── ui/
    ├── mod.rs         # Root layout, top/footer bars, built-in minimum size gate
    ├── icons.rs       # JetBrainsMono Nerd Font glyphs & plain fallback
    ├── format.rs      # Byte/bit/uptime/percentage/duration formatters
    ├── performance.rs # Compact Devices sidebar, detail charts, responsive stats panel
    ├── apps.rs        # Collapsible Apps & Processes table
    ├── modals.rs      # Confirm Kill, Signal Picker, Details, Help, Theme Picker
    └── widgets/
        ├── area_chart.rs # Custom Unicode Braille area chart with grid & dual-series
        └── mem_bar.rs    # Segmented Memory Composition bar
```

---

## License

This project is licensed under the [MIT License](LICENSE).

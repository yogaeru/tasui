# tasui

A lightweight Linux system monitor TUI written in **Rust + Ratatui**, inspired by **Windows Task Manager** and **Linux Mission Center**.

It reads telemetry directly from `/proc`, `/sys`, `libc`, and optional NVIDIA NVML without spawning background polling subprocesses, keeping resource overhead minimal while delivering smooth 1-minute Braille area charts, grouped App/Process management, Vim navigation, `btop`-style signal controls, and TOML-based theming.

---

## Preview

| Performance | Apps |
|---|---|
| ![tasui Performance view](assets/performance.webp) | ![tasui Apps view](assets/apps.webp) |

---

## Features

- **Mission Center & Task Manager Layout**
  - **Performance Tab (`1`)**: Scrollable `Devices` sidebar with live mini-graphs, high-resolution Unicode Braille 1-minute area charts, and hardware metrics/specs for **CPU** (plus Per-Core Grid mode), **Memory** (with segmented composition bar & Swap gauge), **GPU** (NVIDIA NVML + AMD/Intel DRM sysfs), **Drives** (NVMe/SSD/HDD active %, Read/Write rates, temperature, mounts), and **Network** (Wired/Wireless/Bridge/Other throughput, IPv4/IPv6, MAC, link speed).
  - **Apps Tab (`2`)**: Groups desktop applications (via `.desktop` entries and systemd/flatpak cgroup scopes, aggregating all descendant processes) separately from background `Processes` trees, with live filtering and keyboard or clickable column sorting (`Name`, `PID`, `CPU`, `Memory`, `Swap`, `Drive`, and when a GPU is present: `GPU` & `GPU Mem`).
- **Vim-First Navigation & `btop`-Style Process Control**
  - Full Vim motions (`h/j/k/l`, `gg`/`G`, `Ctrl+d`/`Ctrl+u`, `zo`/`zc`/`za`/`zM`/`zR`, `gt`/`gT`, `/` search + `n`/`N`) and mouse support (click, scroll, drag-to-resize sidebars).
  - Quick process termination: `t` (`SIGTERM` with confirmation), `K` / `X` (`SIGKILL` with confirmation), and `s` (`btop`-style Signal Picker for `SIGTERM`, `SIGKILL`, `SIGINT`, `SIGHUP`, `SIGSTOP`, `SIGCONT`), acting on either a single process or an entire App group.
- **Dynamic Sidebars & Built-in Size Gate**
  - Resize left and right Performance sidebars live with `[` / `]`, `{` / `}`, reset with `0`, or drag the sidebar borders directly with the mouse.
  - Built-in minimum terminal size gate (`90×24`) prevents garbled layouts on tiny windows, while responsive multi-column fallbacks keep charts and hardware specs visible on compact terminals.
- **Unified TOML Configuration & Themes**
  - Pure TOML config (`~/.config/tasui/config.toml`) for borders (`rounded`, `plain`, `double`, `thick`, `none`), JetBrainsMono Nerd Font icons (`icons = true` by default), transparent background, gridlines, and default sidebar widths.
  - TOML-based themes (`~/.config/tasui/theme.toml`) with **10 built-in presets** (Kanagawa by default), an interactive **Live Preview Theme Picker (`c`)**, and instant reload (`R`).

---

## Requirements & Font

- **OS**: Linux (`/proc`, `/sys`, optional `libnvidia-ml.so.1` for NVIDIA GPUs)
- **Toolchain**: Rust (edition 2024)
- **Recommended Font**: **JetBrainsMono Nerd Font** (enabled by default; set `icons = false` in `config.toml` for plain Unicode/ASCII fallback)

---

## Installation

```bash
git clone <your-repo-url>
cd tasui
cargo install --path .
```

This builds the optimized release binary and installs `tasui` into your Cargo `bin` directory (`~/.cargo/bin` or `$CARGO_HOME/bin`).

To install without NVIDIA NVML support:

```bash
cargo install --path . --no-default-features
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
transparent_background = false  # inherit terminal background (Color::Reset)
show_grid = true                # subtle grid lines inside 1-minute charts

[layout]
left_sidebar_width = 36         # 22..56 cols
right_sidebar_width = 40        # 26..60 cols
show_sidebar = true

[behavior]
interval_ms = 1000              # 250..10000 ms
default_tab = "performance"     # "performance" | "apps"
```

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
│   └── process.rs     # .desktop/cgroup App grouping, process tree, safe libc::kill
└── ui/
    ├── mod.rs         # Root layout, top/footer bars, built-in minimum size gate
    ├── icons.rs       # JetBrainsMono Nerd Font glyphs & plain fallback
    ├── format.rs      # Byte/bit/uptime/percentage formatters
    ├── performance.rs # Devices sidebar, detail charts, responsive stats panel
    ├── apps.rs        # Collapsible Apps & Processes table
    ├── modals.rs      # Confirm Kill, Signal Picker, Details, Help, Theme Picker
    └── widgets/
        ├── area_chart.rs # Custom Unicode Braille area chart with grid & dual-series
        └── mem_bar.rs    # Segmented Memory Composition bar
```

---

## License

This project is licensed under the [MIT License](LICENSE).

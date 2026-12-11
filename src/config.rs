use std::env;
use std::fs;
use std::path::{Path, PathBuf};

use ratatui::widgets::{Block, BorderType, Borders};

pub const RIGHT_SIDEBAR_MIN_WIDTH: u16 = 26;
pub const RIGHT_SIDEBAR_MAX_WIDTH: u16 = 36;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum BorderKind {
    #[default]
    Rounded,
    Plain,
    Double,
    Thick,
    None,
}

impl BorderKind {
    pub fn parse(raw: &str) -> Result<Self, String> {
        match raw.trim().to_ascii_lowercase().as_str() {
            "rounded" | "round" => Ok(Self::Rounded),
            "plain" | "square" | "sharp" => Ok(Self::Plain),
            "double" => Ok(Self::Double),
            "thick" | "heavy" => Ok(Self::Thick),
            "none" | "off" | "borderless" => Ok(Self::None),
            other => Err(format!(
                "unknown border_style '{other}' (expected rounded, plain, double, thick, or none)"
            )),
        }
    }

    pub fn border_type(self) -> BorderType {
        match self {
            Self::Rounded | Self::None => BorderType::Rounded,
            Self::Plain => BorderType::Plain,
            Self::Double => BorderType::Double,
            Self::Thick => BorderType::Thick,
        }
    }

    pub fn apply_to_block<'a>(self, block: Block<'a>) -> Block<'a> {
        match self {
            Self::None => block.borders(Borders::NONE),
            _ => block.borders(Borders::ALL).border_type(self.border_type()),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ProcessMemoryMode {
    /// Full Proportional Set Size (`Pss` from `smaps_rollup`, fallback `VmRSS`).
    #[default]
    Pss,
    /// Strictly non-reclaimable process memory (`Pss_Anon + Pss_Shmem`, fallback `RssAnon + RssShmem`).
    PssAnon,
}

impl ProcessMemoryMode {
    pub fn parse(raw: &str) -> Result<Self, String> {
        match raw.trim().to_ascii_lowercase().as_str() {
            "pss" | "full" | "pss_full" | "pss-full" => Ok(Self::Pss),
            "pss-anon" | "pss_anon" | "anon" | "private" | "strict" => Ok(Self::PssAnon),
            other => Err(format!(
                "unknown process_memory_mode '{other}' (expected pss or pss-anon)"
            )),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Config {
    pub theme: String,
    pub border_style: BorderKind,
    pub icons: bool,
    pub transparent_background: bool,
    pub left_sidebar_width: u16,
    pub right_sidebar_width: u16,
    pub interval_ms: u64,
    pub default_tab: String,
    pub show_sidebar: bool,
    pub show_grid: bool,
    pub process_memory_mode: ProcessMemoryMode,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            theme: "kanagawa".to_string(),
            border_style: BorderKind::Rounded,
            icons: true,
            transparent_background: false,
            left_sidebar_width: 32,
            right_sidebar_width: 34,
            interval_ms: 1000,
            default_tab: "performance".to_string(),
            show_sidebar: true,
            show_grid: true,
            process_memory_mode: ProcessMemoryMode::Pss,
        }
    }
}

impl Config {
    pub fn config_dir() -> Option<PathBuf> {
        if let Ok(xdg) = env::var("XDG_CONFIG_HOME")
            && !xdg.trim().is_empty()
        {
            return Some(PathBuf::from(xdg).join("tasui"));
        }
        env::var("HOME")
            .ok()
            .filter(|h| !h.trim().is_empty())
            .map(|h| PathBuf::from(h).join(".config").join("tasui"))
    }

    pub fn default_path() -> Option<PathBuf> {
        Self::config_dir().map(|d| d.join("config.toml"))
    }

    pub fn load_or_default(explicit_path: Option<&Path>) -> (Self, Option<PathBuf>, Option<String>) {
        if let Some(p) = explicit_path {
            return match Self::load_from_path(p) {
                Ok(cfg) => (cfg, Some(p.to_path_buf()), None),
                Err(err) => (
                    Self::default(),
                    Some(p.to_path_buf()),
                    Some(format!("Config load failed ({}): {err}", p.display())),
                ),
            };
        }

        if let Some(p) = Self::default_path()
            && p.is_file()
        {
            return match Self::load_from_path(&p) {
                Ok(cfg) => (cfg, Some(p), None),
                Err(err) => (
                    Self::default(),
                    Some(p.clone()),
                    Some(format!("Config load failed ({}): {err}", p.display())),
                ),
            };
        }

        (Self::default(), None, None)
    }

    pub fn load_from_path(path: &Path) -> Result<Self, String> {
        let content = fs::read_to_string(path)
            .map_err(|e| format!("unable to read '{}': {e}", path.display()))?;
        Self::parse_toml(&content)
    }

    pub fn parse_toml(input: &str) -> Result<Self, String> {
        let mut cfg = Self::default();

        for (idx, raw_line) in input.lines().enumerate() {
            let line = strip_comment(raw_line).trim();
            if line.is_empty() || (line.starts_with('[') && line.ends_with(']')) {
                continue;
            }
            let Some((lhs, rhs)) = line.split_once('=') else {
                return Err(format!("TOML syntax error at line {}", idx + 1));
            };
            let key = lhs.trim().to_ascii_lowercase().replace('-', "_");
            let val = rhs.trim();

            match key.as_str() {
                "theme" => cfg.theme = parse_string(val, idx + 1)?,
                "border_style" => cfg.border_style = BorderKind::parse(&parse_string(val, idx + 1)?)?,
                "icons" => cfg.icons = parse_bool(val, idx + 1)?,
                "transparent_background" => cfg.transparent_background = parse_bool(val, idx + 1)?,
                "left_sidebar_width" => {
                    cfg.left_sidebar_width = parse_u16(val, idx + 1)?.clamp(22, 56);
                }
                "right_sidebar_width" => {
                    cfg.right_sidebar_width = parse_u16(val, idx + 1)?
                        .clamp(RIGHT_SIDEBAR_MIN_WIDTH, RIGHT_SIDEBAR_MAX_WIDTH);
                }
                "interval_ms" => cfg.interval_ms = parse_u64(val, idx + 1)?.clamp(250, 10_000),
                "default_tab" => cfg.default_tab = parse_string(val, idx + 1)?,
                "show_sidebar" => cfg.show_sidebar = parse_bool(val, idx + 1)?,
                "show_grid" => cfg.show_grid = parse_bool(val, idx + 1)?,
                "process_memory_mode" => {
                    cfg.process_memory_mode = ProcessMemoryMode::parse(&parse_string(val, idx + 1)?)?;
                }
                _ => {}
            }
        }

        Ok(cfg)
    }

    pub fn default_toml_template() -> &'static str {
        DEFAULT_CONFIG_TEMPLATE
    }
}

fn strip_comment(line: &str) -> &str {
    let mut in_double = false;
    let mut in_single = false;
    for (idx, ch) in line.char_indices() {
        match ch {
            '"' if !in_single => in_double = !in_double,
            '\'' if !in_double => in_single = !in_single,
            '#' if !in_double && !in_single => return &line[..idx],
            _ => {}
        }
    }
    line
}

fn parse_string(raw: &str, line_no: usize) -> Result<String, String> {
    let double = raw.starts_with('"') && raw.ends_with('"');
    let single = raw.starts_with('\'') && raw.ends_with('\'');
    if raw.len() >= 2 && (double || single) {
        Ok(raw[1..raw.len() - 1].to_string())
    } else {
        Err(format!("expected quoted string at line {line_no}"))
    }
}

fn parse_bool(raw: &str, line_no: usize) -> Result<bool, String> {
    match raw.to_ascii_lowercase().as_str() {
        "true" => Ok(true),
        "false" => Ok(false),
        _ => Err(format!("expected boolean true/false at line {line_no}")),
    }
}

fn parse_u16(raw: &str, line_no: usize) -> Result<u16, String> {
    raw.replace('_', "")
        .parse::<u16>()
        .map_err(|_| format!("expected integer at line {line_no}"))
}

fn parse_u64(raw: &str, line_no: usize) -> Result<u64, String> {
    raw.replace('_', "")
        .parse::<u64>()
        .map_err(|_| format!("expected integer at line {line_no}"))
}

const DEFAULT_CONFIG_TEMPLATE: &str = r##"# tasui Appearance & Behavior Configuration
# Default location: ~/.config/tasui/config.toml
# Press 'R' inside the TUI to reload config.toml and theme.toml.

[appearance]
# Built-in preset name or path to a custom theme.toml file:
# Presets: kanagawa, catppuccin-mocha, catppuccin-macchiato, nord, dracula,
#          tokyo-night, gruvbox, rose-pine, everforest, one-dark
theme = "kanagawa"

# Border style for cards, panels, and modals:
# "rounded" | "plain" | "double" | "thick" | "none"
border_style = "rounded"

# JetBrainsMono Nerd Font glyphs (set false for plain ASCII/Unicode fallback)
icons = true

# Inherit terminal transparency (overrides background and panel surfaces to Color::Reset)
transparent_background = false

# Render subtle grid lines inside 1-minute Braille area graphs
show_grid = true

[layout]
# Performance tab initial sidebar widths (can also be resized live with [ / ], { / }, or mouse drag)
left_sidebar_width = 32
right_sidebar_width = 34
show_sidebar = true

[behavior]
# Sampling interval in milliseconds (250..10000)
interval_ms = 1000

# Initial tab: "performance" or "apps"
default_tab = "performance"

# Per-process memory metric in the Apps tab:
# "pss"      -> Full PSS (Pss_Anon + Pss_File + Pss_Shmem, fallback VmRSS)
# "pss-anon" -> Strict non-reclaimable PSS (Pss_Anon + Pss_Shmem, fallback RssAnon + RssShmem)
process_memory_mode = "pss"
"##;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_custom_config_and_clamp_widths() {
        let toml = r##"
            [appearance]
            theme = "catppuccin-mocha"
            border_style = "double"
            icons = false
            transparent_background = true
            show_grid = false

            [layout]
            left_sidebar_width = 120
            right_sidebar_width = 10
            show_sidebar = false

            [behavior]
            interval_ms = 500
            default_tab = "apps"
            process_memory_mode = "pss-anon"
        "##;
        let cfg = Config::parse_toml(toml).expect("valid config");
        assert_eq!(cfg.theme, "catppuccin-mocha");
        assert_eq!(cfg.border_style, BorderKind::Double);
        assert!(!cfg.icons);
        assert!(cfg.transparent_background);
        assert!(!cfg.show_grid);
        assert_eq!(cfg.left_sidebar_width, 56);
        assert_eq!(cfg.right_sidebar_width, RIGHT_SIDEBAR_MIN_WIDTH);
        assert!(!cfg.show_sidebar);
        assert_eq!(cfg.interval_ms, 500);
        assert_eq!(cfg.default_tab, "apps");
        assert_eq!(cfg.process_memory_mode, ProcessMemoryMode::PssAnon);

        let oversized = Config::parse_toml("right_sidebar_width = 90").expect("valid config");
        assert_eq!(oversized.right_sidebar_width, RIGHT_SIDEBAR_MAX_WIDTH);
        assert_eq!(oversized.process_memory_mode, ProcessMemoryMode::Pss);
    }

    #[test]
    fn invalid_border_style_errors() {
        let err = Config::parse_toml(r#"border_style = "wavy""#).unwrap_err();
        assert!(err.contains("border_style"));
    }

    #[test]
    fn invalid_process_memory_mode_errors() {
        let err = Config::parse_toml(r#"process_memory_mode = "vsz""#).unwrap_err();
        assert!(err.contains("process_memory_mode"));
    }
}

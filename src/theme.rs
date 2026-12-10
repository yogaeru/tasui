use std::collections::HashMap;
use std::env;
use std::fs;
use std::path::{Path, PathBuf};

use ratatui::style::Color;

use crate::config::Config;

/// Simplified single-source Material You (MD3) token schema (11 core tokens).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SimpleTokens {
    pub background: Color,
    pub surface: Color,
    pub surface_high: Color,
    pub text: Color,
    pub muted: Color,
    pub border: Color,
    pub primary: Color,
    pub secondary: Color,
    pub tertiary: Color,
    pub warning: Color,
    pub error: Color,
}

impl Default for SimpleTokens {
    fn default() -> Self {
        Self {
            background: rgb(0x11, 0x13, 0x18),
            surface: rgb(0x19, 0x1C, 0x22),
            surface_high: rgb(0x28, 0x2A, 0x31),
            text: rgb(0xE2, 0xE2, 0xE9),
            muted: rgb(0x9A, 0xA2, 0xB1),
            border: rgb(0x45, 0x4C, 0x5C),
            primary: rgb(0x4E, 0xA1, 0xF3),
            secondary: rgb(0x34, 0xD3, 0x99),
            tertiary: rgb(0xC0, 0x84, 0xFC),
            warning: rgb(0xFB, 0xBF, 0x24),
            error: rgb(0xF8, 0x71, 0x71),
        }
    }
}

/// Resolved palette used across all UI components, derived from `SimpleTokens`.
#[derive(Debug, Clone)]
pub struct Theme {
    pub source_label: String,
    pub preset_id: Option<String>,

    pub background: Color,
    pub surface: Color,
    pub surface_dim: Color,
    pub surface_high: Color,
    pub text: Color,
    pub muted: Color,
    pub border: Color,
    pub grid: Color,

    pub primary: Color,
    pub primary_container: Color,
    pub on_primary_container: Color,

    pub secondary: Color,
    pub secondary_container: Color,
    pub on_secondary_container: Color,

    pub tertiary: Color,
    pub warning: Color,

    pub error: Color,
    pub error_container: Color,
    pub on_error_container: Color,

    // Device graph colors derived from the simplified palette
    pub cpu: Color,
    pub cpu_fill: Color,
    pub memory: Color,
    pub memory_fill: Color,
    pub gpu: Color,
    pub gpu_fill: Color,
    pub disk: Color,
    pub disk_fill: Color,
    pub network_tx: Color,
    pub network_rx: Color,
    pub network_fill: Color,
}

impl Default for Theme {
    fn default() -> Self {
        Self::default_dark()
    }
}

pub const PRESET_NAMES: &[&str] = &[
    "default",
    "catppuccin-mocha",
    "catppuccin-macchiato",
    "nord",
    "dracula",
    "tokyo-night",
    "gruvbox",
    "rose-pine",
    "kanagawa",
    "everforest",
    "one-dark",
];

impl Theme {
    pub fn preset_names() -> &'static [&'static str] {
        PRESET_NAMES
    }

    pub fn default_dark() -> Self {
        Self::from_tokens(
            SimpleTokens::default(),
            "preset: default".to_string(),
            Some("default".to_string()),
        )
    }

    pub fn from_preset(name: &str) -> Option<Self> {
        let key = name.trim().to_ascii_lowercase().replace('_', "-");
        let (canonical, tokens) = match key.as_str() {
            "default" | "mission-center" => ("default", SimpleTokens::default()),
            "catppuccin-mocha" | "catppuccin" | "mocha" => (
                "catppuccin-mocha",
                SimpleTokens {
                    background: rgb(0x1E, 0x1E, 0x2E),
                    surface: rgb(0x18, 0x18, 0x25),
                    surface_high: rgb(0x31, 0x32, 0x44),
                    text: rgb(0xCD, 0xD6, 0xF4),
                    muted: rgb(0xA6, 0xAD, 0xC8),
                    border: rgb(0x58, 0x5B, 0x70),
                    primary: rgb(0x89, 0xB4, 0xFA),
                    secondary: rgb(0xA6, 0xE3, 0xA1),
                    tertiary: rgb(0xCB, 0xA6, 0xF7),
                    warning: rgb(0xF9, 0xE2, 0xAF),
                    error: rgb(0xF3, 0x8B, 0xA8),
                },
            ),
            "catppuccin-macchiato" | "macchiato" => (
                "catppuccin-macchiato",
                SimpleTokens {
                    background: rgb(0x24, 0x27, 0x3A),
                    surface: rgb(0x1E, 0x20, 0x30),
                    surface_high: rgb(0x36, 0x3A, 0x4F),
                    text: rgb(0xCA, 0xD3, 0xF5),
                    muted: rgb(0xA5, 0xAD, 0xCB),
                    border: rgb(0x5B, 0x60, 0x78),
                    primary: rgb(0x8A, 0xAD, 0xF4),
                    secondary: rgb(0xA6, 0xDA, 0x95),
                    tertiary: rgb(0xC6, 0xA0, 0xF6),
                    warning: rgb(0xEE, 0xD4, 0x9F),
                    error: rgb(0xED, 0x87, 0x96),
                },
            ),
            "nord" => (
                "nord",
                SimpleTokens {
                    background: rgb(0x2E, 0x34, 0x40),
                    surface: rgb(0x3B, 0x42, 0x52),
                    surface_high: rgb(0x43, 0x4C, 0x5E),
                    text: rgb(0xEC, 0xEF, 0xF4),
                    muted: rgb(0xD8, 0xDE, 0xE9),
                    border: rgb(0x4C, 0x56, 0x6A),
                    primary: rgb(0x88, 0xC0, 0xD0),
                    secondary: rgb(0xA3, 0xBE, 0x8C),
                    tertiary: rgb(0xB4, 0x8E, 0xAD),
                    warning: rgb(0xEB, 0xCB, 0x8B),
                    error: rgb(0xBF, 0x61, 0x6A),
                },
            ),
            "dracula" => (
                "dracula",
                SimpleTokens {
                    background: rgb(0x28, 0x2A, 0x36),
                    surface: rgb(0x21, 0x22, 0x2C),
                    surface_high: rgb(0x44, 0x47, 0x5A),
                    text: rgb(0xF8, 0xF8, 0xF2),
                    muted: rgb(0xA4, 0xB1, 0xD4),
                    border: rgb(0x62, 0x72, 0xA4),
                    primary: rgb(0x8B, 0xE9, 0xFD),
                    secondary: rgb(0x50, 0xFA, 0x7B),
                    tertiary: rgb(0xBD, 0x93, 0xF9),
                    warning: rgb(0xFF, 0xB8, 0x6C),
                    error: rgb(0xFF, 0x55, 0x55),
                },
            ),
            "tokyo-night" | "tokyonight" => (
                "tokyo-night",
                SimpleTokens {
                    background: rgb(0x1A, 0x1B, 0x26),
                    surface: rgb(0x16, 0x16, 0x1E),
                    surface_high: rgb(0x29, 0x2E, 0x42),
                    text: rgb(0xC0, 0xCA, 0xF5),
                    muted: rgb(0x7A, 0xA2, 0xF7),
                    border: rgb(0x3B, 0x42, 0x61),
                    primary: rgb(0x7A, 0xA2, 0xF7),
                    secondary: rgb(0x9E, 0xCE, 0x6A),
                    tertiary: rgb(0xBB, 0x9A, 0xF7),
                    warning: rgb(0xE0, 0xAF, 0x68),
                    error: rgb(0xF7, 0x76, 0x8E),
                },
            ),
            "gruvbox" | "gruvbox-dark" => (
                "gruvbox",
                SimpleTokens {
                    background: rgb(0x28, 0x28, 0x28),
                    surface: rgb(0x1D, 0x20, 0x21),
                    surface_high: rgb(0x3C, 0x38, 0x36),
                    text: rgb(0xEB, 0xDB, 0xB2),
                    muted: rgb(0xA8, 0x99, 0x84),
                    border: rgb(0x50, 0x49, 0x45),
                    primary: rgb(0x83, 0xA5, 0x98),
                    secondary: rgb(0xB8, 0xBB, 0x26),
                    tertiary: rgb(0xD3, 0x86, 0x9B),
                    warning: rgb(0xFA, 0xBD, 0x2F),
                    error: rgb(0xFB, 0x49, 0x34),
                },
            ),
            "rose-pine" | "rosepine" => (
                "rose-pine",
                SimpleTokens {
                    background: rgb(0x19, 0x17, 0x24),
                    surface: rgb(0x1F, 0x1D, 0x2E),
                    surface_high: rgb(0x26, 0x23, 0x3A),
                    text: rgb(0xE0, 0xDE, 0xF4),
                    muted: rgb(0x90, 0x8C, 0xAA),
                    border: rgb(0x40, 0x3D, 0x52),
                    primary: rgb(0x9C, 0xCF, 0xD8),
                    secondary: rgb(0x31, 0x74, 0x8F),
                    tertiary: rgb(0xC4, 0xA7, 0xE7),
                    warning: rgb(0xF6, 0xC1, 0x77),
                    error: rgb(0xEB, 0x6F, 0x92),
                },
            ),
            "kanagawa" => (
                "kanagawa",
                SimpleTokens {
                    background: rgb(0x1F, 0x1F, 0x28),
                    surface: rgb(0x16, 0x16, 0x1D),
                    surface_high: rgb(0x2A, 0x2A, 0x37),
                    text: rgb(0xDC, 0xD7, 0xBA),
                    muted: rgb(0x9E, 0x9B, 0x93),
                    border: rgb(0x54, 0x54, 0x6D),
                    primary: rgb(0x7E, 0x9C, 0xD8),
                    secondary: rgb(0x98, 0xBB, 0x6C),
                    tertiary: rgb(0x95, 0x7F, 0xB8),
                    warning: rgb(0xE6, 0xC3, 0x84),
                    error: rgb(0xE4, 0x68, 0x76),
                },
            ),
            "everforest" => (
                "everforest",
                SimpleTokens {
                    background: rgb(0x27, 0x2E, 0x33),
                    surface: rgb(0x2E, 0x38, 0x3C),
                    surface_high: rgb(0x37, 0x41, 0x45),
                    text: rgb(0xD3, 0xC6, 0xAA),
                    muted: rgb(0x9D, 0xA9, 0xA0),
                    border: rgb(0x4F, 0x5B, 0x58),
                    primary: rgb(0x7F, 0xBB, 0xB3),
                    secondary: rgb(0xA7, 0xC0, 0x80),
                    tertiary: rgb(0xD6, 0x99, 0xB6),
                    warning: rgb(0xDB, 0xBC, 0x7F),
                    error: rgb(0xE6, 0x7E, 0x80),
                },
            ),
            "one-dark" | "onedark" => (
                "one-dark",
                SimpleTokens {
                    background: rgb(0x28, 0x2C, 0x34),
                    surface: rgb(0x21, 0x25, 0x2B),
                    surface_high: rgb(0x32, 0x38, 0x42),
                    text: rgb(0xAB, 0xB2, 0xBF),
                    muted: rgb(0x7F, 0x84, 0x8E),
                    border: rgb(0x4B, 0x52, 0x63),
                    primary: rgb(0x61, 0xAF, 0xEF),
                    secondary: rgb(0x98, 0xC3, 0x79),
                    tertiary: rgb(0xC6, 0x78, 0xDD),
                    warning: rgb(0xE5, 0xC0, 0x7B),
                    error: rgb(0xE0, 0x6C, 0x75),
                },
            ),
            _ => return None,
        };

        Some(Self::from_tokens(
            tokens,
            format!("preset: {canonical}"),
            Some(canonical.to_string()),
        ))
    }

    pub fn from_tokens(
        tokens: SimpleTokens,
        source_label: String,
        preset_id: Option<String>,
    ) -> Self {
        let surface_rgb = to_rgb_tuple(tokens.surface).unwrap_or((0x19, 0x1C, 0x22));
        let bg_rgb = to_rgb_tuple(tokens.background).unwrap_or(surface_rgb);

        let surface_dim = blend_rgb(bg_rgb, (0, 0, 0), 0.78);
        let grid = blend_rgb(
            to_rgb_tuple(tokens.border).unwrap_or((0x45, 0x4C, 0x5C)),
            surface_rgb,
            0.48,
        );

        let primary_container = blend_color(tokens.primary, surface_rgb, 0.28);
        let on_primary_container = contrasting_fg(primary_container, tokens.text);

        let secondary_container = blend_color(tokens.secondary, surface_rgb, 0.24);
        let on_secondary_container = contrasting_fg(secondary_container, tokens.text);

        let error_container = blend_color(tokens.error, surface_rgb, 0.30);
        let on_error_container = contrasting_fg(error_container, tokens.text);

        let cpu = tokens.primary;
        let cpu_fill = blend_color(cpu, surface_rgb, 0.32);

        let memory = blend_color(
            tokens.primary,
            to_rgb_tuple(tokens.tertiary).unwrap_or((0xC0, 0x84, 0xFC)),
            0.72,
        );
        let memory_fill = blend_color(memory, surface_rgb, 0.32);

        let gpu = tokens.warning;
        let gpu_fill = blend_color(gpu, surface_rgb, 0.32);

        let disk = tokens.secondary;
        let disk_fill = blend_color(disk, surface_rgb, 0.32);

        let network_tx = tokens.tertiary;
        let network_rx = blend_color(
            tokens.error,
            to_rgb_tuple(tokens.tertiary).unwrap_or((0xC0, 0x84, 0xFC)),
            0.45,
        );
        let network_fill = blend_color(network_tx, surface_rgb, 0.30);

        Self {
            source_label,
            preset_id,
            background: tokens.background,
            surface: tokens.surface,
            surface_dim,
            surface_high: tokens.surface_high,
            text: tokens.text,
            muted: tokens.muted,
            border: tokens.border,
            grid,
            primary: tokens.primary,
            primary_container,
            on_primary_container,
            secondary: tokens.secondary,
            secondary_container,
            on_secondary_container,
            tertiary: tokens.tertiary,
            warning: tokens.warning,
            error: tokens.error,
            error_container,
            on_error_container,
            cpu,
            cpu_fill,
            memory,
            memory_fill,
            gpu,
            gpu_fill,
            disk,
            disk_fill,
            network_tx,
            network_rx,
            network_fill,
        }
    }

    pub fn with_transparent(mut self, transparent: bool) -> Self {
        if transparent {
            self.background = Color::Reset;
            self.surface_dim = Color::Reset;
        }
        self
    }

    pub fn resolve_default_path() -> Option<PathBuf> {
        let dir = Config::config_dir()?;
        let path = dir.join("theme.toml");
        path.is_file().then_some(path)
    }

    pub fn default_init_path() -> Option<PathBuf> {
        Config::config_dir().map(|d| d.join("theme.toml"))
    }

    /// Resolve a theme from:
    /// 1) Preset name (e.g. "catppuccin-mocha", "nord", "dracula")
    /// 2) Explicit TOML file path (supports ~/ expansion)
    /// 3) Default user theme file (`~/.config/monitoringtui/theme.toml`)
    /// 4) Built-in `default` preset
    pub fn resolve(spec: Option<&str>, transparent_bg: bool) -> (Self, Option<String>) {
        if let Some(raw) = spec {
            let trimmed = raw.trim();
            if !trimmed.is_empty() {
                if let Some(preset) = Self::from_preset(trimmed) {
                    return (preset.with_transparent(transparent_bg), None);
                }
                let expanded = expand_tilde(trimmed);
                return match Self::load_from_path(&expanded) {
                    Ok(t) => (t.with_transparent(transparent_bg), None),
                    Err(err) => (
                        Self::default_dark().with_transparent(transparent_bg),
                        Some(format!("Theme error ({}): {err}", expanded.display())),
                    ),
                };
            }
        }

        if let Some(path) = Self::resolve_default_path() {
            return match Self::load_from_path(&path) {
                Ok(t) => (t.with_transparent(transparent_bg), None),
                Err(err) => (
                    Self::default_dark().with_transparent(transparent_bg),
                    Some(format!("Theme error ({}): {err}", path.display())),
                ),
            };
        }

        (Self::default_dark().with_transparent(transparent_bg), None)
    }

    pub fn load_from_path(path: &Path) -> Result<Self, String> {
        let content = fs::read_to_string(path)
            .map_err(|e| format!("unable to read '{}': {e}", path.display()))?;
        let tokens = parse_toml_tokens(&content)?;
        Ok(Self::from_tokens(
            tokens,
            path.display().to_string(),
            None,
        ))
    }

    pub fn default_toml_template() -> &'static str {
        DEFAULT_TOML_TEMPLATE
    }
}

pub fn expand_tilde(raw: &str) -> PathBuf {
    if let Some(rest) = raw.strip_prefix("~/")
        && let Ok(home) = env::var("HOME")
    {
        return PathBuf::from(home).join(rest);
    }
    PathBuf::from(raw)
}

const fn rgb(r: u8, g: u8, b: u8) -> Color {
    Color::Rgb(r, g, b)
}

fn to_rgb_tuple(c: Color) -> Option<(u8, u8, u8)> {
    match c {
        Color::Rgb(r, g, b) => Some((r, g, b)),
        _ => None,
    }
}

fn blend_rgb(a: (u8, u8, u8), b: (u8, u8, u8), a_weight: f32) -> Color {
    let w = a_weight.clamp(0.0, 1.0);
    let inv = 1.0 - w;
    Color::Rgb(
        (a.0 as f32 * w + b.0 as f32 * inv).round() as u8,
        (a.1 as f32 * w + b.1 as f32 * inv).round() as u8,
        (a.2 as f32 * w + b.2 as f32 * inv).round() as u8,
    )
}

fn blend_color(fg: Color, bg: (u8, u8, u8), fg_weight: f32) -> Color {
    match fg {
        Color::Rgb(r, g, b) => blend_rgb((r, g, b), bg, fg_weight),
        _ => Color::Rgb(bg.0, bg.1, bg.2),
    }
}

fn contrasting_fg(bg: Color, fallback: Color) -> Color {
    let Some((r, g, b)) = to_rgb_tuple(bg) else {
        return fallback;
    };
    let luma = 0.2126 * (r as f32) + 0.7152 * (g as f32) + 0.0722 * (b as f32);
    if luma > 155.0 {
        rgb(0x11, 0x13, 0x18)
    } else {
        rgb(0xEE, 0xF2, 0xFA)
    }
}

pub fn parse_color_value(raw: &str) -> Result<Color, String> {
    let val = raw.trim();
    if val.eq_ignore_ascii_case("reset") || val.eq_ignore_ascii_case("transparent") {
        return Ok(Color::Reset);
    }

    let hex = val
        .strip_prefix('#')
        .ok_or_else(|| format!("invalid color '{val}', expected #RRGGBB or 'reset'"))?;
    if hex.len() != 6 {
        return Err(format!(
            "invalid hex color '{val}', expected 6 hex digits (#RRGGBB)"
        ));
    }

    let r = u8::from_str_radix(&hex[0..2], 16)
        .map_err(|_| format!("invalid red channel in '{val}'"))?;
    let g = u8::from_str_radix(&hex[2..4], 16)
        .map_err(|_| format!("invalid green channel in '{val}'"))?;
    let b = u8::from_str_radix(&hex[4..6], 16)
        .map_err(|_| format!("invalid blue channel in '{val}'"))?;

    Ok(Color::Rgb(r, g, b))
}

fn normalize_key(key: &str) -> String {
    let mut out = String::with_capacity(key.len() + 4);
    for (idx, ch) in key.chars().enumerate() {
        if ch == '-' {
            out.push('_');
        } else if ch.is_ascii_uppercase() {
            if idx > 0 && !out.ends_with('_') {
                out.push('_');
            }
            out.push(ch.to_ascii_lowercase());
        } else {
            out.push(ch.to_ascii_lowercase());
        }
    }
    out
}

fn apply_token_map(map: &HashMap<String, String>) -> Result<SimpleTokens, String> {
    let mut t = SimpleTokens::default();
    for (key, raw_val) in map {
        let color = parse_color_value(raw_val)?;
        match key.as_str() {
            "background" | "bg" => t.background = color,
            "surface" | "surface_container" | "surface_container_low" => t.surface = color,
            "surface_high" | "surface_container_high" | "surface_container_highest" => {
                t.surface_high = color
            }
            "text" | "on_surface" | "foreground" | "fg" => t.text = color,
            "muted" | "on_surface_variant" | "subtext" => t.muted = color,
            "border" | "outline" | "outline_variant" => t.border = color,
            "primary" => t.primary = color,
            "secondary" => t.secondary = color,
            "tertiary" => t.tertiary = color,
            "warning" => t.warning = color,
            "error" => t.error = color,
            _ => {}
        }
    }
    Ok(t)
}

fn parse_toml_tokens(input: &str) -> Result<SimpleTokens, String> {
    let mut map = HashMap::new();
    for (line_idx, raw_line) in input.lines().enumerate() {
        let stripped = strip_toml_comment(raw_line).trim();
        if stripped.is_empty() || (stripped.starts_with('[') && stripped.ends_with(']')) {
            continue;
        }
        let Some((lhs, rhs)) = stripped.split_once('=') else {
            return Err(format!("TOML syntax error at line {}", line_idx + 1));
        };
        let key = normalize_key(lhs.trim());
        let val = parse_toml_string(rhs.trim())
            .ok_or_else(|| format!("expected quoted string at line {}", line_idx + 1))?;
        map.insert(key, val);
    }
    apply_token_map(&map)
}

fn strip_toml_comment(line: &str) -> &str {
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

fn parse_toml_string(raw: &str) -> Option<String> {
    let double = raw.starts_with('"') && raw.ends_with('"');
    let single = raw.starts_with('\'') && raw.ends_with('\'');
    if raw.len() >= 2 && (double || single) {
        Some(raw[1..raw.len() - 1].to_string())
    } else {
        None
    }
}

const DEFAULT_TOML_TEMPLATE: &str = r##"# monitoringtui Material You Theme (Single-Source TOML, 11 Tokens)
# Place at ~/.config/monitoringtui/theme.toml
# Press 'R' inside the TUI to reload changes, or press 'c' to switch presets live.
# Tip: Use "transparent" or "reset" for background to inherit terminal transparency.

background = "#111318"
surface = "#191C22"
surface_high = "#282A31"
text = "#E2E2E9"
muted = "#9AA2B1"
border = "#454C5C"
primary = "#4EA1F3"
secondary = "#34D399"
tertiary = "#C084FC"
warning = "#FBBF24"
error = "#F87171"
"##;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_simple_toml_and_reset() {
        let toml = r##"
            background = "transparent"
            surface = "#181825"
            primary = "#89B4FA"
            text = "#CDD6F4"
        "##;
        let tokens = parse_toml_tokens(toml).expect("valid toml");
        assert_eq!(tokens.background, Color::Reset);
        assert_eq!(tokens.surface, Color::Rgb(0x18, 0x18, 0x25));
        assert_eq!(tokens.primary, Color::Rgb(0x89, 0xB4, 0xFA));
        assert_eq!(tokens.text, Color::Rgb(0xCD, 0xD6, 0xF4));
    }

    #[test]
    fn parse_toml_with_md3_aliases_and_sections() {
        let toml = r##"
            [colors]
            background = "#101418"
            on_surface_variant = "#C2C7CF"
            primary = "#9ECAFF"
            outline = "#8C9199"
        "##;
        let tokens = parse_toml_tokens(toml).expect("valid toml with aliases");
        assert_eq!(tokens.background, Color::Rgb(0x10, 0x14, 0x18));
        assert_eq!(tokens.muted, Color::Rgb(0xC2, 0xC7, 0xCF));
        assert_eq!(tokens.primary, Color::Rgb(0x9E, 0xCA, 0xFF));
        assert_eq!(tokens.border, Color::Rgb(0x8C, 0x91, 0x99));
    }

    #[test]
    fn all_presets_load_and_transparent_works() {
        for name in Theme::preset_names() {
            let t = Theme::from_preset(name).expect("preset exists");
            assert_eq!(t.preset_id.as_deref(), Some(*name));
        }
        let nord = Theme::from_preset("nord").unwrap().with_transparent(true);
        assert_eq!(nord.background, Color::Reset);
    }

    #[test]
    fn invalid_hex_returns_error() {
        let err = parse_toml_tokens(r##"primary = "#12345Z""##).unwrap_err();
        assert!(err.contains("invalid"));
    }
}

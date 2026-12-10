use ratatui::buffer::Buffer;
use ratatui::layout::Rect;
use ratatui::style::{Color, Style};
use ratatui::widgets::Widget;

const BRAILLE_BITS: [[u8; 4]; 2] = [
    [0x01, 0x02, 0x04, 0x40],
    [0x08, 0x10, 0x20, 0x80],
];

/// Mission Center inspired Braille area chart supporting gridlines, shaded area fill,
/// dual-series overlays (Network Send/Recv, Disk Read/Write), and compact sidebar thumbnails.
pub struct BrailleAreaChart<'a> {
    pub title: Option<&'a str>,
    pub max_label: Option<&'a str>,
    pub primary: &'a [f64],
    pub secondary: Option<&'a [f64]>,
    pub max_y: f64,
    pub stroke_color: Color,
    pub fill_color: Color,
    pub secondary_color: Color,
    pub grid_color: Color,
    pub surface_color: Color,
    pub label_color: Color,
    pub compact: bool,
    pub show_grid: bool,
    pub total_slots: usize,
}

impl<'a> BrailleAreaChart<'a> {
    pub fn new(primary: &'a [f64], stroke_color: Color, fill_color: Color) -> Self {
        Self {
            title: None,
            max_label: None,
            primary,
            secondary: None,
            max_y: 100.0,
            stroke_color,
            fill_color,
            secondary_color: stroke_color,
            grid_color: Color::DarkGray,
            surface_color: Color::Reset,
            label_color: Color::Gray,
            compact: false,
            show_grid: true,
            total_slots: 60,
        }
    }

    pub fn title(mut self, title: &'a str) -> Self {
        self.title = Some(title);
        self
    }

    pub fn max_label(mut self, label: &'a str) -> Self {
        self.max_label = Some(label);
        self
    }

    pub fn secondary(mut self, data: &'a [f64], color: Color) -> Self {
        self.secondary = Some(data);
        self.secondary_color = color;
        self
    }

    pub fn max_y(mut self, max_y: f64) -> Self {
        self.max_y = if max_y <= 0.0 { 1.0 } else { max_y };
        self
    }

    pub fn colors(mut self, grid: Color, surface: Color, label: Color) -> Self {
        self.grid_color = grid;
        self.surface_color = surface;
        self.label_color = label;
        self
    }

    pub fn compact(mut self, compact: bool) -> Self {
        self.compact = compact;
        self
    }

    pub fn show_grid(mut self, show_grid: bool) -> Self {
        self.show_grid = show_grid;
        self
    }
}

impl Widget for BrailleAreaChart<'_> {
    fn render(self, area: Rect, buf: &mut Buffer) {
        let min_h = if self.compact { 1 } else { 2 };
        if area.width < 2 || area.height < min_h {
            return;
        }

        // Fill background
        for y in area.y..area.y + area.height {
            for x in area.x..area.x + area.width {
                if let Some(cell) = buf.cell_mut((x, y)) {
                    cell.set_bg(self.surface_color);
                }
            }
        }

        let mut plot = area;
        if !self.compact && (self.title.is_some() || self.max_label.is_some()) && area.height >= 3 {
            if let Some(title) = self.title {
                buf.set_stringn(
                    area.x,
                    area.y,
                    title,
                    area.width as usize,
                    Style::default().fg(self.label_color).bg(self.surface_color),
                );
            }
            if let Some(max_lbl) = self.max_label {
                let lbl_len = max_lbl.chars().count() as u16;
                if area.width > lbl_len {
                    buf.set_stringn(
                        area.x + area.width - lbl_len,
                        area.y,
                        max_lbl,
                        lbl_len as usize,
                        Style::default().fg(self.label_color).bg(self.surface_color),
                    );
                }
            }
            plot = Rect {
                x: area.x,
                y: area.y + 1,
                width: area.width,
                height: area.height - 1,
            };
        }

        if plot.width < 2 || plot.height < 1 {
            return;
        }

        // Draw subtle background grid when enabled and not compact
        if !self.compact && self.show_grid {
            let v_step = (plot.width / 10).max(5);
            let h_step = (plot.height / 5).max(3);
            for dy in 0..plot.height {
                let is_h = dy > 0 && dy < plot.height - 1 && dy % h_step == 0;
                for dx in 0..plot.width {
                    let is_v = dx > 0 && dx < plot.width - 1 && dx % v_step == 0;
                    let ch = match (is_h, is_v) {
                        (true, true) => Some('┼'),
                        (true, false) => Some('─'),
                        (false, true) => Some('│'),
                        (false, false) => None,
                    };
                    if let Some(c) = ch
                        && let Some(cell) = buf.cell_mut((plot.x + dx, plot.y + dy))
                    {
                        cell.set_char(c);
                        cell.set_fg(self.grid_color);
                    }
                }
            }

            // Crisp bottom baseline
            let bottom_y = plot.y + plot.height - 1;
            for dx in 0..plot.width {
                if let Some(cell) = buf.cell_mut((plot.x + dx, bottom_y)) {
                    cell.set_char('─');
                    cell.set_fg(self.grid_color);
                }
            }
        }

        let sub_w = (plot.width as usize) * 2;
        let sub_h = (plot.height as usize) * 4;
        let max_sub_y = sub_h.saturating_sub(1);

        let primary_heights = sample_to_subcols(self.primary, sub_w, self.total_slots, self.max_y, max_sub_y);
        let secondary_heights = self
            .secondary
            .map(|s| sample_to_subcols(s, sub_w, self.total_slots, self.max_y, max_sub_y));

        // Render cell by cell
        for cell_x in 0..plot.width as usize {
            let sx0 = cell_x * 2;
            let sx1 = sx0 + 1;

            let p0 = primary_heights[sx0];
            let p1 = primary_heights[sx1];

            let s0 = secondary_heights.as_ref().map(|h| h[sx0]);
            let s1 = secondary_heights.as_ref().map(|h| h[sx1]);

            for cell_y in 0..plot.height as usize {
                let top_sub_y = cell_y * 4;
                let bot_sub_y = top_sub_y + 3;

                let mut stroke_mask = 0u8;
                let mut fill_mask = 0u8;
                let mut sec_mask = 0u8;

                for (col_idx, &h_val) in [(0usize, &p0), (1usize, &p1)] {
                    if let Some(curve_y) = h_val {
                        let neighbor_y = if col_idx == 0 {
                            p1.unwrap_or(curve_y)
                        } else {
                            p0.unwrap_or(curve_y)
                        };
                        let line_min = curve_y.min(neighbor_y);
                        let line_max = curve_y.max(neighbor_y);

                        for (row_idx, &bit) in BRAILLE_BITS[col_idx].iter().enumerate() {
                            let sy = top_sub_y + row_idx;
                            if sy >= line_min && sy <= line_max && (sy == curve_y || (line_max - line_min <= 4 && sy >= line_min && sy <= line_max)) {
                                stroke_mask |= bit;
                            } else if sy > curve_y {
                                // Subtle dithered fill pattern below curve
                                if (sx0 + col_idx + sy) % 2 == 0 || sy == max_sub_y {
                                    fill_mask |= bit;
                                }
                            }
                        }
                    }
                }

                if let (Some(sh0), Some(sh1)) = (s0, s1) {
                    for (col_idx, &h_val) in [(0usize, &sh0), (1usize, &sh1)] {
                        if let Some(curve_y) = h_val {
                            let neighbor_y = if col_idx == 0 {
                                sh1.unwrap_or(curve_y)
                            } else {
                                sh0.unwrap_or(curve_y)
                            };
                            let line_min = curve_y.min(neighbor_y);
                            let line_max = curve_y.max(neighbor_y);
                            for (row_idx, &bit) in BRAILLE_BITS[col_idx].iter().enumerate() {
                                let sy = top_sub_y + row_idx;
                                if sy >= line_min && sy <= line_max && (sy == curve_y || line_max - line_min <= 3) {
                                    sec_mask |= bit;
                                }
                            }
                        }
                    }
                }

                let px = plot.x + cell_x as u16;
                let py = plot.y + cell_y as u16;
                let _ = bot_sub_y;

                if let Some(cell) = buf.cell_mut((px, py)) {
                    if sec_mask != 0 && stroke_mask == 0 {
                        let ch = char::from_u32(0x2800 + sec_mask as u32).unwrap_or(' ');
                        cell.set_char(ch);
                        cell.set_fg(self.secondary_color);
                    } else if stroke_mask != 0 {
                        let combined = stroke_mask | fill_mask | sec_mask;
                        let ch = char::from_u32(0x2800 + combined as u32).unwrap_or(' ');
                        cell.set_char(ch);
                        cell.set_fg(self.stroke_color);
                    } else if fill_mask != 0 {
                        let ch = char::from_u32(0x2800 + fill_mask as u32).unwrap_or(' ');
                        cell.set_char(ch);
                        cell.set_fg(self.fill_color);
                    }
                }
            }
        }
    }
}

/// Map `data` (up to `total_slots`, right-aligned to the newest sample on the right)
/// into `sub_w` sub-columns with `Some(sub_y)` where `0` is top and `max_sub_y` is bottom.
fn sample_to_subcols(
    data: &[f64],
    sub_w: usize,
    total_slots: usize,
    max_y: f64,
    max_sub_y: usize,
) -> Vec<Option<usize>> {
    let mut out = vec![None; sub_w];
    if data.is_empty() || sub_w == 0 {
        return out;
    }

    let slots = total_slots.max(data.len()).max(2);
    let len = data.len();
    let missing = slots.saturating_sub(len);

    for (sx, slot) in out.iter_mut().enumerate().take(sub_w) {
        // Position in [0.0, slots - 1]
        let pos = if sub_w > 1 {
            (sx as f64 / (sub_w - 1) as f64) * (slots - 1) as f64
        } else {
            (slots - 1) as f64
        };

        if pos < missing as f64 {
            // Left empty area before history starts
            *slot = Some(max_sub_y);
            continue;
        }

        let local = (pos - missing as f64).clamp(0.0, (len - 1) as f64);
        let i0 = local.floor() as usize;
        let i1 = (i0 + 1).min(len - 1);
        let frac = local - i0 as f64;
        let val = data[i0] * (1.0 - frac) + data[i1] * frac;
        let norm = (val / max_y).clamp(0.0, 1.0);
        let y_from_top = max_sub_y - (norm * max_sub_y as f64).round() as usize;
        *slot = Some(y_from_top.min(max_sub_y));
    }

    out
}

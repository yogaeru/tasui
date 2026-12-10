use ratatui::buffer::Buffer;
use ratatui::layout::Rect;
use ratatui::style::{Color, Style};
use ratatui::widgets::Widget;

use crate::ui::format::format_bytes_compact;

pub struct MemoryCompositionBar {
    pub total_bytes: u64,
    pub in_use_bytes: u64,
    pub buffers_bytes: u64,
    pub cached_bytes: u64,
    pub in_use_color: Color,
    pub buffers_color: Color,
    pub cached_color: Color,
    pub free_color: Color,
    pub text_color: Color,
    pub muted_color: Color,
    pub bg_color: Color,
}

impl Widget for MemoryCompositionBar {
    fn render(self, area: Rect, buf: &mut Buffer) {
        if area.width < 10 || area.height < 2 {
            return;
        }

        let total = self.total_bytes.max(1) as f64;
        let w = area.width as usize;

        let in_use_w = ((self.in_use_bytes as f64 / total) * w as f64).round() as usize;
        let buf_w = ((self.buffers_bytes as f64 / total) * w as f64).round() as usize;
        let cache_w = ((self.cached_bytes as f64 / total) * w as f64).round() as usize;

        let bar_y = area.y;
        for dx in 0..w {
            let color = if dx < in_use_w {
                self.in_use_color
            } else if dx < in_use_w + buf_w {
                self.buffers_color
            } else if dx < in_use_w + buf_w + cache_w {
                self.cached_color
            } else {
                self.free_color
            };
            if let Some(cell) = buf.cell_mut((area.x + dx as u16, bar_y)) {
                cell.set_char('█');
                cell.set_fg(color);
                cell.set_bg(self.bg_color);
            }
        }

        // Legend row below bar
        if area.height >= 2 {
            let avail = self
                .total_bytes
                .saturating_sub(self.in_use_bytes)
                .saturating_sub(self.buffers_bytes)
                .saturating_sub(self.cached_bytes);
            let mut x = area.x;
            let y = area.y + 1;
            let items = [
                ("■ In Use ", self.in_use_color, format_bytes_compact(self.in_use_bytes)),
                ("■ Buffers ", self.buffers_color, format_bytes_compact(self.buffers_bytes)),
                ("■ Cached ", self.cached_color, format_bytes_compact(self.cached_bytes)),
                ("■ Free ", self.free_color, format_bytes_compact(avail)),
            ];
            for (label, color, val) in items {
                let seg = format!("{label}{val}  ");
                let seg_w = seg.chars().count() as u16;
                if x + seg_w > area.x + area.width {
                    break;
                }
                buf.set_string(x, y, "■ ", Style::default().fg(color).bg(self.bg_color));
                let rest = &seg["■ ".len()..];
                buf.set_string(
                    x + 2,
                    y,
                    rest,
                    Style::default().fg(self.muted_color).bg(self.bg_color),
                );
                let _ = self.text_color;
                x += seg_w;
            }
        }
    }
}

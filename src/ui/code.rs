use ratatui::buffer::Buffer;
use ratatui::layout::Rect;
use ratatui::style::Color;

use super::put;
use super::text::{Row, MORE};
use crate::theme::Theme;

pub fn draw(buf: &mut Buffer, at: Rect, row: &Row, t: &Theme, bg: Color) {
    if at.width == 0 {
        return;
    }
    let room = usize::from(at.width);
    for run in &row.runs {
        if run.column + run.width > room {
            break;
        }
        let x = at.x.saturating_add(run.column as u16);
        let style = t.syntax_style(run.kind).bg(bg);
        put(buf, x, at.y, &run.text, style, run.width as u16);
    }
    if row.more_after {
        let x = at.x.saturating_add(at.width - 1);
        put(buf, x, at.y, MORE, style_of_more(t, bg), 1);
    }
}

pub fn more_before(buf: &mut Buffer, x: u16, y: u16, t: &Theme, bg: Color) {
    put(buf, x, y, MORE, style_of_more(t, bg), 1);
}

fn style_of_more(t: &Theme, bg: Color) -> ratatui::style::Style {
    ratatui::style::Style::default().fg(t.muted).bg(bg)
}

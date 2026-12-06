use ratatui::buffer::Buffer;
use ratatui::layout::Rect;
use ratatui::style::Color;

use super::put;
use crate::syntax::{Kind, Span};
use crate::theme::Theme;
use crate::util;

pub fn draw(buf: &mut Buffer, at: Rect, shown: &str, spans: &[Span], t: &Theme, bg: Color) {
    if at.width == 0 {
        return;
    }
    let plain = t.syntax_style(Kind::Plain).bg(bg);
    put(buf, at.x, at.y, shown, plain, at.width);
    let room = usize::from(at.width);
    let mut column = 0;
    let mut done = 0;
    for span in spans {
        let (Some(gap), Some(token)) = (shown.get(done..span.start), shown.get(span.range()))
        else {
            return;
        };
        column += util::width(gap);
        if column >= room {
            return;
        }
        let token_width = util::width(token);
        let style = t.syntax_style(span.kind);
        for x in column..(column + token_width).min(room) {
            let x = at.x.saturating_add(x as u16);
            if let Some(cell) = buf.cell_mut((x, at.y)) {
                cell.set_style(style);
            }
        }
        column += token_width;
        done = span.end;
    }
}

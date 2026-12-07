use crate::files::{lines_of, Body, Measures, Preview, Seen, SIDEWAYS_STEP};
use crate::scroll::At;
use crate::syntax::Span;
use crate::ui::text::{self, Row};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Window {
    pub top: usize,
    pub top_row: usize,
    pub height: usize,
    pub from: usize,
    pub room: usize,
    pub wraps: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ScreenRow {
    pub line: usize,
    pub first: bool,
    pub row: Row,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Screen {
    pub rows: Vec<ScreenRow>,
    pub reached_the_end: bool,
    pub longest: usize,
}

impl Screen {
    pub fn last_line(&self) -> Option<usize> {
        self.rows.last().map(|row| row.line)
    }
}

#[derive(Debug)]
pub struct Reading {
    text: Preview,
    measures: Measures,
    pub first: usize,
    pub top: usize,
    pub row: usize,
    pub columns: usize,
    pub seen: Seen,
}

impl Reading {
    pub fn new(name: &str, lines: Vec<String>, colours: Vec<Vec<Span>>, first: usize) -> Reading {
        let size = lines.iter().map(|line| line.len() as u64 + 1).sum();
        let top = first.min(lines.len().saturating_sub(1));
        Reading {
            text: Preview {
                path: name.to_string(),
                size,
                modified: None,
                truncated: false,
                body: Body::Text(lines),
                colours,
                counted: None,
            },
            measures: Measures::default(),
            first,
            top,
            row: 0,
            columns: 0,
            seen: Seen::default(),
        }
    }

    pub fn lines(&self) -> usize {
        self.text.lines()
    }

    pub fn fit(&mut self, room: usize, wraps: bool) {
        self.top = self.top.min(self.lines().saturating_sub(1));
        self.row = match wraps {
            true => self
                .row
                .min(self.measures.rows(&self.text, self.top, room) - 1),
            false => 0,
        };
    }

    pub fn rows_of(&mut self, line: usize, room: usize) -> usize {
        self.measures.rows(&self.text, line, room)
    }

    pub fn screen(&mut self, at: Window) -> Screen {
        match at.wraps {
            true => self.wrapped_screen(at),
            false => self.cut_screen(at),
        }
    }

    fn cut_screen(&mut self, at: Window) -> Screen {
        let end = at.top.saturating_add(at.height).min(self.lines());
        let mut rows = Vec::new();
        let mut longest = 0;
        for line in at.top..end {
            let shown = self.text.shown_line(line).unwrap_or_default();
            longest = longest.max(self.measures.columns(&self.text, line, at.room));
            rows.push(ScreenRow {
                line,
                first: true,
                row: text::cut(&shown, self.text.colours_of_line(line), at.from, at.room),
            });
        }
        Screen {
            rows,
            reached_the_end: end >= self.lines(),
            longest,
        }
    }

    fn wrapped_screen(&mut self, at: Window) -> Screen {
        let mut rows = Vec::new();
        for line in at.top..self.lines() {
            let shown = self.text.shown_line(line).unwrap_or_default();
            let ranges = self.measures.wraps(&self.text, line, at.room);
            let skip = match line == at.top {
                true => at.top_row.min(ranges.len().saturating_sub(1)),
                false => 0,
            };
            for (k, range) in ranges.iter().cloned().enumerate().skip(skip) {
                if rows.len() == at.height {
                    return Screen {
                        rows,
                        reached_the_end: false,
                        longest: 0,
                    };
                }
                rows.push(ScreenRow {
                    line,
                    first: k == 0,
                    row: text::piece(&shown, self.text.colours_of_line(line), range, at.room),
                });
            }
        }
        Screen {
            rows,
            reached_the_end: true,
            longest: 0,
        }
    }

    pub fn scroll_by(&mut self, delta: i32, wraps: bool) {
        if wraps && self.seen.room > 0 {
            self.rows_by(delta);
            return;
        }
        let last = self.lines().saturating_sub(1) as i64;
        self.top = (self.top as i64 + i64::from(delta)).clamp(0, last) as usize;
        self.row = 0;
    }

    fn rows_by(&mut self, delta: i32) {
        let lines = self.lines();
        if lines == 0 {
            return;
        }
        let room = self.seen.room;
        let mut line = self.top.min(lines - 1);
        let mut rows_here = self.measures.rows(&self.text, line, room);
        let mut row = self.row.min(rows_here - 1);
        for _ in 0..delta.unsigned_abs() {
            if delta > 0 && row + 1 < rows_here {
                row += 1;
            } else if delta > 0 && line + 1 < lines {
                line += 1;
                row = 0;
                rows_here = self.measures.rows(&self.text, line, room);
            } else if delta < 0 && row > 0 {
                row -= 1;
            } else if delta < 0 && line > 0 {
                line -= 1;
                rows_here = self.measures.rows(&self.text, line, room);
                row = rows_here - 1;
            } else {
                break;
            }
        }
        self.top = line;
        self.row = row;
    }

    pub fn to_top(&mut self) {
        self.top = 0;
        self.row = 0;
    }

    pub fn to_end(&mut self, wraps: bool) {
        let seen = self.seen;
        let mut lines = lines_of(&self.text, &mut self.measures, seen.room, wraps);
        let end = match seen.rows {
            0 => lines.within(At::END),
            rows => lines.settle(At::END, rows),
        };
        self.top = end.line;
        self.row = end.row;
    }

    fn furthest_column(&self) -> usize {
        self.seen.longest.saturating_sub(self.seen.room)
    }

    pub fn right(&mut self) {
        let furthest = self.furthest_column().max(self.columns);
        self.columns = (self.columns + SIDEWAYS_STEP).min(furthest);
    }

    pub fn left(&mut self) {
        self.columns = self.columns.saturating_sub(SIDEWAYS_STEP);
    }

    pub fn first_column(&mut self) {
        self.columns = 0;
    }

    pub fn last_column(&mut self) {
        self.columns = self.furthest_column();
    }

    pub fn wrap_changed(&mut self) {
        self.row = 0;
        self.columns = 0;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn reading(lines: &[&str], first: usize) -> Reading {
        let lines: Vec<String> = lines.iter().map(|line| line.to_string()).collect();
        Reading::new("notes.md", lines, Vec::new(), first)
    }

    fn shown(screen: &Screen) -> Vec<(usize, bool, String)> {
        screen
            .rows
            .iter()
            .map(|row| (row.line, row.first, row.row.plain()))
            .collect()
    }

    fn window(top: usize, height: usize, room: usize, wraps: bool) -> Window {
        Window {
            top,
            top_row: 0,
            height,
            from: 0,
            room,
            wraps,
        }
    }

    #[test]
    fn it_opens_on_the_first_line_it_was_told_and_never_past_the_end() {
        assert_eq!(reading(&["---", "a: b", "---", "text"], 3).top, 3);
        assert_eq!(reading(&["one"], 9).top, 0);
        assert_eq!(reading(&[], 0).top, 0);
    }

    #[test]
    fn wrapped_rows_keep_the_number_on_the_first_row_of_each_line() {
        let mut r = reading(&["the quick brown fox", "jumps"], 0);
        let screen = r.screen(window(0, 10, 10, true));
        assert_eq!(
            shown(&screen),
            [
                (0, true, "the quick".to_string()),
                (0, false, "brown fox".to_string()),
                (1, true, "jumps".to_string())
            ]
        );
        assert!(screen.reached_the_end);
        let cut = r.screen(window(0, 1, 10, true));
        assert_eq!(cut.rows.len(), 1);
        assert!(!cut.reached_the_end);
    }

    #[test]
    fn unwrapped_lines_are_cut_and_measured_for_scrolling_sideways() {
        let mut r = reading(&["0123456789abcdef", "xy"], 0);
        let screen = r.screen(window(0, 5, 8, false));
        assert_eq!(screen.rows[0].row.plain(), "0123456");
        assert!(screen.rows[0].row.more_after);
        assert_eq!(screen.longest, 16);
        r.seen = Seen {
            room: 8,
            rows: 5,
            longest: screen.longest,
        };
        r.right();
        assert_eq!(r.columns, 8, "never past the end of the longest line");
        r.left();
        assert_eq!(r.columns, 0);
        r.last_column();
        assert_eq!(r.columns, 8);
        r.first_column();
        assert_eq!(r.columns, 0);
    }

    #[test]
    fn scrolling_moves_by_rows_while_wrapping_and_by_lines_otherwise() {
        let mut r = reading(&["aa bb cc", "dd", "ee"], 0);
        r.seen = Seen {
            room: 2,
            rows: 2,
            longest: 0,
        };
        r.scroll_by(1, true);
        assert_eq!((r.top, r.row), (0, 1));
        r.scroll_by(2, true);
        assert_eq!((r.top, r.row), (1, 0));
        r.scroll_by(-1, true);
        assert_eq!((r.top, r.row), (0, 2));
        r.scroll_by(30, false);
        assert_eq!((r.top, r.row), (2, 0));
        r.scroll_by(-30, false);
        assert_eq!((r.top, r.row), (0, 0));
        r.to_end(true);
        assert_eq!((r.top, r.row), (1, 0), "the last row at the bottom");
        r.seen.rows = 1;
        r.to_end(true);
        assert_eq!((r.top, r.row), (2, 0));
        r.seen.rows = 2;
        r.to_end(false);
        assert_eq!((r.top, r.row), (1, 0));
        r.to_top();
        assert_eq!((r.top, r.row), (0, 0));
    }

    #[test]
    fn nothing_to_read_scrolls_nowhere() {
        let mut r = reading(&[], 0);
        r.seen = Seen {
            room: 10,
            rows: 5,
            longest: 0,
        };
        r.scroll_by(5, true);
        r.scroll_by(5, false);
        r.to_end(true);
        r.fit(10, true);
        assert_eq!((r.top, r.row), (0, 0));
        assert!(r.screen(window(0, 5, 10, true)).rows.is_empty());
        assert!(r.screen(window(0, 5, 10, false)).rows.is_empty());
    }
}

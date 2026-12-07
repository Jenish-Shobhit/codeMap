#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct At {
    pub line: usize,
    pub row: usize,
}

impl At {
    pub const START: At = At { line: 0, row: 0 };
    pub const END: At = At {
        line: usize::MAX,
        row: usize::MAX,
    };

    pub fn line(line: usize) -> At {
        At { line, row: 0 }
    }
}

const REMEMBERED: usize = 8;

pub struct Lines<F> {
    count: usize,
    height: F,
    known: [Option<(usize, usize)>; REMEMBERED],
    next: usize,
}

impl<F: FnMut(usize) -> usize> Lines<F> {
    pub fn new(count: usize, height: F) -> Lines<F> {
        Lines {
            count,
            height,
            known: [None; REMEMBERED],
            next: 0,
        }
    }

    pub fn rows(&mut self, line: usize) -> usize {
        let known = self.known.iter().flatten().find(|(at, _)| *at == line);
        if let Some(&(_, rows)) = known {
            return rows;
        }
        let rows = (self.height)(line).max(1);
        self.known[self.next] = Some((line, rows));
        self.next = (self.next + 1) % REMEMBERED;
        rows
    }

    pub fn last_row(&mut self) -> At {
        let Some(last) = self.count.checked_sub(1) else {
            return At::START;
        };
        At {
            line: last,
            row: self.rows(last) - 1,
        }
    }

    pub fn within(&mut self, at: At) -> At {
        if at.line >= self.count {
            return self.last_row();
        }
        let rows = self.rows(at.line);
        At {
            line: at.line,
            row: at.row.min(rows - 1),
        }
    }

    pub fn moved(&mut self, from: At, by: i64) -> At {
        match by {
            i64::MIN => return At::START,
            i64::MAX => return self.last_row(),
            _ => {}
        }
        if self.count == 0 {
            return At::START;
        }
        let At { mut line, mut row } = self.within(from);
        let mut rows = self.rows(line);
        let mut left = by.unsigned_abs();
        while left > 0 {
            if by > 0 {
                let below = (rows - 1 - row) as u64;
                if left <= below {
                    row += left as usize;
                    break;
                }
                if line + 1 >= self.count {
                    row = rows - 1;
                    break;
                }
                left -= below + 1;
                line += 1;
                rows = self.rows(line);
                row = 0;
            } else {
                if left <= row as u64 {
                    row -= left as usize;
                    break;
                }
                if line == 0 {
                    row = 0;
                    break;
                }
                left -= row as u64 + 1;
                line -= 1;
                rows = self.rows(line);
                row = rows - 1;
            }
        }
        At { line, row }
    }

    pub fn last_top(&mut self, room: usize) -> At {
        let mut left = room.max(1);
        for line in (0..self.count).rev() {
            let rows = self.rows(line);
            if rows >= left {
                return At {
                    line,
                    row: rows - left,
                };
            }
            left -= rows;
        }
        At::START
    }

    pub fn settle(&mut self, top: At, room: usize) -> At {
        let top = self.within(top);
        if self.count - top.line.min(self.count) >= room.max(1) {
            return top;
        }
        top.min(self.last_top(room))
    }

    pub fn rows_down_to(&mut self, top: At, to: At, most: usize) -> usize {
        if to < top {
            return 0;
        }
        if top.line == to.line {
            return to.row - top.row + 1;
        }
        let mut used = self.rows(top.line) - top.row.min(self.rows(top.line) - 1);
        for line in top.line + 1..to.line {
            if used > most {
                return used;
            }
            used += self.rows(line);
        }
        used + to.row + 1
    }

    pub fn keep_in_view(&mut self, top: At, cursor: At, room: usize) -> At {
        let cursor = self.within(cursor);
        if room == 0 || cursor < top {
            return cursor;
        }
        match self.rows_down_to(top, cursor, room) <= room {
            true => top,
            false => self.moved(cursor, 1 - room as i64),
        }
    }

    pub fn keep_line_in_view(&mut self, top: At, line: usize, room: usize) -> At {
        if line < top.line {
            return At::line(line);
        }
        let end = At {
            line,
            row: self.rows(line) - 1,
        };
        self.keep_in_view(top, end, room)
            .min(At::line(line))
            .max(top)
    }

    pub fn step(&mut self, top: At, cursor: usize, down: bool, room: usize) -> (At, usize) {
        let Some(last) = self.count.checked_sub(1) else {
            return (At::START, 0);
        };
        let cursor = cursor.min(last);
        if room == 0 {
            let next = match down {
                true => (cursor + 1).min(last),
                false => cursor.saturating_sub(1),
            };
            return (top, next);
        }
        let top = self.within(top);
        match down {
            true => {
                let end = At {
                    line: cursor,
                    row: self.rows(cursor) - 1,
                };
                if cursor >= top.line && self.rows_down_to(top, end, room) > room {
                    (self.moved(top, 1), cursor)
                } else if cursor < last {
                    (self.keep_line_in_view(top, cursor + 1, room), cursor + 1)
                } else {
                    (top, cursor)
                }
            }
            false => {
                if top.line == cursor && top.row > 0 {
                    return (self.moved(top, -1), cursor);
                }
                let Some(above) = cursor.checked_sub(1) else {
                    return (top, cursor);
                };
                match above < top.line {
                    true => {
                        let row = self.rows(above).saturating_sub(room);
                        (At { line: above, row }, above)
                    }
                    false => (top, above),
                }
            }
        }
    }

    pub fn steps(&mut self, top: At, cursor: usize, by: i64, room: usize) -> (At, usize) {
        let mut at = (top, cursor);
        for _ in 0..by.unsigned_abs() {
            let next = self.step(at.0, at.1, by > 0, room);
            if next == at {
                break;
            }
            at = next;
        }
        at
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn lines(heights: &[usize]) -> Lines<impl FnMut(usize) -> usize + '_> {
        Lines::new(heights.len(), |line| heights[line])
    }

    fn at(line: usize, row: usize) -> At {
        At { line, row }
    }

    #[test]
    fn moving_counts_drawn_rows_through_tall_lines() {
        let heights = [1, 5, 1, 1];
        let mut text = lines(&heights);
        assert_eq!(text.moved(At::START, 1), at(1, 0));
        assert_eq!(text.moved(at(1, 0), 3), at(1, 3));
        assert_eq!(text.moved(at(1, 3), 2), at(2, 0));
        assert_eq!(text.moved(at(2, 0), -2), at(1, 3));
        assert_eq!(text.moved(at(1, 3), -99), At::START);
        assert_eq!(text.moved(At::START, 99), at(3, 0));
        assert_eq!(text.moved(at(2, 0), i64::MIN), At::START);
        assert_eq!(text.moved(At::START, i64::MAX), at(3, 0));
        assert_eq!(text.moved(At::END, -1), at(2, 0));
    }

    #[test]
    fn the_last_top_puts_the_last_row_at_the_bottom() {
        let heights = [1, 1, 1, 8];
        let mut text = lines(&heights);
        assert_eq!(text.last_top(3), at(3, 5), "a line taller than the pane");
        assert_eq!(text.last_top(9), at(2, 0));
        assert_eq!(text.last_top(20), At::START, "everything fits");
        assert_eq!(text.settle(At::END, 3), at(3, 5));
        assert_eq!(text.settle(at(3, 7), 3), at(3, 5));
        assert_eq!(text.settle(at(3, 2), 3), at(3, 2));
        assert_eq!(text.settle(at(1, 4), 2), at(1, 0), "a row past the line");
        let none: [usize; 0] = [];
        assert_eq!(lines(&none).settle(At::END, 5), At::START);
        assert_eq!(lines(&none).moved(At::END, 3), At::START);
    }

    #[test]
    fn settling_is_cheap_far_from_the_end() {
        let mut asked = 0;
        let settled = Lines::new(10_000, |_| {
            asked += 1;
            3
        })
        .settle(at(10, 1), 30);
        assert_eq!(settled, at(10, 1));
        assert_eq!(asked, 1);
    }

    #[test]
    fn a_walk_through_a_tall_line_measures_it_once() {
        let mut asked = Vec::new();
        let moved = Lines::new(3, |line| {
            asked.push(line);
            [1, 300, 1][line]
        })
        .steps(at(1, 0), 1, 30, 10);
        assert_eq!(moved, (at(1, 30), 1));
        assert_eq!(asked, [1]);
    }

    #[test]
    fn the_cursor_stays_in_view_in_rows() {
        let heights = [1, 1, 4, 1, 1];
        let mut text = lines(&heights);
        assert_eq!(text.keep_in_view(At::START, at(2, 3), 6), At::START);
        assert_eq!(text.keep_in_view(At::START, at(3, 0), 6), at(1, 0));
        assert_eq!(text.keep_in_view(at(3, 0), at(2, 1), 6), at(2, 1));
        assert_eq!(text.keep_line_in_view(At::START, 2, 3), at(2, 0));
        assert_eq!(text.keep_line_in_view(At::START, 2, 5), at(1, 0));
        assert_eq!(text.keep_line_in_view(at(2, 2), 2, 3), at(2, 2));
        assert_eq!(text.keep_line_in_view(at(3, 0), 1, 3), at(1, 0));
        assert_eq!(text.rows_down_to(at(2, 1), at(4, 0), 99), 5);
    }

    #[test]
    fn a_cursor_reads_a_line_taller_than_the_pane_row_by_row() {
        let heights = [1, 6, 1, 1];
        let mut text = lines(&heights);
        let room = 3;
        let down = |text: &mut Lines<_>, now: (At, usize)| text.step(now.0, now.1, true, room);
        let mut now = (At::START, 0);
        now = down(&mut text, now);
        assert_eq!(now, (at(1, 0), 1), "the tall line starts at the top");
        for row in 1..=3 {
            now = down(&mut text, now);
            assert_eq!(now, (at(1, row), 1), "its hidden rows come up one by one");
        }
        now = down(&mut text, now);
        assert_eq!(now, (at(1, 4), 2), "then the cursor moves on");
        now = text.step(now.0, now.1, false, room);
        assert_eq!(now, (at(1, 4), 1));
        now = text.steps(now.0, now.1, -9, room);
        assert_eq!(now, (At::START, 0));
        now = text.step(now.0, 3, false, room);
        assert_eq!(now, (At::START, 2), "a cursor already in view moves alone");
        assert_eq!(text.step(at(2, 0), 2, false, room), (at(1, 3), 1));
        assert_eq!(
            text.steps(At::START, 0, 2, 0),
            (At::START, 2),
            "never drawn"
        );
        assert_eq!(text.steps(at(2, 0), 3, 5, room), (at(2, 0), 3));
    }

    fn every_shape_of(count: u32) -> impl Iterator<Item = Vec<usize>> {
        (0..3usize.pow(count)).map(move |shape| {
            (0..count)
                .map(|i| 1 + shape / 3usize.pow(i) % 3)
                .collect()
        })
    }

    #[test]
    fn every_walk_stays_on_a_row_that_exists_with_the_cursor_in_the_pane() {
        for count in 1..=5 {
            for heights in every_shape_of(count) {
                for room in 1..=5 {
                    let mut text = lines(&heights);
                    let mut now = (At::START, 0);
                    for by in [1, 1, 3, -1, 30, -2, -30, 7, 1, -1] {
                        now = text.steps(now.0, now.1, by, room);
                        let (top, cursor) = now;
                        let seen = format!("{heights:?} in {room} after {by}: {now:?}");
                        assert!(top.line < heights.len(), "{seen}");
                        assert!(top.row < heights[top.line], "{seen}");
                        assert!(cursor < heights.len(), "{seen}");
                        let end = at(cursor, heights[cursor] - 1);
                        assert!(top <= end, "the cursor is above the pane: {seen}");
                        let starts = text.rows_down_to(top, At::line(cursor), room);
                        assert!(
                            top.line == cursor || starts <= room,
                            "the cursor is below the pane: {seen}"
                        );
                        let moved = text.moved(top, by);
                        assert!(moved.row < heights[moved.line], "{seen}");
                        let settled = text.settle(top, room);
                        assert!(settled <= top, "{seen}");
                    }
                    let walked = text.steps(At::START, 0, 99, room);
                    assert_eq!(walked.1, heights.len() - 1, "{heights:?} in {room}");
                    let back = text.steps(walked.0, walked.1, -99, room);
                    assert_eq!(back, (At::START, 0), "{heights:?} in {room}");
                }
            }
        }
    }
}

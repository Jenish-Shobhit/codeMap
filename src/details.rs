#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Details {
    pub top: usize,
    pub inside: bool,
    pub overflows: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Showing {
    pub top: usize,
    pub rows: usize,
    pub above: bool,
    pub below: bool,
}

pub const FEWEST_ROWS_FOR_MARKS: usize = 3;

impl Details {
    pub fn scroll_by(&mut self, rows: i64) {
        self.top = match rows {
            i64::MIN => 0,
            i64::MAX => usize::MAX,
            rows => self
                .top
                .saturating_add_signed(rows.clamp(isize::MIN as i64, isize::MAX as i64) as isize),
        };
    }

    pub fn back_to_the_top(&mut self) {
        *self = Details::default();
    }

    pub fn fit(&mut self, lines: usize, room: usize) -> Showing {
        if lines <= room {
            *self = Details::default();
            return Showing {
                top: 0,
                rows: lines,
                above: false,
                below: false,
            };
        }
        self.overflows = true;
        let marks = room >= FEWEST_ROWS_FOR_MARKS;
        let last_top = lines - room + usize::from(marks);
        self.top = self.top.min(last_top);
        let above = marks && self.top > 0;
        let below = marks && self.top < last_top;
        Showing {
            top: self.top,
            rows: room - usize::from(above) - usize::from(below),
            above,
            below,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn details_that_fit_show_whole_with_no_marks_and_cannot_be_entered() {
        let mut details = Details {
            top: 4,
            inside: true,
            overflows: true,
        };
        let showing = details.fit(5, 5);
        assert_eq!(
            showing,
            Showing {
                top: 0,
                rows: 5,
                above: false,
                below: false
            }
        );
        assert_eq!(details, Details::default());
    }

    #[test]
    fn details_past_the_pane_mark_what_is_hidden_and_end_on_their_last_line() {
        let mut details = Details::default();
        let first = details.fit(20, 6);
        assert_eq!(
            (first.top, first.rows, first.above, first.below),
            (0, 5, false, true)
        );
        assert!(details.overflows);
        details.scroll_by(3);
        let middle = details.fit(20, 6);
        assert_eq!(
            (middle.top, middle.rows, middle.above, middle.below),
            (3, 4, true, true)
        );
        details.scroll_by(i64::MAX);
        let last = details.fit(20, 6);
        assert_eq!(
            (last.top, last.rows, last.above, last.below),
            (15, 5, true, false)
        );
        assert_eq!(last.top + last.rows, 20, "the last line is shown");
        details.scroll_by(-100);
        assert_eq!(details.fit(20, 6).top, 0);
        details.scroll_by(i64::MIN);
        assert_eq!(details.top, 0);
    }

    #[test]
    fn a_pane_too_short_for_marks_scrolls_without_them() {
        let mut details = Details::default();
        details.scroll_by(i64::MAX);
        let showing = details.fit(10, 2);
        assert_eq!(
            showing,
            Showing {
                top: 8,
                rows: 2,
                above: false,
                below: false
            }
        );
    }
}

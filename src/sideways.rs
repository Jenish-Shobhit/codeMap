use crate::app::App;
use crate::files::SIDEWAYS_STEP;

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Sideways {
    pub columns: usize,
    pub wraps: bool,
    pub room: usize,
    pub longest: usize,
    pub height: usize,
    owner: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Moved {
    Moved,
    AtTheLeftEdge,
}

impl Sideways {
    pub fn follow(&mut self, owner: &str) {
        if self.owner != owner {
            self.owner = owner.to_string();
            self.columns = 0;
        }
    }

    pub fn seen(&mut self, room: usize, longest: usize) {
        self.room = room;
        self.longest = longest;
    }

    pub fn from(&self) -> usize {
        match self.wraps {
            true => 0,
            false => self.columns,
        }
    }

    fn furthest(&self) -> usize {
        self.longest.saturating_sub(self.room)
    }

    pub fn right(&mut self) {
        let furthest = self.furthest().max(self.columns);
        self.columns = (self.columns + SIDEWAYS_STEP).min(furthest);
    }

    pub fn left(&mut self) -> Moved {
        if self.wraps || self.columns == 0 {
            return Moved::AtTheLeftEdge;
        }
        self.columns = self.columns.saturating_sub(SIDEWAYS_STEP);
        Moved::Moved
    }

    pub fn first_column(&mut self) {
        self.columns = 0;
    }

    pub fn last_column(&mut self) {
        self.columns = self.furthest();
    }

    pub fn place(&self) -> Option<String> {
        if self.wraps {
            return Some("wrapped".to_string());
        }
        (self.columns > 0).then(|| {
            format!(
                "columns {}–{}",
                self.columns + 1,
                self.columns + self.room.max(1)
            )
        })
    }
}

impl App {
    pub fn toggle_diff_wrap(&mut self) {
        let sideways = &mut self.sideways;
        sideways.wraps = !sideways.wraps;
        sideways.columns = 0;
        self.message = Some(match sideways.wraps {
            true => "wrapping long lines in diffs".to_string(),
            false => "not wrapping long lines in diffs".to_string(),
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn seen(room: usize, longest: usize) -> Sideways {
        let mut s = Sideways::default();
        s.seen(room, longest);
        s
    }

    #[test]
    fn right_stops_where_the_longest_line_ends() {
        let mut s = seen(40, 70);
        s.right();
        assert_eq!(s.columns, 16);
        s.right();
        assert_eq!(s.columns, 30);
        s.right();
        assert_eq!(s.columns, 30);
        assert_eq!(s.place().as_deref(), Some("columns 31–70"));
        s.first_column();
        assert_eq!(s.place(), None);
        s.last_column();
        assert_eq!(s.columns, 30);
    }

    #[test]
    fn left_steps_back_then_says_it_is_at_the_edge() {
        let mut s = seen(10, 100);
        s.right();
        s.right();
        assert_eq!(s.left(), Moved::Moved);
        assert_eq!(s.columns, 16);
        assert_eq!(s.left(), Moved::Moved);
        assert_eq!(s.left(), Moved::AtTheLeftEdge);
        assert_eq!(s.columns, 0);
    }

    #[test]
    fn short_lines_do_not_move_and_a_new_page_starts_at_the_left() {
        let mut s = seen(80, 20);
        s.right();
        assert_eq!(s.columns, 0);
        let mut s = seen(10, 100);
        s.follow("status a.rs");
        s.right();
        s.follow("status a.rs");
        assert_eq!(s.columns, 16);
        s.follow("status b.rs");
        assert_eq!(s.columns, 0);
    }

    #[test]
    fn wrapped_lines_have_no_columns_to_move_through() {
        let mut s = seen(10, 100);
        s.right();
        s.wraps = true;
        assert_eq!(s.from(), 0);
        assert_eq!(s.left(), Moved::AtTheLeftEdge);
        assert_eq!(s.place().as_deref(), Some("wrapped"));
    }
}

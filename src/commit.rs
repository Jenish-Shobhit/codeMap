use std::ops::Range;

use crate::scroll::{At, Lines};
use crate::ui::text::{self, Spot};
use crate::util;

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum Field {
    #[default]
    Subject,
    Body,
}

pub const EMPTY_SUBJECT: &str = "an empty subject does not commit · write one first";
pub const SAID_NOTHING: &str = "a hook refused the commit and said nothing";
const MOST_PROBLEM_LINES: usize = 2_000;

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct BodyView {
    pub width: usize,
    pub rows: usize,
    pub top: At,
}

#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct CommitBox {
    pub open: bool,
    pub subject: String,
    pub body: String,
    pub field: Field,
    pub busy: bool,
    pub problem: Vec<String>,
    pub dropped: usize,
    pub makes_a_merge: bool,
    pub view: BodyView,
    subject_after_caret: usize,
    body_after_caret: usize,
}

fn typed(c: char) -> bool {
    !c.is_control()
}

pub fn on_a_char(text: &str, at: usize) -> usize {
    let mut at = at.min(text.len());
    while !text.is_char_boundary(at) {
        at -= 1;
    }
    at
}

fn line_around(text: &str, at: usize) -> Range<usize> {
    let start = text[..at].rfind('\n').map_or(0, |newline| newline + 1);
    let end = text[at..].find('\n').map_or(text.len(), |newline| at + newline);
    start..end
}

pub struct Wrapped<'a> {
    text: &'a str,
    starts: Vec<usize>,
    width: usize,
}

impl<'a> Wrapped<'a> {
    pub fn new(text: &'a str, width: usize) -> Wrapped<'a> {
        let starts = std::iter::once(0)
            .chain(text.match_indices('\n').map(|(at, _)| at + 1))
            .collect();
        Wrapped {
            text,
            starts,
            width,
        }
    }

    pub fn count(&self) -> usize {
        self.starts.len()
    }

    pub fn start(&self, line: usize) -> usize {
        self.starts[line]
    }

    pub fn line(&self, line: usize) -> &'a str {
        let start = self.starts[line];
        let end = self
            .starts
            .get(line + 1)
            .map_or(self.text.len(), |next| next - 1);
        &self.text[start..end]
    }

    pub fn rows(&self, line: usize) -> Vec<Range<usize>> {
        text::wrap_ranges(self.line(line), self.width)
    }

    pub fn lines(&self) -> Lines<impl FnMut(usize) -> usize + '_> {
        Lines::new(self.count(), |line| self.rows(line).len())
    }

    pub fn rows_up_to(&self, most: usize) -> usize {
        let mut seen = 0;
        for line in 0..self.count() {
            if seen >= most {
                break;
            }
            seen += self.rows(line).len();
        }
        seen.min(most)
    }

    pub fn spot(&self, caret: usize) -> (At, usize) {
        let line = self.starts.partition_point(|&start| start <= caret) - 1;
        let within = caret - self.starts[line];
        let spot = text::spot_of(self.line(line), &self.rows(line), within);
        (
            At {
                line,
                row: spot.row,
            },
            spot.column,
        )
    }

    pub fn caret(&self, at: At, column: usize) -> usize {
        let line = at.line.min(self.count() - 1);
        let spot = Spot {
            row: at.row,
            column,
        };
        self.starts[line] + text::caret_at(self.line(line), &self.rows(line), spot)
    }
}

impl CommitBox {
    fn text(&mut self) -> &mut String {
        match self.field {
            Field::Subject => &mut self.subject,
            Field::Body => &mut self.body,
        }
    }

    fn text_of(&self, field: Field) -> &str {
        match field {
            Field::Subject => &self.subject,
            Field::Body => &self.body,
        }
    }

    fn after_caret(&self, field: Field) -> usize {
        match field {
            Field::Subject => self.subject_after_caret,
            Field::Body => self.body_after_caret,
        }
    }

    pub fn caret_in(&self, field: Field) -> usize {
        let text = self.text_of(field);
        on_a_char(text, text.len().saturating_sub(self.after_caret(field)))
    }

    pub fn caret(&self) -> usize {
        self.caret_in(self.field)
    }

    fn put_caret(&mut self, at: usize) {
        let after = self.text_of(self.field).len().saturating_sub(at);
        match self.field {
            Field::Subject => self.subject_after_caret = after,
            Field::Body => self.body_after_caret = after,
        }
    }

    fn insert(&mut self, typed: &str) {
        let at = self.caret();
        self.text().insert_str(at, typed);
    }

    pub fn fill_subject(&mut self, subject: String) {
        self.subject = subject;
        self.subject_after_caret = 0;
    }

    pub fn left(&mut self) {
        let (text, at) = (self.text_of(self.field), self.caret());
        let line = line_around(text, at);
        let to = match at == line.start {
            true => at.saturating_sub(1),
            false => line.start + text::cluster_before(&text[line.clone()], at - line.start),
        };
        self.put_caret(to);
    }

    pub fn right(&mut self) {
        let (text, at) = (self.text_of(self.field), self.caret());
        let line = line_around(text, at);
        let to = match at == line.end {
            true => (at + 1).min(text.len()),
            false => line.start + text::cluster_after(&text[line.clone()], at - line.start),
        };
        self.put_caret(to);
    }

    pub fn home(&mut self) {
        let line = line_around(self.text_of(self.field), self.caret());
        self.put_caret(line.start);
    }

    pub fn end(&mut self) {
        let line = line_around(self.text_of(self.field), self.caret());
        self.put_caret(line.end);
    }

    fn body_moved(&self, rows: i64) -> (usize, At) {
        let wrapped = Wrapped::new(&self.body, self.view.width);
        let (at, column) = wrapped.spot(self.caret_in(Field::Body));
        let mut lines = wrapped.lines();
        let to = lines.moved(at, rows);
        let top = lines.moved(self.view.top, rows);
        (wrapped.caret(to, column), top)
    }

    fn move_in_the_body(&mut self, rows: i64, view_too: bool) {
        if self.field != Field::Body {
            return;
        }
        let (caret, top) = self.body_moved(rows);
        self.put_caret(caret);
        if view_too {
            self.view.top = top;
        }
    }

    pub fn up(&mut self) {
        self.move_in_the_body(-1, false);
    }

    pub fn down(&mut self) {
        self.move_in_the_body(1, false);
    }

    fn page(&self) -> i64 {
        i64::try_from(self.view.rows.max(1)).unwrap_or(i64::MAX)
    }

    pub fn page_up(&mut self) {
        self.move_in_the_body(-self.page(), true);
    }

    pub fn page_down(&mut self) {
        self.move_in_the_body(self.page(), true);
    }

    fn clear_problem(&mut self) {
        self.problem.clear();
        self.dropped = 0;
    }

    pub fn open(&mut self) {
        self.open = true;
        self.busy = false;
        self.clear_problem();
    }

    pub fn close(&mut self) {
        self.open = false;
        self.busy = false;
        self.clear_problem();
    }

    pub fn type_char(&mut self, c: char) {
        if typed(c) {
            self.insert(c.encode_utf8(&mut [0; 4]));
            self.clear_problem();
        }
    }

    pub fn paste(&mut self, pasted: &str) {
        let lines = pasted.replace("\r\n", "\n").replace('\r', "\n");
        let kept: String = match self.field {
            Field::Subject => lines
                .split('\n')
                .map(str::trim)
                .filter(|line| !line.is_empty())
                .collect::<Vec<_>>()
                .join(" "),
            Field::Body => lines,
        };
        let body = self.field == Field::Body;
        let cleaned: String = kept
            .chars()
            .filter_map(|c| match c {
                '\n' if body => Some(c),
                c => util::as_pasted(c),
            })
            .collect();
        self.insert(&cleaned);
        self.clear_problem();
    }

    pub fn backspace(&mut self) {
        let at = self.caret();
        let text = self.text();
        if let Some(gone) = text[..at].chars().next_back() {
            text.replace_range(at - gone.len_utf8()..at, "");
        }
        self.clear_problem();
    }

    pub fn clear_field(&mut self) {
        self.text().clear();
        self.put_caret(0);
        self.clear_problem();
    }

    pub fn new_line(&mut self) {
        if self.field == Field::Body {
            self.insert("\n");
        }
    }

    pub fn other_field(&mut self) {
        self.field = match self.field {
            Field::Subject => Field::Body,
            Field::Body => Field::Subject,
        };
    }

    pub fn is_empty(&self) -> bool {
        self.subject.trim().is_empty() && self.body.trim().is_empty()
    }

    pub fn message(&self) -> Option<(String, String)> {
        let subject = self.subject.trim();
        (!subject.is_empty()).then(|| (subject.to_string(), self.body.trim_end().to_string()))
    }

    pub fn refuse(&mut self, why: &str) {
        self.busy = false;
        let mut lines: Vec<&str> = why
            .lines()
            .map(str::trim_end)
            .filter(|line| !line.trim().is_empty())
            .collect();
        if lines.is_empty() {
            lines.push(SAID_NOTHING);
        }
        let skipped = lines.len().saturating_sub(MOST_PROBLEM_LINES);
        self.problem = lines[skipped..].iter().map(|l| l.to_string()).collect();
        self.dropped = skipped;
    }

    pub fn committed(&mut self) {
        *self = CommitBox::default();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn typing(text: &str) -> CommitBox {
        let mut b = CommitBox::default();
        b.open();
        for c in text.chars() {
            b.type_char(c);
        }
        b
    }

    #[test]
    fn typing_goes_to_the_subject_until_tab_moves_to_the_body() {
        let mut b = typing("fix: the loop");
        assert_eq!((b.subject.as_str(), b.body.as_str()), ("fix: the loop", ""));
        b.new_line();
        assert_eq!(b.subject, "fix: the loop", "the subject is one line");
        b.other_field();
        assert_eq!(b.field, Field::Body);
        b.type_char('a');
        b.new_line();
        b.type_char('b');
        assert_eq!(b.body, "a\nb");
        b.backspace();
        b.backspace();
        assert_eq!(b.body, "a", "backspace joins the lines again");
        b.other_field();
        b.backspace();
        assert_eq!(b.subject, "fix: the loo");
    }

    #[test]
    fn clearing_empties_the_field_the_cursor_is_in() {
        let mut b = typing("subject");
        b.other_field();
        b.type_char('x');
        b.clear_field();
        assert_eq!((b.subject.as_str(), b.body.as_str()), ("subject", ""));
        b.other_field();
        b.clear_field();
        assert_eq!(b.subject, "");
        b.backspace();
        assert_eq!(b.subject, "");
    }

    #[test]
    fn closing_keeps_the_draft_and_a_commit_clears_it() {
        let mut b = typing("subject");
        b.other_field();
        b.type_char('x');
        b.refuse("hook said no");
        b.close();
        assert!(!b.open && b.problem.is_empty());
        b.open();
        assert_eq!(
            (b.subject.as_str(), b.body.as_str(), b.field),
            ("subject", "x", Field::Body)
        );
        b.committed();
        assert_eq!(b, CommitBox::default());
    }

    #[test]
    fn the_message_is_the_trimmed_subject_and_the_body() {
        assert_eq!(typing("   ").message(), None);
        let mut b = typing("  fix: trim me ");
        b.other_field();
        b.paste("line one\r\n  indented\n\n\n");
        assert_eq!(
            b.message(),
            Some((
                "fix: trim me".to_string(),
                "line one\n  indented".to_string()
            ))
        );
    }

    #[test]
    fn a_problem_keeps_its_lines_until_the_next_edit() {
        let mut b = typing("subject");
        b.busy = true;
        b.refuse("\nAuthor identity unknown\n\n*** Please tell me who you are.\n\nRun\n  a\n  b\n");
        assert!(!b.busy);
        assert_eq!(
            b.problem,
            [
                "Author identity unknown",
                "*** Please tell me who you are.",
                "Run",
                "  a",
                "  b"
            ]
        );
        assert_eq!(b.dropped, 0);
        let noise: String = (0..3000).map(|n| format!("line {n}\n")).collect();
        b.refuse(&noise);
        assert_eq!(b.problem.len(), 2_000);
        assert_eq!(b.problem.last().map(String::as_str), Some("line 2999"));
        assert_eq!(b.dropped, 1_000, "the lines left out are still counted");
        b.refuse("hook said no");
        assert_eq!(b.dropped, 0);
        b.refuse(&noise);
        b.type_char('!');
        assert!(b.problem.is_empty() && b.dropped == 0);
        assert_eq!(b.subject, "subject!");
    }

    #[test]
    fn a_refusal_with_no_words_says_a_hook_refused_in_silence() {
        let mut b = typing("subject");
        for silent in ["", "\n", "  \n\t\n"] {
            b.refuse(silent);
            assert_eq!(b.problem, [SAID_NOTHING]);
            assert_eq!(b.dropped, 0);
        }
    }

    #[test]
    fn a_pasted_tab_is_one_space_in_the_subject_and_in_the_body_where_tab_is_not_typed() {
        let mut b = typing("");
        b.paste("a\tb");
        assert_eq!(b.subject, "a b");
        b.other_field();
        b.paste("\tfirst\n\t\tsecond\u{0}\u{7f}");
        assert_eq!(b.body, " first\n  second");
        assert_eq!(
            b.message(),
            Some(("a b".to_string(), " first\n  second".to_string()))
        );
    }

    #[test]
    fn pasted_text_is_text_and_a_pasted_subject_stays_on_one_line() {
        let mut b = typing("");
        b.paste("fix: one\n\n  two\u{1b}[31m\tthree\r\n");
        assert_eq!(b.subject, "fix: one two[31m three");
        b.other_field();
        b.paste("a\u{7}b\r\nc\rd");
        assert_eq!(b.body, "ab\nc\nd");
        b.type_char('\n');
        b.type_char('\u{1b}');
        b.type_char('\t');
        assert_eq!(b.body, "ab\nc\nd", "control characters are not typed");
    }
}

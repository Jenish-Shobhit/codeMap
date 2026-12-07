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
    let end = text[at..]
        .find('\n')
        .map_or(text.len(), |newline| at + newline);
    start..end
}

pub fn char_before(text: &str, at: usize) -> usize {
    let at = on_a_char(text, at);
    let line = line_around(text, at);
    match at == line.start {
        true => at.saturating_sub(1),
        false => line.start + text::cluster_before(&text[line.clone()], at - line.start),
    }
}

pub fn char_after(text: &str, at: usize) -> usize {
    let at = on_a_char(text, at);
    let line = line_around(text, at);
    match at == line.end {
        true => (at + 1).min(text.len()),
        false => line.start + text::cluster_after(&text[line.clone()], at - line.start),
    }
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

    fn char_before_the_caret(&self) -> Range<usize> {
        let at = self.caret();
        char_before(self.text_of(self.field), at)..at
    }

    fn char_after_the_caret(&self) -> Range<usize> {
        let at = self.caret();
        at..char_after(self.text_of(self.field), at)
    }

    pub fn left(&mut self) {
        let to = self.char_before_the_caret().start;
        self.put_caret(to);
    }

    pub fn right(&mut self) {
        let to = self.char_after_the_caret().end;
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

    fn take_away(&mut self, gone: Range<usize>) {
        let stays = gone.start;
        self.text().replace_range(gone, "");
        self.put_caret(stays);
        self.clear_problem();
    }

    pub fn backspace(&mut self) {
        let gone = self.char_before_the_caret();
        self.take_away(gone);
    }

    pub fn delete(&mut self) {
        let gone = self.char_after_the_caret();
        self.take_away(gone);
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

    fn in_the_body(text: &str, width: usize, rows: usize) -> CommitBox {
        let mut b = typing("subject");
        b.other_field();
        b.paste(text);
        b.view = BodyView {
            width,
            rows,
            top: At::START,
        };
        b
    }

    fn split_at_the_caret(b: &CommitBox) -> (&str, &str) {
        b.text_of(b.field).split_at(b.caret())
    }

    #[test]
    fn the_caret_starts_at_the_end_and_what_is_typed_goes_in_at_the_caret() {
        let mut b = typing("fix: loop");
        assert_eq!(b.caret(), 9);
        for _ in 0..4 {
            b.left();
        }
        assert_eq!(split_at_the_caret(&b), ("fix: ", "loop"));
        b.type_char('a');
        b.paste("n endless\n");
        b.type_char(' ');
        assert_eq!(b.subject, "fix: an endless loop");
        assert_eq!(split_at_the_caret(&b), ("fix: an endless ", "loop"));
        b.backspace();
        b.backspace();
        assert_eq!(b.subject, "fix: an endlesloop");
        b.home();
        assert_eq!(b.caret(), 0);
        b.backspace();
        b.left();
        assert_eq!(b.subject, "fix: an endlesloop", "nothing before the start");
        b.end();
        b.right();
        assert_eq!(b.caret(), b.subject.len(), "nothing after the end");
        b.left();
        b.clear_field();
        assert_eq!((b.subject.as_str(), b.caret()), ("", 0));
        b.type_char('x');
        assert_eq!(split_at_the_caret(&b), ("x", ""));
    }

    #[test]
    fn left_and_right_step_over_a_letter_with_its_marks_and_a_wide_character_whole() {
        let mut b = typing("e\u{301}日👩\u{200d}👩\u{200d}👧x");
        let mut stops = vec![b.caret()];
        while b.caret() > 0 {
            b.left();
            stops.push(b.caret());
        }
        assert_eq!(stops, [25, 24, 6, 3, 0]);
        for _ in 0..3 {
            b.right();
        }
        assert_eq!(split_at_the_caret(&b).1, "x");
        b.backspace();
        assert_eq!(b.subject, "e\u{301}日x", "backspace takes the family whole");
    }

    fn after(step: fn(&mut CommitBox), b: &CommitBox) -> CommitBox {
        let mut stepped = b.clone();
        step(&mut stepped);
        stepped
    }

    const AWKWARD_BODY: &str =
        "ae\u{301}b🇯🇵c👨\u{200d}👩\u{200d}👧日1\u{fe0f}\u{20e3}👍🏽\n\u{301}x\n\nend\u{200d}";

    #[test]
    fn backspace_and_delete_take_away_what_left_and_right_step_over() {
        let mut at = in_the_body(AWKWARD_BODY, 8, 6);
        loop {
            let caret = at.caret();
            let before = after(CommitBox::left, &at).caret();
            let erased = after(CommitBox::backspace, &at);
            let what = format!("{caret}: {:?}", split_at_the_caret(&at));
            assert_eq!(
                erased.body,
                [&AWKWARD_BODY[..before], &AWKWARD_BODY[caret..]].concat(),
                "{what}"
            );
            assert_eq!(erased.caret(), before, "{what}");
            let past = after(CommitBox::right, &at).caret();
            let deleted = after(CommitBox::delete, &at);
            assert_eq!(
                deleted.body,
                [&AWKWARD_BODY[..caret], &AWKWARD_BODY[past..]].concat(),
                "{what}"
            );
            assert_eq!(deleted.caret(), caret, "{what}");
            if caret == 0 {
                break;
            }
            at.left();
        }
    }

    #[test]
    fn backspace_never_leaves_half_a_flag_a_joiner_or_a_mark_behind() {
        let mut b = typing("");
        for (pasted, typed) in [
            ("ae\u{301}", 'X'),
            (" b🇯🇵", 'Y'),
            (" c👨\u{200d}👩\u{200d}👧", 'Z'),
            (" 👍🏽", '!'),
        ] {
            b.paste(pasted);
            b.backspace();
            b.type_char(typed);
        }
        assert_eq!(b.subject, "aXbYcZ!", "a pasted subject is trimmed");
    }

    #[test]
    fn delete_takes_the_character_after_the_caret_and_the_caret_stays() {
        let mut b = typing("abcdef");
        b.left();
        b.left();
        b.delete();
        assert_eq!(split_at_the_caret(&b), ("abcd", "f"));
        b.end();
        b.delete();
        assert_eq!(
            split_at_the_caret(&b),
            ("abcdf", ""),
            "nothing after the end"
        );
        b.home();
        b.delete();
        assert_eq!(split_at_the_caret(&b), ("", "bcdf"));
        b.type_char('B');
        assert_eq!(b.subject, "Bbcdf");
        let mut body = in_the_body("first\nsecond", 0, 6);
        body.up();
        body.end();
        body.refuse("hook said no");
        body.delete();
        assert_eq!(
            split_at_the_caret(&body),
            ("first", "second"),
            "the lines join"
        );
        assert!(body.problem.is_empty(), "an edit clears the refusal");
        assert_eq!(body.subject, "subject", "the other field stays");
    }

    #[test]
    fn a_line_with_no_caret_loses_its_last_character_whole() {
        let mut line = String::from("find b🇯🇵");
        line.truncate(char_before(&line, line.len()));
        assert_eq!(line, "find b");
        let mut family = String::from("c👨\u{200d}👩\u{200d}👧");
        family.truncate(char_before(&family, family.len()));
        assert_eq!(family, "c");
        assert_eq!(char_before("", 0), 0);
        assert_eq!(char_after("", 0), 0);
        assert_eq!(char_after("e\u{301}x", 0), 3);
    }

    #[test]
    fn in_the_body_left_and_right_cross_lines_and_home_and_end_keep_to_the_line() {
        let mut b = in_the_body("first\nsecond", 0, 6);
        b.home();
        assert_eq!(split_at_the_caret(&b), ("first\n", "second"));
        b.left();
        assert_eq!(split_at_the_caret(&b), ("first", "\nsecond"));
        b.home();
        assert_eq!(b.caret(), 0);
        b.end();
        b.right();
        assert_eq!(split_at_the_caret(&b), ("first\n", "second"));
        b.end();
        assert_eq!(b.caret(), b.body.len());
        b.type_char('!');
        b.new_line();
        b.type_char('3');
        assert_eq!(b.body, "first\nsecond!\n3");
    }

    #[test]
    fn up_and_down_move_the_caret_a_drawn_row_in_the_same_column() {
        let mut b = in_the_body("one\ntwo words here\nthree", 5, 6);
        let after_each = |b: &mut CommitBox, step: fn(&mut CommitBox)| {
            step(b);
            split_at_the_caret(b).1.to_string()
        };
        assert_eq!(
            after_each(&mut b, CommitBox::up),
            "\nthree",
            "a shorter row"
        );
        assert_eq!(after_each(&mut b, CommitBox::up), "s here\nthree");
        b.left();
        b.left();
        assert_eq!(after_each(&mut b, CommitBox::up), "o words here\nthree");
        assert_eq!(
            after_each(&mut b, CommitBox::up),
            "e\ntwo words here\nthree"
        );
        assert_eq!(
            after_each(&mut b, CommitBox::up),
            "e\ntwo words here\nthree",
            "the first row"
        );
        for _ in 0..3 {
            b.down();
        }
        assert_eq!(split_at_the_caret(&b).1, "re\nthree");
        assert_eq!(after_each(&mut b, CommitBox::down), "ree");
        assert_eq!(after_each(&mut b, CommitBox::down), "ree", "the last row");
        let mut never_drawn = in_the_body("a long first line\nb", 0, 0);
        never_drawn.up();
        assert_eq!(split_at_the_caret(&never_drawn).1, " long first line\nb");
    }

    #[test]
    fn a_page_key_moves_the_caret_and_the_view_by_the_rows_the_body_shows() {
        let lines: Vec<String> = (1..=20).map(|n| format!("line {n}")).collect();
        let mut b = in_the_body(&lines.join("\n"), 40, 6);
        b.view.top = At::line(14);
        b.page_up();
        assert_eq!(b.view.top, At::line(8));
        assert!(split_at_the_caret(&b).1.starts_with("\nline 15"));
        b.page_up();
        b.page_up();
        assert_eq!(b.view.top, At::START);
        assert_eq!(split_at_the_caret(&b).0, "line 1\nline 2");
        b.page_down();
        assert_eq!(b.view.top, At::line(6));
        assert!(split_at_the_caret(&b).1.starts_with("\nline 9"));
        for _ in 0..5 {
            b.page_down();
        }
        assert_eq!(split_at_the_caret(&b).1, "0", "column 6 of the last line");
        b.other_field();
        let before = b.clone();
        b.page_up();
        b.up();
        assert_eq!(b, before, "the subject has one row");
    }

    #[test]
    fn moving_keeps_a_refusal_and_editing_clears_it() {
        let mut b = in_the_body("a\nb", 10, 6);
        b.refuse("hook said no");
        for step in [
            CommitBox::left,
            CommitBox::right,
            CommitBox::home,
            CommitBox::end,
            CommitBox::up,
            CommitBox::down,
            CommitBox::page_up,
            CommitBox::page_down,
        ] {
            step(&mut b);
            assert_eq!(b.problem, ["hook said no"]);
        }
        b.backspace();
        assert!(b.problem.is_empty());
    }

    #[test]
    fn a_subject_filled_in_for_a_merge_takes_the_caret_to_its_end() {
        let mut b = typing("  ");
        b.left();
        b.fill_subject("Merge branch 'side'".to_string());
        b.type_char('!');
        assert_eq!(b.subject, "Merge branch 'side'!");
    }

    #[test]
    fn a_wrapped_body_finds_the_row_and_column_of_any_caret() {
        let body = "日本語のテキスト\n\ne\u{301}t\u{e9} done";
        let wrapped = Wrapped::new(body, 6);
        assert_eq!(wrapped.count(), 3);
        assert_eq!(wrapped.rows_up_to(99), 6);
        assert_eq!(wrapped.rows_up_to(2), 2);
        assert_eq!(wrapped.spot(0), (At::START, 0));
        assert_eq!(wrapped.spot(9), (At { line: 0, row: 1 }, 0));
        assert_eq!(wrapped.spot(12), (At { line: 0, row: 1 }, 2));
        assert_eq!(wrapped.spot(25), (At::line(1), 0));
        assert_eq!(wrapped.spot(body.len()), (At { line: 2, row: 1 }, 4));
        assert_eq!(wrapped.caret(At { line: 0, row: 1 }, 3), 12);
        assert_eq!(wrapped.caret(At::line(1), 9), 25);
        assert_eq!(wrapped.caret(At { line: 7, row: 7 }, 0), body.len());
    }
}

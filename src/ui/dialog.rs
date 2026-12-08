use ratatui::buffer::Buffer;
use ratatui::layout::Rect;

use ratatui::style::Style;

use super::parts::{MORE_ABOVE, MORE_BELOW};
use super::{bold, draw_box, parts, put, style, text, Line};
use crate::app::App;
use crate::ask::{Ask, Question};
use crate::commit::{on_a_char, BodyView, Field, Wrapped};
use crate::git::FileDiff;
use crate::scroll::At;
use crate::theme::Theme;
use crate::util;

type Span = (String, Style);

const BOX_WIDTH: u16 = 78;
const BODY_ROWS: usize = 6;
const LABEL: u16 = 9;
const MORE: &str = "…";
const FEWEST_NAME_CELLS: usize = 5;
const BETWEEN_ANSWERS: &str = " · ";
const BETWEEN_KEYS: &str = "   ";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Sides {
    margin: u16,
    padding: u16,
}

const SIDES: [Sides; 4] = [
    Sides {
        margin: 2,
        padding: 2,
    },
    Sides {
        margin: 0,
        padding: 2,
    },
    Sides {
        margin: 0,
        padding: 1,
    },
    Sides {
        margin: 0,
        padding: 0,
    },
];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Ends {
    margin: u16,
    gaps: usize,
}

fn every_ends(gaps: usize) -> Vec<Ends> {
    let mut ends: Vec<Ends> = (0..=gaps)
        .rev()
        .map(|kept| Ends {
            margin: 1,
            gaps: kept,
        })
        .collect();
    ends.push(Ends { margin: 0, gaps: 0 });
    ends
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Frame {
    sides: Sides,
    ends: Ends,
}

impl Frame {
    fn width(&self, area: Rect) -> u16 {
        BOX_WIDTH.min(area.width.saturating_sub(2 * self.sides.margin))
    }

    fn inner_width(&self, area: Rect) -> usize {
        usize::from(self.width(area).saturating_sub(2 + 2 * self.sides.padding))
    }

    fn most_rows(&self, area: Rect) -> usize {
        usize::from(area.height.saturating_sub(2 * self.ends.margin + 2))
    }

    fn placed(&self, area: Rect, rows: usize) -> Rect {
        let w = self.width(area);
        let most = area.height.saturating_sub(2 * self.ends.margin);
        let h = u16::try_from(rows + 2).unwrap_or(u16::MAX).min(most);
        Rect::new(
            area.x + (area.width - w) / 2,
            area.y + (area.height - h) / 2,
            w,
            h,
        )
    }
}

struct Tried<P> {
    loss: Vec<usize>,
    plan: P,
}

fn least_lost<P>(tried: impl Iterator<Item = Tried<P>>) -> Option<P> {
    tried.min_by(|a, b| a.loss.cmp(&b.loss)).map(|t| t.plan)
}

struct Framed {
    frame: Frame,
    given_up: [usize; 2],
}

fn every_frame(gaps: usize) -> Vec<Framed> {
    let mut frames = Vec::new();
    for (fewer_rows, ends) in every_ends(gaps).into_iter().enumerate() {
        for (narrower, sides) in SIDES.into_iter().enumerate() {
            frames.push(Framed {
                frame: Frame { sides, ends },
                given_up: [fewer_rows, narrower],
            });
        }
    }
    frames
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct Keys {
    rows: Vec<Vec<(String, String)>>,
    between: &'static str,
}

impl Keys {
    fn row_width(&self, row: &[(String, String)]) -> usize {
        let pairs: usize = row
            .iter()
            .map(|(key, does)| util::width(key) + 1 + util::width(does))
            .sum();
        pairs + util::width(self.between) * row.len().saturating_sub(1)
    }

    fn fits(&self, width: usize) -> bool {
        self.rows.iter().all(|row| self.row_width(row) <= width)
    }

    fn lines(&self, t: &Theme) -> Vec<Line<'static>> {
        self.rows
            .iter()
            .map(|row| {
                let mut line = Line::new();
                for (i, (key, does)) in row.iter().enumerate() {
                    if i > 0 {
                        line = line.push(self.between, style(t.muted, t.rail));
                    }
                    line = line
                        .push(key.clone(), style(t.text2, t.rail))
                        .push(format!(" {does}"), style(t.muted, t.rail));
                }
                line
            })
            .collect()
    }
}

fn pair(key: &str, does: &str) -> (String, String) {
    (key.to_string(), does.to_string())
}

fn answers(asked: &Ask) -> Vec<Keys> {
    let (verb, short) = (asked.verb(), asked.short_verb());
    let keys = |rows: Vec<Vec<(String, String)>>| Keys {
        rows,
        between: BETWEEN_ANSWERS,
    };
    vec![
        keys(vec![vec![pair("y", verb), pair("any other key", "keeps")]]),
        keys(vec![vec![pair("y", verb), pair("other keys", "keep")]]),
        keys(vec![
            vec![pair("y", verb)],
            vec![pair("other keys", "keep")],
        ]),
        keys(vec![
            vec![pair("y", short)],
            vec![pair("other keys", "keep")],
        ]),
    ]
}

fn commit_keys(field: Field) -> Vec<Keys> {
    let (enter, tab) = match field {
        Field::Subject => (pair("enter", "commit"), pair("tab", "body")),
        Field::Body => (pair("enter", "new line"), pair("tab", "subject")),
    };
    let clear = pair("ctrl u", "clear");
    let keeps = pair("esc", "close, keeps the draft");
    let closes = pair("esc", "close");
    let keys = |rows: Vec<Vec<(String, String)>>| Keys {
        rows,
        between: BETWEEN_KEYS,
    };
    vec![
        keys(vec![vec![
            enter.clone(),
            tab.clone(),
            clear.clone(),
            keeps.clone(),
        ]]),
        keys(vec![
            vec![enter.clone(), tab.clone(), clear.clone()],
            vec![keeps],
        ]),
        keys(vec![vec![
            enter.clone(),
            tab.clone(),
            clear.clone(),
            closes.clone(),
        ]]),
        keys(vec![vec![enter.clone(), tab], vec![clear, closes.clone()]]),
        keys(vec![vec![enter.clone(), closes.clone()]]),
        keys(vec![vec![enter], vec![closes]]),
    ]
}

fn commit_keys_that_fit_both_fields(field: Field, width: usize) -> Vec<(usize, Keys)> {
    commit_keys(Field::Subject)
        .into_iter()
        .zip(commit_keys(Field::Body))
        .enumerate()
        .filter(|(_, (on_subject, on_body))| on_subject.fits(width) && on_body.fits(width))
        .map(|(shorter, (on_subject, on_body))| match field {
            Field::Subject => (shorter, on_subject),
            Field::Body => (shorter, on_body),
        })
        .collect()
}

struct Dialog<'a> {
    buf: &'a mut Buffer,
    inner: Rect,
    y: u16,
}

impl<'a> Dialog<'a> {
    fn open(buf: &'a mut Buffer, r: Rect, padding: u16, title: &str, t: &Theme) -> Self {
        draw_box(buf, r, t.rail, style(t.rule, t.rail));
        put(
            buf,
            r.x + 2,
            r.y,
            &format!(" {title} "),
            bold(style(t.text, t.rail)),
            r.width.saturating_sub(4),
        );
        let inner = Rect::new(
            r.x + 1 + padding,
            r.y + 1,
            r.width.saturating_sub(2 + 2 * padding),
            r.height.saturating_sub(2),
        );
        Dialog {
            buf,
            inner,
            y: inner.y,
        }
    }

    fn row(&mut self, line: Line) {
        if self.y < self.inner.y + self.inner.height {
            line.draw(self.buf, self.inner.x, self.y, self.inner.width);
        }
        self.y += 1;
    }

    fn gap_if(&mut self, kept: bool) {
        if kept {
            self.y += 1;
        }
    }
}

fn wrap_words(words: &[String], width: usize) -> Vec<String> {
    let mut rows: Vec<String> = Vec::new();
    for word in words {
        match rows.last_mut() {
            Some(row) if util::width(row) + 1 + util::width(word) <= width => {
                row.push(' ');
                row.push_str(word);
            }
            _ => rows.push(word.clone()),
        }
    }
    rows
}

fn words_within(text: &str, width: usize) -> Vec<String> {
    text.split(' ')
        .filter(|word| !word.is_empty())
        .map(|word| util::truncate(word, width))
        .collect()
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct Words {
    words: Vec<String>,
    name_at: usize,
    name: String,
    glue: String,
    width: usize,
}

fn file_name_hidden(name: &str, shown: &str) -> usize {
    let file_name = name.rsplit('/').next().unwrap_or(name);
    if shown.ends_with(file_name) {
        return 0;
    }
    util::width(file_name).saturating_sub(util::width(shown).saturating_sub(util::width(MORE)))
}

fn name_within(name: &str, glue: &str, width: usize) -> (String, usize) {
    let whole = format!("{name}{glue}");
    if util::width(&whole) <= width {
        return (whole, 0);
    }
    let room = width.saturating_sub(util::width(glue)).max(1);
    let cut = util::path_within(name, room);
    let hidden = file_name_hidden(name, &cut);
    (util::truncate_left(&format!("{cut}{glue}"), width), hidden)
}

impl Words {
    fn name_word_within(&self, more_after: bool, width: usize) -> String {
        let glue = match more_after {
            true => format!("{}{MORE}", self.glue),
            false => self.glue.clone(),
        };
        name_within(&self.name, &glue, width).0
    }

    fn name_word(&self, more_after: bool) -> String {
        self.name_word_within(more_after, self.width)
    }

    fn name_alone(&self, more_after: bool) -> String {
        let word = self.name_word(more_after);
        if self.name_at == 0 || word.starts_with(MORE) {
            return word;
        }
        let cut_at_a_folder =
            self.name_word_within(more_after, util::width(&word).saturating_sub(1));
        if cut_at_a_folder.starts_with(MORE) {
            return cut_at_a_folder;
        }
        let words_before = format!("{MORE} ");
        match self.width.checked_sub(util::width(&words_before)) {
            Some(room) if room >= FEWEST_NAME_CELLS => {
                format!("{words_before}{}", self.name_word_within(more_after, room))
            }
            _ => word,
        }
    }

    fn file_name_hidden(&self) -> usize {
        name_within(&self.name, &self.glue, self.width).1
    }

    fn marked(&self, start: usize, end: usize) -> Vec<String> {
        let more_after = end + 1 < self.words.len();
        let mut shown: Vec<String> = Vec::new();
        let name_first_and_cut = start == self.name_at && self.words[start].starts_with(MORE);
        if start > 0 && !name_first_and_cut {
            shown.push(MORE.to_string());
        }
        for at in start..=end {
            match at == self.name_at {
                true => shown.push(self.name_word(more_after && at == end)),
                false => shown.push(self.words[at].clone()),
            }
        }
        if more_after && end != self.name_at {
            if let Some(last) = shown.last_mut() {
                *last = util::truncate(&format!("{last}{MORE}"), self.width);
            }
        }
        wrap_words(&shown, self.width)
    }
}

fn question_words(question: &Question, width: usize) -> Words {
    let width = width.max(1);
    let after = util::sanitize_line(&question.after);
    let (glue, rest) = after.split_at(after.find(' ').unwrap_or(after.len()));
    let name = util::sanitize_line(&question.name);
    let mut words = words_within(&util::sanitize_line(&question.before), width);
    let name_at = words.len();
    words.push(name_within(&name, glue, width).0);
    words.extend(words_within(rest, width));
    Words {
        words,
        name_at,
        name,
        glue: glue.to_string(),
        width,
    }
}

fn around_the_name(words: &Words, rows: usize) -> (Vec<String>, usize) {
    let all = wrap_words(&words.words, words.width);
    let count = words.words.len();
    if all.len() <= rows {
        return (all, 0);
    }
    if rows == 0 || count == 0 {
        return (Vec::new(), count);
    }
    let at = words.name_at.min(count - 1);
    let fits = |start: usize, end: usize| words.marked(start, end).len() <= rows;
    if !fits(at, at) {
        return (vec![words.name_alone(at + 1 < count)], count - 1);
    }
    let (mut start, mut end) = (at, at);
    while start > 0 && fits(start - 1, end) {
        start -= 1;
    }
    while end + 1 < count && fits(start, end + 1) {
        end += 1;
    }
    (words.marked(start, end), count - (end - start + 1))
}

fn caution_rows(forms: &[String], width: usize, room: usize) -> (Vec<String>, usize) {
    let Some(shortest) = forms.last() else {
        return (Vec::new(), 0);
    };
    for (lost, form) in forms.iter().enumerate() {
        let rows = wrap_words(&words_within(form, width), width);
        if rows.len() <= room {
            return (rows, lost);
        }
    }
    if room == 0 {
        return (Vec::new(), forms.len() + 1);
    }
    let mut rows = wrap_words(&words_within(shortest, width), width);
    rows.truncate(room);
    if let Some(last) = rows.last_mut() {
        *last = util::truncate(&format!("{last}{MORE}"), width);
    }
    (rows, forms.len())
}

const QUESTION_GAPS: usize = 2;

struct QuestionPlan {
    frame: Frame,
    answer: Keys,
    question: Vec<String>,
    caution: Vec<String>,
}

impl QuestionPlan {
    fn rows(&self) -> usize {
        self.frame.ends.gaps + self.question.len() + self.caution.len() + self.answer.rows.len()
    }
}

fn plan_question(area: Rect, asked: &Ask) -> Option<QuestionPlan> {
    let question = asked.question();
    let cautions: Vec<String> = asked
        .cautions()
        .iter()
        .map(|c| util::sanitize_line(c))
        .collect();
    let answers = answers(asked);
    let mut tried = Vec::new();
    for Framed { frame, given_up } in every_frame(QUESTION_GAPS) {
        let width = frame.inner_width(area);
        let most = frame.most_rows(area);
        let words = question_words(&question, width);
        for (shorter, answer) in answers.iter().enumerate() {
            let below = answer.rows.len() + frame.ends.gaps;
            if !answer.fits(width) || below > most {
                continue;
            }
            let room = most - below;
            let (asking, hidden) = around_the_name(&words, room);
            let (caution, caution_lost) =
                caution_rows(&cautions, width, room.saturating_sub(asking.len()));
            tried.push(Tried {
                loss: vec![
                    hidden,
                    caution_lost,
                    words.file_name_hidden(),
                    shorter,
                    given_up[0],
                    given_up[1],
                ],
                plan: QuestionPlan {
                    frame,
                    answer: answer.clone(),
                    question: asking,
                    caution,
                },
            });
        }
    }
    least_lost(tried.into_iter())
}

pub fn question(buf: &mut Buffer, area: Rect, asked: &Ask, t: &Theme) {
    let Some(plan) = plan_question(area, asked) else {
        return;
    };
    let r = plan.frame.placed(area, plan.rows());
    let mut d = Dialog::open(buf, r, plan.frame.sides.padding, asked.title(), t);
    let gaps = plan.frame.ends.gaps;
    d.gap_if(gaps >= 2);
    for line in &plan.question {
        d.row(Line::new().push(line.clone(), bold(style(t.text, t.rail))));
    }
    let warning = match asked {
        Ask::Open(_) => t.modified,
        _ => t.del,
    };
    for line in &plan.caution {
        d.row(Line::new().push(line.clone(), style(warning, t.rail)));
    }
    d.gap_if(gaps >= 1);
    for line in plan.answer.lines(t) {
        d.row(line);
    }
}

const CARET_AT_THE_END: &str = "█";

fn clipped(text: &str, room: usize) -> String {
    text::piece(text, &[], 0..text.len(), room).plain()
}

fn typed_spans(text: &str, caret: Option<usize>, room: usize, t: &Theme) -> Vec<Span> {
    let look = style(t.text, t.rail);
    let with_the_cursor = room + CURSOR;
    let Some(at) = caret.map(|at| on_a_char(text, at)) else {
        return vec![(clipped(text, with_the_cursor), look)];
    };
    let (before, rest) = text.split_at(at);
    let (under, after) = rest.split_at(text::cluster_after(rest, 0));
    let used = util::width(before) + util::width(under);
    if under.is_empty() || used > with_the_cursor {
        return vec![
            (clipped(before, room), look),
            (CARET_AT_THE_END.to_string(), look),
        ];
    }
    vec![
        (before.to_string(), look),
        (under.to_string(), style(t.rail, t.text)),
        (clipped(after, with_the_cursor - used), look),
    ]
}

fn around_the_caret(text: &str, caret: usize, room: usize) -> (String, usize) {
    let (before, rest) = text.split_at(on_a_char(text, caret));
    if rest.is_empty() {
        let shown = util::truncate_left(before, room);
        let end = shown.len();
        return (shown, end);
    }
    if util::width(text) <= room {
        return (text.to_string(), before.len());
    }
    let whole = room + CURSOR;
    let (under, after) = rest.split_at(text::cluster_after(rest, 0));
    let used = util::width(under);
    let before = match util::width(before) + used < whole {
        true => before.to_string(),
        false => util::truncate_left(before, whole.saturating_sub(used + 1)),
    };
    let after = util::truncate(after, whole.saturating_sub(util::width(&before) + used));
    (format!("{before}{under}{after}"), before.len())
}

fn field<'a>(label: &str, typed: Vec<Span>, active: bool, t: &Theme) -> Line<'a> {
    let label_style = if active {
        bold(style(t.text, t.rail))
    } else {
        style(t.muted, t.rail)
    };
    Line::new()
        .push(util::pad(label, LABEL as usize), label_style)
        .extend(typed)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Marks {
    above: &'static str,
    below: &'static str,
    both: &'static str,
}

const MARKS_IN_WORDS: Marks = Marks {
    above: MORE_ABOVE,
    below: MORE_BELOW,
    both: "↑↓ more",
};

const MARKS_AS_ARROWS: Marks = Marks {
    above: "↑",
    below: "↓",
    both: "↑↓",
};

impl Marks {
    fn for_room(typed: usize, rows: usize) -> Marks {
        match typed >= MARKS_IN_WORDS.width_for(rows) + FEWEST_TYPED {
            true => MARKS_IN_WORDS,
            false => MARKS_AS_ARROWS,
        }
    }

    fn width_for(&self, rows: usize) -> usize {
        let widest = match rows {
            1 => self.both,
            _ => self.above,
        };
        util::width(widest) + parts::BESIDE_THE_MARK
    }

    fn of(&self, above: bool, below: bool) -> Option<&'static str> {
        match (above, below) {
            (true, true) => Some(self.both),
            (true, false) => Some(self.above),
            (false, true) => Some(self.below),
            (false, false) => None,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct BodyRow {
    text: String,
    caret: Option<usize>,
    mark: Option<&'static str>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct BodyShown {
    rows: Vec<BodyRow>,
    view: BodyView,
}

fn next_row(wrapped: &Wrapped, at: At, rows_in_line: usize) -> Option<At> {
    if at.row + 1 < rows_in_line {
        return Some(At {
            row: at.row + 1,
            ..at
        });
    }
    (at.line + 1 < wrapped.count()).then(|| At::line(at.line + 1))
}

fn show_body(body: &str, caret: usize, top: At, typed: usize, room: usize) -> BodyShown {
    let marks = Marks::for_room(typed, room);
    let scrolls = room > 0 && Wrapped::new(body, typed).rows_up_to(room + 1) > room;
    let width = match scrolls {
        true => typed.saturating_sub(marks.width_for(room)).max(1),
        false => typed,
    };
    let wrapped = Wrapped::new(body, width);
    let (caret_at, _) = wrapped.spot(caret);
    let mut lines = wrapped.lines();
    let top = lines.settle(top, room);
    let top = lines.keep_in_view(top, caret_at, room);
    let mut rows: Vec<BodyRow> = Vec::new();
    let mut ranges = (top.line, wrapped.rows(top.line));
    let mut at = Some(top);
    while let Some(here) = at.filter(|_| rows.len() < room) {
        if ranges.0 != here.line {
            ranges = (here.line, wrapped.rows(here.line));
        }
        let in_line = &ranges.1;
        let range = in_line[here.row.min(in_line.len() - 1)].clone();
        let starts_at = wrapped.start(here.line) + range.start;
        rows.push(BodyRow {
            text: wrapped.line(here.line)[range].to_string(),
            caret: (here == caret_at).then(|| caret - starts_at),
            mark: None,
        });
        at = next_row(&wrapped, here, in_line.len());
    }
    let (above, below) = (top != At::START, at.is_some());
    match rows.as_mut_slice() {
        [only] => only.mark = marks.of(above, below),
        [first, .., last] => {
            first.mark = marks.of(above, false);
            last.mark = marks.of(false, below);
        }
        [] => {}
    }
    BodyShown {
        rows,
        view: BodyView {
            width,
            rows: room,
            top,
        },
    }
}

const COMMIT_GAPS: usize = 4;
const FEWEST_TYPED: usize = 12;
const CURSOR: usize = 1;

fn typed_room(inner_width: usize) -> usize {
    inner_width.saturating_sub(usize::from(LABEL) + CURSOR)
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
struct Shown {
    subject: bool,
    body: usize,
    state: bool,
    problem: usize,
}

struct Wanted {
    on_subject: bool,
    body: usize,
    problem: bool,
}

fn share_rows(room: usize, wanted: &Wanted, problem_rows: usize) -> (Shown, Vec<usize>) {
    let mut left = room;
    let mut take = |most: usize| {
        let taken = most.min(left);
        left -= taken;
        taken
    };
    let typed = take(1);
    let problem_last = take(usize::from(wanted.problem));
    let other = take(1);
    let state = take(1);
    let problem_more = take(problem_rows.saturating_sub(problem_last));
    let body_more = take(wanted.body.saturating_sub(1));
    let (subject, body_first) = match wanted.on_subject {
        true => (typed, other),
        false => (other, typed),
    };
    let shown = Shown {
        subject: subject > 0,
        body: body_first + body_more,
        state: state > 0,
        problem: problem_last + problem_more,
    };
    let lost = vec![
        1 - typed,
        usize::from(wanted.problem) - problem_last,
        1 - other,
        1 - state,
        problem_rows.saturating_sub(shown.problem),
        wanted.body.saturating_sub(1).saturating_sub(body_more),
    ];
    (shown, lost)
}

struct CommitPlan {
    frame: Frame,
    keys: Keys,
    shown: Shown,
}

impl CommitPlan {
    fn rows(&self) -> usize {
        self.frame.ends.gaps
            + usize::from(self.shown.subject)
            + self.shown.body
            + usize::from(self.shown.state)
            + self.shown.problem
            + self.keys.rows.len()
    }
}

struct Refusal {
    said: String,
    dropped: usize,
}

impl Refusal {
    fn of(problem: &[String], dropped: usize, most_rows: usize) -> Refusal {
        let kept = problem.len().min(most_rows.max(1));
        let start = problem.len() - kept;
        Refusal {
            said: problem[start..].join("\n"),
            dropped: dropped + start,
        }
    }

    fn rows(&self, width: usize, most: usize) -> Vec<String> {
        if self.said.is_empty() {
            return Vec::new();
        }
        parts::said_rows(
            "",
            &self.said,
            width,
            most,
            parts::Keep::Last {
                dropped_before: self.dropped,
            },
        )
    }
}

struct Needed {
    width: usize,
    problem: usize,
    body: usize,
}

fn plan_commit(area: Rect, app: &App, refusal: &Refusal) -> Option<CommitPlan> {
    let commit = &app.commit;
    let most_rows = usize::from(area.height);
    let mut needed: Vec<Needed> = Vec::new();
    let mut tried = Vec::new();
    for Framed { frame, given_up } in every_frame(COMMIT_GAPS) {
        let width = frame.inner_width(area);
        let (problem_rows, body_rows) = match needed.iter().find(|n| n.width == width) {
            Some(known) => (known.problem, known.body),
            None => {
                let known = Needed {
                    width,
                    problem: refusal.rows(width, most_rows).len(),
                    body: Wrapped::new(&commit.body, typed_room(width)).rows_up_to(BODY_ROWS),
                };
                let rows = (known.problem, known.body);
                needed.push(known);
                rows
            }
        };
        let wanted = Wanted {
            on_subject: commit.field == Field::Subject,
            body: body_rows,
            problem: !refusal.said.is_empty(),
        };
        for (shorter, keys) in commit_keys_that_fit_both_fields(commit.field, width) {
            let below = keys.rows.len() + frame.ends.gaps;
            let most = frame.most_rows(area);
            if below > most {
                continue;
            }
            let (shown, mut loss) = share_rows(most - below, &wanted, problem_rows);
            loss.insert(1, FEWEST_TYPED.saturating_sub(typed_room(width)));
            loss.push(shorter);
            loss.extend(given_up);
            tried.push(Tried {
                loss,
                plan: CommitPlan { frame, keys, shown },
            });
        }
    }
    least_lost(tried.into_iter())
}

fn subject_spans(app: &App, room: usize, t: &Theme) -> Vec<Span> {
    let commit = &app.commit;
    let caret = commit.caret_in(Field::Subject);
    let (shown, at) = around_the_caret(&commit.subject, caret, room);
    let on_subject = commit.field == Field::Subject;
    typed_spans(&shown, on_subject.then_some(at), room, t)
}

fn body_line(row: &BodyRow, first: bool, active: bool, inner: usize, t: &Theme) -> Line<'static> {
    let label = if first { "body" } else { "" };
    let room = typed_room(inner);
    let caret = row.caret.filter(|_| active);
    let typed = field(label, typed_spans(&row.text, caret, room, t), active, t);
    match row.mark {
        Some(mark) => Line::new().extend(parts::with_mark(typed.spans, mark, inner, t, t.rail)),
        None => typed,
    }
}

pub fn commit_box(buf: &mut Buffer, area: Rect, app: &mut App) {
    let t = app.theme;
    let refusal = Refusal::of(
        &app.commit.problem,
        app.commit.dropped,
        usize::from(area.height),
    );
    let Some(plan) = plan_commit(area, app, &refusal) else {
        return;
    };
    let inner = plan.frame.inner_width(area);
    let room = typed_room(inner);
    let commit = &app.commit;
    let body = show_body(
        &commit.body,
        commit.caret_in(Field::Body),
        commit.view.top,
        room,
        plan.shown.body,
    );
    app.commit.view = body.view;
    let commit = &app.commit;
    let r = plan.frame.placed(area, plan.rows());
    let mut d = Dialog::open(buf, r, plan.frame.sides.padding, &app.commit_title(), &t);
    let width = d.inner.width;
    let on_subject = commit.field == Field::Subject;
    let gaps = plan.frame.ends.gaps;
    d.gap_if(gaps >= 4);
    if plan.shown.subject {
        d.row(field(
            "subject",
            subject_spans(app, room, &t),
            on_subject,
            &t,
        ));
    }
    d.gap_if(gaps >= 2);
    for (i, row) in body.rows.iter().enumerate() {
        d.row(body_line(row, i == 0, !on_subject, inner, &t));
    }
    d.gap_if(gaps >= 3);
    if plan.shown.state {
        d.row(staged_line(app, &t));
    }
    for said in refusal.rows(usize::from(width), plan.shown.problem) {
        d.row(Line::new().push(said, style(t.del, t.rail)));
    }
    d.gap_if(gaps >= 1);
    for line in plan.keys.lines(&t) {
        d.row(line);
    }
}

fn staged_line(app: &App, t: &Theme) -> Line<'static> {
    let staged = util::plural(app.status.staged.len(), "file staged", "files staged");
    let added = app.status.staged.iter().map(FileDiff::adds).sum();
    let removed = app.status.staged.iter().map(FileDiff::dels).sum();
    let counts = parts::counts(added, removed, t, t.rail);
    let mut state = Line::new().push(staged, style(t.text2, t.rail));
    if !counts.is_empty() {
        state = state.push("   ", style(t.text, t.rail)).extend(counts);
    }
    if app.commit.busy {
        state = state.push(" · committing…", style(t.muted, t.rail));
    }
    state
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_question_wraps_between_words_and_keeps_the_end_of_a_long_path() {
        let asking = |path: &str| Question::naming("delete the untracked file ", path, "?");
        let rows = |q: &Question, width| wrap_words(&question_words(q, width).words, width);
        assert_eq!(
            rows(&asking("notes.md"), 40),
            ["delete the untracked file notes.md?"]
        );
        assert_eq!(
            rows(&asking("notes.md"), 20),
            ["delete the untracked", "file notes.md?"]
        );
        let long = asking("a/very/long/path/to/notes.md");
        assert_eq!(
            rows(&long, 16),
            ["delete the", "untracked file", "…/to/notes.md?"]
        );
        assert_eq!(question_words(&long, 16).file_name_hidden(), 0);
        assert_eq!(question_words(&long, 40).file_name_hidden(), 0);
        assert!(rows(&long, 1).iter().all(|row| util::width(row) <= 1));
        let script = Question::naming("open ", "a-long-script-name.sh", " in its own application?");
        assert_eq!(rows(&script, 12)[1], "a-long…me.sh");
        assert_eq!(question_words(&script, 12).file_name_hidden(), 10);
        assert_eq!(question_words(&script, 20).file_name_hidden(), 2);
        assert_eq!(question_words(&script, 30).file_name_hidden(), 0);
    }

    #[test]
    fn a_question_too_tall_for_its_rows_keeps_the_words_around_the_name() {
        let cut = |question: &Question, width, rows| {
            around_the_name(&question_words(question, width), rows)
        };
        let untracked = Question::naming("delete the untracked file ", "u.txt", "?");
        assert_eq!(
            cut(&untracked, 18, 2),
            (
                vec!["… the untracked".to_string(), "file u.txt?".to_string()],
                1
            )
        );
        let kind = Question::naming(
            "",
            "l2f",
            " is a file now. Discard it and bring the link back? Its text will be lost.",
        );
        let (rows, hidden) = cut(&kind, 18, 2);
        assert_eq!(rows, ["l2f is a file now.", "Discard it and…"]);
        assert!(hidden > 0);
        let (rows, hidden) = cut(&kind, 18, 1);
        assert_eq!(rows, ["l2f is a file…"]);
        assert!(hidden > 0);
        assert_eq!(cut(&untracked, 18, 0), (Vec::new(), 5));
        let script = Question::naming(
            "open ",
            "a-script-with-a-rather-long-name-that-runs.sh",
            " in its own application?",
        );
        assert_eq!(cut(&script, 16, 2).0, ["open", "a-scrip…runs.sh…"]);
        assert_eq!(cut(&script, 16, 1).0, ["… a-scri…uns.sh…"]);
        assert_eq!(cut(&script, 6, 1).0, ["a-…sh…"]);
        let deep = Question::naming("delete the untracked file ", "a/b/c/notes.md", "?");
        assert_eq!(cut(&deep, 16, 1).0, ["…/c/notes.md?"]);
    }

    #[test]
    fn a_caution_takes_its_longest_form_that_fits_and_is_cut_with_a_mark_when_none_does() {
        let forms = [
            "1 commit exists only on this branch and would become unreachable".to_string(),
            "1 commit would become unreachable".to_string(),
        ];
        assert_eq!(caution_rows(&forms, 40, 2).1, 0);
        assert_eq!(
            caution_rows(&forms, 40, 1),
            (vec!["1 commit would become unreachable".to_string()], 1)
        );
        assert_eq!(
            caution_rows(&forms, 20, 1),
            (vec!["1 commit would…".to_string()], 2)
        );
        assert_eq!(caution_rows(&forms, 20, 0), (Vec::new(), 3));
        assert_eq!(caution_rows(&[], 20, 0), (Vec::new(), 0));
    }

    #[test]
    fn rows_are_shared_by_what_matters_most_after_a_refused_commit() {
        let wanted = |on_subject| Wanted {
            on_subject,
            body: 6,
            problem: true,
        };
        let shown = |room, on_subject, problem| share_rows(room, &wanted(on_subject), problem).0;
        assert_eq!(
            shown(1, true, 9),
            Shown {
                subject: true,
                ..Shown::default()
            }
        );
        assert_eq!(
            shown(2, false, 9),
            Shown {
                body: 1,
                problem: 1,
                ..Shown::default()
            }
        );
        assert_eq!(
            shown(4, true, 9),
            Shown {
                subject: true,
                body: 1,
                state: true,
                problem: 1,
            }
        );
        assert_eq!(shown(8, true, 3).problem, 3);
        assert_eq!(shown(8, true, 3).body, 3);
        assert_eq!(shown(40, true, 3).body, 6);
    }

    fn rows_of_shown(shown: &Shown) -> usize {
        usize::from(shown.subject) + shown.body + usize::from(shown.state) + shown.problem
    }

    #[test]
    fn what_a_frame_shows_and_loses_does_not_hang_on_the_field_in_focus() {
        for room in 0..12 {
            for problem_rows in [0, 1, 9] {
                for body in 1..=BODY_ROWS {
                    let wanted = |on_subject| Wanted {
                        on_subject,
                        body,
                        problem: problem_rows > 0,
                    };
                    let (on_subject, subject_lost) = share_rows(room, &wanted(true), problem_rows);
                    let (on_body, body_lost) = share_rows(room, &wanted(false), problem_rows);
                    let what = format!("{room} rows, {problem_rows} refused, body {body}");
                    assert_eq!(subject_lost, body_lost, "{what}");
                    assert_eq!(
                        rows_of_shown(&on_subject),
                        rows_of_shown(&on_body),
                        "{what}"
                    );
                }
            }
        }
        for width in 0..=90 {
            let forms = |field| -> Vec<(usize, usize)> {
                commit_keys_that_fit_both_fields(field, width)
                    .iter()
                    .map(|(shorter, keys)| (*shorter, keys.rows.len()))
                    .collect()
            };
            assert_eq!(forms(Field::Subject), forms(Field::Body), "{width}");
        }
    }

    #[test]
    fn a_long_subject_shows_the_text_around_its_caret() {
        let subject = "fix: the parser drops the last line of a file";
        assert_eq!(
            around_the_caret(subject, subject.len(), 20),
            (
                "…last line of a file".to_string(),
                "…last line of a file".len()
            ),
            "at the end, as before: the end of what is typed"
        );
        assert_eq!(
            around_the_caret(subject, 0, 20),
            ("fix: the parser drop…".to_string(), 0)
        );
        let last = subject.find("last").unwrap_or_default();
        let (shown, at) = around_the_caret(subject, last, 20);
        assert_eq!(shown, "… parser drops the l…");
        assert!(shown[at..].starts_with("l"), "{shown} {at}");
        assert!(util::width(&shown) <= 20 + CURSOR);
        assert_eq!(around_the_caret("short", 2, 20), ("short".to_string(), 2));
        let wide = "日本語のテキストを書く";
        for caret in (0..=wide.len()).step_by(3) {
            let (shown, at) = around_the_caret(wide, caret, 7);
            assert!(util::width(&shown) <= 7 + CURSOR, "{caret}: {shown}");
            assert!(shown.is_char_boundary(at), "{caret}: {shown} {at}");
            if caret < wide.len() {
                assert_eq!(shown[at..].chars().next(), wide[caret..].chars().next());
            }
        }
    }

    type Seen = (String, Option<usize>, Option<&'static str>);

    fn rows_of(shown: &BodyShown) -> Vec<Seen> {
        shown
            .rows
            .iter()
            .map(|row| (row.text.clone(), row.caret, row.mark))
            .collect()
    }

    fn seen(text: &str, caret: Option<usize>, mark: Option<&'static str>) -> Seen {
        (text.to_string(), caret, mark)
    }

    #[test]
    fn the_body_shows_the_row_of_its_caret_and_marks_what_is_out_of_view() {
        let body: String = (1..=10).map(|n| format!("L{n}\n")).collect::<String>() + "end";
        let at_the_end = show_body(&body, body.len(), At::START, 40, 3);
        assert_eq!(
            rows_of(&at_the_end),
            [
                seen("L9", None, Some(MORE_ABOVE)),
                seen("L10", None, None),
                seen("end", Some(3), None),
            ]
        );
        assert_eq!(at_the_end.view.width, 40 - MARKS_IN_WORDS.width_for(3));
        let line_five = body.find("L5").unwrap_or_default();
        let up = show_body(&body, line_five, at_the_end.view.top, 40, 3);
        assert_eq!(
            rows_of(&up),
            [
                seen("L5", Some(0), Some(MORE_ABOVE)),
                seen("L6", None, None),
                seen("L7", None, Some(MORE_BELOW)),
            ],
            "the caret at the top row"
        );
        let held = show_body(&body, line_five + 3, up.view.top, 40, 3);
        assert_eq!(
            held.view.top, up.view.top,
            "the view stays while the caret is in it"
        );
        let top = show_body(&body, 0, held.view.top, 40, 3);
        assert_eq!(rows_of(&top)[0], seen("L1", Some(0), None));
        assert_eq!(top.rows[2].mark, Some(MORE_BELOW));
        let one_row = show_body(&body, line_five, At::START, 40, 1);
        assert_eq!(
            rows_of(&one_row),
            [seen("L5", Some(0), Some(MARKS_IN_WORDS.both))]
        );
        let narrow = show_body(&body, line_five, At::START, 8, 1);
        assert_eq!(narrow.rows[0].mark, Some(MARKS_AS_ARROWS.both));
        assert!(narrow.view.width >= 1);
    }

    #[test]
    fn a_body_that_fits_keeps_its_whole_width_and_has_no_marks() {
        let shown = show_body("one\ntwo", 3, At::line(1), 30, 6);
        assert_eq!(
            rows_of(&shown),
            [seen("one", Some(3), None), seen("two", None, None)]
        );
        assert_eq!(
            shown.view,
            BodyView {
                width: 30,
                rows: 6,
                top: At::START
            }
        );
        assert!(show_body("one\ntwo", 3, At::START, 30, 0).rows.is_empty());
    }

    #[test]
    fn a_wrapped_line_puts_the_caret_on_the_row_that_holds_it() {
        let body = "words that wrap onto a second row 日本語 and a third";
        for caret in [0, 6, 25, 34, 37, body.len()] {
            let shown = show_body(body, caret, At::START, 30, 2);
            let with_caret: Vec<&BodyRow> = shown
                .rows
                .iter()
                .filter(|row| row.caret.is_some())
                .collect();
            assert_eq!(with_caret.len(), 1, "{caret}: {:?}", shown.rows);
            let row = with_caret[0];
            let column = row.caret.unwrap_or_default().min(row.text.len());
            assert!(row.text.is_char_boundary(column), "{caret} {row:?}");
            assert!(
                body[caret..].starts_with(&row.text[column..]),
                "{caret} {row:?}"
            );
            for row in &shown.rows {
                assert!(util::width(&row.text) <= shown.view.width, "{row:?}");
            }
        }
    }
}

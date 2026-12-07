use ratatui::buffer::Buffer;
use ratatui::layout::Rect;
use ratatui::style::{Color, Style};

use std::cell::RefCell;

use super::code;
use super::diff::{self, Marked, Painter, Row, Rows};
use super::parts::{self, Span, BAR_CELL};
use super::{bold, put, style, Areas, Line};
use crate::app::App;
use crate::blame::{BlamePage, AGE_STEPS};
use crate::branches::told;
use crate::files::{human_size, Seen};
use crate::git::blame::{BlameCommit, BlameLine, BlameRead, Blamed, BLAME_BYTES};
use crate::git::FileDiff;
use crate::paint::Paint;
use crate::reading::{Reading, ScreenRow, Window};
use crate::sideways::Sideways;
use crate::theme::{self, Theme};
use crate::util;

const STRIP: usize = 2;
const ID_WIDTH: usize = 7;
const DATE_WIDTH: usize = 11;
const FEWEST_DIGITS: usize = 4;
const POINTER: usize = 3;
const FEWEST_AUTHOR: usize = 6;
const MOST_AUTHOR: usize = 16;
const NOT_COMMITTED: [&str; 2] = ["not committed yet", "not committed"];
const GAP: &str = "   ";

pub fn summary(app: &App) -> Option<String> {
    let page = app.blame.as_ref()?;
    let mut line = format!("blame {}", parts::shown_name(&page.path));
    if let Some(blamed) = page.blamed() {
        let count = blamed.lines.len();
        let said = match page.diff {
            Some(_) => format!("line {} of {count}", page.selected_number()),
            None => util::plural(count, "line", "lines"),
        };
        line.push_str(&format!(" · {said}"));
    }
    Some(line)
}

pub fn render(buf: &mut Buffer, a: &Areas, app: &mut App) {
    let t = app.theme;
    let body = a.body;
    let wraps = app.blame_wraps;
    let Some(page) = app.blame.as_mut() else {
        return;
    };
    if body.width == 0 || body.height == 0 {
        return;
    }
    let name = parts::shown_name(&page.path);
    match &page.read {
        None => say(
            buf,
            body,
            &[("reading the blame…".into(), style(t.muted, t.body))],
        ),
        Some(Err(e)) => {
            let said = format!("could not blame {name} · {}", told(e));
            say(buf, body, &[(said, style(t.del, t.body))]);
        }
        Some(Ok(BlameRead::Lines(_))) if page.diff.is_some() => {
            let mut look = Look {
                paint: &app.paint,
                sideways: &mut app.sideways,
            };
            diff(buf, body, page, &t, &mut look)
        }
        Some(Ok(BlameRead::Lines(_))) => lines(buf, body, page, &t, wraps),
        Some(Ok(refused)) => say(buf, body, &refusal(&name, refused, &t)),
    }
}

fn say(buf: &mut Buffer, body: Rect, lines: &[(String, Style)]) {
    for (y, (text, look)) in (body.y..body.y + body.height).zip(lines) {
        put(buf, body.x, y, text, *look, body.width);
    }
}

fn refusal(name: &str, read: &BlameRead, t: &Theme) -> Vec<(String, Style)> {
    let (first, second) = match read {
        BlameRead::NotCommitted => (
            format!("{name} is not committed yet · nothing to blame"),
            "a new or untracked file has a blame once it is committed".to_string(),
        ),
        BlameRead::NotRegular => (
            format!("{name} is not a regular file · nothing to blame"),
            "blame reads a text file line by line".to_string(),
        ),
        BlameRead::Deleted => (
            format!("{name} is deleted from the working tree · nothing to blame"),
            "L lists the commits that touched it".to_string(),
        ),
        BlameRead::Binary => (
            format!("{name} is a binary file · nothing to blame"),
            "blame reads a text file line by line".to_string(),
        ),
        BlameRead::TooLarge(size) => (
            format!("{name} is {} · too large to blame here", human_size(*size)),
            format!("blame reads files up to {}", human_size(BLAME_BYTES)),
        ),
        BlameRead::Empty | BlameRead::Lines(_) => {
            (format!("{name} is empty · nothing to blame"), String::new())
        }
    };
    vec![
        (first, style(t.text, t.body)),
        (second, style(t.muted, t.body)),
    ]
}

pub fn age_colour(step: u8, t: &Theme) -> Color {
    let newest = AGE_STEPS - 1;
    match step {
        0 => t.rule,
        step if step >= newest => t.accent,
        step => theme::blend(t.accent, t.rule, f32::from(step) / f32::from(newest)),
    }
}

fn strip_colour(page: &BlamePage, line: &BlameLine, t: &Theme) -> Color {
    match line.commit {
        Some(commit) => age_colour(page.age_of(commit), t),
        None => t.add,
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Columns {
    id: bool,
    author: usize,
    date: bool,
    digits: usize,
    room: usize,
}

impl Columns {
    fn fit(width: u16, author_width: usize, count: usize) -> Columns {
        let digits = count.to_string().len().max(FEWEST_DIGITS);
        let author = author_width.clamp(FEWEST_AUTHOR, MOST_AUTHOR);
        let width = usize::from(width);
        let text_room = |meta: usize| width.saturating_sub(STRIP + meta + digits + POINTER);
        let full = ID_WIDTH + 1 + author + 1 + DATE_WIDTH + 1;
        let (id, author, date) = if text_room(full) >= 40 {
            (true, author, true)
        } else if text_room(ID_WIDTH + 1 + DATE_WIDTH + 1) >= 30 {
            (true, 0, true)
        } else if text_room(ID_WIDTH + 1) >= 16 {
            (true, 0, false)
        } else {
            (false, 0, false)
        };
        let mut columns = Columns {
            id,
            author,
            date,
            digits,
            room: 0,
        };
        columns.room = width.saturating_sub(columns.gutter());
        columns
    }

    fn meta_width(&self) -> usize {
        let mut width = 0;
        if self.id {
            width += ID_WIDTH + 1;
        }
        if self.author > 0 {
            width += self.author + 1;
        }
        if self.date {
            width += DATE_WIDTH + 1;
        }
        width
    }

    fn gutter(&self) -> usize {
        STRIP + self.meta_width() + self.digits + POINTER
    }
}

fn centred_top(text: &mut Reading, sel: usize, rows: usize, room: usize, wraps: bool) -> usize {
    if !wraps {
        return sel.saturating_sub(rows / 2);
    }
    let mut top = sel;
    let mut above = 0;
    while top > 0 {
        let height = text.rows_of(top - 1, room);
        if above + height > rows / 2 {
            break;
        }
        above += height;
        top -= 1;
    }
    top
}

fn keep_in_view(page: &mut BlamePage, rows: usize, room: usize, wraps: bool) {
    let count = page.line_count();
    page.sel = page.sel.min(count.saturating_sub(1));
    let sel = page.sel;
    let Some(text) = page.text.as_mut() else {
        return;
    };
    if rows == 0 {
        return;
    }
    text.row = 0;
    if page.centre {
        text.top = centred_top(text, sel, rows, room, wraps);
        page.centre = false;
    }
    if !wraps {
        text.top = text.top.min(count.saturating_sub(rows));
    }
    let top = text.top.min(sel);
    text.top = diff::keep_in_view(top, sel, rows, |line| match wraps {
        true => text.rows_of(line, room),
        false => 1,
    });
}

fn place(wraps: bool, columns: usize, room: usize) -> Option<String> {
    let mut sideways = Sideways::default();
    sideways.wraps = wraps;
    sideways.columns = columns;
    sideways.room = room;
    sideways.place()
}

fn lines(buf: &mut Buffer, body: Rect, page: &mut BlamePage, t: &Theme, wraps: bool) {
    let rows = usize::from(body.height.saturating_sub(2));
    let columns = Columns::fit(body.width, page.author_width, page.line_count());
    keep_in_view(page, rows, columns.room, wraps);
    let Some(text) = page.text.as_mut() else {
        return;
    };
    let window = Window {
        top: text.top,
        top_row: 0,
        height: rows,
        from: text.columns,
        room: columns.room,
        wraps,
    };
    let screen = text.screen(window);
    text.seen = Seen {
        room: columns.room,
        rows,
        longest: screen.longest,
    };
    let at = place(wraps, text.columns, columns.room);
    page.built = screen.rows.len();
    let page = &*page;
    let Some(blamed) = page.blamed() else {
        return;
    };
    let selected = page.selected_line();
    top_line(blamed, selected, usize::from(body.width), at, t)
        .draw(buf, body.x, body.y, body.width);
    for (k, shown) in screen.rows.iter().enumerate() {
        let y = body.y + 2 + k as u16;
        let row = Gutter {
            page,
            blamed,
            columns: &columns,
            writes_commit: k == 0 || (shown.first && page.blocks.starts_at(shown.line)),
        };
        row.draw(buf, Rect::new(body.x, y, body.width, 1), shown, t);
    }
}

fn commit_facts(c: &BlameCommit, now: i64) -> [String; 4] {
    let author = parts::shown(&c.author);
    let ago = util::ago_in_words(c.time, now);
    [
        format!("{author} · {} · {ago}", util::date_time(c.time)),
        format!("{author} · {} · {ago}", util::date(c.time)),
        format!("{author} · {ago}"),
        ago,
    ]
}

fn commit_spans(c: &BlameCommit, room: usize, t: &Theme) -> Vec<Span> {
    let mut left: Vec<Span> = vec![
        (c.short().to_string(), style(t.muted, t.body)),
        ("  ".into(), style(t.text, t.body)),
    ];
    left.extend(parts::subject_spans(&c.summary, t, t.body, false));
    let used = parts::spans_width(&left) + GAP.len();
    let facts = commit_facts(c, util::now_unix())
        .into_iter()
        .find(|said| used + util::width(said) <= room);
    if let Some(said) = facts {
        left.push((GAP.into(), style(t.text, t.body)));
        left.push((said, style(t.muted, t.body)));
    }
    left
}

fn not_committed_spans(line: &BlameLine, t: &Theme) -> Vec<Span> {
    vec![
        (NOT_COMMITTED[0].into(), bold(style(t.add, t.body))),
        (
            format!(" · line {} changed since the last commit", line.number),
            style(t.muted, t.body),
        ),
    ]
}

fn top_line(
    blamed: &Blamed,
    selected: Option<&BlameLine>,
    width: usize,
    at: Option<String>,
    t: &Theme,
) -> Line<'static> {
    let right: Vec<Span> = at
        .map(|said| vec![(said, style(t.muted, t.body))])
        .unwrap_or_default();
    let taken = match right.is_empty() {
        true => 0,
        false => parts::spans_width(&right) + GAP.len(),
    };
    let room = width.saturating_sub(taken);
    let left = match selected {
        Some(line) => match blamed.commit_of(line) {
            Some(c) => commit_spans(c, room, t),
            None => not_committed_spans(line, t),
        },
        None => Vec::new(),
    };
    Line::new().extend(diff::spread(left, right, width, style(t.text, t.body)))
}

struct Gutter<'a> {
    page: &'a BlamePage,
    blamed: &'a Blamed,
    columns: &'a Columns,
    writes_commit: bool,
}

impl Gutter<'_> {
    fn draw(&self, buf: &mut Buffer, at: Rect, shown: &ScreenRow, t: &Theme) {
        let Some(line) = self.blamed.lines.get(shown.line) else {
            return;
        };
        let selected = shown.line == self.page.sel;
        let bg = match selected {
            true => t.active_row,
            false => t.body,
        };
        self.line(line, shown.first, selected, bg, t)
            .draw(buf, at.x, at.y, at.width);
        let gutter = self.columns.gutter();
        if gutter >= usize::from(at.width) {
            return;
        }
        let x = at.x + gutter as u16;
        if shown.row.more_before {
            code::more_before(buf, x - 1, at.y, t, bg);
        }
        let room = (usize::from(at.width) - gutter) as u16;
        code::draw(buf, Rect::new(x, at.y, room, 1), &shown.row, t, bg);
    }

    fn line(
        &self,
        line: &BlameLine,
        first: bool,
        selected: bool,
        bg: Color,
        t: &Theme,
    ) -> Line<'static> {
        let columns = self.columns;
        let mut out = Line::new()
            .bg(bg)
            .push(BAR_CELL, style(strip_colour(self.page, line, t), bg))
            .push(" ", style(t.text, bg));
        let meta = columns.meta_width();
        if meta > 0 {
            out = out.extend(match (self.writes_commit, self.blamed.commit_of(line)) {
                (false, _) => vec![(" ".repeat(meta), style(t.text, bg))],
                (true, Some(c)) => commit_columns(c, columns, t, bg),
                (true, None) => vec![(not_committed_in(meta), style(t.add, bg))],
            });
        }
        let number = match first {
            true => format!("{:>width$}", line.number, width = columns.digits),
            false => " ".repeat(columns.digits),
        };
        let pointer = match selected && first {
            true => " › ",
            false => "   ",
        };
        out.push(number, style(t.muted, bg))
            .push(pointer, bold(style(t.text, bg)))
    }
}

fn not_committed_in(meta: usize) -> String {
    let room = meta.saturating_sub(1);
    let said = NOT_COMMITTED
        .iter()
        .find(|said| util::width(said) <= room)
        .map_or_else(
            || util::truncate(NOT_COMMITTED[1], room),
            |said| said.to_string(),
        );
    util::pad(&said, meta)
}

fn commit_columns(c: &BlameCommit, columns: &Columns, t: &Theme, bg: Color) -> Vec<Span> {
    let mut out: Vec<Span> = Vec::new();
    if columns.id {
        out.push((util::pad(c.short(), ID_WIDTH + 1), style(t.muted, bg)));
    }
    if columns.author > 0 {
        let author = parts::shown(&c.author);
        out.push((util::pad(&author, columns.author + 1), style(t.text, bg)));
    }
    if columns.date {
        out.push((
            util::pad(&util::date(c.time), DATE_WIDTH + 1),
            style(t.muted, bg),
        ));
    }
    out
}

fn landing(
    rows: &Rows,
    files: &[FileDiff],
    marked: Marked,
    room: usize,
    painter: &mut Painter,
) -> usize {
    let Some(row @ Row::Line(f, h, _)) = rows.find_line(marked) else {
        return 0;
    };
    let Some(target) = rows.index_of(row) else {
        return 0;
    };
    let start = rows.index_of(Row::Hunk(f, h)).unwrap_or(target);
    let mut height = |index: usize| match rows.at(index) {
        Some(Row::Line(f, h, l)) => painter.height(&files[f].path, &files[f].hunks[h], l),
        _ => 1,
    };
    let whole_hunk: usize = (start..=target).map(&mut height).sum();
    if whole_hunk <= room {
        return start;
    }
    let mut top = target;
    let mut above = 0;
    while top > start {
        let taller = height(top - 1);
        if above + taller > room / 2 {
            break;
        }
        above += taller;
        top -= 1;
    }
    top
}

fn diff(buf: &mut Buffer, body: Rect, page: &mut BlamePage, t: &Theme, look: &mut Look) {
    let Some(blamed) = page.blamed() else {
        return;
    };
    let Some(sha) = page.diff.as_ref().map(|d| d.sha.clone()) else {
        return;
    };
    look.sideways.follow(&format!("blame {} {sha}", page.path));
    if let Some(c) = blamed.commits.iter().find(|c| c.sha == sha) {
        Line::new()
            .extend(commit_spans(c, usize::from(body.width), t))
            .draw(buf, body.x, body.y, body.width);
    }
    let Some(shown) = page.diff.as_mut() else {
        return;
    };
    let area = diff::below(body, 2);
    let Some(files) = &shown.files else {
        say(
            buf,
            area,
            &[("reading the diff…".into(), style(t.muted, t.body))],
        );
        return;
    };
    let digits = diff::digits_of(files);
    let marked_path = shown.marked.path.clone();
    let marked = Marked {
        path: &marked_path,
        line: shown.marked.line,
    };
    let mut painter = Painter::new(
        t,
        look.paint.borrow_mut(),
        digits,
        look.sideways,
        area.width,
    );
    painter.mark(marked);
    if !shown.landed {
        let rows = Rows::new(files, files.len() > 1);
        let room = usize::from(diff::below(area, 2).height);
        shown.scroll = landing(&rows, files, marked, room, &mut painter);
        shown.landed = true;
    }
    let place = look.sideways.place();
    let total = diff::commit_files(buf, area, files, shown.scroll, place, &mut painter);
    let (room, longest) = (painter.room(), painter.longest);
    drop(painter);
    look.sideways.seen(room, longest);
    shown.scroll = shown.scroll.min(total.saturating_sub(1));
}

struct Look<'a> {
    paint: &'a RefCell<Paint>,
    sideways: &'a mut Sideways,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_author_gives_way_first_then_the_date_then_the_sha() {
        let at = |width: u16| {
            let c = Columns::fit(width, 14, 239);
            (c.id, c.author, c.date)
        };
        assert_eq!(at(164), (true, 14, true));
        assert_eq!(at(84), (true, 14, true));
        assert_eq!(at(83), (true, 0, true));
        assert_eq!(at(59), (true, 0, true));
        assert_eq!(at(58), (true, 0, false));
        assert_eq!(at(33), (true, 0, false));
        assert_eq!(at(32), (false, 0, false));
        for width in 0..200u16 {
            let c = Columns::fit(width, 14, 239);
            assert!(c.gutter() + c.room <= usize::from(width).max(c.gutter()));
            assert_eq!(c.digits, 4, "the line number always has its column");
        }
        assert_eq!(Columns::fit(164, 40, 239).author, MOST_AUTHOR);
        assert_eq!(Columns::fit(164, 0, 100_000).digits, 6);
    }

    #[test]
    fn not_committed_says_as_much_as_fits() {
        assert_eq!(not_committed_in(34).trim_end(), "not committed yet");
        assert_eq!(util::width(&not_committed_in(34)), 34);
        assert_eq!(not_committed_in(15).trim_end(), "not committed");
        assert_eq!(not_committed_in(8), "not co… ");
        assert_eq!(not_committed_in(0), "");
    }

    #[test]
    fn authors_and_subjects_show_control_and_bidi_characters_as_dots() {
        let t = Theme::from_config_text("");
        let c = BlameCommit {
            sha: "a".repeat(40),
            author: "Eve\u{1b}[31m\u{202e}Mallory".into(),
            time: 0,
            summary: "fix: \u{202e}gnorw\u{7}".into(),
            filename: "a.rs".into(),
            previous: None,
        };
        let columns = Columns::fit(200, 20, 9);
        let written: Vec<String> = commit_columns(&c, &columns, &t, t.body)
            .into_iter()
            .chain(commit_spans(&c, 200, &t))
            .map(|(said, _)| said)
            .collect();
        let all = written.concat();
        assert!(all.contains("Eve·[31m·Mallory"), "{all}");
        assert!(all.contains("fix: ·gnorw·"), "{all}");
        assert!(
            !all.chars().any(|ch| ch.is_control() || ch == '\u{202e}'),
            "{all:?}"
        );
    }

    #[test]
    fn the_strip_steps_from_grey_to_the_accent() {
        let t = Theme::from_config_text("");
        assert_eq!(age_colour(0, &t), t.rule);
        assert_eq!(age_colour(AGE_STEPS - 1, &t), t.accent);
        assert_eq!(age_colour(u8::MAX, &t), t.accent);
        let steps: Vec<Color> = (0..AGE_STEPS).map(|s| age_colour(s, &t)).collect();
        for pair in steps.windows(2) {
            assert_ne!(pair[0], pair[1], "{steps:?}");
        }
        let plain = Theme::from_config_text("[theme]\nname = \"terminal\"\n");
        assert_eq!(age_colour(AGE_STEPS - 1, &plain), plain.accent);
        assert_eq!(age_colour(2, &plain), plain.rule);
    }
}

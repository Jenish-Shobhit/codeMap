use std::cell::{RefCell, RefMut};

use ratatui::buffer::Buffer;
use ratatui::layout::Rect;
use ratatui::style::{Color, Style};

use super::parts::{self, Span};
use super::text::{self, Row as TextRow, MORE};
use super::{bold, put, style, Line};
use crate::git::diff::{Kind, LINK, PLAIN_FILE, PROGRAM, SUBMODULE};
use crate::git::{DiffLine, FileDiff, FileStatus, Hunk, LineEndings, LineKind};
use crate::paint::Paint;
use crate::scroll::{At, Lines};
use crate::sideways::Sideways;
use crate::theme::Theme;
use crate::util;

const FEWEST_DIGITS: usize = 4;
const LONGEST_SECTION: usize = 50;

pub fn digits_of<'a>(files: impl IntoIterator<Item = &'a FileDiff>) -> usize {
    let highest = files
        .into_iter()
        .flat_map(|f| &f.hunks)
        .map(|h| {
            let old = h.old_start.saturating_add(h.old_lines);
            let new = h.new_start.saturating_add(h.new_lines);
            old.max(new)
        })
        .max()
        .unwrap_or(0);
    highest.to_string().len().max(FEWEST_DIGITS)
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct RowMark {
    pub cursor: bool,
    pub selected: bool,
}

fn lines_named(hunk: &Hunk) -> (u32, u32) {
    match hunk.new_lines {
        0 => (
            hunk.old_start,
            hunk.old_start
                .saturating_add(hunk.old_lines.saturating_sub(1)),
        ),
        _ => (hunk.new_start, hunk.new_end()),
    }
}

const HUNK_MARK: &str = "@@ ";
const FEWEST_SECTION_CELLS: usize = 8;

fn heading_words(hunk: &Hunk, width: usize) -> String {
    let (range, lines) = match lines_named(hunk) {
        (start, end) if start == end => (start.to_string(), "line"),
        (start, end) => (format!("{start}–{end}"), "lines"),
    };
    let section = parts::shown(&hunk.section);
    let section = section.trim();
    if section.is_empty() {
        let longest_first = [
            format!("{HUNK_MARK}{lines} {range}"),
            format!("{HUNK_MARK}{range}"),
        ];
        return parts::longest_that_fits(&longest_first, width)
            .cloned()
            .unwrap_or_else(|| HUNK_MARK.trim_end().to_string());
    }
    let range = format!(" · {range}");
    let mark_and_range = util::width(HUNK_MARK) + util::width(&range);
    let section = util::truncate(section, LONGEST_SECTION);
    match width.checked_sub(mark_and_range) {
        Some(room) if room >= FEWEST_SECTION_CELLS.min(util::width(&section)) => {
            format!("{HUNK_MARK}{}{range}", util::truncate(&section, room))
        }
        _ => {
            let room = width.saturating_sub(util::width(HUNK_MARK));
            format!("{HUNK_MARK}{}", util::truncate(&section, room))
        }
    }
}

pub fn heading(hunk: &Hunk, width: usize, t: &Theme, bg: Color, strong: bool) -> Line<'static> {
    let look = match strong {
        true => bold(style(t.renamed, bg)),
        false => style(t.renamed, bg),
    };
    Line::new().bg(bg).push(heading_words(hunk, width), look)
}

pub fn spread(left: Vec<Span>, right: Vec<Span>, width: usize, look: Style) -> Vec<Span> {
    let right_w = parts::spans_width(&right);
    let left_w = parts::spans_width(&left);
    if right.is_empty() || right_w + 2 > width {
        return parts::clip(left, width);
    }
    let room = width - right_w - 2;
    let mut out = parts::clip(left, room);
    let used = parts::spans_width(&out).min(left_w);
    out.push((" ".repeat(width - right_w - used), look));
    out.extend(right);
    out
}

fn what_the_mode_made_it(old: u32, new: u32) -> Option<&'static str> {
    let became_a_file = Kind::of(new) == Some(Kind::File) && Kind::of(old) != Some(Kind::File);
    match (old, new) {
        (PLAIN_FILE, PROGRAM) => Some("now runs as a program"),
        (PROGRAM, PLAIN_FILE) => Some("no longer runs as a program"),
        (_, LINK) => Some("now a link"),
        (_, SUBMODULE) => Some("now a submodule"),
        _ if became_a_file => Some("now a file"),
        _ => None,
    }
}

pub fn mode_words(old: u32, new: u32) -> String {
    let numbers = format!("{old:06o} → {new:06o}");
    match what_the_mode_made_it(old, new) {
        Some(said) => format!("{said} ({numbers})"),
        None => format!("mode {numbers}"),
    }
}

fn mode_words_without_numbers(old: u32, new: u32) -> &'static str {
    what_the_mode_made_it(old, new).unwrap_or("mode changed")
}

const REPOSITORY: &str = "a repository of its own";
const ENDINGS_CHANGED: &str = "line endings changed";

fn endings_words(endings: LineEndings) -> &'static str {
    match endings {
        LineEndings::ToCrlf => "line endings changed · LF → CRLF",
        LineEndings::ToLf => "line endings changed · CRLF → LF",
        LineEndings::Mixed => ENDINGS_CHANGED,
    }
}

struct Said {
    whole: String,
    short: String,
}

impl Said {
    fn same(words: &str) -> Said {
        Said {
            whole: words.to_string(),
            short: words.to_string(),
        }
    }
}

fn what_it_became(file: &FileDiff) -> Option<Said> {
    if let Some((old, new)) = file.mode_change() {
        return Some(Said {
            whole: mode_words(old, new),
            short: mode_words_without_numbers(old, new).to_string(),
        });
    }
    if file.is_repository() {
        return Some(Said::same(REPOSITORY));
    }
    if !file.is_link() {
        return None;
    }
    Some(match file.link_target() {
        Some(target) => {
            let target = parts::shown_name(&target);
            Said {
                whole: format!("link → {}", util::path_within(&target, LONGEST_SECTION)),
                short: "link".to_string(),
            }
        }
        None => Said::same("link"),
    })
}

pub fn kind_words_longest_first(file: &FileDiff) -> Vec<String> {
    let endings = file.line_endings().map(|endings| Said {
        whole: endings_words(endings).to_string(),
        short: ENDINGS_CHANGED.to_string(),
    });
    let mut said = match (what_it_became(file), endings) {
        (Some(what), Some(endings)) => vec![
            format!("{} · {}", what.whole, endings.whole),
            format!("{} · {}", what.short, endings.short),
            what.short,
        ],
        (Some(only), None) | (None, Some(only)) => vec![only.whole, only.short],
        (None, None) => Vec::new(),
    };
    said.dedup();
    said
}

pub fn kind_of_change(file: &FileDiff) -> Option<String> {
    kind_words_longest_first(file).into_iter().next()
}

const BEFORE_THE_KIND: &str = "   ";

fn kind_said(said: String, t: &Theme) -> Vec<Span> {
    vec![
        (BEFORE_THE_KIND.into(), style(t.text, t.body)),
        (said, style(t.renamed, t.body)),
    ]
}

pub fn kind_spans(file: &FileDiff, t: &Theme) -> Vec<Span> {
    kind_of_change(file)
        .map(|said| kind_said(said, t))
        .unwrap_or_default()
}

fn with_a_kind_that_fits(
    left: &[Span],
    file: &FileDiff,
    room: usize,
    t: &Theme,
) -> Option<Vec<Span>> {
    let used = parts::spans_width(left) + util::width(BEFORE_THE_KIND);
    let said = kind_words_longest_first(file)
        .into_iter()
        .find(|said| used + util::width(said) <= room)?;
    let mut with = left.to_vec();
    with.extend(kind_said(said, t));
    Some(with)
}

const FEWEST_PATH_CELLS: usize = 8;

pub fn path_cut_to_fit(mut path_first: Vec<Span>, room: usize) -> Vec<Span> {
    let used = parts::spans_width(&path_first);
    let Some(path) = path_first.first().map(|(path, _)| path.clone()) else {
        return path_first;
    };
    if used <= room {
        return path_first;
    }
    let for_the_path = room.saturating_sub(used - util::width(&path));
    if for_the_path < FEWEST_PATH_CELLS {
        return parts::clip(path_first, room);
    }
    path_first[0].0 = util::path_within(&path, for_the_path);
    path_first
}

pub fn with_the_kind_that_fits(
    path_first: Vec<Span>,
    file: &FileDiff,
    room: usize,
    t: &Theme,
) -> Vec<Span> {
    with_a_kind_that_fits(&path_first, file, room, t)
        .unwrap_or_else(|| path_cut_to_fit(path_first, room))
}

pub fn kind_beside(
    path_first: &[Span],
    file: &FileDiff,
    right: &[Span],
    width: usize,
    t: &Theme,
) -> Option<Vec<Span>> {
    let room = match right.is_empty() {
        true => width,
        false => width.checked_sub(parts::spans_width(right) + 2)?,
    };
    let with = with_a_kind_that_fits(path_first, file, room, t)?;
    Some(spread(with, right.to_vec(), width, style(t.text, t.body)))
}

pub fn spread_with_the_kind(
    path_first: Vec<Span>,
    file: &FileDiff,
    right: Vec<Span>,
    width: usize,
    t: &Theme,
) -> Vec<Span> {
    let look = style(t.text, t.body);
    let with_a_kind = kind_beside(&path_first, file, &right, width, t)
        .or_else(|| kind_beside(&path_first, file, &[], width, t));
    if let Some(spread) = with_a_kind {
        return spread;
    }
    let beside_the_right = width
        .checked_sub(parts::spans_width(&right) + 2)
        .filter(|_| !right.is_empty());
    let whole_beside_the_right =
        beside_the_right.filter(|room| parts::spans_width(&path_first) <= *room);
    let others = parts::spans_width(&path_first[1.min(path_first.len())..]);
    let cut_beside_the_right = beside_the_right.filter(|room| *room >= others + FEWEST_PATH_CELLS);
    match whole_beside_the_right.or(cut_beside_the_right) {
        Some(room) => spread(path_cut_to_fit(path_first, room), right, width, look),
        None => path_cut_to_fit(path_first, width),
    }
}

pub fn without_text(file: &FileDiff) -> Option<String> {
    if file.binary || !file.hunks.is_empty() || file.unread.is_some() {
        return None;
    }
    if let Some(inside) = file.submodule {
        return Some(inside.words());
    }
    match file.status {
        FileStatus::Modified | FileStatus::Copied | FileStatus::KindChanged => {
            file.mode_change().map(|(old, new)| mode_words(old, new))
        }
        _ if file.is_repository() => Some(REPOSITORY.to_string()),
        _ => None,
    }
}

pub fn path_and_counts(file: &FileDiff, t: &Theme, look: Style) -> Vec<Span> {
    let mut out = path_and_counts_alone(file, t, look);
    out.extend(kind_spans(file, t));
    out
}

fn path_and_counts_alone(file: &FileDiff, t: &Theme, look: Style) -> Vec<Span> {
    let mut out: Vec<Span> = vec![(parts::shown_name(&file.path), look)];
    if let Some(old) = &file.old_path {
        let how = match file.status {
            FileStatus::Copied => "copied from",
            _ => "←",
        };
        out.push((
            format!("  {how} {}", parts::shown_name(old)),
            style(t.renamed, t.body),
        ));
    }
    let counts = parts::counts(file.adds(), file.dels(), t, t.body);
    if !counts.is_empty() {
        out.push(("   ".into(), style(t.text, t.body)));
        out.extend(counts);
    }
    out
}

pub fn path_counts_and_kind(file: &FileDiff, room: usize, t: &Theme, look: Style) -> Vec<Span> {
    with_the_kind_that_fits(path_and_counts_alone(file, t, look), file, room, t)
}

pub fn facts_at_the_right(place: Option<String>, last: Vec<Span>, t: &Theme) -> Vec<Span> {
    let mut out: Vec<Span> = Vec::new();
    if let Some(place) = place {
        out.push((place, style(t.muted, t.body)));
        if !last.is_empty() {
            out.push((" · ".into(), style(t.muted, t.body)));
        }
    }
    out.extend(last);
    out
}

pub fn hunk_of(n: usize, of: usize, t: &Theme) -> Vec<Span> {
    match of {
        0 => Vec::new(),
        _ => vec![(format!("hunk {n} of {of}"), style(t.muted, t.body))],
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Marked<'a> {
    pub path: &'a str,
    pub line: u32,
}

impl Marked<'_> {
    fn is(&self, path: &str, line: &DiffLine) -> bool {
        self.path == path && line.kind != LineKind::Del && line.new_no == Some(self.line)
    }
}

pub fn line_height(
    paint: &mut Paint,
    path: &str,
    hunk: &Hunk,
    at: usize,
    room: usize,
    wraps: bool,
) -> usize {
    if !wraps || room == 0 {
        return 1;
    }
    paint
        .text(path, hunk, at)
        .map_or(1, |text| text::wrap_ranges(text, room).len().max(1))
}

pub struct Heights<'a> {
    paint: RefMut<'a, Paint>,
    room: usize,
    wraps: bool,
}

impl<'a> Heights<'a> {
    pub fn new(paint: &'a RefCell<Paint>, sideways: &Sideways) -> Heights<'a> {
        Heights {
            paint: paint.borrow_mut(),
            room: sideways.room,
            wraps: sideways.wraps,
        }
    }

    pub fn of(&mut self, path: &str, hunk: &Hunk, at: usize) -> usize {
        line_height(&mut self.paint, path, hunk, at, self.room, self.wraps)
    }
}

pub struct Painter<'a> {
    pub t: &'a Theme,
    paint: RefMut<'a, Paint>,
    digits: usize,
    wraps: bool,
    from: usize,
    width: usize,
    pub longest: usize,
    marked: Option<Marked<'a>>,
}

struct Band {
    bg: Color,
    word: Color,
    sign: &'static str,
    sign_fg: Color,
}

fn band(kind: LineKind, mark: RowMark, t: &Theme) -> Band {
    let (plain, word, sign, sign_fg) = match kind {
        LineKind::Add => (t.add_bg, t.add_word, "+", t.add),
        LineKind::Del => (t.del_bg, t.del_word, "−", t.del),
        LineKind::Context => (t.body, t.body, " ", t.muted),
    };
    let bg = if mark.selected {
        t.selection
    } else if mark.cursor {
        t.active_row
    } else {
        plain
    };
    let word = match kind {
        LineKind::Context => bg,
        _ => word,
    };
    Band {
        bg,
        word,
        sign,
        sign_fg,
    }
}

fn number(n: Option<u32>, digits: usize) -> String {
    match n {
        Some(n) => format!("{n:>digits$}"),
        None => " ".repeat(digits),
    }
}

impl<'a> Painter<'a> {
    pub fn new(
        t: &'a Theme,
        paint: RefMut<'a, Paint>,
        digits: usize,
        sideways: &Sideways,
        width: u16,
    ) -> Painter<'a> {
        Painter {
            t,
            paint,
            digits,
            wraps: sideways.wraps,
            from: sideways.from(),
            width: usize::from(width),
            longest: 0,
            marked: None,
        }
    }

    pub fn mark(&mut self, marked: Marked<'a>) {
        self.marked = Some(marked);
    }

    fn mark_of(&self, path: &str, line: Option<&DiffLine>) -> RowMark {
        let cursor = line.is_some_and(|line| self.marked.is_some_and(|m| m.is(path, line)));
        RowMark {
            cursor,
            selected: false,
        }
    }

    pub fn gutter(&self) -> usize {
        self.digits * 2 + 4
    }

    pub fn room(&self) -> usize {
        self.width.saturating_sub(self.gutter())
    }

    pub fn height(&mut self, path: &str, hunk: &Hunk, at: usize) -> usize {
        let room = self.room();
        line_height(&mut self.paint, path, hunk, at, room, self.wraps)
    }

    fn rows_of(&mut self, path: &str, hunk: &Hunk, at: usize) -> Vec<TextRow> {
        let room = self.room();
        let (wraps, from) = (self.wraps, self.from);
        let Some(line) = self.paint.line(path, hunk, at) else {
            return Vec::new();
        };
        self.longest = self.longest.max(line.width);
        match wraps {
            true => text::wrap_ranges(line.text, room)
                .into_iter()
                .map(|range| text::piece_marked(line.text, line.spans, line.marks, range, room))
                .collect(),
            false => vec![text::cut_marked(
                line.text, line.spans, line.marks, from, room,
            )],
        }
    }

    pub fn code(
        &mut self,
        buf: &mut Buffer,
        at: Rect,
        file: Code,
        mark: RowMark,
        skip: usize,
    ) -> u16 {
        let Code { path, hunk, line } = file;
        let Some(dl) = hunk.lines.get(line) else {
            return 0;
        };
        let t = self.t;
        let look = band(dl.kind, mark, t);
        let digits = self.digits;
        let gutter = self.gutter();
        let room = self.room();
        let rows = self.rows_of(path, hunk, line);
        let first = format!(
            "{} {} ",
            number(dl.old_no, digits),
            number(dl.new_no, digits)
        );
        let blank = " ".repeat(first.len());
        let mut used = 0;
        let shown = rows.iter().enumerate().skip(skip);
        for (k, row) in shown.take(usize::from(at.height)) {
            let y = at.y + used;
            let (numbers, sign) = match k {
                0 => (first.clone(), look.sign),
                _ => (blank.clone(), " "),
            };
            Line::new()
                .bg(look.bg)
                .push(numbers, style(t.muted, look.bg))
                .push(sign, style(look.sign_fg, look.bg))
                .draw(buf, at.x, y, at.width);
            used += 1;
            if gutter >= usize::from(at.width) {
                continue;
            }
            if row.more_before {
                put(
                    buf,
                    at.x + gutter as u16 - 1,
                    y,
                    MORE,
                    style(t.muted, look.bg),
                    1,
                );
            }
            let x = at.x + gutter as u16;
            runs(buf, x, y, room, row, t, &look);
        }
        used
    }
}

fn runs(buf: &mut Buffer, x: u16, y: u16, room: usize, row: &TextRow, t: &Theme, look: &Band) {
    for run in &row.runs {
        if run.column + run.width > room {
            break;
        }
        let bg = match run.marked {
            true => look.word,
            false => look.bg,
        };
        let at = x.saturating_add(run.column as u16);
        put(
            buf,
            at,
            y,
            &run.text,
            t.syntax_style(run.kind).bg(bg),
            run.width as u16,
        );
    }
    if row.more_after && room > 0 {
        let at = x.saturating_add(room as u16 - 1);
        put(buf, at, y, MORE, style(t.muted, look.bg), 1);
    }
}

#[derive(Clone, Copy)]
pub struct Code<'a> {
    pub path: &'a str,
    pub hunk: &'a Hunk,
    pub line: usize,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Row {
    Head(usize),
    Renamed(usize),
    Binary(usize),
    Hunk(usize, usize),
    Line(usize, usize, usize),
    Gap(usize),
}

pub struct Rows<'a> {
    files: &'a [FileDiff],
    heads: bool,
}

fn file_of(row: Row) -> usize {
    match row {
        Row::Head(f)
        | Row::Renamed(f)
        | Row::Binary(f)
        | Row::Hunk(f, _)
        | Row::Line(f, _, _)
        | Row::Gap(f) => f,
    }
}

impl<'a> Rows<'a> {
    pub fn new(files: &'a [FileDiff], heads: bool) -> Rows<'a> {
        Rows { files, heads }
    }

    fn of_file(&self, f: &FileDiff) -> usize {
        let around = match self.heads {
            true => 2,
            false => 0,
        };
        around
            + usize::from(f.old_path.is_some())
            + usize::from(f.binary)
            + f.hunks.iter().map(|h| 1 + h.lines.len()).sum::<usize>()
    }

    pub fn count(&self) -> usize {
        self.files.iter().map(|f| self.of_file(f)).sum()
    }

    fn first_of(&self, file: usize) -> Option<Row> {
        let f = self.files.get(file)?;
        Some(if self.heads {
            Row::Head(file)
        } else if f.old_path.is_some() {
            Row::Renamed(file)
        } else if f.binary {
            Row::Binary(file)
        } else if !f.hunks.is_empty() {
            Row::Hunk(file, 0)
        } else {
            return self.first_of(file + 1);
        })
    }

    fn after_the_hunks(&self, file: usize) -> Option<Row> {
        match self.heads {
            true => Some(Row::Gap(file)),
            false => self.first_of(file + 1),
        }
    }

    pub fn next(&self, row: Row) -> Option<Row> {
        let file_of = |row: Row| match row {
            Row::Head(f)
            | Row::Renamed(f)
            | Row::Binary(f)
            | Row::Hunk(f, _)
            | Row::Line(f, _, _)
            | Row::Gap(f) => f,
        };
        let f = &self.files[file_of(row)];
        let hunks_from = |file: usize, h: usize| match f.hunks.get(h) {
            Some(_) => Some(Row::Hunk(file, h)),
            None => self.after_the_hunks(file),
        };
        match row {
            Row::Head(file) if f.old_path.is_some() => Some(Row::Renamed(file)),
            Row::Head(file) | Row::Renamed(file) if f.binary => Some(Row::Binary(file)),
            Row::Head(file) | Row::Renamed(file) | Row::Binary(file) => hunks_from(file, 0),
            Row::Hunk(file, h) | Row::Line(file, h, _) => {
                let next_line = match row {
                    Row::Line(_, _, l) => l + 1,
                    _ => 0,
                };
                match f.hunks[h].lines.get(next_line) {
                    Some(_) => Some(Row::Line(file, h, next_line)),
                    None => hunks_from(file, h + 1),
                }
            }
            Row::Gap(file) => self.first_of(file + 1),
        }
    }

    pub fn at(&self, index: usize) -> Option<Row> {
        let mut left = index;
        for (file, f) in self.files.iter().enumerate() {
            let rows = self.of_file(f);
            if left >= rows {
                left -= rows;
                continue;
            }
            let before =
                usize::from(self.heads) + usize::from(f.old_path.is_some()) + usize::from(f.binary);
            if left >= before {
                return Some(
                    self.in_the_hunks(file, before, left)
                        .unwrap_or(Row::Gap(file)),
                );
            }
            let mut row = self.first_of(file)?;
            for _ in 0..left {
                row = self.next(row)?;
            }
            return Some(row);
        }
        None
    }

    fn in_the_hunks(&self, file: usize, before: usize, left: usize) -> Option<Row> {
        let f = &self.files[file];
        let mut before = before;
        for (h, hunk) in f.hunks.iter().enumerate() {
            let size = 1 + hunk.lines.len();
            if left < before + size {
                return Some(match left - before {
                    0 => Row::Hunk(file, h),
                    k => Row::Line(file, h, k - 1),
                });
            }
            before += size;
        }
        None
    }

    pub fn index_of(&self, row: Row) -> Option<usize> {
        let file = file_of(row);
        let f = self.files.get(file)?;
        let before: usize = self.files[..file].iter().map(|f| self.of_file(f)).sum();
        let heads = usize::from(self.heads);
        let renamed = usize::from(f.old_path.is_some());
        let hunks_from = heads + renamed + usize::from(f.binary);
        let past = |h: usize| -> Option<usize> {
            f.hunks.get(h)?;
            Some(f.hunks[..h].iter().map(|h| 1 + h.lines.len()).sum())
        };
        let at = match row {
            Row::Head(_) if self.heads => 0,
            Row::Renamed(_) if f.old_path.is_some() => heads,
            Row::Binary(_) if f.binary => heads + renamed,
            Row::Hunk(_, h) => hunks_from + past(h)?,
            Row::Line(_, h, l) if l < f.hunks.get(h)?.lines.len() => hunks_from + past(h)? + 1 + l,
            Row::Gap(_) if self.heads => self.of_file(f) - 1,
            _ => return None,
        };
        Some(before + at)
    }

    pub fn find_line(&self, marked: Marked) -> Option<Row> {
        let (file, f) = self
            .files
            .iter()
            .enumerate()
            .find(|(_, f)| f.path == marked.path)?;
        f.hunks.iter().enumerate().find_map(|(h, hunk)| {
            let l = hunk
                .lines
                .iter()
                .position(|line| marked.is(&f.path, line))?;
            Some(Row::Line(file, h, l))
        })
    }

    pub fn hunk_at(&self, index: usize) -> Option<(usize, usize)> {
        let mut row = self.at(index)?;
        loop {
            match row {
                Row::Hunk(f, h) | Row::Line(f, h, _) => return Some((f, h)),
                _ => row = self.next(row)?,
            }
        }
    }

    pub fn lines<'b>(
        &'b self,
        mut line_height: impl FnMut(&str, &Hunk, usize) -> usize + 'b,
    ) -> Lines<impl FnMut(usize) -> usize + 'b> {
        Lines::new(self.count(), move |index| match self.at(index) {
            Some(Row::Line(f, h, l)) => {
                let file = &self.files[f];
                line_height(&file.path, &file.hunks[h], l)
            }
            _ => 1,
        })
    }

    pub fn top_in(&self, wanted: At, room: u16, painter: &mut Painter) -> At {
        self.lines(|path, hunk, at| painter.height(path, hunk, at))
            .settle(wanted, usize::from(room))
    }

    pub fn moved(&self, from: At, by: i64, heights: &mut Heights) -> At {
        self.lines(|path, hunk, at| heights.of(path, hunk, at))
            .moved(from, by)
    }

    pub fn file_at(&self, index: usize) -> Option<usize> {
        match self.at(index)? {
            Row::Head(f)
            | Row::Renamed(f)
            | Row::Binary(f)
            | Row::Hunk(f, _)
            | Row::Line(f, _, _)
            | Row::Gap(f) => Some(f),
        }
    }
}

pub fn draw_rows(buf: &mut Buffer, area: Rect, rows: &Rows, top: At, painter: &mut Painter) -> At {
    let t = painter.t;
    let top = rows.top_in(top, area.height, painter);
    let bottom = area.y.saturating_add(area.height);
    let mut y = area.y;
    let mut row = rows.at(top.line);
    let mut skip = top.row;
    while let Some(here) = row {
        if y >= bottom {
            break;
        }
        let left = Rect::new(area.x, y, area.width, bottom - y);
        let used = match here {
            Row::Head(f) => {
                let file = &rows.files[f];
                let look = bold(style(t.text, t.body));
                Line::new()
                    .extend(path_counts_and_kind(file, area.width.into(), t, look))
                    .draw(buf, area.x, y, area.width);
                1
            }
            Row::Renamed(f) => {
                let file = &rows.files[f];
                let how = match file.status {
                    FileStatus::Copied => "copied",
                    _ => "renamed",
                };
                let old = file.old_path.as_deref().unwrap_or_default();
                Line::new()
                    .push(
                        format!("{how} from {}", parts::shown_name(old)),
                        style(t.renamed, t.body),
                    )
                    .draw(buf, area.x, y, area.width);
                1
            }
            Row::Binary(_) => {
                Line::new()
                    .push("binary", style(t.modified, t.body))
                    .draw(buf, area.x, y, area.width);
                1
            }
            Row::Hunk(f, h) => {
                let hunk = &rows.files[f].hunks[h];
                heading(hunk, area.width.into(), t, t.body, false).draw(buf, area.x, y, area.width);
                1
            }
            Row::Line(f, h, l) => {
                let file = &rows.files[f];
                let code = Code {
                    path: &file.path,
                    hunk: &file.hunks[h],
                    line: l,
                };
                let mark = painter.mark_of(&file.path, file.hunks[h].lines.get(l));
                painter.code(buf, left, code, mark, std::mem::take(&mut skip))
            }
            Row::Gap(_) => 1,
        };
        y = y.saturating_add(used.max(1));
        row = rows.next(here);
    }
    top
}

pub fn draw_lines(buf: &mut Buffer, area: Rect, lines: &[Line]) -> u16 {
    let shown = lines.len().min(usize::from(area.height));
    for (k, line) in lines.iter().take(shown).enumerate() {
        line.draw(buf, area.x, area.y + k as u16, area.width);
    }
    shown as u16
}

pub fn below(area: Rect, rows: u16) -> Rect {
    let rows = rows.min(area.height);
    Rect::new(area.x, area.y + rows, area.width, area.height - rows)
}

pub fn one_file(
    buf: &mut Buffer,
    area: Rect,
    file: &FileDiff,
    top: At,
    painter: &mut Painter,
) -> At {
    draw_rows(
        buf,
        area,
        &Rows::new(std::slice::from_ref(file), false),
        top,
        painter,
    )
}

pub fn commit_files(
    buf: &mut Buffer,
    area: Rect,
    files: &[FileDiff],
    scroll: At,
    place: Option<String>,
    painter: &mut Painter,
) -> At {
    let t = painter.t;
    let rows = Rows::new(files, files.len() > 1);
    let scroll = rows.top_in(scroll, below(area, 2).height, painter);
    let shown = rows.file_at(scroll.line).unwrap_or(0);
    let Some(file) = files.get(shown) else {
        put(
            buf,
            area.x,
            area.y,
            "no files changed",
            style(t.muted, t.body),
            area.width,
        );
        return At::START;
    };
    let hunk = match rows.hunk_at(scroll.line) {
        Some((f, h)) if f == shown => h + 1,
        _ => 1,
    };
    let path = (parts::shown_name(&file.path), bold(style(t.text, t.body)));
    let mut counts = parts::counts(file.adds(), file.dels(), t, t.body);
    if !counts.is_empty() {
        counts.insert(0, ("   ".into(), style(t.text, t.body)));
    }
    let in_that_commit = (" in that commit".into(), style(t.muted, t.body));
    let with_words = [vec![path.clone(), in_that_commit], counts.clone()].concat();
    let bare = [vec![path], counts].concat();
    let right = facts_at_the_right(place, hunk_of(hunk, file.hunks.len(), t), t);
    let width = usize::from(area.width);
    let tries = [
        (&with_words, &right[..]),
        (&bare, &right[..]),
        (&with_words, &[][..]),
        (&bare, &[][..]),
    ];
    let with_a_kind = tries
        .into_iter()
        .find_map(|(left, right)| kind_beside(left, file, right, width, t));
    let head = match with_a_kind {
        Some(head) => head,
        None => spread_with_the_kind(with_words, file, right, width, t),
    };
    Line::new()
        .extend(head)
        .draw(buf, area.x, area.y, area.width);
    draw_rows(buf, below(area, 2), &rows, scroll, painter)
}

pub fn commit_line(
    short: &str,
    subject: &str,
    facts: &[String],
    width: u16,
    t: &Theme,
) -> Line<'static> {
    let mut left: Vec<Span> = vec![
        (short.to_string(), style(t.muted, t.body)),
        ("  ".into(), style(t.text, t.body)),
    ];
    left.extend(parts::subject_spans(subject, t, t.body, false));
    let room = usize::from(width).saturating_sub(parts::spans_width(&left) + 2);
    let right = facts
        .iter()
        .find(|said| util::width(said) <= room)
        .map(|said| vec![(said.clone(), style(t.muted, t.body))])
        .unwrap_or_default();
    Line::new().extend(spread(
        left,
        right,
        usize::from(width),
        style(t.text, t.body),
    ))
}

pub fn keep_in_view(
    top: usize,
    cursor: usize,
    room: usize,
    mut height: impl FnMut(usize) -> usize,
) -> usize {
    if room == 0 || cursor < top {
        return cursor;
    }
    let mut top = top.max((cursor + 1).saturating_sub(room));
    let mut used: usize = (top..=cursor).map(&mut height).sum();
    while used > room && top < cursor {
        used -= height(top);
        top += 1;
    }
    top
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::git::diff;
    use crate::history::{diff_row_count, hunk_starts};

    const RENAMED_WITH_TWO_HUNKS: &str = "diff --git a/old.rs b/new.rs
similarity index 80%
rename from old.rs
rename to new.rs
--- a/old.rs
+++ b/new.rs
@@ -1,3 +1,3 @@ fn main
 one
-two
+2
 three
@@ -10,2 +10,3 @@
 ten
+ten and a half
 eleven
";

    fn walked(rows: &Rows) -> Vec<Row> {
        let mut out = Vec::new();
        let mut row = rows.at(0);
        while let Some(here) = row {
            out.push(here);
            row = rows.next(here);
        }
        out
    }

    #[test]
    fn the_rows_of_one_file_match_the_history_counts() {
        let files = diff::parse(RENAMED_WITH_TWO_HUNKS);
        let rows = Rows::new(&files, false);
        let all = walked(&rows);
        assert_eq!(all.len(), diff_row_count(&files[0]));
        assert_eq!(all.len(), rows.count());
        assert_eq!(all[0], Row::Renamed(0));
        for start in hunk_starts(&files[0]) {
            assert!(matches!(all[start], Row::Hunk(0, _)), "{start}: {all:?}");
        }
        for (i, row) in all.iter().enumerate() {
            assert_eq!(rows.at(i), Some(*row), "{i}");
        }
        assert_eq!(rows.at(all.len()), None);
        assert_eq!(rows.hunk_at(0), Some((0, 0)));
        assert_eq!(rows.hunk_at(6), Some((0, 1)));
    }

    #[test]
    fn a_list_of_files_has_a_head_and_a_gap_around_each() {
        let mut files = diff::parse(RENAMED_WITH_TWO_HUNKS);
        files.extend(diff::parse(
            "diff --git a/b.rs b/b.rs\n--- a/b.rs\n+++ b/b.rs\n@@ -1 +1 @@\n-a\n+b\n",
        ));
        files.push(FileDiff {
            binary: true,
            hunks: Vec::new(),
            ..files[1].clone()
        });
        let rows = Rows::new(&files, true);
        let all = walked(&rows);
        assert_eq!(all.len(), rows.count());
        assert_eq!(all[0], Row::Head(0));
        assert_eq!(all[1], Row::Renamed(0));
        assert!(all.contains(&Row::Gap(0)) && all.contains(&Row::Head(1)));
        assert_eq!(
            &all[all.len() - 3..],
            [Row::Head(2), Row::Binary(2), Row::Gap(2)]
        );
        for (i, row) in all.iter().enumerate() {
            assert_eq!(rows.at(i), Some(*row), "{i}");
        }
        assert_eq!(rows.file_at(all.len() - 1), Some(2));
    }

    #[test]
    fn files_without_rows_are_passed_over() {
        let mut files = diff::parse("diff --git a/a.rs b/a.rs\nold mode 100644\nnew mode 100755\n");
        files.extend(diff::parse(RENAMED_WITH_TWO_HUNKS));
        let rows = Rows::new(&files, false);
        assert_eq!(rows.at(0), Some(Row::Renamed(1)));
        assert_eq!(walked(&rows).len(), rows.count());
    }

    #[test]
    fn the_view_follows_the_cursor_with_rows_of_any_height() {
        let one = |_: usize| 1;
        assert_eq!(keep_in_view(0, 3, 10, one), 0);
        assert_eq!(keep_in_view(0, 12, 10, one), 3);
        assert_eq!(keep_in_view(8, 5, 10, one), 5);
        let tall = |row: usize| if row == 4 { 6 } else { 1 };
        assert_eq!(keep_in_view(0, 3, 8, tall), 0);
        assert_eq!(keep_in_view(0, 5, 8, tall), 3);
        assert_eq!(keep_in_view(0, 6, 8, tall), 4);
        assert_eq!(keep_in_view(0, 4, 3, tall), 4, "a row taller than the room");
        assert_eq!(keep_in_view(2, 2, 0, one), 2);
    }

    #[test]
    fn a_heading_names_the_section_or_the_lines() {
        let files = diff::parse(RENAMED_WITH_TWO_HUNKS);
        let t = Theme::from_config_text("");
        let said = |h: &Hunk| heading(h, 80, &t, t.body, false).spans[0].0.clone();
        assert_eq!(said(&files[0].hunks[0]), "@@ fn main · 1–3");
        assert_eq!(said(&files[0].hunks[1]), "@@ lines 10–12");
        let one = diff::parse("diff --git a/a b/a\n--- a/a\n+++ b/a\n@@ -7 +7 @@\n-x\n+y\n");
        assert_eq!(said(&one[0].hunks[0]), "@@ line 7");
        let gone = diff::parse(
            "diff --git a/a b/a\ndeleted file mode 100644\n--- a/a\n+++ /dev/null\n@@ -1,3 +0,0 @@\n-x\n-y\n-z\n",
        );
        assert_eq!(
            said(&gone[0].hunks[0]),
            "@@ lines 1–3",
            "a hunk that only removes names the lines it removed"
        );
    }

    #[test]
    fn the_words_for_a_change_of_mode_name_what_the_file_became() {
        assert_eq!(
            mode_words(0o100644, 0o100755),
            "now runs as a program (100644 → 100755)"
        );
        assert_eq!(
            mode_words(0o100755, 0o100644),
            "no longer runs as a program (100755 → 100644)"
        );
        assert_eq!(
            mode_words(0o100644, 0o120000),
            "now a link (100644 → 120000)"
        );
        assert_eq!(
            mode_words(0o120000, 0o160000),
            "now a submodule (120000 → 160000)"
        );
        assert_eq!(
            mode_words(0o120000, 0o100644),
            "now a file (120000 → 100644)"
        );
        assert_eq!(
            mode_words(0o160000, 0o100755),
            "now a file (160000 → 100755)"
        );
        assert_eq!(
            mode_words(0o160000, 0o120000),
            "now a link (160000 → 120000)"
        );
        assert_eq!(
            mode_words(0o100755, 0o160000),
            "now a submodule (100755 → 160000)"
        );
        assert_eq!(mode_words(0o100664, 0o100755), "mode 100664 → 100755");
        assert_eq!(
            mode_words(0o040000, 0o100644),
            "now a file (040000 → 100644)"
        );
    }

    #[test]
    fn a_change_of_kind_says_what_the_path_became_beside_its_counts() {
        let link_to_file = "diff --git a/l2f b/l2f\ndeleted file mode 120000\nindex 4cbb553..0000000\n--- a/l2f\n+++ /dev/null\n@@ -1 +0,0 @@\n-target.txt\n\\ No newline at end of file\ndiff --git a/l2f b/l2f\nnew file mode 100644\nindex 0000000..3f899ea\n--- /dev/null\n+++ b/l2f\n@@ -0,0 +1 @@\n+now a file\n";
        let file = &diff::parse(link_to_file)[0];
        assert_eq!(
            kind_of_change(file).as_deref(),
            Some("now a file (120000 → 100644)")
        );
        let t = Theme::from_config_text("");
        let said: String = path_and_counts(file, &t, Style::default())
            .into_iter()
            .map(|(text, _)| text)
            .collect();
        assert_eq!(said, "l2f   +1 −1   now a file (120000 → 100644)");
    }

    #[test]
    fn the_kind_of_change_joins_what_the_file_is_and_its_line_endings() {
        let said = |text: &str| kind_of_change(&diff::parse(text)[0]);
        let mode_and_endings = "diff --git a/r.sh b/r.sh\nold mode 100644\nnew mode 100755\n--- a/r.sh\n+++ b/r.sh\n@@ -1 +1 @@\n-x\n+x\r\n";
        assert_eq!(
            said(mode_and_endings).as_deref(),
            Some("now runs as a program (100644 → 100755) · line endings changed · LF → CRLF")
        );
        let mixed = "diff --git a/f b/f\n--- a/f\n+++ b/f\n@@ -1,2 +1,2 @@\n-a\r\n-b\n+a\n+b\r\n";
        assert_eq!(said(mixed).as_deref(), Some("line endings changed"));
        let gone_link = "diff --git a/l b/l\ndeleted file mode 120000\n--- a/l\n+++ /dev/null\n@@ -1 +0,0 @@\n-t\n";
        assert_eq!(said(gone_link).as_deref(), Some("link"));
        let far = format!(
            "diff --git a/l b/l\nnew file mode 120000\n--- /dev/null\n+++ b/l\n@@ -0,0 +1 @@\n+/{}/end\n",
            "x".repeat(80)
        );
        assert_eq!(said(&far).as_deref(), Some("link → …/end"));
        let deep = "diff --git a/l b/l\nnew file mode 120000\n--- /dev/null\n+++ b/l\n@@ -0,0 +1 @@\n+../../a/somewhat/longer/path/to/the/target/that/it/names.txt\n";
        assert_eq!(
            said(deep).as_deref(),
            Some("link → …/longer/path/to/the/target/that/it/names.txt")
        );
        assert_eq!(said(RENAMED_WITH_TWO_HUNKS), None);
    }

    const LINK_TO_FILE: &str = "diff --git a/l2f b/l2f\ndeleted file mode 120000\nindex 4cbb553..0000000\n--- a/l2f\n+++ /dev/null\n@@ -1 +0,0 @@\n-target.txt\n\\ No newline at end of file\ndiff --git a/l2f b/l2f\nnew file mode 100644\nindex 0000000..3f899ea\n--- /dev/null\n+++ b/l2f\n@@ -0,0 +1 @@\n+now a file\n";

    fn joined(spans: &[Span]) -> String {
        spans.iter().map(|(text, _)| text.as_str()).collect()
    }

    #[test]
    fn the_kind_of_change_gives_up_its_numbers_before_its_words() {
        let file = &diff::parse(LINK_TO_FILE)[0];
        assert_eq!(
            kind_words_longest_first(file),
            ["now a file (120000 → 100644)", "now a file"]
        );
        let t = Theme::from_config_text("");
        let at = |room: usize| joined(&path_counts_and_kind(file, room, &t, Style::default()));
        assert_eq!(at(80), "l2f   +1 −1   now a file (120000 → 100644)");
        for room in [27, 30, 41] {
            assert_eq!(at(room), "l2f   +1 −1   now a file", "{room}");
        }
        assert_eq!(at(20), "l2f   +1 −1");
        let mode_and_endings = "diff --git a/r.sh b/r.sh\nold mode 100644\nnew mode 100755\n--- a/r.sh\n+++ b/r.sh\n@@ -1 +1 @@\n-x\n+x\r\n";
        assert_eq!(
            kind_words_longest_first(&diff::parse(mode_and_endings)[0]),
            [
                "now runs as a program (100644 → 100755) · line endings changed · LF → CRLF",
                "now runs as a program · line endings changed",
                "now runs as a program",
            ]
        );
        let odd_mode = "diff --git a/f b/f\nold mode 100664\nnew mode 100755\n";
        assert_eq!(
            kind_words_longest_first(&diff::parse(odd_mode)[0]),
            ["mode 100664 → 100755", "mode changed"]
        );
    }

    #[test]
    fn a_heading_head_keeps_the_kind_and_the_facts_whole_or_leaves_them_out() {
        let file = &diff::parse(LINK_TO_FILE)[0];
        let t = Theme::from_config_text("");
        let left = || vec![("l2f".to_string(), Style::default())];
        let right = || vec![("hunk 1 of 2".to_string(), Style::default())];
        let at = |width: usize| joined(&spread_with_the_kind(left(), file, right(), width, &t));
        assert_eq!(
            at(60),
            format!(
                "l2f   now a file (120000 → 100644){}hunk 1 of 2",
                " ".repeat(15)
            )
        );
        assert_eq!(at(30), "l2f   now a file   hunk 1 of 2");
        assert_eq!(at(20), "l2f   now a file");
        assert_eq!(at(12), "l2f");
    }

    #[test]
    fn a_heading_drops_its_range_whole_rather_than_cut_a_number() {
        let t = Theme::from_config_text("");
        let long = "diff --git a/a b/a\n--- a/a\n+++ b/a\n@@ -2918,8 +2918,8 @@ fn one_row_down(before: &str, now: &str) -> bool {\n-x\n+y\n";
        let hunk = &diff::parse(long)[0].hunks[0];
        let said = |width: usize| heading(hunk, width, &t, t.body, false).spans[0].0.clone();
        assert_eq!(
            said(80),
            "@@ fn one_row_down(before: &str, now: &str) -> bool { · 2918–2925"
        );
        assert_eq!(
            said(64),
            "@@ fn one_row_down(before: &str, now: &str) -> bool… · 2918–2925"
        );
        assert_eq!(said(28), "@@ fn one_row_d… · 2918–2925");
        assert_eq!(said(20), "@@ fn one_row_down(…");
        for width in 0..90 {
            let shown = said(width);
            assert!(
                shown.ends_with("2918–2925") || !shown.contains('2'),
                "{width}: {shown}"
            );
        }
        let plain = "diff --git a/a b/a\n--- a/a\n+++ b/a\n@@ -2918,8 +2918,8 @@\n-x\n+y\n";
        let hunk = &diff::parse(plain)[0].hunks[0];
        let said = |width: usize| heading(hunk, width, &t, t.body, false).spans[0].0.clone();
        assert_eq!(said(40), "@@ lines 2918–2925");
        assert_eq!(said(16), "@@ 2918–2925");
        assert_eq!(said(8), "@@");
    }

    #[test]
    fn the_numbers_grow_past_four_digits() {
        let files = diff::parse(RENAMED_WITH_TWO_HUNKS);
        assert_eq!(digits_of(&files), 4);
        let far = diff::parse(
            "diff --git a/a b/a\n--- a/a\n+++ b/a\n@@ -99998,2 +99998,3 @@\n x\n+y\n z\n",
        );
        assert_eq!(digits_of(&far), 6);
    }
}

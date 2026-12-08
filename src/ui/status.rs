use ratatui::buffer::Buffer;
use ratatui::layout::Rect;
use ratatui::style::{Color, Style};

use super::diff::{self, Code, Painter, RowMark};
use super::files::status_color;
use super::parts::{self, Span};
use super::{bold, put, style, Areas, Line, Rail};
use crate::app::{App, Focus};
use crate::git::conflict::{is_conflict_mark, InConflict};
use crate::git::tip::Track;
use crate::git::write::takes_hunks;
use crate::git::{FileDiff, FileStatus};
use crate::scroll::Lines;
use crate::status::{diff_rows, DiffRow, Group, StatusState};
use crate::theme::Theme;
use crate::util::{self, parent_dir};

const COUNTS: usize = 10;
const CLEAN: &str = "nothing to commit, working tree clean";

pub fn render(buf: &mut Buffer, a: &Areas, app: &mut App) {
    let t = app.theme;
    let body = a.body;
    if let Some((lead, text, color)) = notice(app) {
        super::said(buf, body, lead, &text, style(color, t.body));
        return;
    }
    list(buf, a.rail, app);
    if body.width == 0 {
        return;
    }
    if app.status.selected().is_none() {
        put(
            buf,
            body.x,
            body.y,
            CLEAN,
            style(t.muted, t.body),
            body.width,
        );
        return;
    }
    diff_body(buf, body, app);
}

pub(super) fn notice(app: &App) -> Option<(&'static str, String, Color)> {
    let t = app.theme;
    if app.not_a_repo() {
        let text = format!("not a git repository · {}", app.tilde(&app.root));
        return Some(("", text, t.modified));
    }
    if let Some(text) = app.no_working_folder() {
        return Some(("", text, t.modified));
    }
    if !app.repo_known || !app.status.loaded {
        return Some(("", "reading git status…".into(), t.muted));
    }
    app.status
        .error
        .as_ref()
        .map(|e| (crate::git::lead_for(e), e.clone(), t.del))
}

#[derive(Clone, Copy)]
struct Shown<'a> {
    group: Group,
    conflict: Option<&'a InConflict>,
    words: bool,
}

pub(super) fn conflict_chip(entry: &InConflict, words: bool, t: &Theme) -> Span {
    match words {
        true => parts::chip(
            &format!("{IN_CONFLICT} · {}", entry.conflict.words()),
            t.conflict,
            t,
        ),
        false => parts::chip(IN_CONFLICT, t.conflict, t),
    }
}

fn group_chip(file: &FileDiff, shown: Shown, t: &Theme) -> Span {
    match (shown.group, shown.conflict) {
        (_, Some(entry)) => conflict_chip(entry, shown.words, t),
        (Group::Staged, None) => parts::chip("staged", t.add, t),
        _ if file.status == FileStatus::Untracked => parts::chip("untracked", t.renamed, t),
        _ => parts::chip("not staged", t.modified, t),
    }
}

fn heading(file: &FileDiff, shown: Shown, t: &Theme) -> Vec<Span> {
    let mut left = diff::path_and_counts(file, t, bold(style(t.text, t.body)));
    left.push(("   ".into(), style(t.text, t.body)));
    left.push(group_chip(file, shown, t));
    if let Some(cut) = file.cut {
        left.push((format!("    {}", cut.note()), style(t.muted, t.body)));
    }
    left
}

fn without_hunks(file: &FileDiff) -> String {
    if let Some(why) = &file.unread {
        return why.says();
    }
    if let Some(said) = diff::without_text(file) {
        return said;
    }
    match file.status {
        _ if file.binary => "binary",
        FileStatus::Renamed => "renamed, content unchanged",
        FileStatus::Deleted => "deleted",
        FileStatus::Added | FileStatus::Untracked => "empty file",
        FileStatus::Modified | FileStatus::Copied | FileStatus::KindChanged => "no text changes",
    }
    .to_string()
}

const BESIDE_THE_FACTS: usize = 2;
const FEWEST_PATH_CELLS: usize = 8;

fn beside(left: &[Span], right: &[Span]) -> usize {
    let gap = match right.is_empty() {
        true => 0,
        false => BESIDE_THE_FACTS,
    };
    parts::spans_width(left) + gap + parts::spans_width(right)
}

fn fits_beside(left: &[Span], right: &[Span], width: usize) -> bool {
    beside(left, right) <= width
}

fn shorter_kind_to_fit(
    left: &[Span],
    right: &[Span],
    kinds: &[String],
    width: usize,
) -> Option<Vec<Span>> {
    if fits_beside(left, right, width) {
        return Some(left.to_vec());
    }
    let at = left
        .iter()
        .rposition(|(text, _)| Some(text) == kinds.first())?;
    let mut shorter = left.to_vec();
    kinds.iter().skip(1).find_map(|kind| {
        shorter[at].0 = kind.clone();
        fits_beside(&shorter, right, width).then(|| shorter.clone())
    })
}

fn path_cut_first(mut spans: Vec<Span>, width: usize) -> Vec<Span> {
    let Some(path) = spans.first().map(|(path, _)| path.clone()) else {
        return spans;
    };
    let others = parts::spans_width(&spans) - util::width(&path);
    let room = width.saturating_sub(others);
    if room < FEWEST_PATH_CELLS {
        return parts::clip(spans, width);
    }
    spans[0].0 = util::path_within(&path, room);
    spans
}

fn name_and_counts(file: &FileDiff, t: &Theme) -> Vec<Span> {
    let mut spans = vec![(parts::shown_name(&file.path), bold(style(t.text, t.body)))];
    let counts = parts::counts(file.adds(), file.dels(), t, t.body);
    if !counts.is_empty() {
        spans.push(("   ".into(), style(t.text, t.body)));
        spans.extend(counts);
    }
    spans
}

pub(super) struct TopLeft {
    pub(super) with_words: Vec<Span>,
    pub(super) with_chip: Vec<Span>,
}

pub(super) struct TopRight {
    pub(super) place: Option<String>,
    pub(super) long: Vec<Span>,
    pub(super) short: Vec<Span>,
}

pub(super) fn fitted_top_row(
    file: &FileDiff,
    left: TopLeft,
    right: TopRight,
    width: usize,
    t: &Theme,
) -> Vec<Span> {
    let no_chip = diff::path_and_counts(file, t, bold(style(t.text, t.body)));
    let kinds = diff::kind_words_longest_first(file);
    let place = || right.place.clone();
    let facts = |last: &[Span]| diff::facts_at_the_right(place(), last.to_vec(), t);
    let whole = [
        (&left.with_words, facts(&right.long)),
        (&left.with_words, facts(&right.short)),
        (&left.with_chip, facts(&right.short)),
        (&no_chip, facts(&right.short)),
    ];
    let look = style(t.text, t.body);
    for (left, right) in whole {
        if fits_beside(left, &right, width) {
            return diff::spread(left.clone(), right, width, look);
        }
    }
    for right in [facts(&right.short), facts(&[]), Vec::new()] {
        if let Some(left) = shorter_kind_to_fit(&no_chip, &right, &kinds, width) {
            return diff::spread(left, right, width, look);
        }
    }
    let bare = name_and_counts(file, t);
    match fits_beside(&bare, &[], width) {
        true => diff::spread(bare, Vec::new(), width, look),
        false => path_cut_first(bare, width),
    }
}

fn tint(buf: &mut Buffer, at: Rect, from: usize, color: Color) {
    let right = at.x.saturating_add(at.width);
    for y in at.y..at.y.saturating_add(at.height) {
        for x in at.x.saturating_add(from as u16)..right {
            buf[(x, y)].set_fg(color);
        }
    }
}

fn diff_body(buf: &mut Buffer, body: Rect, app: &mut App) {
    let t = app.theme;
    let group = app.status.selected_group();
    let conflict = app.status.selected_conflict();
    let focused = app.status.focus == Focus::Body;
    let cursor = app.status.scroll;
    let under_cursor = app.status.hunk_at_cursor();
    let Some(file) = app.status.selected() else {
        return;
    };
    app.sideways
        .follow(&format!("status {group:?} {}", file.path));
    let hunks = match takes_hunks(file) {
        true => file.hunks.len(),
        false => 0,
    };
    let hunk = diff::hunk_of(under_cursor.map_or(0, |h| h + 1), hunks, &t);
    let shown = |words: bool| Shown {
        group,
        conflict,
        words,
    };
    let left = TopLeft {
        with_words: heading(file, shown(true), &t),
        with_chip: heading(file, shown(false), &t),
    };
    let right = TopRight {
        place: app.sideways.place(),
        long: hunk.clone(),
        short: hunk,
    };
    let top_line = fitted_top_row(file, left, right, usize::from(body.width), &t);
    Line::new()
        .extend(top_line)
        .draw(buf, body.x, body.y, body.width);
    if file.hunks.is_empty() {
        let (said, color) = match conflict {
            Some(entry) => (entry.about(), t.conflict),
            None if file.binary || file.unread.is_some() => (without_hunks(file), t.modified),
            None => (without_hunks(file), t.muted),
        };
        let below = diff::below(body, 2);
        super::said(buf, below, "", &said, style(color, t.body));
        return;
    }
    let area = Rect::new(
        body.x,
        body.y.saturating_add(2),
        body.width,
        body.height.saturating_sub(2),
    );
    let rows = diff_rows(file);
    let digits = diff::digits_of([file]);
    let mut painter = Painter::new(
        &t,
        app.paint.borrow_mut(),
        digits,
        &app.sideways,
        area.width,
    );
    let room = usize::from(area.height);
    let mut lines = Lines::new(rows.len(), |i| match rows[i] {
        DiffRow::Hunk(_) => 1,
        DiffRow::Line(h, l) => painter.height(&file.path, &file.hunks[h], l),
    });
    let settled = lines.settle(app.status.top, room);
    let top = lines.keep_line_in_view(settled, cursor, room);
    let bottom = area.y.saturating_add(area.height);
    let mut y = area.y;
    let mut skip = top.row;
    for (i, row) in rows.iter().enumerate().skip(top.line) {
        if y >= bottom {
            break;
        }
        let is_cursor = focused && i == cursor;
        let left = Rect::new(area.x, y, area.width, bottom - y);
        let used = match *row {
            DiffRow::Hunk(h) => {
                let bg = match is_cursor {
                    true => t.active_row,
                    false => t.body,
                };
                let strong = focused && hunks > 0 && under_cursor == Some(h);
                let width = usize::from(area.width);
                diff::heading(&file.hunks[h], width, &t, bg, strong)
                    .draw(buf, area.x, y, area.width);
                1
            }
            DiffRow::Line(h, l) => {
                let code = Code {
                    path: &file.path,
                    hunk: &file.hunks[h],
                    line: l,
                };
                let mark = RowMark {
                    cursor: is_cursor,
                    selected: false,
                };
                let used = painter.code(buf, left, code, mark, std::mem::take(&mut skip));
                if conflict.is_some() && is_conflict_mark(&file.hunks[h].lines[l].text) {
                    let marked = Rect::new(area.x, y, area.width, used);
                    tint(buf, marked, painter.gutter(), t.conflict);
                }
                used
            }
        };
        y = y.saturating_add(used.max(1));
    }
    let (room, longest) = (painter.room(), painter.longest);
    drop(painter);
    app.sideways.seen(room, longest);
    app.sideways.height = usize::from(area.height);
    app.status.top = top;
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum ListRow {
    Title(String),
    Folder(String),
    File(usize),
    Gap,
}

fn group<'a>(
    rows: &mut Vec<ListRow>,
    title: &str,
    paths: impl ExactSizeIterator<Item = &'a str>,
    first: usize,
) {
    rows.push(ListRow::Title(format!("{title} · {}", paths.len())));
    by_folder_of(rows, paths, first);
}

pub(super) fn by_folder(rows: &mut Vec<ListRow>, files: &[FileDiff], first: usize) {
    by_folder_of(rows, files.iter().map(|f| f.path.as_str()), first);
}

fn paths(files: &[FileDiff]) -> impl ExactSizeIterator<Item = &str> {
    files.iter().map(|f| f.path.as_str())
}

const IN_CONFLICT: &str = "in conflict";
const STAGED: &str = "staged";
const NOT_STAGED: &str = "not staged";

fn by_folder_of<'a>(rows: &mut Vec<ListRow>, paths: impl Iterator<Item = &'a str>, first: usize) {
    let mut folder = None;
    for (i, path) in paths.enumerate() {
        let parent = parent_dir(path);
        if folder != Some(parent) {
            folder = Some(parent);
            rows.push(ListRow::Folder(if parent.is_empty() {
                "./".to_string()
            } else {
                format!("{parent}/")
            }));
        }
        rows.push(ListRow::File(first + i));
    }
}

fn list_rows(status: &StatusState) -> Vec<ListRow> {
    let mut rows = Vec::new();
    let conflicts = status.conflicts.len();
    if conflicts > 0 {
        let names = status.conflicts.iter().map(InConflict::path);
        group(&mut rows, IN_CONFLICT, names, 0);
        rows.push(ListRow::Gap);
    }
    group(&mut rows, STAGED, paths(&status.staged), conflicts);
    rows.push(ListRow::Gap);
    let first_not_staged = conflicts + status.staged.len();
    group(
        &mut rows,
        NOT_STAGED,
        paths(&status.unstaged),
        first_not_staged,
    );
    rows
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Slot<'a> {
    Title { title: &'a str, more_above: bool },
    Folder { name: &'a str, more_above: bool },
    File(usize),
    Gap,
    MoreBelow,
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct Window {
    top: usize,
    end: usize,
    pinned: Vec<usize>,
    below: bool,
}

impl Window {
    fn shows(&self, at: usize) -> bool {
        self.top <= at && at < self.end
    }

    fn hides_rows_above(&self) -> bool {
        (0..self.top).any(|row| !self.pinned.contains(&row))
    }
}

fn is_title(row: &ListRow) -> bool {
    matches!(row, ListRow::Title(_))
}

fn is_folder(row: &ListRow) -> bool {
    matches!(row, ListRow::Folder(_))
}

fn headings_over(rows: &[ListRow], top: usize) -> Vec<usize> {
    let above = &rows[..top];
    let title = || above.iter().rposition(is_title);
    match rows.get(top) {
        Some(ListRow::File(_)) => title()
            .into_iter()
            .chain(above.iter().rposition(is_folder))
            .collect(),
        Some(ListRow::Folder(_)) => title().into_iter().collect(),
        _ => Vec::new(),
    }
}

fn laid_out(rows: &[ListRow], top: usize, height: usize) -> Window {
    let mut pinned = headings_over(rows, top);
    pinned.truncate(height.saturating_sub(1));
    let room = height.saturating_sub(pinned.len()).max(1);
    let (end, below) = match rows.len() - top {
        left if left <= room => (rows.len(), false),
        _ if room >= 2 => (top + room - 1, true),
        _ => (top + room, false),
    };
    Window {
        top,
        end,
        pinned,
        below,
    }
}

fn with_context(rows: &[ListRow], window: &Window, at: usize) -> bool {
    let after = at + 1 >= rows.len() || at + 1 < window.end;
    let before = at == 0 || at > window.top || window.pinned.contains(&(at - 1));
    window.shows(at) && after && before
}

fn last_top(rows: &[ListRow], height: usize) -> usize {
    let n = rows.len();
    (n.saturating_sub(height)..n)
        .find(|&top| rows[top] != ListRow::Gap && laid_out(rows, top, height).end == n)
        .unwrap_or(n - 1)
}

fn following(rows: &[ListRow], at: usize, top: usize, height: usize, last: usize) -> usize {
    let good = |top: usize| with_context(rows, &laid_out(rows, top, height), at);
    if good(top) {
        return top;
    }
    let shows = |top: usize| laid_out(rows, top, height).shows(at);
    let tops = (at.saturating_sub(height)..=at.min(last)).filter(|&top| rows[top] != ListRow::Gap);
    let closest = |fits: &dyn Fn(usize) -> bool| {
        tops.clone()
            .filter(|&candidate| fits(candidate))
            .min_by_key(|&candidate| candidate.abs_diff(top))
    };
    closest(&good)
        .or_else(|| closest(&shows))
        .unwrap_or(at.min(last))
}

fn slot(row: &ListRow) -> Slot<'_> {
    match row {
        ListRow::Title(title) => Slot::Title {
            title,
            more_above: false,
        },
        ListRow::Folder(name) => Slot::Folder {
            name,
            more_above: false,
        },
        ListRow::File(i) => Slot::File(*i),
        ListRow::Gap => Slot::Gap,
    }
}

fn mark_more_above(slots: &mut [Slot]) {
    let headings = slots
        .iter()
        .take_while(|s| matches!(s, Slot::Title { .. } | Slot::Folder { .. }))
        .count();
    if let Some(Slot::Title { more_above, .. } | Slot::Folder { more_above, .. }) =
        headings.checked_sub(1).map(|last| &mut slots[last])
    {
        *more_above = true;
    }
}

fn slots_of<'a>(rows: &'a [ListRow], window: &Window) -> Vec<Slot<'a>> {
    let shown = window.pinned.iter().copied().chain(window.top..window.end);
    let mut slots: Vec<Slot> = shown.map(|row| slot(&rows[row])).collect();
    if window.hides_rows_above() {
        mark_more_above(&mut slots);
    }
    if window.below {
        slots.push(Slot::MoreBelow);
    }
    slots
}

pub(super) fn visible(
    rows: &[ListRow],
    selected: usize,
    top: usize,
    height: usize,
) -> (usize, Vec<Slot<'_>>) {
    let n = rows.len();
    if height == 0 || n == 0 {
        return (top, Vec::new());
    }
    if n <= height {
        return (0, slots_of(rows, &laid_out(rows, 0, height)));
    }
    let last = last_top(rows, height);
    let mut kept = top.min(last);
    if rows[kept] == ListRow::Gap {
        kept += 1;
    }
    let at = rows.iter().position(|r| *r == ListRow::File(selected));
    let top = match at {
        Some(at) => following(rows, at, kept, height, last),
        None => kept,
    };
    let no_file_above = !rows[..top].iter().any(|r| matches!(r, ListRow::File(_)));
    let fits_from_the_top = at.is_some_and(|at| with_context(rows, &laid_out(rows, 0, height), at));
    let top = match no_file_above && fits_from_the_top {
        true => 0,
        false => top,
    };
    let window = laid_out(rows, top, height);
    let from_the_top = laid_out(rows, 0, height);
    match window.hides_rows_above() || from_the_top.end != window.end {
        true => (window.top, slots_of(rows, &window)),
        false => (0, slots_of(rows, &from_the_top)),
    }
}

pub(super) fn folder_heading(name: &str, room: usize) -> String {
    util::path_within(&parts::shown_name(name), room)
}

pub(super) fn folder_line(name: &str, more_above: bool, width: usize, t: &Theme) -> Line<'static> {
    let room = match more_above {
        true => width.saturating_sub(util::width(parts::MORE_ABOVE) + parts::BESIDE_THE_MARK),
        false => width,
    };
    let left = Line::new().push(folder_heading(name, room), style(t.muted, t.rail));
    with_more_above(left, more_above, width, t)
}

pub(super) fn more_below(width: usize, t: &Theme) -> Line<'static> {
    Line::new().extend(parts::with_mark(
        Vec::new(),
        parts::MORE_BELOW,
        width,
        t,
        t.rail,
    ))
}

fn with_more_above(
    line: Line<'static>,
    more_above: bool,
    width: usize,
    t: &Theme,
) -> Line<'static> {
    if !more_above {
        return line;
    }
    let marked = parts::with_mark(line.spans, parts::MORE_ABOVE, width, t, t.rail);
    Line::new().extend(marked)
}

struct Columns {
    name: usize,
    counts: usize,
    bar: usize,
}

impl Columns {
    fn fit(width: usize, widest_counts: usize) -> Columns {
        let bar = match width {
            w if w >= 40 => 8,
            w if w >= 30 => 4,
            _ => 0,
        };
        let after_bar = usize::from(bar > 0);
        let counts = COUNTS.max(widest_counts + 1);
        Columns {
            name: width.saturating_sub(2 + counts + bar + after_bar).max(4),
            counts,
            bar,
        }
    }
}

fn counts_width(file: &FileDiff, t: &Theme) -> usize {
    match file.binary {
        true => 3,
        false => parts::spans_width(&parts::counts(file.adds(), file.dels(), t, t.rail)),
    }
}

struct Mark {
    selected: bool,
    focused: bool,
}

fn file_line(
    file: &FileDiff,
    columns: &Columns,
    largest: usize,
    mark: Mark,
    t: &Theme,
) -> Line<'static> {
    let bg = if mark.selected { t.active_row } else { t.rail };
    let name = parts::shown_name(util::file_name(&file.path));
    let name_style = if mark.selected && mark.focused {
        bold(style(t.text, bg))
    } else {
        style(t.text, bg)
    };
    let line = Line::new()
        .bg(bg)
        .push(
            format!("{} ", file.status.letter()),
            style(status_color(t, file.status), bg),
        )
        .push(parts::name_column(&name, columns.name), name_style);
    if file.binary {
        return line.push(util::pad("bin", columns.counts), style(t.modified, bg));
    }
    let counts = parts::counts(file.adds(), file.dels(), t, bg);
    let line = line.extend(parts::fill_to(counts, columns.counts, style(t.text, bg)));
    match columns.bar {
        0 => line,
        cells => line.extend(parts::bar(file.adds(), file.dels(), largest, cells, t, bg)),
    }
}

const CONFLICT_LETTER: &str = "U ";
const BEFORE_THE_WORDS: &str = " ";

fn name_and_its_words(name: &str, words: &str, name_room: usize, width: usize) -> Vec<String> {
    let room = width.saturating_sub(util::width(CONFLICT_LETTER));
    let name_column = name_room.max(util::width(name));
    let with_words = name_column + util::width(BEFORE_THE_WORDS) + util::width(words);
    match (with_words <= room, util::width(name) <= room) {
        (true, _) => vec![
            util::pad(name, name_column),
            BEFORE_THE_WORDS.to_string(),
            words.to_string(),
        ],
        (false, true) => vec![name.to_string()],
        (false, false) => vec![util::path_within(name, room)],
    }
}

fn conflict_line(
    entry: &InConflict,
    name_room: usize,
    width: usize,
    mark: Mark,
    t: &Theme,
) -> Line<'static> {
    let bg = if mark.selected { t.active_row } else { t.rail };
    let name = parts::shown_name(util::file_name(entry.path()));
    let name_style = if mark.selected && mark.focused {
        bold(style(t.text, bg))
    } else {
        style(t.text, bg)
    };
    let looks = [name_style, style(t.text, bg), style(t.text2, bg)];
    let shown = name_and_its_words(&name, entry.conflict.words(), name_room, width);
    let line = Line::new()
        .bg(bg)
        .push(CONFLICT_LETTER, style(t.conflict, bg));
    shown
        .into_iter()
        .zip(looks)
        .fold(line, |line, (text, look)| line.push(text, look))
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(super) struct Unseen {
    folder: bool,
    group: bool,
    above: bool,
    below: bool,
}

impl Unseen {
    fn any(self) -> bool {
        self.folder || self.group || self.above || self.below
    }

    fn more(self) -> &'static str {
        match (self.above, self.below) {
            (true, true) => "↑↓",
            (true, false) => "↑",
            (false, true) => "↓",
            (false, false) => "",
        }
    }
}

fn is_marked_above(slot: &Slot) -> bool {
    matches!(
        slot,
        Slot::Title {
            more_above: true,
            ..
        } | Slot::Folder {
            more_above: true,
            ..
        }
    )
}

pub(super) fn what_the_rows_cannot_show(
    rows: &[ListRow],
    top: usize,
    height: usize,
    slots: &[Slot],
) -> Vec<Unseen> {
    if height == 0 || rows.is_empty() {
        return vec![Unseen::default(); slots.len()];
    }
    let window = laid_out(rows, top, height);
    let above = window.hides_rows_above() && !slots.iter().any(is_marked_above);
    let below = window.end < rows.len() && !slots.contains(&Slot::MoreBelow);
    let last = slots.len().saturating_sub(1);
    let (mut title_seen, mut folder_seen) = (false, false);
    let mut unseen = Vec::with_capacity(slots.len());
    for (at, slot) in slots.iter().enumerate() {
        unseen.push(match slot {
            Slot::File(_) => Unseen {
                folder: !folder_seen,
                group: !title_seen,
                above: above && at == 0,
                below: below && at == last,
            },
            _ => Unseen::default(),
        });
        match slot {
            Slot::Title { .. } => (title_seen, folder_seen) = (true, false),
            Slot::Folder { .. } => folder_seen = true,
            _ => {}
        }
    }
    unseen
}

const GROUP_WORDS: [(Group, &str); 2] = [(Group::Staged, STAGED), (Group::NotStaged, NOT_STAGED)];

fn group_words(group: Group, t: &Theme, bg: Color) -> Option<Span> {
    let (_, words) = GROUP_WORDS.iter().find(|(named, _)| *named == group)?;
    let color = match group {
        Group::Staged => t.add,
        _ => t.modified,
    };
    Some((words.to_string(), style(color, bg)))
}

struct Alone<'a> {
    letter: Span,
    path: &'a str,
    name_look: Style,
    bg: Color,
    unseen: Unseen,
}

struct Piece {
    given_up_at: usize,
    spans: Vec<Span>,
}

const BESIDE_A_PIECE: &str = "  ";

fn pieces_after_giving_up(pieces: &[Piece], levels: usize, look: Style) -> Vec<Span> {
    let mut right: Vec<Span> = Vec::new();
    let shown = pieces
        .iter()
        .filter(|piece| piece.given_up_at > levels && !piece.spans.is_empty());
    for piece in shown {
        if !right.is_empty() {
            right.push((BESIDE_A_PIECE.into(), look));
        }
        right.extend(piece.spans.iter().cloned());
    }
    right
}

fn alone_line(row: Alone, pieces: &[Piece], width: usize, t: &Theme) -> Line<'static> {
    let look = style(t.text, row.bg);
    let shown = match row.unseen.folder {
        true => parts::shown_name(row.path),
        false => parts::shown_name(util::file_name(row.path)),
    };
    let lead = util::width(&row.letter.0);
    let room_beside = |right: &[Span]| width.saturating_sub(lead + beside(&[], right));
    let whole_name_in = |room: usize| match row.unseen.folder {
        true => util::path_end(&shown, room),
        false => (util::width(&shown) <= room).then(|| shown.clone()),
    };
    let most_given_up = pieces.iter().map(|p| p.given_up_at).max().unwrap_or(0);
    let fitted = (0..most_given_up).find_map(|levels| {
        let right = pieces_after_giving_up(pieces, levels, look);
        whole_name_in(room_beside(&right)).map(|name| (name, right))
    });
    let (name, right) = fitted.unwrap_or_else(|| {
        let right = pieces_after_giving_up(pieces, most_given_up.saturating_sub(1), look);
        let name = util::path_within(&shown, room_beside(&right));
        (name, right)
    });
    let left = vec![row.letter, (name, row.name_look)];
    Line::new()
        .bg(row.bg)
        .extend(diff::spread(left, right, width, look))
}

const FIRST_GIVEN_UP: usize = 1;
const THEN: usize = 2;
const NEVER_GIVEN_UP: usize = 3;

fn more_piece(unseen: Unseen, t: &Theme, bg: Color) -> Piece {
    let spans = match unseen.more() {
        "" => Vec::new(),
        more => vec![(more.to_string(), style(t.text2, bg))],
    };
    Piece {
        given_up_at: NEVER_GIVEN_UP,
        spans,
    }
}

fn file_alone(
    file: &FileDiff,
    group: Group,
    unseen: Unseen,
    mark: Mark,
    around: &Around,
) -> Line<'static> {
    let t = around.t;
    let bg = if mark.selected { t.active_row } else { t.rail };
    let counts = match file.binary {
        true => vec![("bin".to_string(), style(t.modified, bg))],
        false => parts::counts(file.adds(), file.dels(), t, bg),
    };
    let pieces = match unseen.group {
        true => [
            Piece {
                given_up_at: FIRST_GIVEN_UP,
                spans: counts,
            },
            Piece {
                given_up_at: THEN,
                spans: group_words(group, t, bg).into_iter().collect(),
            },
            more_piece(unseen, t, bg),
        ],
        false => [
            Piece {
                given_up_at: THEN,
                spans: counts,
            },
            Piece {
                given_up_at: FIRST_GIVEN_UP,
                spans: match (file.binary, around.bar) {
                    (true, _) | (false, 0) => Vec::new(),
                    (false, cells) => {
                        parts::bar(file.adds(), file.dels(), around.largest, cells, t, bg)
                    }
                },
            },
            more_piece(unseen, t, bg),
        ],
    };
    let row = Alone {
        letter: (
            format!("{} ", file.status.letter()),
            style(status_color(t, file.status), bg),
        ),
        path: &file.path,
        name_look: name_look(&mark, t, bg),
        bg,
        unseen,
    };
    alone_line(row, &pieces, around.width, t)
}

fn conflict_alone(
    entry: &InConflict,
    unseen: Unseen,
    mark: Mark,
    around: &Around,
) -> Line<'static> {
    let t = around.t;
    let bg = if mark.selected { t.active_row } else { t.rail };
    let pieces = [
        Piece {
            given_up_at: THEN,
            spans: vec![(entry.conflict.words().to_string(), style(t.text2, bg))],
        },
        more_piece(unseen, t, bg),
    ];
    let row = Alone {
        letter: ("U ".to_string(), style(t.conflict, bg)),
        path: entry.path(),
        name_look: name_look(&mark, t, bg),
        bg,
        unseen,
    };
    alone_line(row, &pieces, around.width, t)
}

struct Around<'a> {
    t: &'a Theme,
    width: usize,
    largest: usize,
    bar: usize,
}

fn name_look(mark: &Mark, t: &Theme, bg: Color) -> Style {
    match mark.selected && mark.focused {
        true => bold(style(t.text, bg)),
        false => style(t.text, bg),
    }
}

fn conflict_name_room(conflicts: &[InConflict], width: usize, columns: &Columns) -> usize {
    let words = conflicts
        .iter()
        .map(|c| util::width(c.conflict.words()))
        .max()
        .unwrap_or(0);
    columns.name.min(width.saturating_sub(3 + words)).max(4)
}

fn title_line(title: &str, files: &[FileDiff], columns: &Columns, t: &Theme) -> Line<'static> {
    if title.starts_with(IN_CONFLICT) {
        return Line::new().push(title.to_string(), bold(style(t.conflict, t.rail)));
    }
    let color = match title.starts_with(STAGED) {
        true => t.add,
        false => t.modified,
    };
    let added = files.iter().map(FileDiff::adds).sum();
    let removed = files.iter().map(FileDiff::dels).sum();
    Line::new()
        .push(
            util::pad(title, columns.name + 2),
            bold(style(color, t.rail)),
        )
        .extend(parts::counts(added, removed, t, t.rail))
}

fn shares<const KINDS: usize>(counts: [usize; KINDS], cells: usize) -> [usize; KINDS] {
    let total: usize = counts.iter().sum();
    let mut out = [0usize; KINDS];
    if total == 0 || cells == 0 {
        return out;
    }
    let mut rest: Vec<(usize, usize)> = Vec::new();
    for (i, &n) in counts.iter().enumerate() {
        let exact = n * cells;
        out[i] = match n {
            0 => 0,
            _ => (exact / total).max(1),
        };
        rest.push((exact % total, i));
    }
    rest.sort_by(|a, b| b.0.cmp(&a.0).then(a.1.cmp(&b.1)));
    let mut used: usize = out.iter().sum();
    for &(_, i) in rest.iter().filter(|(_, i)| counts[*i] > 0).cycle() {
        if used >= cells {
            break;
        }
        out[i] += 1;
        used += 1;
    }
    while used > cells {
        let biggest = (0..KINDS).filter(|&i| out[i] > 1).max_by_key(|&i| out[i]);
        let Some(i) = biggest.or_else(|| (0..KINDS).rfind(|&i| out[i] > 0)) else {
            break;
        };
        out[i] -= 1;
        used -= 1;
    }
    out
}

fn branch_line(app: &App, width: usize, t: &Theme) -> Line<'static> {
    let bg = t.rail;
    let branch = app.repo.as_ref().and_then(|r| r.branch.as_deref());
    let rebased = app.status.doing.as_ref().and_then(|d| d.rebased_branch());
    if let (None, Some(rebased)) = (branch, rebased) {
        let (text, look) = parts::chip(rebased, t.accent, t);
        return Line::new()
            .push(text, look)
            .push("  HEAD detached", style(t.muted, bg));
    }
    let Some(branch) = branch else {
        let (text, look) = parts::chip("HEAD", t.modified, t);
        return Line::new()
            .push(text, look)
            .push("  detached, on no branch", style(t.muted, bg));
    };
    let chip = parts::chip(branch, t.accent, t);
    let gap = (BESIDE_THE_BRANCH.to_string(), style(t.text, bg));
    let with_the_chip = |beside: Vec<Span>| match beside.is_empty() {
        true => vec![chip.clone()],
        false => [vec![chip.clone(), gap.clone()], beside].concat(),
    };
    let fitted = beside_the_branch_longest_first(app.status.tip.upstream.as_ref(), t)
        .into_iter()
        .map(with_the_chip)
        .find(|spans| parts::spans_width(spans) <= width)
        .unwrap_or_else(|| vec![chip_cut_to(branch, width, t)]);
    Line::new().extend(fitted)
}

const BESIDE_THE_BRANCH: &str = "  ";

fn chip_cut_to(branch: &str, width: usize, t: &Theme) -> Span {
    let room = width.saturating_sub(parts::chip_width(""));
    parts::chip(
        &util::truncate_middle(&parts::shown(branch), room),
        t.accent,
        t,
    )
}

fn beside_the_branch_longest_first(upstream: Option<&Track>, t: &Theme) -> Vec<Vec<Span>> {
    let bg = t.rail;
    let muted = |text: String| (text, style(t.muted, bg));
    let mut longest_first = match upstream {
        Some(up) if up.gone => vec![
            vec![(
                format!("{} · gone", parts::shown(&up.name)),
                style(t.modified, bg),
            )],
            vec![("gone".to_string(), style(t.modified, bg))],
        ],
        Some(up) => {
            let how_far = match up.ahead == 0 && up.behind == 0 {
                true => vec![muted("in step".to_string())],
                false => vec![
                    (format!("↑{}", up.ahead), style(t.add, bg)),
                    (" ".to_string(), style(t.text, bg)),
                    (format!("↓{}", up.behind), style(t.del, bg)),
                ],
            };
            let gap = (BESIDE_THE_BRANCH.to_string(), style(t.text, bg));
            let named = [how_far.clone(), vec![gap, muted(parts::shown(&up.name))]].concat();
            vec![named, how_far]
        }
        None => vec![vec![muted("no upstream".to_string())]],
    };
    longest_first.push(Vec::new());
    longest_first
}

fn last_line(app: &App, width: usize, t: &Theme) -> Option<Line<'static>> {
    let bg = t.rail;
    if app.repo.as_ref().is_some_and(|r| r.is_empty()) {
        return Some(Line::new().push("no commits yet", style(t.muted, bg)));
    }
    let last = app.status.tip.last.as_ref()?;
    let left = vec![
        ("last ".to_string(), style(t.muted, bg)),
        (last.short().to_string(), style(t.muted, bg)),
        (" ".to_string(), style(t.text, bg)),
        (parts::shown(&last.subject), style(t.text, bg)),
    ];
    let age = util::ago(last.time, util::now_unix());
    let right = vec![(age, style(t.muted, bg))];
    Some(Line::new().extend(diff::spread(left, right, width, style(t.text, bg))))
}

fn progress_line(status: &StatusState, width: usize, t: &Theme) -> Option<Line<'static>> {
    let said = parts::under_way_longest_first(status.doing.as_ref(), status.conflicts.len());
    let fits = parts::longest_that_fits(&said, width).cloned();
    let said = fits.or_else(|| said.last().map(|words| util::truncate(words, width)))?;
    Some(Line::new().push(said, style(t.conflict, t.rail)))
}

fn changed_counts(status: &StatusState) -> [usize; 4] {
    let new = status
        .unstaged
        .iter()
        .filter(|f| f.status == FileStatus::Untracked)
        .count();
    [
        status.conflicts.len(),
        status.staged.len(),
        status.unstaged.len() - new,
        new,
    ]
}

fn share_bar(status: &StatusState, width: usize, t: &Theme) -> Line<'static> {
    let cells = shares(changed_counts(status), width);
    let mut line = Line::new();
    let colors = [t.conflict, t.add, t.modified, t.renamed];
    for (n, color) in cells.into_iter().zip(colors) {
        if n > 0 {
            line = line.push(parts::BAR_CELL.repeat(n), style(color, t.rail));
        }
    }
    line
}

const BETWEEN: &str = " · ";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Wording {
    Full,
    NewInShort,
    ConflictsInShort,
}

const SHORTER_WORDINGS: [Wording; 2] = [Wording::NewInShort, Wording::ConflictsInShort];

struct Count {
    n: usize,
    said: [String; 3],
    color: Color,
}

impl Count {
    fn in_words(n: usize, words: &str, color: Color) -> Count {
        Count {
            n,
            said: std::array::from_fn(|_| format!("{n} {words}")),
            color,
        }
    }

    fn said(&self, wording: Wording) -> &str {
        let at = match wording {
            Wording::Full => 0,
            Wording::NewInShort => 1,
            Wording::ConflictsInShort => 2,
        };
        &self.said[at]
    }
}

fn counts_in(counts: &[&Count], wording: Wording, t: &Theme) -> Vec<Span> {
    let mut spans = Vec::new();
    for (k, count) in counts.iter().enumerate() {
        if k > 0 {
            spans.push((BETWEEN.to_string(), style(t.muted, t.rail)));
        }
        spans.push((count.said(wording).to_string(), style(count.color, t.rail)));
    }
    spans
}

fn given_up_in_turn(counts: &[Count]) -> Vec<Vec<usize>> {
    let nothing: Vec<usize> = (0..counts.len()).filter(|&k| counts[k].n == 0).collect();
    let something_from_the_right = (0..counts.len())
        .rev()
        .filter(|&k| counts[k].n > 0)
        .map(|k| vec![k]);
    std::iter::once(nothing)
        .filter(|nothing| !nothing.is_empty())
        .chain(something_from_the_right)
        .collect()
}

fn kept_longest_first(counts: &[Count]) -> Vec<(Vec<&Count>, Wording)> {
    let every: Vec<&Count> = counts.iter().collect();
    let mut steps = vec![(every.clone(), Wording::Full)];
    steps.extend(SHORTER_WORDINGS.map(|wording| (every.clone(), wording)));
    let mut given_up = Vec::new();
    for turn in given_up_in_turn(counts) {
        given_up.extend(turn);
        let kept: Vec<&Count> = (0..counts.len())
            .filter(|at| !given_up.contains(at))
            .map(|at| &counts[at])
            .collect();
        if kept.is_empty() {
            break;
        }
        steps.extend(SHORTER_WORDINGS.map(|wording| (kept.clone(), wording)));
    }
    steps
}

fn conflict_count(n: usize, t: &Theme) -> Count {
    let said = crate::git::progress::in_conflict_longest_first(n);
    let long = said.first().cloned().unwrap_or_default();
    let short = said.last().cloned().unwrap_or_default();
    Count {
        n,
        said: [long.clone(), long, short],
        color: t.conflict,
    }
}

fn counts_line(status: &StatusState, width: usize, t: &Theme) -> Option<Line<'static>> {
    let [in_conflict, staged, _, new] = changed_counts(status);
    let conflict = conflict_count(in_conflict, t);
    let staged = Count::in_words(staged, "staged", t.add);
    let not_staged = Count::in_words(status.unstaged.len(), "not staged", t.modified);
    let new = Count {
        n: new,
        said: [
            format!("{new} of them new"),
            format!("{new} new"),
            format!("{new} new"),
        ],
        color: t.renamed,
    };
    let counts: Vec<Count> = [conflict, staged, not_staged, new]
        .into_iter()
        .enumerate()
        .filter(|(k, count)| count.n > 0 || matches!(k, 1 | 2))
        .map(|(_, count)| count)
        .collect();
    kept_longest_first(&counts)
        .iter()
        .map(|(kept, wording)| counts_in(kept, *wording, t))
        .find(|spans| parts::spans_width(spans) <= width)
        .map(|spans| Line::new().extend(spans))
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum TopRow {
    Gap,
    Bar,
    LastCommit,
    Branch,
    Counts,
    Progress,
}

const A_FILE_WITH_ITS_TITLE_AND_FOLDER: usize = 3;

fn top_lines(app: &App, width: usize, height: usize, t: &Theme) -> Vec<Option<Line<'static>>> {
    let a_file_shown = app.status.selected().is_some();
    let room = height.saturating_sub(usize::from(a_file_shown));
    let changed = !app.status.is_empty();
    let rows = [
        (TopRow::Branch, Some(branch_line(app, width, t))),
        (TopRow::Progress, progress_line(&app.status, width, t)),
        (TopRow::LastCommit, last_line(app, width, t)),
        (
            TopRow::Bar,
            changed.then(|| share_bar(&app.status, width, t)),
        ),
        (
            TopRow::Counts,
            changed
                .then(|| counts_line(&app.status, width, t))
                .flatten(),
        ),
    ];
    let mut shown: Vec<(TopRow, Option<Line<'static>>)> = rows
        .into_iter()
        .filter_map(|(kept, line)| line.map(|line| (kept, Some(line))))
        .collect();
    let left_under_a_gap = match a_file_shown {
        true => A_FILE_WITH_ITS_TITLE_AND_FOLDER,
        false => 0,
    };
    if shown.len() + 1 + left_under_a_gap <= height {
        shown.push((TopRow::Gap, None));
    }
    while shown.len() > room {
        let Some(first_to_go) = shown
            .iter()
            .enumerate()
            .min_by_key(|(_, (kept, _))| *kept)
            .map(|(at, _)| at)
        else {
            break;
        };
        shown.remove(first_to_go);
    }
    shown.into_iter().map(|(_, line)| line).collect()
}

fn list(buf: &mut Buffer, area: Rect, app: &mut App) {
    if area.width == 0 || area.height == 0 {
        return;
    }
    let t = app.theme;
    let width = usize::from(area.width.saturating_sub(1));
    let mut rail = Rail::new(buf, area, t);
    for line in top_lines(app, width, usize::from(area.height), &t) {
        match line {
            Some(line) => rail.line(line),
            None => rail.blank(),
        }
    }
    let rows = list_rows(&app.status);
    let height = usize::from(rail.room());
    let (top, slots) = visible(&rows, app.status.sel, app.status.list_scroll, height);
    app.status.list_scroll = top;
    let focused = app.status.focus == Focus::Rail;
    let files: Vec<&FileDiff> = app.status.files().collect();
    let changed = || app.status.staged.iter().chain(&app.status.unstaged);
    let widest = changed().map(|f| counts_width(f, &t)).max().unwrap_or(0);
    let columns = Columns::fit(width, widest);
    let largest = changed().map(|f| f.adds() + f.dels()).max().unwrap_or(0);
    let conflict_names = conflict_name_room(&app.status.conflicts, width, &columns);
    let unseen = what_the_rows_cannot_show(&rows, top, height, &slots);
    let around = Around {
        t: &t,
        width,
        largest,
        bar: columns.bar,
    };
    for (slot, unseen) in slots.into_iter().zip(unseen) {
        let line = match slot {
            Slot::Title { title, more_above } => {
                let group = match title.starts_with(STAGED) {
                    true => &app.status.staged,
                    false => &app.status.unstaged,
                };
                with_more_above(
                    title_line(title, group, &columns, &t),
                    more_above,
                    width,
                    &t,
                )
            }
            Slot::Folder { name, more_above } => folder_line(name, more_above, width, &t),
            Slot::File(i) => {
                let mark = Mark {
                    selected: i == app.status.sel,
                    focused,
                };
                match app.status.conflicts.get(i) {
                    Some(entry) if unseen.any() => conflict_alone(entry, unseen, mark, &around),
                    Some(entry) => conflict_line(entry, conflict_names, width, mark, &t),
                    None if unseen.any() => {
                        file_alone(files[i], app.status.group_of(i), unseen, mark, &around)
                    }
                    None => file_line(files[i], &columns, largest, mark, &t),
                }
            }
            Slot::Gap => {
                rail.blank();
                continue;
            }
            Slot::MoreBelow => more_below(width, &t),
        };
        rail.line(line);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::git;

    fn file(path: &str) -> FileDiff {
        FileDiff {
            path: path.into(),
            old_path: None,
            status: FileStatus::Modified,
            binary: false,
            hunks: Vec::new(),
            unread: None,
            cut: None,
            modes: git::Modes::default(),
            submodule: None,
        }
    }

    fn status(staged: &[&str], unstaged: &[&str]) -> StatusState {
        let mut state = StatusState::default();
        state.load(Ok(git::Status {
            staged: staged.iter().map(|p| file(p)).collect(),
            unstaged: unstaged.iter().map(|p| file(p)).collect(),
            ..Default::default()
        }));
        state
    }

    fn title(text: &str) -> ListRow {
        ListRow::Title(text.into())
    }

    fn folder(text: &str) -> ListRow {
        ListRow::Folder(text.into())
    }

    #[test]
    fn the_list_names_each_folder_once_under_both_titles() {
        let rows = list_rows(&status(
            &["src/app.rs", "README.md", "src/keys.rs"],
            &["src/app.rs"],
        ));
        assert_eq!(
            rows,
            [
                title("staged · 3"),
                folder("./"),
                ListRow::File(0),
                folder("src/"),
                ListRow::File(1),
                ListRow::File(2),
                ListRow::Gap,
                title("not staged · 1"),
                folder("src/"),
                ListRow::File(3),
            ]
        );
    }

    #[test]
    fn a_clean_tree_still_lists_both_titles() {
        let rows = list_rows(&status(&[], &[]));
        assert_eq!(
            rows,
            [title("staged · 0"), ListRow::Gap, title("not staged · 0")]
        );
    }

    #[test]
    fn the_list_scrolls_to_keep_the_selection_and_its_headings_in_view() {
        let rows = list_rows(&status(&["a.rs", "b.rs"], &["src/c.rs", "src/d.rs"]));
        let shown = |selected: usize, top: usize, height: usize| {
            let (top, slots) = visible(&rows, selected, top, height);
            (top, told(&slots))
        };
        assert_eq!(shown(0, 0, 4), (0, words(&["staged · 2", "./", "0", "↓"])));
        assert_eq!(
            shown(3, 0, 4),
            (5, words(&["not staged · 2", "src/ ↑", "2", "3"])),
            "down to the last file"
        );
        assert_eq!(
            shown(2, 5, 4).1,
            words(&["not staged · 2", "src/ ↑", "2", "3"]),
            "already in view"
        );
        assert_eq!(
            shown(2, 8, 2).1,
            words(&["not staged · 2 ↑", "2"]),
            "no room for the folder"
        );
        assert_eq!(shown(2, 8, 1).1, words(&["2"]), "nor for the title");
        assert_eq!(
            shown(1, 5, 4).1,
            words(&["staged · 2", "./ ↑", "1", "↓"]),
            "up to a file in the first group"
        );
        assert_eq!(shown(0, 5, 4), (0, words(&["staged · 2", "./", "0", "↓"])));
        assert_eq!(shown(9, 3, 4).0, 3, "nothing selected");
    }

    fn told(slots: &[Slot]) -> Vec<String> {
        slots
            .iter()
            .map(|slot| match *slot {
                Slot::Title { title, more_above }
                | Slot::Folder {
                    name: title,
                    more_above,
                } => match more_above {
                    true => format!("{title} ↑"),
                    false => title.to_string(),
                },
                Slot::File(i) => i.to_string(),
                Slot::Gap => String::new(),
                Slot::MoreBelow => "↓".into(),
            })
            .collect()
    }

    fn words(said: &[&str]) -> Vec<String> {
        said.iter().map(|s| s.to_string()).collect()
    }

    fn two_groups() -> Vec<ListRow> {
        list_rows(&status(
            &["a.rs", "src/b.rs", "src/c.rs", "src/d.rs"],
            &["e.rs", "src/f.rs"],
        ))
    }

    #[test]
    fn the_list_goes_back_to_its_top_when_only_titles_would_be_hidden_above() {
        let unstaged: Vec<String> = (0..12).map(|n| format!("a/f{n:02}.rs")).collect();
        let unstaged: Vec<&str> = unstaged.iter().map(String::as_str).collect();
        let rows = list_rows(&status(&[], &unstaged));
        let (top, slots) = visible(&rows, 0, 2, 9);
        assert_eq!(top, 0);
        assert!(told(&slots).iter().all(|said| !said.ends_with('↑')));
        let (top, slots) = visible(&rows, 6, 6, 9);
        assert_eq!(top, 6);
        assert!(told(&slots).iter().any(|said| said.ends_with('↑')));
    }

    #[test]
    fn the_title_and_the_folder_of_the_top_file_stay_in_view_and_hidden_rows_are_marked() {
        let rows = two_groups();
        let mut top = 0;
        let mut step = |selected: usize| {
            let (moved, slots) = visible(&rows, selected, top, 6);
            top = moved;
            told(&slots)
        };
        assert_eq!(step(0), words(&["staged · 4", "./", "0", "src/", "1", "↓"]));
        assert_eq!(
            step(1),
            words(&["staged · 4", "src/ ↑", "1", "2", "3", "↓"]),
            "one row of context below the selection"
        );
        assert_eq!(
            step(2),
            words(&["staged · 4", "src/ ↑", "1", "2", "3", "↓"])
        );
        assert_eq!(
            step(3),
            words(&["staged · 4", "src/ ↑", "2", "3", "", "↓"]),
            "the title and the folder of the top file are pinned"
        );
        assert_eq!(
            step(4),
            words(&["not staged · 2", "./ ↑", "4", "src/", "5"]),
            "into the next group"
        );
        assert_eq!(
            step(5),
            words(&["not staged · 2", "./ ↑", "4", "src/", "5"])
        );
        assert_eq!(
            step(2),
            words(&["staged · 4", "src/ ↑", "1", "2", "3", "↓"]),
            "back up, with a row of context above"
        );
        assert_eq!(step(0), words(&["staged · 4", "./", "0", "src/", "1", "↓"]));
        assert_eq!(top, 0);
    }

    #[test]
    fn a_short_list_gives_up_the_folder_first_then_the_title_never_the_file() {
        let rows = two_groups();
        let at = |height: usize| told(&visible(&rows, 5, 0, height).1);
        assert_eq!(at(5), words(&["not staged · 2", "./ ↑", "4", "src/", "5"]));
        assert_eq!(at(3), words(&["not staged · 2", "src/ ↑", "5"]));
        assert_eq!(at(2), words(&["not staged · 2 ↑", "5"]));
        assert_eq!(at(1), words(&["5"]));
        assert_eq!(at(0), Vec::<String>::new());
    }

    fn heads_of(rows: &[ListRow], file: usize) -> (Option<&str>, Option<&str>) {
        let at = rows.iter().position(|r| *r == ListRow::File(file)).unwrap();
        let title = rows[..at].iter().rev().find_map(|r| match r {
            ListRow::Title(title) => Some(title.as_str()),
            _ => None,
        });
        let folder = rows[..at].iter().rev().find_map(|r| match r {
            ListRow::Folder(name) => Some(name.as_str()),
            _ => None,
        });
        (title, folder)
    }

    fn heads_above(slots: &[Slot], at: usize) -> (Option<String>, Option<String>) {
        let title = slots[..at].iter().rev().find_map(|s| match s {
            Slot::Title { title, .. } => Some(title.to_string()),
            _ => None,
        });
        let folder = slots[..at].iter().rev().find_map(|s| match s {
            Slot::Folder { name, .. } => Some(name.to_string()),
            _ => None,
        });
        (title, folder)
    }

    #[test]
    fn any_selected_file_is_shown_under_its_group_and_folder_at_any_height() {
        let lists: [(&[&str], &[&str]); 4] = [
            (
                &["a.rs", "src/b.rs", "src/c.rs", "src/d.rs"],
                &["e.rs", "src/f.rs"],
            ),
            (&[], &["x/1", "x/2", "x/3", "x/4", "x/5", "y/6", "y/7"]),
            (&["only.rs"], &[]),
            (
                &["a/b/c/d.rs", "a/b/e.rs", "a-b/f.rs", "z.rs"],
                &["z.rs", "a/z.rs"],
            ),
        ];
        for (staged, unstaged) in lists {
            let state = status(staged, unstaged);
            let rows = list_rows(&state);
            let files = staged.len() + unstaged.len();
            for height in 0..rows.len() + 2 {
                for selected in 0..files {
                    for before in 0..rows.len() + 2 {
                        let (top, slots) = visible(&rows, selected, before, height);
                        let says = told(&slots);
                        assert!(slots.len() <= height, "{says:?} {height}");
                        if height == 0 {
                            continue;
                        }
                        let at = slots.iter().position(|s| *s == Slot::File(selected));
                        let at = at.unwrap_or_else(|| panic!("{says:?} {height}"));
                        let shown: Vec<usize> = slots
                            .iter()
                            .filter_map(|s| match s {
                                Slot::File(i) => Some(*i),
                                _ => None,
                            })
                            .collect();
                        assert!(shown.windows(2).all(|w| w[1] == w[0] + 1), "{says:?}");
                        let below = slots.iter().position(|s| *s == Slot::MoreBelow);
                        assert!(below.is_none_or(|b| b + 1 == slots.len()), "{says:?}");
                        let (title, folder) = heads_of(&rows, selected);
                        let (shown_title, shown_folder) = heads_above(&slots, at);
                        if height >= 2 {
                            assert_eq!(shown_title.as_deref(), title, "{says:?} {height}");
                        }
                        if height >= 3 {
                            assert_eq!(shown_folder.as_deref(), folder, "{says:?} {height}");
                        }
                        if height >= 4 {
                            let hidden = slots.len() - usize::from(below.is_some()) < rows.len();
                            let marked = says.iter().any(|s| s.ends_with('↑')) || below.is_some();
                            assert_eq!(hidden, marked, "{says:?} {height}");
                        }
                        let again = visible(&rows, selected, top, height);
                        assert_eq!(again, (top, slots), "steady at {height}");
                    }
                }
            }
        }
    }

    #[test]
    fn the_bar_shares_its_cells_by_count_and_shows_every_kind_present() {
        assert_eq!(shares([3, 2, 1], 56), [28, 19, 9]);
        assert_eq!(shares([0, 0, 0], 56), [0, 0, 0]);
        assert_eq!(shares([1, 0, 0], 10), [10, 0, 0]);
        assert_eq!(shares([1000, 1, 1], 10), [8, 1, 1]);
        assert_eq!(shares([1, 1, 1], 2), [1, 1, 0]);
        assert_eq!(shares([5, 5, 0], 0), [0, 0, 0]);
        for cells in 3..80 {
            for counts in [[1, 2, 3], [7, 0, 1], [0, 9, 9], [1, 1000, 1]] {
                let got = shares(counts, cells);
                assert_eq!(got.iter().sum::<usize>(), cells, "{counts:?} {cells}");
                for (n, c) in counts.iter().zip(got) {
                    assert_eq!(*n > 0, c > 0, "{counts:?} {cells} {got:?}");
                }
            }
        }
    }

    fn in_conflict(path: &str) -> InConflict {
        InConflict {
            file: file(path),
            conflict: crate::git::conflict::Conflict::BothChanged,
            in_folder: true,
        }
    }

    fn with_conflicts(conflicts: usize, staged: &[&str], unstaged: &[&str]) -> StatusState {
        let mut state = StatusState::default();
        state.load(Ok(git::Status {
            conflicts: (0..conflicts)
                .map(|n| in_conflict(&format!("c{n:02}.txt")))
                .collect(),
            staged: staged.iter().map(|p| file(p)).collect(),
            unstaged: unstaged.iter().map(|p| file(p)).collect(),
            ..Default::default()
        }));
        state
    }

    fn counts_at(state: &StatusState, width: usize) -> String {
        let t = Theme::from_config_text("");
        counts_line(state, width, &t)
            .map(|line| line.spans.iter().map(|(text, _)| text.as_str()).collect())
            .unwrap_or_default()
    }

    #[test]
    fn the_count_line_says_whole_facts_and_gives_up_a_zero_first_then_the_rightmost() {
        let state = with_conflicts(17, &[], &["f.txt"]);
        let steps = [
            (60, "17 in conflict · 0 staged · 1 not staged"),
            (40, "17 in conflict · 0 staged · 1 not staged"),
            (39, "17 conflicts · 0 staged · 1 not staged"),
            (38, "17 conflicts · 0 staged · 1 not staged"),
            (37, "17 in conflict · 1 not staged"),
            (29, "17 in conflict · 1 not staged"),
            (28, "17 conflicts · 1 not staged"),
            (27, "17 conflicts · 1 not staged"),
            (26, "17 in conflict"),
            (14, "17 in conflict"),
            (13, "17 conflicts"),
            (12, "17 conflicts"),
            (11, ""),
            (0, ""),
        ];
        for (width, said) in steps {
            assert_eq!(counts_at(&state, width), said, "at {width}");
        }
        let state = with_conflicts(0, &["a.txt", "b.txt"], &["c.txt", "d.txt"]);
        assert_eq!(counts_at(&state, 30), "2 staged · 2 not staged");
        assert_eq!(counts_at(&state, 22), "2 staged");
        let mut state = with_conflicts(0, &["a.txt"], &["c.txt"]);
        state.unstaged[0].status = FileStatus::Untracked;
        assert_eq!(
            counts_at(&state, 40),
            "1 staged · 1 not staged · 1 of them new"
        );
        assert_eq!(counts_at(&state, 32), "1 staged · 1 not staged · 1 new");
        assert_eq!(counts_at(&state, 25), "1 staged · 1 not staged");
    }

    #[test]
    fn counts_of_nothing_go_together_and_before_any_count_of_something() {
        let state = with_conflicts(1, &[], &[]);
        let steps = [
            (39, "1 in conflict · 0 staged · 0 not staged"),
            (38, "1 conflict · 0 staged · 0 not staged"),
            (36, "1 conflict · 0 staged · 0 not staged"),
            (35, "1 in conflict"),
            (27, "1 in conflict"),
            (13, "1 in conflict"),
            (12, "1 conflict"),
            (10, "1 conflict"),
            (9, ""),
        ];
        for (width, said) in steps {
            assert_eq!(counts_at(&state, width), said, "at {width}");
        }
        let state = with_conflicts(0, &[], &["f.txt"]);
        assert_eq!(counts_at(&state, 30), "0 staged · 1 not staged");
        assert_eq!(counts_at(&state, 20), "1 not staged");
    }

    #[test]
    fn every_count_keeps_its_word_and_its_colour_at_any_width() {
        let t = Theme::from_config_text("");
        let mut state = with_conflicts(17, &["a.txt"], &["f.txt", "g.txt"]);
        state.unstaged[1].status = FileStatus::Untracked;
        let words = ["in conflict", "conflicts", "not staged", "staged", "new"];
        let colors = [t.conflict, t.conflict, t.modified, t.add, t.renamed];
        for width in 0..80 {
            let Some(line) = counts_line(&state, width, &t) else {
                continue;
            };
            assert!(parts::spans_width(&line.spans) <= width, "at {width}");
            for (text, look) in line.spans.iter().filter(|(text, _)| text != BETWEEN) {
                let (number, said) = text.split_once(' ').expect("a number and its words");
                assert!(number.parse::<usize>().is_ok(), "{text:?} at {width}");
                let at = words.iter().position(|w| said.ends_with(w));
                let at = at.unwrap_or_else(|| panic!("{text:?} at {width}"));
                assert_eq!(look.fg, Some(colors[at]), "{text:?} at {width}");
            }
        }
    }

    #[test]
    fn a_name_in_conflict_is_written_whole_and_its_words_give_way_whole() {
        let at = |name: &str, width: usize| {
            name_and_its_words(name, "both changed", 10, width)
                .concat()
                .trim_end()
                .to_string()
        };
        assert_eq!(at("uu.txt", 30), "uu.txt     both changed");
        assert_eq!(at("new·line.txt", 30), "new·line.txt both changed");
        assert_eq!(at("name with space.txt", 30), "name with space.txt");
        assert_eq!(at("name with space.txt", 21), "name with space.txt");
        assert_eq!(at("name with space.txt", 12), "name ….txt");
        for width in 0..40 {
            for name in ["uu.txt", "name with space.txt", "日本語のファイル名.txt"] {
                let shown = name_and_its_words(name, "deleted by them", 8, width).concat();
                let room = width.saturating_sub(CONFLICT_LETTER.len());
                assert!(
                    util::width(&shown) <= room,
                    "{name:?} at {width}: {shown:?}"
                );
                let words_whole = shown.ends_with("deleted by them");
                let without_words = !shown.contains("deleted") && !shown.contains("by them");
                assert!(
                    words_whole || without_words,
                    "{name:?} at {width}: {shown:?}"
                );
            }
        }
    }

    #[test]
    fn file_rows_keep_their_columns_in_any_rail() {
        for width in [20, 27, 30, 39, 40, 57] {
            for widest in [0, 6, 13] {
                let columns = Columns::fit(width, widest);
                let used = 2 + columns.name + columns.counts + columns.bar;
                assert!(used <= width || columns.name == 4, "{width}");
                assert!(columns.counts > widest);
            }
        }
        assert_eq!(Columns::fit(57, 6).name, 36);
        assert_eq!(Columns::fit(57, 13).counts, 14);
    }
}

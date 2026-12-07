use std::collections::HashMap;

use ratatui::buffer::Buffer;
use ratatui::layout::Rect;
use ratatui::style::{Color, Style};

use super::diff::{self, Code, Painter, RowMark};
use super::files::status_color;
use super::parts::{self, Span};
use super::status::{
    by_folder, conflict_chip, fitted_top_row, folder_line, more_below, visible, Slot, TopLeft,
    TopRight,
};
use super::{bold, put, style, Areas, Line, Rail};
use crate::app::{App, CRow, Focus, Scope};
use crate::git::conflict::InConflict;
use crate::git::{FileDiff, FileStatus};
use crate::scroll::Lines;
use crate::store::Comment;
use crate::theme::Theme;
use crate::util;

const LETTER: usize = 2;
const MOST_A_NAME_ASKS_THE_COLUMNS_FOR: usize = 24;
const FULLY_REVIEWED: usize = 5;
const BEFORE_REVIEWED: usize = 4;
const COMMENT_MARK: &str = "▎ ";
const REVIEWED_MARK: &str = "   ✓ reviewed";

pub fn render(buf: &mut Buffer, a: &Areas, app: &mut App) {
    rail(buf, a.rail, app);
    let t = app.theme;
    let body = a.body;
    if body.width == 0 {
        return;
    }
    if let Some((said, color)) = notice(app) {
        super::said(buf, body, "", &said, style(color, t.body));
        return;
    }
    diff_body(buf, body, app);
}

pub(super) fn notice(app: &App) -> Option<(String, Color)> {
    let t = app.theme;
    if app.not_a_repo() {
        let said = format!("not a git repository · {}", app.tilde(&app.root));
        return Some((said, t.modified));
    }
    if let Some(said) = app.no_working_folder() {
        return Some((said, t.modified));
    }
    if !app.repo_known || !app.diffs_loaded {
        return Some(("reading git status…".into(), t.muted));
    }
    if let Some(e) = &app.diff_error {
        return Some((format!("{}{e}", crate::git::lead_for(e)), t.del));
    }
    if !app.diffs.is_empty() {
        return None;
    }
    let turn = (
        &app.scope_info.turn_n,
        app.scope_info.fallback_note.is_none(),
    );
    let said = match turn {
        (Some(n), true) if app.scope == Scope::Turn => format!("turn {n} changed nothing"),
        _ => {
            let subject = app
                .status
                .tip
                .last
                .as_ref()
                .map(|c| parts::shown(&c.subject))
                .unwrap_or_default();
            if subject.is_empty() {
                "no changes since HEAD".to_string()
            } else {
                format!("no changes since HEAD · {subject}")
            }
        }
    };
    Some((said, t.muted))
}

fn reviewed_of(done: usize, total: usize, t: &Theme) -> Vec<Span> {
    match total {
        0 => Vec::new(),
        _ => vec![(
            format!("✓ {done} of {total} reviewed"),
            style(reviewed_color(done, total, t), t.body),
        )],
    }
}

fn reviewed_short(done: usize, total: usize, t: &Theme) -> Vec<Span> {
    match total {
        0 => Vec::new(),
        _ => vec![(
            format!("✓ {done}/{total}"),
            style(reviewed_color(done, total, t), t.body),
        )],
    }
}

fn reviewed_color(done: usize, total: usize, t: &Theme) -> Color {
    match done == total {
        true => t.add,
        false => t.muted,
    }
}

fn heading(file: &FileDiff, conflict: Option<(&InConflict, bool)>, t: &Theme) -> Vec<Span> {
    let mut left = diff::path_and_counts(file, t, bold(style(t.text, t.body)));
    if let Some((entry, words)) = conflict {
        left.push(("   ".into(), style(t.text, t.body)));
        left.push(conflict_chip(entry, words, t));
    }
    if let Some(cut) = file.cut {
        left.push((format!("    {}", cut.note()), style(t.muted, t.body)));
    }
    left
}

fn without_hunks(file: &FileDiff) -> (String, bool) {
    if let Some(said) = diff::without_text(file) {
        return (said, false);
    }
    match (&file.unread, file.status) {
        (Some(why), _) => (why.says(), true),
        (None, FileStatus::Renamed) => ("renamed, content unchanged".into(), false),
        (None, FileStatus::Deleted) => ("deleted".into(), false),
        (None, _) => ("no text changes".into(), false),
    }
}

pub(crate) fn comment_lines(comment: &Comment, room: usize) -> Vec<String> {
    let lines = match comment.start == comment.end {
        true => format!("your comment on line {}", comment.end),
        false => format!("your comment on lines {}–{}", comment.start, comment.end),
    };
    let mut out = vec![lines];
    let room = room.saturating_sub(util::width(COMMENT_MARK)).max(1);
    out.extend(parts::wrap(&parts::shown(&comment.text), room));
    out
}

fn draw_comment(
    buf: &mut Buffer,
    at: Rect,
    lines: &[String],
    indent: usize,
    bg: Color,
    t: &Theme,
) -> u16 {
    let mut used = 0;
    for (k, said) in lines.iter().enumerate().take(usize::from(at.height)) {
        let look = match k {
            0 => style(t.modified, bg),
            _ => style(t.text, bg),
        };
        Line::new()
            .bg(bg)
            .push(" ".repeat(indent), style(t.text, bg))
            .push(COMMENT_MARK, style(t.modified, bg))
            .push(said.clone(), look)
            .draw(buf, at.x, at.y + k as u16, at.width);
        used += 1;
    }
    used
}

fn diff_body(buf: &mut Buffer, body: Rect, app: &mut App) {
    let t = app.theme;
    let file_idx = app.changes.file.min(app.diffs.len().saturating_sub(1));
    let (done, total) = app.reviewed_count(file_idx);
    let rows = app.change_rows(file_idx);
    let Some(f) = app.diffs.get(file_idx) else {
        return;
    };
    app.sideways.follow(&format!("review {}", f.path));
    let conflict = app.status.conflict_of(&f.path);
    let left = TopLeft {
        with_words: heading(f, conflict.map(|c| (c, true)), &t),
        with_chip: heading(f, conflict.map(|c| (c, false)), &t),
    };
    let right = TopRight {
        place: app.sideways.place(),
        long: reviewed_of(done, total, &t),
        short: reviewed_short(done, total, &t),
    };
    let top_line = fitted_top_row(f, left, right, usize::from(body.width), &t);
    Line::new()
        .extend(top_line)
        .draw(buf, body.x, body.y, body.width);
    let below = body.y.saturating_add(2);
    if f.binary {
        let size = std::fs::metadata(app.root.join(&f.path))
            .map(|m| m.len())
            .unwrap_or(0);
        let said = format!("binary · {}", crate::files::human_size(size));
        put(
            buf,
            body.x,
            below,
            &said,
            style(t.modified, t.body),
            body.width,
        );
        return;
    }
    if let Some(entry) = conflict.filter(|_| f.hunks.is_empty()) {
        let said = entry.about();
        super::said(
            buf,
            diff::below(body, 2),
            "",
            &said,
            style(t.conflict, t.body),
        );
        return;
    }
    if f.hunks.is_empty() {
        let (said, unread) = without_hunks(f);
        let color = if unread { t.modified } else { t.muted };
        put(buf, body.x, below, &said, style(color, t.body), body.width);
        return;
    }
    let area = Rect::new(body.x, below, body.width, body.height.saturating_sub(2));
    let digits = diff::digits_of([f]);
    let mut painter = Painter::new(
        &t,
        app.paint.borrow_mut(),
        digits,
        &app.sideways,
        area.width,
    );
    let indent = painter.gutter();
    let comment_room = usize::from(area.width).saturating_sub(indent);
    let cur = app.changes.row.min(rows.len().saturating_sub(1));
    let room = usize::from(area.height);
    let drafts = &app.drafts;
    let mut lines = Lines::new(rows.len(), |i| match rows[i] {
        CRow::Hunk(_) => 1,
        CRow::Line(h, l) => painter.height(&f.path, &f.hunks[h], l),
        CRow::Comment(c) => drafts
            .get(c)
            .map_or(1, |c| comment_lines(c, comment_room).len()),
    });
    let settled = lines.settle(app.changes.scroll, room);
    let top = lines.keep_line_in_view(settled, cur, room);
    let mut skip = top.row;
    let focused = app.changes.focus == Focus::Body;
    let selection = app.changes.anchor.map(|a| (a.min(cur), a.max(cur)));
    let bottom = area.y.saturating_add(area.height);
    let mut y = area.y;
    for (i, row) in rows.iter().enumerate().skip(top.line) {
        if y >= bottom {
            break;
        }
        let is_cur = i == cur && focused;
        let in_selection = selection.is_some_and(|(a, b)| i >= a && i <= b);
        let left = Rect::new(area.x, y, area.width, bottom - y);
        let bg = match is_cur {
            true => t.active_row,
            false => t.body,
        };
        let used = match *row {
            CRow::Hunk(hi) => {
                let h = &f.hunks[hi];
                let reviewed = app.reviews.is_reviewed(&f.path, &h.hash());
                let mark = if reviewed { REVIEWED_MARK } else { "" };
                let room = usize::from(area.width).saturating_sub(util::width(mark));
                diff::heading(h, room, &t, bg, is_cur)
                    .push(mark, style(t.add, bg))
                    .draw(buf, area.x, y, area.width);
                1
            }
            CRow::Line(hi, li) => {
                let code = Code {
                    path: &f.path,
                    hunk: &f.hunks[hi],
                    line: li,
                };
                let mark = RowMark {
                    cursor: is_cur,
                    selected: in_selection,
                };
                painter.code(buf, left, code, mark, std::mem::take(&mut skip))
            }
            CRow::Comment(ci) => match drafts.get(ci) {
                Some(c) => draw_comment(buf, left, &comment_lines(c, comment_room), indent, bg, &t),
                None => 1,
            },
        };
        y = y.saturating_add(used.max(1));
    }
    let (room, longest) = (painter.room(), painter.longest);
    drop(painter);
    app.sideways.seen(room, longest);
    app.sideways.height = usize::from(area.height);
    app.changes.scroll = top;
}

const BESIDE_THE_TITLE: usize = 2;
const FEWEST_NOUN_CELLS: usize = 5;
const BETWEEN: &str = " · ";

fn what_is_compared(noun: &str, files: usize, width: usize) -> String {
    let count = util::plural(files, "file", "files");
    let whole = format!("{noun}{BETWEEN}{count}");
    if util::width(&whole) <= width {
        return whole;
    }
    let noun_room = width.saturating_sub(util::width(BETWEEN) + util::width(&count));
    match noun_room >= FEWEST_NOUN_CELLS {
        true => format!("{}{BETWEEN}{count}", util::truncate_middle(noun, noun_room)),
        false => util::truncate(&count, width),
    }
}

fn reviewed_in(done: usize, total: usize, room: usize) -> Option<String> {
    if total == 0 {
        return None;
    }
    let hunks = util::plural(total, "hunk", "hunks");
    [
        format!("reviewed {done} of {hunks}"),
        format!("{done} of {hunks}"),
        format!("{done} of {total}"),
        format!("{done}/{total}"),
    ]
    .into_iter()
    .find(|said| util::width(said) <= room)
}

fn title(said: String, right: Vec<Span>, width: usize, t: &Theme) -> Line<'static> {
    let left = vec![(said, bold(style(t.muted, t.rail)))];
    Line::new().extend(diff::spread(left, right, width, style(t.text, t.rail)))
}

fn agent_line(a: &crate::app::AgentRow, width: usize, t: &Theme) -> Line<'static> {
    let bg = match a.selected {
        true => t.active_row,
        false => t.rail,
    };
    let (dot, color) = match a.working {
        true => ("● ", t.add),
        false => ("○ ", t.muted),
    };
    let (name, pane) = a.label.rsplit_once(' ').unwrap_or((&a.label, ""));
    let name_look = match a.selected {
        true => bold(style(t.text, bg)),
        false => style(t.text2, bg),
    };
    let left = vec![
        (dot.to_string(), style(color, bg)),
        (parts::shown(name), name_look),
        (format!("  {}", parts::shown(pane)), style(t.muted, bg)),
    ];
    let mut right = vec![(util::plural(a.files, "file", "files"), style(t.text2, bg))];
    let counts = parts::counts(a.adds, a.dels, t, bg);
    if !counts.is_empty() {
        right.push((" ".into(), style(t.text, bg)));
        right.extend(counts);
    }
    Line::new()
        .bg(bg)
        .extend(diff::spread(left, right, width, style(t.text, bg)))
}

fn progress(done: usize, total: usize, width: usize, t: &Theme) -> Line<'static> {
    let green = match (done, total) {
        (_, 0) => 0,
        (0, _) => 0,
        (d, n) if d >= n => width,
        (d, n) => (d * width / n).clamp(1, width.saturating_sub(1)),
    };
    let mut line = Line::new();
    if green > 0 {
        line = line.push(parts::BAR_CELL.repeat(green), style(t.add, t.rail));
    }
    if width > green {
        line = line.push(parts::BAR_CELL.repeat(width - green), style(t.rule, t.rail));
    }
    line
}

struct FileRow<'a> {
    file: &'a FileDiff,
    selected: bool,
    conflict: Option<&'a InConflict>,
    words_width: usize,
    done: usize,
    total: usize,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Widest {
    name: usize,
    counts: usize,
    reviewed: usize,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Columns {
    name: usize,
    counts: usize,
    gap: usize,
    reviewed: usize,
}

impl Columns {
    fn fit(width: usize, widest: Widest) -> Columns {
        let after_name = usize::from(widest.counts > 0);
        let name = widest.name.min(MOST_A_NAME_ASKS_THE_COLUMNS_FOR);
        let room_for = |taken: usize| LETTER + name + after_name + taken <= width;
        let widest_gap = BEFORE_REVIEWED + FULLY_REVIEWED.saturating_sub(widest.reviewed);
        let gap = (1..=widest_gap)
            .rev()
            .find(|gap| widest.reviewed > 0 && room_for(widest.counts + gap + widest.reviewed));
        let (counts, gap, reviewed) = match gap {
            Some(gap) => (widest.counts, gap, widest.reviewed),
            None if room_for(widest.counts) => (widest.counts, 0, 0),
            None => (0, 0, 0),
        };
        Columns {
            name: width.saturating_sub(LETTER + counts + gap + reviewed),
            counts,
            gap,
            reviewed,
        }
    }

    fn name_room(&self) -> usize {
        self.name.saturating_sub(usize::from(self.counts > 0))
    }
}

fn name_of(file: &FileDiff) -> String {
    parts::shown_name(util::file_name(&file.path))
}

fn counts_of(file: &FileDiff, t: &Theme, bg: Color) -> Vec<Span> {
    match file.binary {
        true => vec![("bin".to_string(), style(t.modified, bg))],
        false => parts::counts(file.adds(), file.dels(), t, bg),
    }
}

fn reviewed_mark(done: usize, total: usize) -> String {
    match (done, total) {
        (_, 0) => String::new(),
        (d, n) if d == n => format!("✓ {d}/{n}"),
        (d, n) => format!("{d}/{n}"),
    }
}

fn widest(files: &[FileDiff], counts: &[(usize, usize)], t: &Theme) -> Widest {
    Widest {
        name: files
            .iter()
            .map(|f| util::width(&name_of(f)))
            .max()
            .unwrap_or(0),
        counts: files
            .iter()
            .map(|f| parts::spans_width(&counts_of(f, t, t.rail)))
            .max()
            .unwrap_or(0),
        reviewed: counts
            .iter()
            .map(|&(d, n)| util::width(&reviewed_mark(d, n)))
            .max()
            .unwrap_or(0),
    }
}

fn without_a_change(file: &FileDiff) -> bool {
    file.hunks.is_empty() && !file.binary
}

fn words_of_conflicts_without_a_change(rows: &[(&FileDiff, Option<&InConflict>)]) -> usize {
    rows.iter()
        .filter(|(file, _)| without_a_change(file))
        .filter_map(|(_, conflict)| conflict.map(|entry| util::width(entry.conflict.words())))
        .max()
        .unwrap_or(0)
}

struct Words<'a> {
    said: &'a str,
    widest: usize,
    look: Style,
}

fn name_and_words(name: &str, name_look: Style, words: Words, columns: Columns) -> Vec<Span> {
    let after_letter = columns.name + columns.counts + columns.gap + columns.reviewed;
    let name_wants = util::width(name) + 1;
    let name_column = columns.name.min(
        after_letter
            .saturating_sub(words.widest + 1)
            .max(name_wants),
    );
    let name = util::truncate_left(name, name_column.saturating_sub(1));
    let words_room = after_letter - name_column;
    vec![
        (util::pad(&name, name_column), name_look),
        (util::truncate(words.said, words_room), words.look),
    ]
}

fn file_line(row: FileRow, columns: Columns, t: &Theme) -> Line<'static> {
    let FileRow {
        file,
        selected,
        conflict,
        words_width,
        done,
        total,
    } = row;
    let (letter, letter_color) = match conflict {
        Some(_) => ('U', t.conflict),
        None => (file.status.letter(), status_color(t, file.status)),
    };
    let bg = if selected { t.active_row } else { t.rail };
    let name_look = match selected {
        true => bold(style(t.text, bg)),
        false => style(t.text, bg),
    };
    let line = Line::new()
        .bg(bg)
        .push(format!("{letter} "), style(letter_color, bg));
    if let Some(entry) = conflict.filter(|_| without_a_change(file)) {
        let words = Words {
            said: entry.conflict.words(),
            widest: words_width,
            look: style(t.text2, bg),
        };
        return line.extend(name_and_words(&name_of(file), name_look, words, columns));
    }
    let name = util::truncate_left(&name_of(file), columns.name_room());
    let mut line = line.push(util::pad(&name, columns.name), name_look);
    if columns.counts > 0 {
        let counts = counts_of(file, t, bg);
        let pad = columns.counts.saturating_sub(parts::spans_width(&counts));
        line = line.push(" ".repeat(pad), style(t.text, bg)).extend(counts);
    }
    if columns.reviewed > 0 {
        let reviewed_look = match total > 0 && done == total {
            true => style(t.add, bg),
            false => style(t.muted, bg),
        };
        line = line.push(" ".repeat(columns.gap), style(t.text, bg)).push(
            format!("{:>w$}", reviewed_mark(done, total), w = columns.reviewed),
            reviewed_look,
        );
    }
    line
}

fn foot(app: &App) -> Option<String> {
    if let Some(note) = &app.scope_info.fallback_note {
        return Some(note.clone());
    }
    (!app.scope_info.rail.is_empty()).then(|| app.scope_info.rail.clone())
}

fn rail(buf: &mut Buffer, area: Rect, app: &mut App) {
    if area.width == 0 {
        return;
    }
    let t = app.theme;
    let width = usize::from(area.width.saturating_sub(1));
    let mut r = Rail::new(buf, area, t);
    if !app.agents.is_empty() {
        r.line(title("agents".into(), Vec::new(), width, &t));
        for a in &app.agents {
            r.line(agent_line(a, width, &t));
        }
        r.blank();
    }
    let noun = if app.scope_info.noun.is_empty() {
        "changes".to_string()
    } else {
        app.scope_info.noun.clone()
    };
    let counts: Vec<(usize, usize)> = (0..app.diffs.len())
        .map(|i| app.reviewed_count(i))
        .collect();
    let done: usize = counts.iter().map(|c| c.0).sum();
    let total: usize = counts.iter().map(|c| c.1).sum();
    let in_conflict = app.status.conflicts.len();
    let by_path: HashMap<&str, &InConflict> = app
        .status
        .conflicts
        .iter()
        .map(|entry| (entry.path(), entry))
        .collect();
    let listed: Vec<(&FileDiff, Option<&InConflict>)> = app
        .diffs
        .iter()
        .map(|f| (f, by_path.get(f.path.as_str()).copied()))
        .collect();
    let words_width = words_of_conflicts_without_a_change(&listed);
    let said = what_is_compared(&noun, app.diffs.len(), width);
    let room = width.saturating_sub(util::width(&said) + BESIDE_THE_TITLE);
    let reviewed = reviewed_in(done, total, room)
        .map(|said| vec![(said, style(t.muted, t.rail))])
        .unwrap_or_default();
    r.line(title(said, reviewed, width, &t));
    if total > 0 {
        r.line(progress(done, total, width, &t));
    }
    if in_conflict > 0 {
        let said = util::plural(in_conflict, "file in conflict", "files in conflict");
        r.line(Line::new().push(said, style(t.conflict, t.rail)));
    }
    let mut rows = Vec::new();
    by_folder(&mut rows, &app.diffs, 0);
    let columns = Columns::fit(width, widest(&app.diffs, &counts, &t));
    let foot = foot(app);
    let footer = u16::from(foot.is_some()) * 2 + if app.drafts.is_empty() { 0 } else { 2 };
    let height = usize::from(r.room().saturating_sub(footer));
    let (top, shown) = visible(&rows, app.changes.file, app.changes.list_scroll, height);
    for slot in shown {
        let line = match slot {
            Slot::Folder { name, more_above } => folder_line(name, more_above, width, &t),
            Slot::File(i) => {
                let (done, total) = counts[i];
                let (file, conflict) = listed[i];
                let row = FileRow {
                    file,
                    selected: i == app.changes.file,
                    conflict,
                    words_width,
                    done,
                    total,
                };
                file_line(row, columns, &t)
            }
            Slot::MoreBelow => more_below(width, &t),
            Slot::Title { .. } | Slot::Gap => continue,
        };
        r.line(line);
    }
    app.changes.list_scroll = top;
    if !app.drafts.is_empty() {
        r.blank();
        r.line(
            Line::new()
                .push("draft  ", bold(style(t.text2, t.rail)))
                .push(
                    util::plural(app.drafts.len(), "comment", "comments"),
                    style(t.renamed, t.rail),
                )
                .push(" · P sends", style(t.muted, t.rail)),
        );
    }
    if let Some(said) = foot {
        r.footer(
            Line::new()
                .push("scope  ", bold(style(t.text2, t.rail)))
                .push(said, style(t.muted, t.rail)),
        );
    }
}

#[cfg(test)]
mod tests {
    use super::super::status::ListRow;
    use super::*;

    fn file(path: &str) -> FileDiff {
        FileDiff {
            path: path.into(),
            old_path: None,
            status: FileStatus::Added,
            binary: false,
            hunks: Vec::new(),
            unread: None,
            cut: None,
            modes: crate::git::Modes::default(),
            submodule: None,
        }
    }

    fn rows_of(paths: &[&str]) -> Vec<ListRow> {
        let files: Vec<FileDiff> = paths.iter().map(|p| file(p)).collect();
        let mut rows = Vec::new();
        by_folder(&mut rows, &files, 0);
        rows
    }

    fn told(slots: &[Slot]) -> Vec<String> {
        slots
            .iter()
            .map(|slot| match slot {
                Slot::Folder {
                    name,
                    more_above: true,
                } => format!("{name} ↑"),
                Slot::Folder { name, .. } => name.to_string(),
                Slot::File(i) => i.to_string(),
                Slot::MoreBelow => "↓".into(),
                Slot::Title { title, .. } => title.to_string(),
                Slot::Gap => String::new(),
            })
            .collect()
    }

    fn widest(name: usize, counts: usize, reviewed: usize) -> Widest {
        Widest {
            name,
            counts,
            reviewed,
        }
    }

    fn columns(name: usize, counts: usize, gap: usize, reviewed: usize) -> Columns {
        Columns {
            name,
            counts,
            gap,
            reviewed,
        }
    }

    #[test]
    fn the_columns_of_the_drawing_and_how_they_give_way() {
        assert_eq!(Columns::fit(56, widest(10, 7, 5)), columns(38, 7, 4, 5));
        assert_eq!(
            Columns::fit(56, widest(10, 7, 3)),
            columns(38, 7, 6, 3),
            "the counts end where they would with ✓ 1/1"
        );
        assert_eq!(Columns::fit(27, widest(14, 5, 3)), columns(15, 5, 2, 3));
        assert_eq!(Columns::fit(27, widest(15, 5, 3)), columns(16, 5, 1, 3));
        assert_eq!(
            Columns::fit(27, widest(16, 5, 3)),
            columns(20, 5, 0, 0),
            "the reviewed hunks go"
        );
        assert_eq!(Columns::fit(27, widest(19, 5, 3)), columns(20, 5, 0, 0));
        assert_eq!(
            Columns::fit(27, widest(20, 5, 3)),
            columns(25, 0, 0, 0),
            "then the counts"
        );
        assert_eq!(Columns::fit(27, widest(60, 5, 3)), columns(25, 0, 0, 0));
        assert_eq!(Columns::fit(27, widest(8, 0, 0)), columns(25, 0, 0, 0));
        assert_eq!(Columns::fit(0, widest(8, 5, 3)), columns(0, 0, 0, 0));
        assert_eq!(
            Columns::fit(56, widest(60, 7, 5)),
            columns(38, 7, 4, 5),
            "a long name asks for no more than 24 cells"
        );
        assert_eq!(Columns::fit(32, widest(24, 5, 3)), columns(25, 5, 0, 0));
        assert_eq!(Columns::fit(32, widest(60, 5, 3)), columns(25, 5, 0, 0));
        assert_eq!(Columns::fit(31, widest(60, 5, 3)), columns(29, 0, 0, 0));
    }

    #[test]
    fn the_columns_fit_the_row_keep_names_of_24_cells_whole_and_show_at_the_approved_size() {
        const APPROVED: usize = 56;
        for width in 0..90 {
            for name in [0, 1, 4, 12, 23, 24, 25, 30, 80] {
                for counts in [0, 2, 3, 7, 13] {
                    for reviewed in [0, 3, 5, 9] {
                        let c = Columns::fit(width, widest(name, counts, reviewed));
                        let used = LETTER + c.name + c.counts + c.gap + c.reviewed;
                        assert!(used <= width.max(LETTER), "{width} {c:?}");
                        if c.counts > 0 || c.reviewed > 0 {
                            assert!(c.name_room() >= name.min(24), "{width} {name} {c:?}");
                            assert!(c.name > c.name_room() || c.counts == 0, "{c:?}");
                        }
                        assert!(c.reviewed == 0 || c.counts == counts, "{c:?}");
                        assert!(c.reviewed == 0 || (1..=6).contains(&c.gap), "{c:?}");
                        if width == APPROVED {
                            assert_eq!((c.counts, c.reviewed), (counts, reviewed), "{name}");
                        }
                    }
                }
            }
        }
    }

    const SIX: [&str; 6] = ["a.txt", "b.txt", "c.txt", "d.txt", "src/e.txt", "src/f.txt"];

    #[test]
    fn a_list_that_fits_is_shown_whole_without_marks() {
        let rows = rows_of(&SIX);
        let (top, slots) = visible(&rows, 5, 3, 8);
        assert_eq!(top, 0);
        assert_eq!(told(&slots), ["./", "0", "1", "2", "3", "src/", "4", "5"]);
    }

    #[test]
    fn the_list_follows_the_selection_names_the_folder_on_top_and_marks_hidden_rows() {
        let rows = rows_of(&SIX);
        let mut top = 0;
        let mut step = |selected: usize| {
            let (moved, slots) = visible(&rows, selected, top, 5);
            top = moved;
            told(&slots)
        };
        assert_eq!(step(0), ["./", "0", "1", "2", "↓"]);
        assert_eq!(
            step(3),
            ["./ ↑", "2", "3", "src/", "↓"],
            "the folder above, and a row of context below"
        );
        assert_eq!(step(5), ["./ ↑", "3", "src/", "4", "5"], "the end");
        assert_eq!(step(4), ["./ ↑", "3", "src/", "4", "5"], "stays");
        assert_eq!(step(0), ["./", "0", "1", "2", "↓"], "back to the top");
        assert_eq!(step(4), ["./ ↑", "3", "src/", "4", "5"], "a jump");
        assert_eq!(
            step(2),
            ["./ ↑", "1", "2", "3", "↓"],
            "a row of context above"
        );
        assert_eq!(step(1), ["./", "0", "1", "2", "↓"]);
    }

    #[test]
    fn any_selected_file_is_shown_under_its_folder_at_any_height() {
        let sets: [&[&str]; 4] = [
            &SIX,
            &["a/b/c/d.txt", "a/b/e.txt", "a-b/f.txt", "z.txt"],
            &[
                "x/1.txt", "x/2.txt", "x/3.txt", "x/4.txt", "x/5.txt", "y/6.txt",
            ],
            &["only.txt"],
        ];
        for paths in sets {
            let mut sorted: Vec<FileDiff> = paths.iter().map(|p| file(p)).collect();
            crate::status::by_folder_then_path(&mut sorted);
            let mut rows = Vec::new();
            by_folder(&mut rows, &sorted, 0);
            for height in 0..rows.len() + 2 {
                for selected in 0..paths.len() {
                    for before in 0..rows.len() + 2 {
                        let (top, slots) = visible(&rows, selected, before, height);
                        let says = told(&slots);
                        assert!(slots.len() <= height, "{says:?} {height}");
                        if height == 0 {
                            continue;
                        }
                        assert!(slots.contains(&Slot::File(selected)), "{says:?} {height}");
                        let files: Vec<usize> = slots
                            .iter()
                            .filter_map(|s| match s {
                                Slot::File(i) => Some(*i),
                                _ => None,
                            })
                            .collect();
                        assert!(files.windows(2).all(|w| w[1] == w[0] + 1), "{says:?}");
                        let below = slots.iter().position(|s| *s == Slot::MoreBelow);
                        assert!(below.is_none_or(|at| at + 1 == slots.len()), "{says:?}");
                        if height >= 3 {
                            assert!(matches!(slots[0], Slot::Folder { .. }), "{says:?}");
                            let hidden = files.len() < paths.len();
                            let marked = says[0].ends_with('↑') || below.is_some();
                            assert_eq!(hidden, marked, "{says:?} {height}");
                        }
                        let again = visible(&rows, selected, top, height);
                        assert_eq!(again, (top, slots), "steady");
                    }
                }
            }
        }
    }
}

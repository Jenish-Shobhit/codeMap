use ratatui::buffer::Buffer;
use ratatui::layout::Rect;
use ratatui::style::Color;

use super::diff::{self, Code, Painter, RowMark};
use super::files::status_color;
use super::parts::{self, Span};
use super::{bold, put, style, Areas, Line, Rail};
use crate::app::{App, Focus};
use crate::git::write::takes_hunks;
use crate::git::{FileDiff, FileStatus};
use crate::status::{diff_rows, DiffRow, StatusState};
use crate::theme::Theme;
use crate::util::{self, parent_dir};

const COUNTS: usize = 10;
const CLEAN: &str = "nothing to commit, working tree clean";

pub fn render(buf: &mut Buffer, a: &Areas, app: &mut App) {
    let t = app.theme;
    let body = a.body;
    if let Some((text, color)) = notice(app) {
        put(buf, body.x, body.y, &text, style(color, t.body), body.width);
        return;
    }
    list(buf, a.rail, app);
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

fn notice(app: &App) -> Option<(String, Color)> {
    let t = app.theme;
    if app.not_a_repo() {
        let text = format!("not a git repository · {}", app.tilde(&app.root));
        return Some((text, t.modified));
    }
    if !app.repo_known || !app.status.loaded {
        return Some(("reading git status…".into(), t.muted));
    }
    app.status
        .error
        .as_ref()
        .map(|e| (format!("git: {e}"), t.del))
}

fn group_chip(file: &FileDiff, staged: bool, t: &Theme) -> Span {
    match (staged, file.status) {
        (true, _) => parts::chip("staged", t.add, t),
        (false, FileStatus::Untracked) => parts::chip("untracked", t.renamed, t),
        (false, _) => parts::chip("not staged", t.modified, t),
    }
}

fn heading(file: &FileDiff, staged: bool, t: &Theme) -> Vec<Span> {
    let mut left = diff::path_and_counts(file, t, bold(style(t.text, t.body)));
    left.push(("   ".into(), style(t.text, t.body)));
    left.push(group_chip(file, staged, t));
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
        FileStatus::Modified | FileStatus::Copied => "no text changes",
    }
    .to_string()
}

fn diff_body(buf: &mut Buffer, body: Rect, app: &mut App) {
    let t = app.theme;
    let staged = app.status.selected_is_staged();
    let focused = app.status.focus == Focus::Body;
    let cursor = app.status.scroll;
    let under_cursor = app.status.hunk_at_cursor();
    let Some(file) = app.status.selected() else {
        return;
    };
    app.sideways
        .follow(&format!("status {staged} {}", file.path));
    let hunks = match takes_hunks(file) {
        true => file.hunks.len(),
        false => 0,
    };
    let at_the_right = diff::facts_at_the_right(
        app.sideways.place(),
        diff::hunk_of(under_cursor.map_or(0, |h| h + 1), hunks, &t),
        &t,
    );
    let top_line = diff::spread(
        heading(file, staged, &t),
        at_the_right,
        usize::from(body.width),
        style(t.text, t.body),
    );
    Line::new()
        .extend(top_line)
        .draw(buf, body.x, body.y, body.width);
    if file.hunks.is_empty() {
        let color = match file.binary || file.unread.is_some() {
            true => t.modified,
            false => t.muted,
        };
        let said = without_hunks(file);
        put(
            buf,
            body.x,
            body.y.saturating_add(2),
            &said,
            style(color, t.body),
            body.width,
        );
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
    let top = diff::keep_in_view(app.status.top, cursor, room, |i| match rows[i] {
        DiffRow::Hunk(_) => 1,
        DiffRow::Line(h, l) => painter.height(&file.path, &file.hunks[h], l),
    });
    let bottom = area.y.saturating_add(area.height);
    let mut y = area.y;
    for (i, row) in rows.iter().enumerate().skip(top) {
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
                diff::heading(&file.hunks[h], &t, bg, strong).draw(buf, area.x, y, area.width);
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
                painter.code(buf, left, code, mark)
            }
        };
        y = y.saturating_add(used.max(1));
    }
    let (room, longest) = (painter.room(), painter.longest);
    drop(painter);
    app.sideways.seen(room, longest);
    app.status.top = top;
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum ListRow {
    Title(String),
    Folder(String),
    File(usize),
    Gap,
}

fn group(rows: &mut Vec<ListRow>, title: &str, files: &[FileDiff], first: usize) {
    rows.push(ListRow::Title(format!("{title} · {}", files.len())));
    by_folder(rows, files, first);
}

pub(super) fn by_folder(rows: &mut Vec<ListRow>, files: &[FileDiff], first: usize) {
    let mut folder = None;
    for (i, file) in files.iter().enumerate() {
        let parent = parent_dir(&file.path);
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
    group(&mut rows, "staged", &status.staged, 0);
    rows.push(ListRow::Gap);
    group(
        &mut rows,
        "not staged",
        &status.unstaged,
        status.staged.len(),
    );
    rows
}

pub(super) fn top_showing(rows: &[ListRow], selected: usize, top: usize, height: usize) -> usize {
    let Some(at) = rows.iter().position(|r| *r == ListRow::File(selected)) else {
        return 0;
    };
    let lowest_top = (at + 1).saturating_sub(height);
    if at < top {
        let headings = rows[..at]
            .iter()
            .rev()
            .take_while(|r| matches!(r, ListRow::Title(_) | ListRow::Folder(_)))
            .count();
        (at - headings).max(lowest_top)
    } else {
        top.max(lowest_top)
    }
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
    let name = parts::shown_name(file.path.rsplit('/').next().unwrap_or(&file.path));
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
        .push(util::pad(&name, columns.name), name_style);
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

fn title_line(title: &str, files: &[FileDiff], columns: &Columns, t: &Theme) -> Line<'static> {
    let color = match title.starts_with("staged") {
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

fn shares(counts: [usize; 3], cells: usize) -> [usize; 3] {
    let total: usize = counts.iter().sum();
    let mut out = [0usize; 3];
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
        let biggest = (0..3).filter(|&i| out[i] > 1).max_by_key(|&i| out[i]);
        let Some(i) = biggest.or_else(|| (0..3).rfind(|&i| out[i] > 0)) else {
            break;
        };
        out[i] -= 1;
        used -= 1;
    }
    out
}

fn branch_line(app: &App, t: &Theme) -> Line<'static> {
    let bg = t.rail;
    let branch = app.repo.as_ref().and_then(|r| r.branch.as_deref());
    let Some(branch) = branch else {
        let (text, look) = parts::chip("HEAD", t.modified, t);
        return Line::new()
            .push(text, look)
            .push("  detached, on no branch", style(t.muted, bg));
    };
    let (text, look) = parts::chip(branch, t.accent, t);
    let line = Line::new().push(text, look).push("  ", style(t.text, bg));
    match &app.status.tip.upstream {
        Some(up) if up.gone => line.push(
            format!("{} · gone", parts::shown(&up.name)),
            style(t.modified, bg),
        ),
        Some(up) if up.ahead == 0 && up.behind == 0 => line
            .push("in step", style(t.muted, bg))
            .push("  ", style(t.text, bg))
            .push(parts::shown(&up.name), style(t.muted, bg)),
        Some(up) => line
            .push(format!("↑{}", up.ahead), style(t.add, bg))
            .push(" ", style(t.text, bg))
            .push(format!("↓{}", up.behind), style(t.del, bg))
            .push("  ", style(t.text, bg))
            .push(parts::shown(&up.name), style(t.muted, bg)),
        None => line.push("no upstream", style(t.muted, bg)),
    }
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

fn changed_counts(status: &StatusState) -> [usize; 3] {
    let new = status
        .unstaged
        .iter()
        .filter(|f| f.status == FileStatus::Untracked)
        .count();
    [status.staged.len(), status.unstaged.len() - new, new]
}

fn share_bar(status: &StatusState, width: usize, t: &Theme) -> Line<'static> {
    let cells = shares(changed_counts(status), width);
    let mut line = Line::new();
    for (n, color) in cells.into_iter().zip([t.add, t.modified, t.renamed]) {
        if n > 0 {
            line = line.push(parts::BAR_CELL.repeat(n), style(color, t.rail));
        }
    }
    line
}

fn counts_line(status: &StatusState, t: &Theme) -> Line<'static> {
    let [staged, _, new] = changed_counts(status);
    let bg = t.rail;
    let mut line = Line::new()
        .push(format!("{staged} staged"), style(t.add, bg))
        .push(" · ", style(t.muted, bg))
        .push(
            format!("{} not staged", status.unstaged.len()),
            style(t.modified, bg),
        );
    if new > 0 {
        line = line
            .push(" · ", style(t.muted, bg))
            .push(format!("{new} of them new"), style(t.renamed, bg));
    }
    line
}

fn top_lines(app: &App, width: usize, t: &Theme) -> Vec<Line<'static>> {
    let mut lines = vec![branch_line(app, t)];
    lines.extend(last_line(app, width, t));
    if !app.status.is_empty() {
        lines.push(share_bar(&app.status, width, t));
        lines.push(counts_line(&app.status, t));
    }
    lines
}

fn list(buf: &mut Buffer, area: Rect, app: &mut App) {
    if area.width == 0 || area.height == 0 {
        return;
    }
    let t = app.theme;
    let width = usize::from(area.width.saturating_sub(1));
    let mut rail = Rail::new(buf, area, t);
    for line in top_lines(app, width, &t) {
        rail.line(line);
    }
    rail.blank();
    let rows = list_rows(&app.status);
    let height = usize::from(rail.room());
    app.status.list_scroll = top_showing(&rows, app.status.sel, app.status.list_scroll, height);
    let focused = app.status.focus == Focus::Rail;
    let files: Vec<&FileDiff> = app
        .status
        .staged
        .iter()
        .chain(&app.status.unstaged)
        .collect();
    let widest = files.iter().map(|f| counts_width(f, &t)).max().unwrap_or(0);
    let columns = Columns::fit(width, widest);
    let largest = files.iter().map(|f| f.adds() + f.dels()).max().unwrap_or(0);
    for row in rows.iter().skip(app.status.list_scroll).take(height) {
        match row {
            ListRow::Title(title) => {
                let group = match title.starts_with("staged") {
                    true => &app.status.staged,
                    false => &app.status.unstaged,
                };
                rail.line(title_line(title, group, &columns, &t))
            }
            ListRow::Folder(folder) => {
                rail.line(Line::new().push(parts::shown_name(folder), style(t.muted, t.rail)))
            }
            ListRow::File(i) => {
                let mark = Mark {
                    selected: *i == app.status.sel,
                    focused,
                };
                rail.line(file_line(files[*i], &columns, largest, mark, &t))
            }
            ListRow::Gap => rail.blank(),
        }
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
        assert_eq!(top_showing(&rows, 0, 0, 4), 0);
        assert_eq!(top_showing(&rows, 3, 0, 4), 5, "down to the last file");
        assert_eq!(top_showing(&rows, 2, 5, 4), 5, "already in view");
        assert_eq!(top_showing(&rows, 2, 8, 4), 5, "up, with title and folder");
        assert_eq!(top_showing(&rows, 2, 8, 2), 6, "no room for the title");
        assert_eq!(
            top_showing(&rows, 1, 5, 4),
            3,
            "up to a file without headings"
        );
        assert_eq!(top_showing(&rows, 0, 5, 4), 0);
        assert_eq!(top_showing(&rows, 9, 3, 4), 0, "nothing selected");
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

use ratatui::buffer::Buffer;
use ratatui::layout::Rect;
use ratatui::style::Color;

use super::code;
use super::diff::{self, Painter};
use super::history::{self, FileColumns, Wanted};
use super::parts;
use super::text::{self, Fit};
use super::{bold, put, style, Areas, Line};
use crate::app::{App, Detail, Focus};
use crate::git::{graph, Commit, FileDiff};
use crate::scroll::{At, Lines};
use crate::theme::Theme;
use crate::util;

const COUNTS_WIDTH: usize = 10;
const AFTER_BAR: usize = 4;
const SHA_TO_CHIPS: &str = "  ";
const FILE_ROWS_KEPT: usize = 6;
const FEWEST_BODY_ROWS: usize = 2;
const SHORT_SHA: usize = 7;

pub fn render(buf: &mut Buffer, a: &Areas, app: &mut App) {
    if let Some(listed) = app.open_commit_files().map(<[FileDiff]>::len) {
        app.history.file = app.history.file.min(listed.saturating_sub(1));
    }
    let sel = app
        .history
        .sel
        .min(app.history.commits.len().saturating_sub(1));
    let commit = app.history.commits.get(sel);
    let owner = match (commit, app.open_commit_file()) {
        (Some(c), _) if app.message_chosen() => format!("commit {} message", c.sha),
        (Some(c), Some(f)) => format!("commit {} {}", c.sha, f.path),
        _ => String::new(),
    };
    app.sideways.follow(&owner);
    if let Some(drawn) = draw(buf, a, app) {
        if let Some((room, longest)) = drawn.seen {
            app.sideways.seen(room, longest);
        }
        app.history.diff_scroll = drawn.top;
    }
}

struct Drawn {
    top: At,
    seen: Option<(usize, usize)>,
}

struct Chosen {
    file: usize,
    message: bool,
    focus: Focus,
}

fn draw(buf: &mut Buffer, a: &Areas, app: &App) -> Option<Drawn> {
    let t = app.theme;
    let sel = app
        .history
        .sel
        .min(app.history.commits.len().saturating_sub(1));
    let commit = app.history.commits.get(sel)?;
    let files = app.open_commit_detail();
    let chosen = Chosen {
        file: app.history.file,
        message: app.message_chosen(),
        focus: app.history.focus,
    };
    if a.rail.width > 0 {
        let merge = merge_line(commit, &app.history.commits);
        let lines = summary(commit, merge, files, &chosen, a.rail, 1, &t);
        draw_lines(buf, a.rail, 1, &lines);
    }
    if a.body.width == 0 {
        return None;
    }
    let body = a.body;
    let look = match chosen.focus {
        Focus::Body => bold(style(t.accent, t.body)),
        Focus::Rail => bold(style(t.text, t.body)),
    };
    if chosen.message {
        let (top, width) = message(buf, body, commit, app.history.diff_scroll, look, &t);
        return Some(Drawn {
            top,
            seen: Some((width, 0)),
        });
    }
    let files = match files {
        Detail::Files(files) => files,
        Detail::Unread(why) => {
            if a.rail.width == 0 {
                let lead = crate::git::lead_for(why);
                super::said(buf, body, lead, why, style(t.del, t.body));
            }
            return None;
        }
        Detail::Reading => {
            put(
                buf,
                body.x,
                body.y,
                "reading the diff…",
                style(t.muted, t.body),
                body.width,
            );
            return None;
        }
    };
    let Some(file) = files.get(chosen.file) else {
        put(
            buf,
            body.x,
            body.y,
            "no files changed",
            style(t.muted, t.body),
            body.width,
        );
        return None;
    };
    let area = diff::below(body, 2);
    let digits = diff::digits_of([file]);
    let mut painter = Painter::new(
        &t,
        app.paint.borrow_mut(),
        digits,
        &app.sideways,
        area.width,
    );
    let rows = diff::Rows::new(std::slice::from_ref(file), false);
    let scroll = rows.top_in(app.history.diff_scroll, area.height, &mut painter);
    let hunk = rows.hunk_at(scroll.line).map_or(1, |(_, h)| h + 1);
    let right = diff::facts_at_the_right(
        app.sideways.place(),
        diff::hunk_of(hunk, file.hunks.len(), &t),
        &t,
    );
    let head = diff::spread_with_the_kind(
        history::diff_head(file, &t, look),
        file,
        right,
        usize::from(body.width),
        &t,
    );
    Line::new()
        .extend(head)
        .draw(buf, body.x, body.y, body.width);
    let top = diff::one_file(buf, area, file, scroll, &mut painter);
    Some(Drawn {
        top,
        seen: Some((painter.room(), painter.longest)),
    })
}

fn message_title(c: &Commit, look: ratatui::style::Style, t: &Theme, bg: Color) -> Line<'static> {
    let lines = util::plural(c.message_lines().count(), "line", "lines");
    Line::new()
        .push("message", look)
        .push(format!(" · {lines}"), style(t.muted, bg))
}

pub fn message_rows(line: &str, width: usize) -> usize {
    match width {
        0 => 1,
        width => text::wrap_ranges(&parts::shown_text(line), width)
            .len()
            .max(1),
    }
}

pub fn message_lines<'a>(
    lines: &'a [&'a str],
    width: usize,
) -> Lines<impl FnMut(usize) -> usize + 'a> {
    Lines::new(lines.len(), move |i| message_rows(lines[i], width))
}

fn message(
    buf: &mut Buffer,
    body: Rect,
    c: &Commit,
    wanted: At,
    look: ratatui::style::Style,
    t: &Theme,
) -> (At, usize) {
    message_title(c, look, t, t.body).draw(buf, body.x, body.y, body.width);
    let area = diff::below(body, 2);
    let width = usize::from(area.width);
    let rows_of = |line: &str| {
        let shown = parts::shown_text(line);
        let marks = crate::syntax::with_returns_marked(&shown, Vec::new());
        text::rows(&shown, &marks, width, Fit::Wrap)
    };
    let lines: Vec<&str> = c.message_lines().collect();
    let room = usize::from(area.height);
    let top = message_lines(&lines, width).settle(wanted, room);
    let bottom = area.y.saturating_add(area.height);
    let mut y = area.y;
    let mut skip = top.row;
    for line in lines.iter().skip(top.line) {
        for row in rows_of(line).into_iter().skip(std::mem::take(&mut skip)) {
            if y >= bottom {
                return (top, width);
            }
            code::draw(buf, Rect::new(area.x, y, area.width, 1), &row, t, t.body);
            y += 1;
        }
    }
    (top, width)
}

fn draw_lines(buf: &mut Buffer, area: Rect, inset: usize, lines: &[Line]) {
    let inset = inset as u16;
    for (y, line) in (area.y..area.y + area.height).zip(lines) {
        line.draw(buf, area.x + inset, y, area.width.saturating_sub(inset));
    }
}

fn short(sha: &str) -> String {
    sha.get(..SHORT_SHA).unwrap_or(sha).to_string()
}

fn named(sha: &str, known: &[Commit]) -> String {
    let Some(commit) = known.iter().find(|k| k.sha == sha) else {
        return short(sha);
    };
    match parts::in_chip_order(&commit.chips()).first() {
        Some(label) => parts::shown(&label.name),
        None => short(sha),
    }
}

fn listed(names: &[String]) -> String {
    match names {
        [] => String::new(),
        [one] => one.clone(),
        [rest @ .., last] => format!("{} and {last}", rest.join(", ")),
    }
}

fn merged_and_into(commit: &Commit, known: &[Commit]) -> Option<(Vec<String>, Option<String>)> {
    let parents = commit.distinct_parents();
    let (_, merged) = parents.split_first()?;
    if merged.is_empty() {
        return None;
    }
    let names_the_parents = |said: &graph::MergeSubject| {
        said.merged.len() == parents.len() || said.merged.len() == merged.len()
    };
    match graph::merge_subject(&commit.subject).filter(names_the_parents) {
        Some(said) => Some((
            said.merged.iter().map(|name| parts::shown(name)).collect(),
            said.into.map(|into| parts::shown(&into)),
        )),
        None => Some((merged.iter().map(|sha| named(sha, known)).collect(), None)),
    }
}

pub fn merge_line(commit: &Commit, known: &[Commit]) -> Option<[String; 2]> {
    let (merged, into) = merged_and_into(commit, known)?;
    let into = into.map(|into| format!(" into {into}")).unwrap_or_default();
    let what = format!("merge of {}{into}", listed(&merged));
    Some([what, "diff against the first parent".to_string()])
}

fn summary(
    commit: &Commit,
    merge: Option<[String; 2]>,
    files: Detail,
    chosen: &Chosen,
    area: Rect,
    inset: usize,
    t: &Theme,
) -> Vec<Line<'static>> {
    let bg = if inset > 0 { t.rail } else { t.body };
    let w = (area.width as usize).saturating_sub(inset);
    let h = area.height as usize;
    let now = util::now_unix();
    let mut lines: Vec<Line> = Vec::new();
    let mut top = Line::new().push(commit.short().to_string(), style(t.muted, bg));
    let beside_the_sha = w.saturating_sub(top.width() + util::width(SHA_TO_CHIPS));
    let mut chip_rows = parts::chip_rows(&commit.chips(), beside_the_sha, w, t, bg).into_iter();
    if let Some(first) = chip_rows.next().filter(|row| !row.is_empty()) {
        top = top.push(SHA_TO_CHIPS, style(t.muted, bg)).extend(first);
    }
    lines.push(top);
    lines.extend(chip_rows.map(|row| Line::new().extend(row)));
    lines.extend(history::notes_line(commit, t, bg));
    let merge_rows = merge.iter().flat_map(|said| {
        parts::joined_lines(said, history::FACTS_BETWEEN, w)
            .into_iter()
            .flat_map(|line| parts::wrap(&line, w))
    });
    for row in merge_rows {
        lines.push(Line::new().push(row, style(t.muted, bg)));
    }
    for chunk in parts::wrap(&parts::shown(&commit.subject), w) {
        lines.push(Line::new().push(chunk, bold(style(t.text, bg))));
    }
    let who = [
        parts::shown(&commit.author),
        util::date_time(commit.time),
        util::ago_in_words(commit.time, now),
    ];
    for line in parts::joined_lines(&who, history::FACTS_BETWEEN, w) {
        for row in parts::wrap(&line, w) {
            lines.push(Line::new().push(row, style(t.muted, bg)));
        }
    }
    if commit.has_body() {
        let file_rows = match files {
            Detail::Files(f) => f.len().clamp(1, FILE_ROWS_KEPT),
            Detail::Reading | Detail::Unread(_) => 1,
        };
        let below = 1 + 1 + 1 + file_rows;
        let room = h.saturating_sub(lines.len() + 1 + below);
        if room >= FEWEST_BODY_ROWS {
            lines.push(Line::new());
            lines.extend(history::body_preview(&commit.body, w, room, t, bg));
        }
    }
    lines.push(Line::new());
    if commit.has_body() {
        lines.push(message_row(commit, chosen, t, bg));
    }
    let files = match files {
        Detail::Files(files) => files,
        Detail::Unread(why) => {
            let room = h.saturating_sub(lines.len());
            lines.extend(history::unread_rows(why, w, room, t, bg));
            return lines;
        }
        Detail::Reading => {
            lines.push(Line::new().push("reading files…", style(t.muted, bg)));
            return lines;
        }
    };
    if files.is_empty() {
        lines.push(Line::new().push("no files changed", style(t.muted, bg)));
        return lines;
    }
    let wanted = Wanted {
        name: usize::MAX,
        counts: history::counts_column(files, COUNTS_WIDTH, t),
        after_bar: AFTER_BAR,
    };
    let columns = FileColumns::fit(files, w, wanted);
    let room = h.saturating_sub(lines.len() + 1).max(1);
    let window = parts::window(files.len(), room, 1, chosen.file, 0);
    lines.push(files_head_marked(files, &columns, window.above, w, t, bg));
    let largest = history::largest_change(files);
    let shown = files.iter().enumerate().skip(window.top).take(window.shown);
    for (i, f) in shown {
        let picked = i == chosen.file && !chosen.message;
        let row_bg = if picked { t.active_row } else { bg };
        lines.push(history::file_row(
            f,
            &columns,
            largest,
            t,
            row_bg,
            picked && chosen.focus == Focus::Rail,
        ));
    }
    if window.below {
        lines.push(parts::more_below_line(w, t, bg));
    }
    lines
}

fn files_head_marked(
    files: &[FileDiff],
    columns: &FileColumns,
    more_above: bool,
    width: usize,
    t: &Theme,
    bg: Color,
) -> Line<'static> {
    let head = history::files_head(files, columns, t, bg);
    if !more_above {
        return head;
    }
    let mark = util::width(parts::MORE_ABOVE) + parts::BESIDE_THE_MARK;
    let (title, counts) = history::files_head_parts(files, t, bg);
    let between = (" ".to_string(), style(t.muted, bg));
    let longest_first = [
        head.spans,
        [vec![title.clone(), between], counts].concat(),
        vec![title],
    ];
    let fitting = longest_first
        .into_iter()
        .find(|left| parts::spans_width(left) + mark <= width)
        .unwrap_or_default();
    Line::new().extend(parts::with_mark(fitting, parts::MORE_ABOVE, width, t, bg))
}

fn message_row(commit: &Commit, chosen: &Chosen, t: &Theme, bg: Color) -> Line<'static> {
    let row_bg = if chosen.message { t.active_row } else { bg };
    let look = match chosen.message && chosen.focus == Focus::Rail {
        true => bold(style(t.text, row_bg)),
        false => style(t.text, row_bg),
    };
    message_title(commit, look, t, row_bg).fill(row_bg)
}

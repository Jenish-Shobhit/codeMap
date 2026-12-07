use ratatui::buffer::Buffer;
use ratatui::layout::Rect;
use ratatui::style::Color;

use super::code;
use super::diff::{self, Painter};
use super::history::{self, FileColumns, BAR_CELLS};
use super::parts;
use super::text::{self, Fit};
use super::{bold, put, style, Areas, Line};
use crate::app::{App, Focus};
use crate::git::{Commit, FileDiff};
use crate::theme::Theme;
use crate::util;

const COUNTS_WIDTH: usize = 10;
const AFTER_BAR: usize = 4;
const SHA_TO_CHIPS: &str = "  ";
const FILE_ROWS_KEPT: usize = 6;
const FEWEST_BODY_ROWS: usize = 2;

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
    top: usize,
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
    let files = app.open_commit_files();
    let chosen = Chosen {
        file: app.history.file,
        message: app.message_chosen(),
        focus: app.history.focus,
    };
    let files_here = if a.rail.width > 0 {
        a.rail
    } else if chosen.focus == Focus::Rail {
        a.body
    } else {
        Rect::default()
    };
    if files_here.width > 0 {
        let inset = usize::from(a.rail.width > 0);
        let lines = summary(commit, files, &chosen, files_here, inset, &t);
        draw_lines(buf, files_here, inset, &lines);
    }
    if files_here == a.body {
        return None;
    }
    let body = a.body;
    let look = match chosen.focus {
        Focus::Body => bold(style(t.accent, t.body)),
        Focus::Rail => bold(style(t.text, t.body)),
    };
    if chosen.message {
        let top = message(buf, body, commit, app.history.diff_scroll, look, &t);
        return Some(Drawn { top, seen: None });
    }
    let Some(files) = files else {
        put(
            buf,
            body.x,
            body.y,
            "reading the diff…",
            style(t.muted, t.body),
            body.width,
        );
        return None;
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
    let hunk = rows.hunk_at(scroll).map_or(1, |(_, h)| h + 1);
    let right = diff::facts_at_the_right(
        app.sideways.place(),
        diff::hunk_of(hunk, file.hunks.len(), &t),
        &t,
    );
    let head = diff::spread(
        history::diff_head(file, &t, look).spans,
        right,
        usize::from(body.width),
        style(t.text, t.body),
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

fn message(
    buf: &mut Buffer,
    body: Rect,
    c: &Commit,
    wanted: usize,
    look: ratatui::style::Style,
    t: &Theme,
) -> usize {
    message_title(c, look, t, t.body).draw(buf, body.x, body.y, body.width);
    let area = diff::below(body, 2);
    let width = usize::from(area.width);
    let rows_of = |line: &str| text::rows(&parts::shown(line), &[], width, Fit::Wrap);
    let lines: Vec<&str> = c.message_lines().collect();
    let room = usize::from(area.height);
    let top = diff::pane_top(lines.len(), wanted, room, |i| rows_of(lines[i]).len());
    let bottom = area.y.saturating_add(area.height);
    let mut y = area.y;
    for line in lines.iter().skip(top) {
        for row in rows_of(line) {
            if y >= bottom {
                return top;
            }
            code::draw(buf, Rect::new(area.x, y, area.width, 1), &row, t, t.body);
            y += 1;
        }
    }
    top
}

fn draw_lines(buf: &mut Buffer, area: Rect, inset: usize, lines: &[Line]) {
    let inset = inset as u16;
    for (y, line) in (area.y..area.y + area.height).zip(lines) {
        line.draw(buf, area.x + inset, y, area.width.saturating_sub(inset));
    }
}

fn summary(
    commit: &Commit,
    files: Option<&[FileDiff]>,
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
    lines.extend(history::shallow_line(commit, t, bg));
    for chunk in parts::wrap(&parts::shown(&commit.subject), w) {
        lines.push(Line::new().push(chunk, bold(style(t.text, bg))));
    }
    let who = [
        parts::shown(&commit.author),
        util::date_time(commit.time),
        util::ago_in_words(commit.time, now),
    ];
    for line in parts::joined_lines(&who, history::FACTS_BETWEEN, w) {
        lines.push(Line::new().push(line, style(t.muted, bg)));
    }
    if commit.has_body() {
        let file_rows = files.map_or(1, |f| f.len().clamp(1, FILE_ROWS_KEPT));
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
    let Some(files) = files else {
        lines.push(Line::new().push("reading files…", style(t.muted, bg)));
        return lines;
    };
    if files.is_empty() {
        lines.push(Line::new().push("no files changed", style(t.muted, bg)));
        return lines;
    }
    let columns = FileColumns {
        name: w
            .saturating_sub(2 + COUNTS_WIDTH + BAR_CELLS + AFTER_BAR)
            .max(8),
        counts: COUNTS_WIDTH,
    };
    lines.push(history::files_head(files, columns.name, t, bg));
    let room = h.saturating_sub(lines.len()).max(1);
    let file = chosen.file;
    let start = if file >= room { file + 1 - room } else { 0 };
    let largest = history::largest_change(files);
    for (i, f) in files.iter().enumerate().skip(start).take(room) {
        let picked = i == file && !chosen.message;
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
    lines
}

fn message_row(commit: &Commit, chosen: &Chosen, t: &Theme, bg: Color) -> Line<'static> {
    let row_bg = if chosen.message { t.active_row } else { bg };
    let look = match chosen.message && chosen.focus == Focus::Rail {
        true => bold(style(t.text, row_bg)),
        false => style(t.text, row_bg),
    };
    message_title(commit, look, t, row_bg).fill(row_bg)
}

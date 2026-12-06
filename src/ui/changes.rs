use std::collections::BTreeMap;

use ratatui::buffer::Buffer;
use ratatui::layout::Rect;
use ratatui::style::Color;

use super::diff::{self, Code, Painter, RowMark};
use super::files::status_color;
use super::parts::{self, Span};
use super::{bold, put, style, Areas, Line, Rail};
use crate::app::{App, CRow, Focus, Scope};
use crate::git::{FileDiff, FileStatus};
use crate::store::Comment;
use crate::theme::Theme;
use crate::util::{self, parent_dir};

const COUNTS: usize = 10;
const REVIEWED: usize = 5;
const BEFORE_REVIEWED: usize = 4;
const COMMENT_MARK: &str = "▎ ";

pub fn render(buf: &mut Buffer, a: &Areas, app: &mut App) {
    rail(buf, a.rail, app);
    let t = app.theme;
    let body = a.body;
    if let Some((said, color)) = notice(app) {
        put(buf, body.x, body.y, &said, style(color, t.body), body.width);
        return;
    }
    diff_body(buf, body, app);
}

fn notice(app: &App) -> Option<(String, Color)> {
    let t = app.theme;
    if app.not_a_repo() {
        let said = format!("not a git repository · {}", util::tilde(&app.root));
        return Some((said, t.modified));
    }
    if !app.repo_known || !app.diffs_loaded {
        return Some(("reading git status…".into(), t.muted));
    }
    if let Some(e) = &app.diff_error {
        return Some((format!("git: {e}"), t.del));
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

fn human(n: u64) -> String {
    if n < 1024 {
        format!("{n} B")
    } else {
        format!("{} KB", n / 1024)
    }
}

fn reviewed_of(done: usize, total: usize, t: &Theme) -> Vec<Span> {
    if total == 0 {
        return Vec::new();
    }
    let color = match done == total {
        true => t.add,
        false => t.muted,
    };
    vec![(
        format!("✓ {done} of {total} reviewed"),
        style(color, t.body),
    )]
}

fn heading(file: &FileDiff, t: &Theme) -> Vec<Span> {
    let mut left = diff::path_and_counts(file, t, bold(style(t.text, t.body)));
    if let Some(cut) = file.cut {
        left.push((format!("    {}", cut.note()), style(t.muted, t.body)));
    }
    left
}

fn without_hunks(file: &FileDiff) -> (String, bool) {
    match (&file.unread, file.status) {
        (Some(why), _) => (why.says(), true),
        (None, FileStatus::Renamed) => ("renamed, content unchanged".into(), false),
        (None, FileStatus::Deleted) => ("deleted".into(), false),
        (None, _) => ("no text changes".into(), false),
    }
}

fn comment_lines(comment: &Comment, room: usize) -> Vec<String> {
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
    let at_the_right =
        diff::facts_at_the_right(app.sideways.place(), reviewed_of(done, total, &t), &t);
    let top_line = diff::spread(
        heading(f, &t),
        at_the_right,
        usize::from(body.width),
        style(t.text, t.body),
    );
    Line::new()
        .extend(top_line)
        .draw(buf, body.x, body.y, body.width);
    let below = body.y.saturating_add(2);
    if f.binary {
        let size = std::fs::metadata(app.root.join(&f.path))
            .map(|m| m.len())
            .unwrap_or(0);
        let said = format!("binary · {}", human(size));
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
    let top = diff::keep_in_view(app.changes.scroll, cur, room, |i| match rows[i] {
        CRow::Hunk(_) => 1,
        CRow::Line(h, l) => painter.height(&f.path, &f.hunks[h], l),
        CRow::Comment(c) => drafts
            .get(c)
            .map_or(1, |c| comment_lines(c, comment_room).len()),
    });
    let focused = app.changes.focus == Focus::Body;
    let selection = app.changes.anchor.map(|a| (a.min(cur), a.max(cur)));
    let bottom = area.y.saturating_add(area.height);
    let mut y = area.y;
    for (i, row) in rows.iter().enumerate().skip(top) {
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
                let mut line = diff::heading(h, &t, bg, is_cur);
                if app.reviews.is_reviewed(&f.path, &h.hash()) {
                    line = line.push("   ✓ reviewed", style(t.add, bg));
                }
                line.draw(buf, area.x, y, area.width);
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
                painter.code(buf, left, code, mark)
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
    app.changes.scroll = top;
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
    done: usize,
    total: usize,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct RowWidths {
    counts: usize,
    reviewed: usize,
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

fn row_widths(files: &[FileDiff], counts: &[(usize, usize)], t: &Theme) -> RowWidths {
    let widest_counts = files
        .iter()
        .map(|f| parts::spans_width(&counts_of(f, t, t.rail)))
        .max()
        .unwrap_or(0);
    let widest_reviewed = counts
        .iter()
        .map(|&(d, n)| util::width(&reviewed_mark(d, n)))
        .max()
        .unwrap_or(0);
    RowWidths {
        counts: COUNTS.max(widest_counts),
        reviewed: REVIEWED.max(widest_reviewed),
    }
}

fn file_line(row: FileRow, widths: RowWidths, width: usize, t: &Theme) -> Line<'static> {
    let FileRow {
        file,
        selected,
        done,
        total,
    } = row;
    let bg = if selected { t.active_row } else { t.rail };
    let name_w = width
        .saturating_sub(2 + widths.counts + BEFORE_REVIEWED + widths.reviewed + 1)
        .max(4);
    let name = parts::shown(file.path.rsplit('/').next().unwrap_or(&file.path));
    let name_look = match selected {
        true => bold(style(t.text, bg)),
        false => style(t.text, bg),
    };
    let counts = counts_of(file, t, bg);
    let pad = widths.counts.saturating_sub(parts::spans_width(&counts));
    let reviewed = reviewed_mark(done, total);
    let reviewed_look = match total > 0 && done == total {
        true => style(t.add, bg),
        false => style(t.muted, bg),
    };
    Line::new()
        .bg(bg)
        .push(
            format!("{} ", file.status.letter()),
            style(status_color(t, file.status), bg),
        )
        .push(util::pad(&name, name_w), name_look)
        .push(" ".repeat(pad), style(t.text, bg))
        .extend(counts)
        .push(" ".repeat(BEFORE_REVIEWED), style(t.text, bg))
        .push(
            format!("{reviewed:>w$}", w = widths.reviewed),
            reviewed_look,
        )
}

fn foot(app: &App) -> Option<String> {
    if let Some(note) = &app.scope_info.fallback_note {
        return Some(note.clone());
    }
    (!app.scope_info.rail.is_empty()).then(|| app.scope_info.rail.clone())
}

fn rail(buf: &mut Buffer, area: Rect, app: &App) {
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
    let reviewed = match total {
        0 => Vec::new(),
        _ => vec![(
            format!(
                "reviewed {done} of {}",
                util::plural(total, "hunk", "hunks")
            ),
            style(t.muted, t.rail),
        )],
    };
    let said = format!(
        "{noun} · {}",
        util::plural(app.diffs.len(), "file", "files")
    );
    r.line(title(said, reviewed, width, &t));
    if total > 0 {
        r.line(progress(done, total, width, &t));
    }
    let mut groups: BTreeMap<String, Vec<usize>> = BTreeMap::new();
    for (i, f) in app.diffs.iter().enumerate() {
        groups
            .entry(parent_dir(&f.path).to_string())
            .or_default()
            .push(i);
    }
    let widths = row_widths(&app.diffs, &counts, &t);
    let foot = foot(app);
    let footer = u16::from(foot.is_some()) * 2 + if app.drafts.is_empty() { 0 } else { 2 };
    'outer: for (dir, idxs) in &groups {
        if r.room() <= footer {
            break;
        }
        let folder = match dir.is_empty() {
            true => "./".to_string(),
            false => format!("{}/", parts::shown(dir)),
        };
        r.line(Line::new().push(folder, style(t.muted, t.rail)));
        for &i in idxs {
            if r.room() <= footer {
                r.line(Line::new().push("…", style(t.muted, t.rail)));
                break 'outer;
            }
            let (done, total) = counts[i];
            let row = FileRow {
                file: &app.diffs[i],
                selected: i == app.changes.file,
                done,
                total,
            };
            r.line(file_line(row, widths, width, &t));
        }
    }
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

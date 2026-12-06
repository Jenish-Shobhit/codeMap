use std::collections::BTreeMap;

use ratatui::buffer::Buffer;
use ratatui::layout::Rect;
use ratatui::style::{Color, Style};

use super::{bold, parts, put, style, Areas, Line, Rail};
use crate::app::{App, CRow, Focus};
use crate::git::{DiffLine, FileDiff, FileStatus, Hunk, LineKind};
use crate::theme::Theme;
use crate::util::{self, parent_dir};

pub fn render(buf: &mut Buffer, a: &Areas, app: &mut App) {
    rail(buf, a.rail, app);
    let t = app.theme;
    let body = a.body;
    if app.not_a_repo() {
        put(
            buf,
            body.x,
            body.y,
            &format!("not a git repository · {}", util::tilde(&app.root)),
            style(t.modified, t.body),
            body.width,
        );
        return;
    }
    if !app.repo_known || !app.diffs_loaded {
        put(
            buf,
            body.x,
            body.y,
            "reading git status…",
            style(t.muted, t.body),
            body.width,
        );
        return;
    }
    if let Some(e) = &app.diff_error {
        put(
            buf,
            body.x,
            body.y,
            &format!("git: {e}"),
            style(t.del, t.body),
            body.width,
        );
        return;
    }
    if app.diffs.is_empty() {
        let msg = match (
            &app.scope_info.turn_n,
            app.scope_info.fallback_note.is_none(),
        ) {
            (Some(n), true) if matches!(app.scope, crate::app::Scope::Turn) => {
                format!("turn {n} changed nothing")
            }
            _ => {
                let subject = app
                    .history
                    .commits
                    .first()
                    .map(|c| c.subject.clone())
                    .unwrap_or_default();
                if subject.is_empty() {
                    "no changes since HEAD".to_string()
                } else {
                    format!("no changes since HEAD · {subject}")
                }
            }
        };
        put(
            buf,
            body.x,
            body.y,
            &msg,
            style(t.muted, t.body),
            body.width,
        );
        return;
    }
    let file_idx = app.changes.file.min(app.diffs.len() - 1);
    let f = app.diffs[file_idx].clone();
    let (done, total) = app.reviewed_count(file_idx);
    let mut head = Line::new().push(f.path.clone(), bold(style(t.text, t.body)));
    if let Some(old) = &f.old_path {
        head = head.push(format!("  ← {old}"), style(t.renamed, t.body));
    }
    head = head.push("   ", style(t.muted, t.body));
    if f.adds() > 0 {
        head = head.push(format!("+{}", f.adds()), style(t.add, t.body));
    }
    if f.dels() > 0 {
        head = head.push(format!(" −{}", f.dels()), style(t.del, t.body));
    }
    if total > 0 {
        let st = if done == total {
            style(t.add, t.body)
        } else {
            style(t.muted, t.body)
        };
        head = head.push(format!("    ✓ {done} of {total}"), st);
    }
    if let Some(cut) = f.cut {
        head = head.push(format!("    {}", cut.note()), style(t.muted, t.body));
    }
    head.draw(buf, body.x, body.y, body.width);
    if f.binary {
        let size = std::fs::metadata(app.root.join(&f.path))
            .map(|m| m.len())
            .unwrap_or(0);
        put(
            buf,
            body.x,
            body.y + 2,
            &format!("binary · {}", human(size)),
            style(t.modified, t.body),
            body.width,
        );
        return;
    }
    if f.hunks.is_empty() {
        let what = match (&f.unread, f.status) {
            (Some(why), _) => why.says(),
            (None, FileStatus::Renamed) => "renamed, content unchanged".to_string(),
            (None, FileStatus::Deleted) => "deleted".to_string(),
            (None, _) => "no text changes".to_string(),
        };
        let color = if f.unread.is_some() {
            t.modified
        } else {
            t.muted
        };
        put(
            buf,
            body.x,
            body.y + 2,
            &what,
            style(color, t.body),
            body.width,
        );
        return;
    }
    let rows = app.change_rows(file_idx);
    let view_h = body.height.saturating_sub(1) as usize;
    let cur = app.changes.row.min(rows.len().saturating_sub(1));
    if cur < app.changes.scroll {
        app.changes.scroll = cur;
    } else if cur >= app.changes.scroll + view_h {
        app.changes.scroll = cur + 1 - view_h;
    }
    let sel_range = app.changes.anchor.map(|a| (a.min(cur), a.max(cur)));
    for (i, row) in rows
        .iter()
        .enumerate()
        .skip(app.changes.scroll)
        .take(view_h)
    {
        let y = body.y + 1 + (i - app.changes.scroll) as u16;
        let is_cur = i == cur && app.changes.focus == Focus::Body;
        let in_sel = sel_range.is_some_and(|(a, b)| i >= a && i <= b);
        match row {
            CRow::Hunk(hi) => {
                let h = &f.hunks[*hi];
                let name = hunk_name(h);
                let reviewed = app.reviews.is_reviewed(&f.path, &h.hash());
                let bg = if is_cur { t.active_row } else { t.body };
                let mut line = Line::new()
                    .bg(bg)
                    .push("@@ ", style(t.rule, bg))
                    .push(name, style(t.text2, bg))
                    .push(
                        format!(" · {}–{}", h.new_start, h.new_end()),
                        style(t.muted, bg),
                    );
                if reviewed {
                    line = line.push("   ✓ reviewed", style(t.add, bg));
                }
                line.draw(buf, body.x, y, body.width);
            }
            CRow::Line(hi, li) => {
                let dl = &f.hunks[*hi].lines[*li];
                diff_line(
                    buf,
                    Rect::new(body.x, y, body.width, 1),
                    dl,
                    &t,
                    RowMark {
                        cursor: is_cur,
                        selected: in_sel,
                    },
                );
            }
            CRow::Comment(ci) => {
                let c = &app.drafts[*ci];
                let bg = if is_cur { t.active_row } else { t.body };
                Line::new()
                    .bg(bg)
                    .push("        ⎿ ", style(t.renamed, bg))
                    .push(c.text.clone(), style(t.renamed, bg))
                    .draw(buf, body.x, y, body.width);
            }
        }
    }
}

pub(super) fn hunk_name(h: &Hunk) -> String {
    if h.section.is_empty() {
        "top level".into()
    } else {
        util::truncate(&h.section, 40)
    }
}

fn human(n: u64) -> String {
    if n < 1024 {
        format!("{n} B")
    } else {
        format!("{} KB", n / 1024)
    }
}

#[derive(Debug, Clone, Copy, Default)]
pub struct RowMark {
    pub cursor: bool,
    pub selected: bool,
}

pub fn diff_line(buf: &mut Buffer, at: Rect, dl: &DiffLine, t: &Theme, mark: RowMark) {
    let (x, y, w) = (at.x, at.y, at.width);
    let RowMark { cursor, selected } = mark;
    let (sign, band, sign_color, text_color): (&str, Color, Color, Color) = match dl.kind {
        LineKind::Add => ("+", t.add_bg, t.add, t.text),
        LineKind::Del => ("−", t.del_bg, t.del, t.text),
        LineKind::Context => (" ", t.body, t.muted, t.text2),
    };
    let bg = if selected {
        t.selection
    } else if cursor && dl.kind == LineKind::Context {
        t.active_row
    } else {
        band
    };
    let no = dl
        .new_no
        .or(dl.old_no)
        .map(|n| n.to_string())
        .unwrap_or_default();
    let marker = if cursor { "›" } else { " " };
    let st = |c: Color| -> Style { style(c, bg) };
    let text = util::sanitize_line(&dl.text);
    Line::new()
        .bg(bg)
        .push(marker, bold(st(t.text)))
        .push(format!("{no:>4}"), st(t.muted))
        .push(sign, st(sign_color))
        .push(" ", st(text_color))
        .push(
            text,
            if cursor {
                bold(st(text_color))
            } else {
                st(text_color)
            },
        )
        .draw(buf, x, y, w);
}

fn rail(buf: &mut Buffer, area: Rect, app: &App) {
    if area.width == 0 {
        return;
    }
    let t = app.theme;
    let mut r = Rail::new(buf, area, t);
    if !app.agents.is_empty() {
        r.section("agents");
        for a in &app.agents {
            let bg = t.rail;
            let (dot, c) = if a.working {
                ("● ", t.add)
            } else {
                ("○ ", t.muted)
            };
            let mut line = Line::new()
                .push(dot, style(c, bg))
                .push(
                    util::pad(&a.label, 14),
                    if a.selected {
                        bold(style(t.text, bg))
                    } else {
                        style(t.text2, bg)
                    },
                )
                .push(
                    format!(" {}", util::plural(a.files, "file", "files")),
                    style(t.muted, bg),
                );
            if a.adds > 0 {
                line = line.push(format!(" +{}", a.adds), style(t.add, bg));
            }
            if a.dels > 0 {
                line = line.push(format!(" −{}", a.dels), style(t.del, bg));
            }
            r.line(line);
        }
        r.blank();
    }
    let noun = if app.scope_info.noun.is_empty() {
        "changes".to_string()
    } else {
        app.scope_info.noun.clone()
    };
    r.section(&format!(
        "{noun} · {}",
        util::plural(app.diffs.len(), "file", "files")
    ));
    let mut groups: BTreeMap<String, Vec<usize>> = BTreeMap::new();
    for (i, f) in app.diffs.iter().enumerate() {
        groups
            .entry(parent_dir(&f.path).to_string())
            .or_default()
            .push(i);
    }
    let footer = 2 + if app.drafts.is_empty() { 0 } else { 2 };
    'outer: for (dir, idxs) in &groups {
        if r.room() <= footer {
            break;
        }
        r.line(Line::new().push(
            if dir.is_empty() {
                "./".to_string()
            } else {
                format!("{dir}/")
            },
            style(t.text2, t.rail),
        ));
        for &i in idxs {
            if r.room() <= footer {
                r.line(Line::new().push("…", style(t.muted, t.rail)));
                break 'outer;
            }
            let f = &app.diffs[i];
            let sel = i == app.changes.file;
            let bg = if sel { t.active_row } else { t.rail };
            let letter = f.status.letter();
            let lc = match f.status {
                FileStatus::Added | FileStatus::Untracked => t.add,
                FileStatus::Deleted => t.del,
                FileStatus::Renamed | FileStatus::Copied => t.renamed,
                FileStatus::Modified => t.modified,
            };
            let name = f.path.rsplit('/').next().unwrap_or(&f.path);
            let (done, total) = app.reviewed_count(i);
            let mut line = Line::new()
                .bg(bg)
                .push(format!("{letter} "), style(lc, bg))
                .push(
                    util::pad(name, 20),
                    if sel {
                        bold(style(t.text, bg))
                    } else {
                        style(t.text, bg)
                    },
                );
            if f.binary {
                line = line.push(" bin", style(t.modified, bg));
            } else {
                if f.adds() > 0 {
                    line = line.push(format!(" +{}", f.adds()), style(t.add, bg));
                }
                if f.dels() > 0 {
                    line = line.push(format!(" −{}", f.dels()), style(t.del, bg));
                }
            }
            if total > 0 && done == total {
                line = line.push(" ✓", style(t.add, bg));
            }
            r.line(line);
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
    let scope = app
        .scope_info
        .fallback_note
        .clone()
        .unwrap_or_else(|| app.scope_info.rail.clone());
    r.footer(
        Line::new()
            .push("scope  ", bold(style(t.text2, t.rail)))
            .push(scope, style(t.muted, t.rail)),
    );
}

pub fn render_diff_list(
    buf: &mut Buffer,
    area: Rect,
    files: &[FileDiff],
    scroll: usize,
    t: &Theme,
) -> usize {
    let mut rows: Vec<Line> = Vec::new();
    for f in files {
        let mut head = Line::new().push(parts::shown(&f.path), bold(style(t.text, t.body)));
        if f.adds() > 0 {
            head = head.push(format!("  +{}", f.adds()), style(t.add, t.body));
        }
        if f.dels() > 0 {
            head = head.push(format!(" −{}", f.dels()), style(t.del, t.body));
        }
        rows.push(head);
        rows.extend(file_diff_rows(f, t));
        rows.push(Line::new());
    }
    draw_rows(buf, area, &rows, scroll)
}

pub fn draw_rows(buf: &mut Buffer, area: Rect, rows: &[Line], scroll: usize) -> usize {
    for (i, line) in rows
        .iter()
        .skip(scroll)
        .take(area.height as usize)
        .enumerate()
    {
        line.draw(buf, area.x, area.y + i as u16, area.width);
    }
    rows.len()
}

pub fn file_diff_rows(f: &FileDiff, t: &Theme) -> Vec<Line<'static>> {
    file_diff_window(f, t, 0, usize::MAX)
}

pub fn file_diff_window(f: &FileDiff, t: &Theme, start: usize, count: usize) -> Vec<Line<'static>> {
    let wanted = start..start.saturating_add(count);
    let mut rows: Vec<Line> = Vec::new();
    let mut at = 0;
    let mut row = |make: &dyn Fn() -> Line<'static>| {
        if wanted.contains(&at) {
            rows.push(make());
        }
        at += 1;
    };
    if let Some(old) = &f.old_path {
        let how = match f.status {
            FileStatus::Copied => "copied",
            _ => "renamed",
        };
        row(&|| {
            let was = format!("  {how} from {}", parts::shown(old));
            Line::new().push(was, style(t.renamed, t.body))
        });
    }
    if f.binary {
        row(&|| Line::new().push("  binary", style(t.modified, t.body)));
    }
    for h in &f.hunks {
        row(&|| hunk_head(h, t));
        for dl in &h.lines {
            row(&|| diff_list_line(dl, t));
        }
    }
    rows
}

fn hunk_head(h: &Hunk, t: &Theme) -> Line<'static> {
    let head = Line::new().push("@@ ", style(t.rule, t.body));
    if h.section.is_empty() {
        return head.push(
            format!("lines {}–{}", h.new_start, h.new_end()),
            style(t.muted, t.body),
        );
    }
    head.push(
        util::truncate(&parts::shown(&h.section), 50),
        style(t.text2, t.body),
    )
    .push(
        format!(" · {}–{}", h.new_start, h.new_end()),
        style(t.muted, t.body),
    )
}

fn diff_list_line(dl: &DiffLine, t: &Theme) -> Line<'static> {
    let (sign, bg, sc, tc) = match dl.kind {
        LineKind::Add => ("+", t.add_bg, t.add, t.text),
        LineKind::Del => ("−", t.del_bg, t.del, t.text),
        LineKind::Context => (" ", t.body, t.muted, t.text2),
    };
    let no = dl
        .new_no
        .or(dl.old_no)
        .map(|n| n.to_string())
        .unwrap_or_default();
    Line::new()
        .bg(bg)
        .push(format!(" {no:>4}"), style(t.muted, bg))
        .push(sign, style(sc, bg))
        .push(" ", style(tc, bg))
        .push(util::sanitize_line(&dl.text), style(tc, bg))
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

    fn texts(lines: &[Line]) -> Vec<String> {
        lines
            .iter()
            .map(|l| l.spans.iter().map(|(s, _)| s.as_str()).collect())
            .collect()
    }

    #[test]
    fn a_window_of_the_diff_is_the_same_rows_as_the_whole_diff() {
        let files = diff::parse(RENAMED_WITH_TWO_HUNKS);
        let file = &files[0];
        let t = Theme::from_config_text("");
        let whole = texts(&file_diff_rows(file, &t));
        assert_eq!(whole.len(), diff_row_count(file));
        assert_eq!(whole[0], "  renamed from old.rs");
        for start in hunk_starts(file) {
            assert!(whole[start].starts_with("@@ "), "{start}: {whole:?}");
        }
        for start in 0..whole.len() + 2 {
            for count in 0..whole.len() + 2 {
                let window = texts(&file_diff_window(file, &t, start, count));
                let end = (start + count).min(whole.len());
                assert_eq!(window, whole[start.min(end)..end], "{start} {count}");
            }
        }
    }
}

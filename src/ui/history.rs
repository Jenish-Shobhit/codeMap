use ratatui::buffer::Buffer;
use ratatui::layout::Rect;
use ratatui::style::Color;

use super::diff::{self, Painter};
use super::parts::{self, Span};
use super::{bold, commit_page, put, style, Areas, Line, Rail};
use crate::app::{App, HISTORY_LIMIT};
use crate::git::graph::{self, Fit, Glyph, Mark, Reach, HEAD_COMMIT};
use crate::git::{Commit, FileDiff};
use crate::history::FileHistory;
use crate::paint::Paint;
use crate::scroll::At;
use crate::sideways::Sideways;
use crate::syntax::Kind;
use crate::theme::Theme;
use crate::util;
use std::cell::RefCell;

pub const AUTHOR_WIDTH: usize = 10;
pub const AGE_WIDTH: usize = 5;
const BEFORE_AUTHOR: usize = 3;
const AFTER_AGE: usize = 1;
const FILES_IN_THE_SIDE: usize = 8;
const FEWEST_BODY_LINES: usize = 2;
const FEWEST_DIFF_LINES: usize = 4;
pub const BAR_CELLS: usize = 5;

pub fn file_summary(app: &App) -> Option<String> {
    let file = app.file_history.as_ref()?;
    let mut line = format!("history of {}", parts::shown_name(&file.path));
    if file.loaded && file.log.error.is_none() {
        let shown = file.log.commits.len();
        let count = if shown >= HISTORY_LIMIT {
            format!("{shown}+ commits")
        } else {
            util::plural(shown, "commit", "commits")
        };
        line.push_str(&format!(" · {count}"));
    }
    Some(line)
}

fn history_read(app: &App) -> bool {
    app.history_loaded && app.history.error.is_none()
}

fn said_in_the_body(buf: &mut Buffer, body: Rect, e: &str, t: &Theme) {
    let lead = crate::git::lead_for(e);
    super::said(buf, body, lead, e, style(t.del, t.body));
}

fn no_commits_touch(buf: &mut Buffer, body: Rect, file: &FileHistory, t: &Theme) {
    if let Some(e) = &file.log.error {
        said_in_the_body(buf, body, e, t);
        return;
    }
    let lines = [
        (
            format!(
                "no commit has touched {} yet",
                parts::shown_name(&file.path)
            ),
            style(t.text, t.body),
        ),
        (
            "a new or untracked file has a history once it is committed".to_string(),
            style(t.muted, t.body),
        ),
    ];
    for (y, (text, look)) in (body.y..).zip(lines) {
        put(buf, body.x, y, &text, look, body.width);
    }
}

pub fn header_summary(app: &App) -> Option<String> {
    let repo = app.repo.as_ref().filter(|_| history_read(app))?;
    if repo.head.is_none() {
        return Some("no commits yet".into());
    }
    Some(format!(
        "{} · {} · {} · HEAD {}",
        util::plural(
            app.history.total.max(app.history.commits.len()),
            "commit",
            "commits"
        ),
        util::plural(app.history.branches, "branch", "branches"),
        util::plural(app.history.worktrees.max(1), "worktree", "worktrees"),
        head_name(app)
    ))
}

fn head_name(app: &App) -> String {
    let Some(repo) = app.repo.as_ref() else {
        return "HEAD".into();
    };
    let name = repo
        .branch
        .clone()
        .or_else(|| repo.head.as_ref().map(|h| h[..7.min(h.len())].to_string()))
        .unwrap_or_else(|| "HEAD".into());
    parts::shown(&name)
}

pub fn lane_color(t: &Theme, lane: usize) -> Color {
    [t.renamed, t.config, t.branch, t.modified][lane % 4]
}

pub fn graph_spans(glyphs: &[Glyph], t: &Theme, bg: Color) -> Vec<Span> {
    let mut out: Vec<Span> = Vec::new();
    for glyph in glyphs {
        let look = match glyph.mark {
            Mark::Commit if glyph.ch == HEAD_COMMIT => bold(style(t.add, bg)),
            Mark::Commit => bold(style(lane_color(t, glyph.lane), bg)),
            Mark::Hidden => style(t.muted, bg),
            Mark::Line => style(lane_color(t, glyph.lane), bg),
        };
        match out.last_mut() {
            Some((text, last)) if *last == look => text.push(glyph.ch),
            _ => out.push((glyph.ch.to_string(), look)),
        }
    }
    out
}

pub fn plain_dot(t: &Theme, bg: Color) -> Vec<Span> {
    graph_spans(&[Glyph::commit(false, 0)], t, bg)
}

pub struct Row<'a> {
    pub graph: Vec<Span>,
    pub commit: &'a Commit,
    pub note: Option<Span>,
    pub selected: bool,
}

pub fn commit_line(row: Row, width: usize, now: i64, t: &Theme, bg: Color) -> Line<'static> {
    let muted = style(t.muted, bg);
    let commit = row.commit;
    let mut left = row.graph;
    if !left.is_empty() {
        left.push((" ".to_string(), muted));
    }
    left.push((format!("{} ", commit.short()), muted));
    let right_w = BEFORE_AUTHOR + AUTHOR_WIDTH + AGE_WIDTH + AFTER_AGE;
    let region = width.saturating_sub(parts::spans_width(&left) + right_w);
    let middle = parts::subject_beside_chips(
        parts::subject_spans(&commit.subject, t, bg, row.selected),
        &commit.chips(),
        row.note,
        region,
        t,
        bg,
    );
    let author = parts::short_author(&commit.author, AUTHOR_WIDTH);
    let age = util::ago(commit.time, now);
    Line::new()
        .fill(bg)
        .extend(left)
        .extend(parts::fill_to(middle, region, muted))
        .push(" ".repeat(BEFORE_AUTHOR), muted)
        .push(util::pad(&author, AUTHOR_WIDTH), muted)
        .push(format!("{age:>AGE_WIDTH$}"), muted)
}

pub const SHALLOW_END: &str = "shallow · history ends here";
pub const REPLACED: &str = "replaced with git replace";

fn words_of(note: &str) -> String {
    match note {
        graph::SHALLOW_END => SHALLOW_END.to_string(),
        graph::REPLACED => REPLACED.to_string(),
        other => parts::shown(other),
    }
}

fn said_notes(c: &Commit) -> Option<String> {
    let notes: Vec<String> = c.notes().into_iter().map(words_of).collect();
    (!notes.is_empty()).then(|| notes.join(" · "))
}

fn notes_beside(c: &Commit, t: &Theme, bg: Color) -> Option<Span> {
    said_notes(c).map(|said| (format!("  {said}"), style(t.muted, bg)))
}

pub fn notes_line(c: &Commit, t: &Theme, bg: Color) -> Option<Line<'static>> {
    said_notes(c).map(|said| Line::new().push(said, style(t.muted, bg)))
}

fn rename_note(file: &FileHistory, i: usize, t: &Theme, bg: Color) -> Option<Span> {
    let from = file.renamed_from(i)?;
    let how = if file.copied_from(i) {
        "copied"
    } else {
        "renamed"
    };
    Some((
        format!("  {how} from {}", parts::shown_name(from)),
        style(t.renamed, bg),
    ))
}

pub fn render(buf: &mut Buffer, a: &Areas, app: &mut App) {
    let t = app.theme;
    app.ensure_commit_detail();
    if app.commit_is_open() && !app.history.commits.is_empty() {
        commit_page::render(buf, a, app);
        return;
    }
    if app.file_history.is_some() {
        file_rail(buf, a.rail, app);
    } else if app.history.find.is_some() {
        find_rail(buf, a.rail, app);
    } else {
        rail(buf, a.rail, app);
    }
    let body = a.body;
    if body.width == 0 {
        return;
    }
    if app.not_a_repo() {
        put(
            buf,
            body.x,
            body.y,
            &format!("not a git repository · {}", app.tilde(&app.root)),
            style(t.modified, t.body),
            body.width,
        );
        return;
    }
    if !app.shown_history_loaded() {
        put(
            buf,
            body.x,
            body.y,
            "reading history…",
            style(t.muted, t.body),
            body.width,
        );
        return;
    }
    if app.shown_history().commits.is_empty() {
        match &app.file_history {
            Some(file) => no_commits_touch(buf, body, file, &t),
            None => match &app.history.error {
                Some(e) => said_in_the_body(buf, body, e, &t),
                None => {
                    put(
                        buf,
                        body.x,
                        body.y,
                        "no commits yet",
                        style(t.muted, t.body),
                        body.width,
                    );
                }
            },
        }
        return;
    }
    if app.shown_history().show_diff {
        opened_in_a_file(buf, body, app);
        return;
    }
    let shown = app.shown_history();
    let c = &shown.commits[shown.sel.min(shown.commits.len() - 1)];
    let files = shown
        .detail
        .as_ref()
        .filter(|(s, _)| *s == c.sha)
        .map(|(_, d)| d.as_slice());
    side(
        buf,
        body,
        c,
        files,
        app.file_history.is_some(),
        &t,
        &app.paint,
    );
}

fn opened_in_a_file(buf: &mut Buffer, body: Rect, app: &mut App) {
    let t = app.theme;
    let shown = app.shown_history();
    let sel = shown.sel.min(shown.commits.len().saturating_sub(1));
    let Some(c) = shown.commits.get(sel).cloned() else {
        return;
    };
    let path = app
        .file_history
        .as_ref()
        .map(|f| f.path.clone())
        .unwrap_or_default();
    app.sideways.follow(&format!("file {path} {}", c.sha));
    let now = util::now_unix();
    let author = parts::shown(&c.author);
    let ago = util::ago_in_words(c.time, now);
    let facts = [
        format!("{author} · {} · {ago}", util::date(c.time)),
        format!("{author} · {ago}"),
        ago,
    ];
    diff::commit_line(c.short(), &c.subject, &facts, body.width, &t)
        .draw(buf, body.x, body.y, body.width);
    let area = diff::below(body, 2);
    let shown = app.shown_history();
    let Some((_, files)) = shown.detail.as_ref().filter(|(s, _)| *s == c.sha) else {
        put(
            buf,
            area.x,
            area.y,
            "reading the diff…",
            style(t.muted, t.body),
            area.width,
        );
        return;
    };
    let digits = diff::digits_of(files);
    let mut painter = Painter::new(
        &t,
        app.paint.borrow_mut(),
        digits,
        &app.sideways,
        area.width,
    );
    let scroll = shown.diff_scroll;
    let top = diff::commit_files(buf, area, files, scroll, app.sideways.place(), &mut painter);
    let (room, longest) = (painter.room(), painter.longest);
    drop(painter);
    app.sideways.seen(room, longest);
    app.shown_history_mut().diff_scroll = top;
}

pub const FACTS_BETWEEN: &str = " · ";

pub fn facts(c: &Commit, now: i64, width: usize) -> Vec<String> {
    let facts = [
        c.short().to_string(),
        parts::shown(&c.author),
        util::date_time(c.time),
        util::ago_in_words(c.time, now),
    ];
    parts::joined_lines(&facts, FACTS_BETWEEN, width)
        .iter()
        .flat_map(|line| parts::wrap(line, width))
        .collect()
}

struct BodyRow {
    line: usize,
    ends_its_line: bool,
    text: String,
}

pub fn body_preview(
    body: &str,
    width: usize,
    room: usize,
    t: &Theme,
    bg: Color,
) -> Vec<Line<'static>> {
    let mut rows: Vec<BodyRow> = Vec::new();
    for (line, paragraph) in body.lines().enumerate() {
        let wrapped = parts::wrap(&parts::shown_text(paragraph), width);
        let last = wrapped.len().saturating_sub(1);
        rows.extend(wrapped.into_iter().enumerate().map(|(i, text)| BodyRow {
            line,
            ends_its_line: i == last,
            text,
        }));
        if rows.len() > room {
            break;
        }
    }
    let cut = rows.len() > room;
    if cut {
        rows.truncate(room.saturating_sub(1));
    }
    let whole_lines = rows
        .last()
        .map_or(0, |row| row.line + usize::from(row.ends_its_line));
    let mut out: Vec<Line> = rows
        .into_iter()
        .map(|row| {
            Line::new().extend(parts::returns_muted(
                &row.text,
                style(t.text, bg),
                style(t.syntax_style(Kind::Marker).fg.unwrap_or(t.muted), bg),
            ))
        })
        .collect();
    if cut {
        let hidden = body.lines().count().saturating_sub(whole_lines);
        out.push(Line::new().push(
            format!("… {} more", util::plural(hidden, "line", "lines")),
            style(t.muted, bg),
        ));
    }
    out
}

pub fn totals(files: &[FileDiff]) -> (usize, usize) {
    files
        .iter()
        .fold((0, 0), |(a, d), f| (a + f.adds(), d + f.dels()))
}

pub fn largest_change(files: &[FileDiff]) -> usize {
    files.iter().map(|f| f.adds() + f.dels()).max().unwrap_or(0)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FileColumns {
    pub name: usize,
    pub counts: usize,
    pub bar: usize,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Wanted {
    pub name: usize,
    pub counts: usize,
    pub bar: usize,
    pub after_bar: usize,
}

const KIND_LETTER: usize = 2;
const BEFORE_THE_COUNTS: usize = 1;

impl FileColumns {
    pub fn fit(files: &[FileDiff], width: usize, wanted: Wanted) -> FileColumns {
        FileColumns::fit_paths(files.iter().map(|f| f.path.as_str()), width, wanted)
    }

    pub fn fit_paths<'a>(
        paths: impl IntoIterator<Item = &'a str>,
        width: usize,
        wanted: Wanted,
    ) -> FileColumns {
        let needed = paths
            .into_iter()
            .map(|path| util::width(&util::shortest_whole_name(&parts::shown_name(path))))
            .max()
            .unwrap_or(0)
            + BEFORE_THE_COUNTS;
        let room_beside = |counts: usize, bar: usize| {
            let after = match bar {
                0 => 0,
                cells => cells + wanted.after_bar,
            };
            width.saturating_sub(KIND_LETTER + counts + after)
        };
        let ways = [(wanted.counts, wanted.bar), (wanted.counts, 0), (0, 0)];
        let (counts, bar) = ways
            .into_iter()
            .find(|&(counts, bar)| needed <= room_beside(counts, bar))
            .unwrap_or((0, 0));
        let room = room_beside(counts, bar);
        FileColumns {
            name: wanted.name.min(room).max(needed.min(room)),
            counts,
            bar,
        }
    }
}

pub fn counts_column(files: &[FileDiff], fewest: usize, t: &Theme) -> usize {
    let widest = files
        .iter()
        .map(|f| parts::spans_width(&parts::counts(f.adds(), f.dels(), t, t.body)))
        .max()
        .unwrap_or(0);
    fewest.max(widest + 1)
}

pub fn file_row(
    f: &FileDiff,
    columns: &FileColumns,
    largest: usize,
    t: &Theme,
    bg: Color,
    strong: bool,
) -> Line<'static> {
    let name_look = match strong {
        true => bold(style(t.text, bg)),
        false => style(t.text, bg),
    };
    let name = util::path_within(&parts::shown_name(&f.path), columns.name.saturating_sub(1));
    let counts = match f.binary {
        true => vec![("binary".to_string(), style(t.modified, bg))],
        false => parts::counts(f.adds(), f.dels(), t, bg),
    };
    let line = Line::new()
        .fill(bg)
        .push(
            format!("{} ", f.status.letter()),
            style(super::files::status_color(t, f.status), bg),
        )
        .push(util::pad(&name, columns.name), name_look);
    let line = match columns.counts {
        0 => line,
        cells => line.extend(parts::fill_to(counts, cells, style(t.muted, bg))),
    };
    match columns.bar {
        0 => line,
        cells => line.extend(parts::bar(f.adds(), f.dels(), largest, cells, t, bg)),
    }
}

pub fn files_head_parts(files: &[FileDiff], t: &Theme, bg: Color) -> (Span, Vec<Span>) {
    let (added, removed) = totals(files);
    let title = util::plural(files.len(), "file", "files");
    (
        (title, bold(style(t.muted, bg))),
        parts::counts(added, removed, t, bg),
    )
}

const BESIDE_THE_TITLE: usize = 3;

pub fn files_head(
    files: &[FileDiff],
    columns: &FileColumns,
    t: &Theme,
    bg: Color,
) -> Line<'static> {
    let ((title, look), counts) = files_head_parts(files, t, bg);
    let title_column = match columns.counts {
        0 => util::width(&title) + BESIDE_THE_TITLE,
        _ => columns.name + KIND_LETTER,
    };
    Line::new()
        .fill(bg)
        .push(util::pad(&title, title_column), look)
        .extend(counts)
}

pub fn diff_head(f: &FileDiff, t: &Theme, look: ratatui::style::Style) -> Vec<Span> {
    let mut head = vec![(parts::shown_name(&f.path), look)];
    let counts = parts::counts(f.adds(), f.dels(), t, t.body);
    if !counts.is_empty() {
        head.push(("   ".to_string(), style(t.text, t.body)));
        head.extend(counts);
    }
    head
}

fn named_then(f: &FileDiff, width: usize, t: &Theme) -> Line<'static> {
    let name = match &f.old_path {
        Some(old) => format!(
            "{} → {}",
            parts::shown_name(old),
            parts::shown_name(&f.path)
        ),
        None => parts::shown_name(&f.path),
    };
    let letter = (
        format!("{} ", f.status.letter()),
        style(super::files::status_color(t, f.status), t.body),
    );
    let room = width.saturating_sub(util::width(&letter.0));
    let named = vec![(name, style(t.text, t.body))];
    Line::new()
        .push(letter.0, letter.1)
        .extend(diff::with_the_kind_that_fits(named, f, room, t))
}

fn side_diff(buf: &mut Buffer, area: Rect, file: &FileDiff, t: &Theme, paint: &RefCell<Paint>) {
    let digits = diff::digits_of([file]);
    let still = Sideways::default();
    let mut painter = Painter::new(t, paint.borrow_mut(), digits, &still, area.width);
    diff::one_file(buf, area, file, At::START, &mut painter);
}

fn side(
    buf: &mut Buffer,
    body: Rect,
    c: &Commit,
    files: Option<&[FileDiff]>,
    in_a_file: bool,
    t: &Theme,
    paint: &RefCell<Paint>,
) {
    let w = body.width as usize;
    let h = body.height as usize;
    let now = util::now_unix();
    let mut top: Vec<Line> = Vec::new();
    for chunk in parts::wrap(&parts::shown(&c.subject), w) {
        top.push(Line::new().push(chunk, bold(style(t.text, t.body))));
    }
    for line in facts(c, now, w) {
        top.push(Line::new().push(line, style(t.muted, t.body)));
    }
    for chips in parts::chip_rows(&c.chips(), w, w, t, t.body) {
        top.push(Line::new().extend(chips));
    }
    top.extend(notes_line(c, t, t.body));
    let listed = files.map_or(1, |f| f.len().min(FILES_IN_THE_SIDE + 1));
    let below = match in_a_file {
        true => 2 + FEWEST_DIFF_LINES,
        false => 2 + listed + 1 + FEWEST_DIFF_LINES,
    };
    if !in_a_file && !c.body.is_empty() {
        top.push(Line::new());
        let room = h.saturating_sub(top.len() + below).max(FEWEST_BODY_LINES);
        top.extend(body_preview(&c.body, w, room, t, t.body));
    }
    top.push(Line::new());
    let Some(files) = files else {
        top.push(Line::new().push("reading files…", style(t.muted, t.body)));
        diff::draw_lines(buf, body, &top);
        return;
    };
    let shown_file = files.first();
    if in_a_file {
        let (added, removed) = totals(files);
        top.push(
            Line::new()
                .push("this file in that commit", bold(style(t.text, t.body)))
                .push("   ", style(t.text, t.body))
                .extend(parts::counts(added, removed, t, t.body)),
        );
        for f in files {
            top.push(named_then(f, w, t));
        }
        let used = diff::draw_lines(buf, body, &top);
        if let Some(f) = shown_file {
            side_diff(buf, diff::below(body, used), f, t, paint);
        }
        return;
    }
    if files.is_empty() {
        top.push(Line::new().push("no files changed", style(t.muted, t.body)));
        diff::draw_lines(buf, body, &top);
        return;
    }
    let shown_files = if files.len() > FILES_IN_THE_SIDE + 1 {
        FILES_IN_THE_SIDE
    } else {
        files.len()
    };
    let longest = files
        .iter()
        .map(|f| util::width(&parts::shown_name(&f.path)))
        .max()
        .unwrap_or(0);
    let wanted = Wanted {
        name: (longest + 2).max(26),
        counts: counts_column(files, 11, t),
        bar: BAR_CELLS,
        after_bar: 1,
    };
    let columns = FileColumns::fit(&files[..shown_files], w, wanted);
    top.push(files_head(files, &columns, t, t.body));
    let largest = largest_change(files);
    for (i, f) in files.iter().enumerate().take(shown_files) {
        let bg = if i == 0 { t.active_row } else { t.body };
        top.push(file_row(f, &columns, largest, t, bg, i == 0));
    }
    if shown_files < files.len() {
        top.push(Line::new().push(
            format!(
                "… {} more",
                util::plural(files.len() - shown_files, "file", "files")
            ),
            style(t.muted, t.body),
        ));
    }
    top.push(Line::new().push("─".repeat(w.saturating_sub(1)), style(t.rule, t.body)));
    if let Some(f) = shown_file {
        let head = diff_head(f, t, bold(style(t.text, t.body)));
        top.push(Line::new().extend(diff::with_the_kind_that_fits(head, f, w, t)));
    }
    let used = diff::draw_lines(buf, body, &top);
    if let Some(f) = shown_file {
        side_diff(buf, diff::below(body, used), f, t, paint);
    }
}

fn keep_in_view(sel: usize, scroll: usize, room: usize) -> usize {
    let room = room.max(1);
    if sel < scroll {
        sel
    } else if sel >= scroll + room {
        sel + 1 - room
    } else {
        scroll
    }
}

pub fn history_title(app: &App, width: usize) -> String {
    let history = &app.history;
    let listed = history.commits.len();
    let count = if listed >= HISTORY_LIMIT && history.total > listed {
        format!("latest {listed} of {} commits", history.total)
    } else {
        util::plural(listed, "commit", "commits")
    };
    let reach = match history.reach {
        Reach::AllBranches => "all branches".to_string(),
        Reach::OnlyHead => format!("only {}", head_name(app)),
    };
    let longest_first = match history_read(app) {
        true => vec![
            format!("history · {count} · {reach}"),
            format!("history · {count}"),
        ],
        false => vec![format!("history · {reach}")],
    };
    longest_first
        .into_iter()
        .find(|title| util::width(title) <= width)
        .unwrap_or_else(|| "history".to_string())
}

pub struct Searched {
    pub matches: usize,
    pub loaded: usize,
    pub total: usize,
}

impl Searched {
    pub fn title(&self, width: usize) -> String {
        let found = format!("matches · {}", self.matches);
        if self.loaded >= self.total {
            return found;
        }
        let (loaded, total) = (self.loaded, self.total);
        [
            format!("{found} · searched the latest {loaded} of {total}"),
            format!("{found} · latest {loaded} of {total}"),
        ]
        .into_iter()
        .find(|title| util::width(title) <= width)
        .unwrap_or(found)
    }
}

fn file_rail(buf: &mut Buffer, area: Rect, app: &mut App) {
    if area.width == 0 {
        return;
    }
    let t = app.theme;
    let now = util::now_unix();
    let Some(file) = app.file_history.as_mut() else {
        return;
    };
    let rows = (area.height as usize).saturating_sub(1).max(1);
    let log = &mut file.log;
    log.scroll = keep_in_view(log.sel, log.scroll, rows);
    let file = &*file;
    let width = area.width.saturating_sub(1) as usize;
    let mut r = Rail::new(buf, area, t);
    r.section(&format!("history of {}", parts::shown_name(&file.path)));
    for (i, c) in file
        .log
        .commits
        .iter()
        .enumerate()
        .skip(file.log.scroll)
        .take(rows)
    {
        let selected = i == file.log.sel;
        let bg = if selected { t.active_row } else { t.rail };
        let row = Row {
            graph: plain_dot(&t, bg),
            commit: c,
            note: rename_note(file, i, &t, bg).or_else(|| notes_beside(c, &t, bg)),
            selected,
        };
        r.line(commit_line(row, width, now, &t, bg));
    }
}

fn find_rail(buf: &mut Buffer, area: Rect, app: &mut App) {
    if area.width == 0 {
        return;
    }
    let t = app.theme;
    let now = util::now_unix();
    let history = &app.history;
    let Some(find) = &history.find else {
        return;
    };
    let rows = (area.height as usize).saturating_sub(1).max(1);
    let at = find
        .matches
        .iter()
        .position(|&i| i == history.sel)
        .unwrap_or(0);
    let start = keep_in_view(at, 0, rows);
    let width = area.width.saturating_sub(1) as usize;
    let mut r = Rail::new(buf, area, t);
    let searched = Searched {
        matches: find.matches.len(),
        loaded: history.commits.len(),
        total: history.total,
    };
    r.section(&searched.title(width));
    if find.matches.is_empty() {
        r.line(Line::new().push("no commit matches", style(t.muted, t.rail)));
    }
    for &i in find.matches.iter().skip(start).take(rows) {
        let c = &history.commits[i];
        let selected = i == history.sel;
        let bg = if selected { t.active_row } else { t.rail };
        let row = Row {
            graph: plain_dot(&t, bg),
            commit: c,
            note: notes_beside(c, &t, bg),
            selected,
        };
        r.line(commit_line(row, width, now, &t, bg));
    }
}

pub fn graph_budget(width: usize) -> usize {
    (width / 3).max(1)
}

fn rail(buf: &mut Buffer, area: Rect, app: &mut App) {
    if area.width == 0 {
        return;
    }
    let t = app.theme;
    let now = util::now_unix();
    let title = history_title(app, area.width.saturating_sub(1).into());
    let rows = (area.height as usize).saturating_sub(1).max(1);
    let history = &mut app.history;
    history.scroll = keep_in_view(history.sel, history.scroll, rows);
    let history = &*history;
    let width = area.width.saturating_sub(1) as usize;
    let mut r = Rail::new(buf, area, t);
    r.section(&title);
    let end = (history.scroll + rows).min(history.commits.len().min(history.rows.len()));
    let shown = history.scroll.min(end)..end;
    let widest = history.rows[shown.clone()]
        .iter()
        .map(|row| row.slots.len())
        .max()
        .unwrap_or(1);
    let fit = Fit::new(widest, graph_budget(width));
    for i in shown {
        let c = &history.commits[i];
        let selected = i == history.sel;
        let bg = if selected { t.active_row } else { t.rail };
        let glyphs = history.rows[i].glyphs(fit, c.is_head());
        let row = Row {
            graph: graph_spans(&glyphs, &t, bg),
            commit: c,
            note: notes_beside(c, &t, bg),
            selected,
        };
        r.line(commit_line(row, width, now, &t, bg));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::git::diff::unchanged;

    fn files(paths: &[&str]) -> Vec<FileDiff> {
        paths.iter().map(|p| unchanged(p)).collect()
    }

    const BESIDE: Wanted = Wanted {
        name: 26,
        counts: 11,
        bar: BAR_CELLS,
        after_bar: 1,
    };

    #[test]
    fn a_file_name_gets_room_from_the_bar_then_the_counts_before_it_is_cut() {
        let listed = files(&["CHANGELOG.md", "docs/keys.md", "src/again.rs"]);
        let whole = FileColumns::fit(&listed, 60, BESIDE);
        assert_eq!((whole.name, whole.counts, whole.bar), (26, 11, BAR_CELLS));
        let narrow = FileColumns::fit(&listed, 28, BESIDE);
        assert_eq!(
            (narrow.counts, narrow.bar),
            (11, 0),
            "the bar gives way first"
        );
        assert!(narrow.name > util::width("CHANGELOG.md"), "{narrow:?}");
        let long = files(&["CONTRIBUTING.md", "tests/no_comments.rs"]);
        let narrow = FileColumns::fit(&long, 28, BESIDE);
        assert_eq!((narrow.counts, narrow.bar), (0, 0), "then the counts");
        assert_eq!(narrow.name, 26);
        let tiny = FileColumns::fit(&long, 10, BESIDE);
        assert_eq!((tiny.name, tiny.counts, tiny.bar), (8, 0, 0));
    }

    #[test]
    fn a_name_in_the_side_is_never_cut_at_its_start() {
        let t = Theme::from_config_text("");
        let listed = files(&[
            "CHANGELOG.md",
            "SECURITY.md",
            "src/again.rs",
            "src/ui/history.rs",
        ]);
        for width in 10..80 {
            let columns = FileColumns::fit(&listed, width, BESIDE);
            for f in &listed {
                let row: String = file_row(f, &columns, 1, &t, t.body, false)
                    .spans
                    .iter()
                    .map(|(text, _)| text.as_str())
                    .collect();
                let name = row[2..].split("  ").next().unwrap_or_default().trim();
                let cut_inside = name.starts_with('…') && !name.starts_with("…/");
                assert!(!cut_inside, "{name:?} at {width}");
                assert!(util::width(row.trim_end()) <= width, "{row:?} at {width}");
            }
        }
    }

    #[test]
    fn the_columns_count_wide_and_combining_letters_by_the_cells_they_take() {
        let wanted = Wanted {
            name: 10,
            counts: 11,
            bar: 8,
            after_bar: 0,
        };
        let wide = "docs/日本語のファイル名.md";
        let accented = "re\u{301}sume\u{301}-de\u{301}taille\u{301}.txt";
        let whole_wide = util::width("…/日本語のファイル名.md") + 1;
        let whole_accented = util::width(accented) + 1;
        assert_eq!(whole_wide, 24);
        assert_eq!(whole_accented, 20);
        let at = |width: usize| FileColumns::fit_paths([wide, accented], width, wanted);
        let columns = |name, counts, bar| FileColumns { name, counts, bar };
        assert_eq!(at(2 + 24 + 11 + 8), columns(24, 11, 8));
        assert_eq!(at(2 + 24 + 11 + 7), columns(24, 11, 0));
        assert_eq!(at(2 + 24 + 10), columns(24, 0, 0));
        assert_eq!(
            FileColumns::fit_paths([accented], 2 + 20 + 11 + 8, wanted),
            columns(20, 11, 8)
        );
    }
}

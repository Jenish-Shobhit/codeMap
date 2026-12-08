use std::collections::BTreeSet;
use std::time::UNIX_EPOCH;

use ratatui::buffer::Buffer;
use ratatui::layout::Rect;
use ratatui::style::{Color, Style};

use super::history::{FileColumns, Wanted};
use super::parts::{self, Span};
use super::text::{self, Row as TextRow};
use super::{bold, put, style, Areas, Line, Rail};
use crate::app::{App, Focus};
use crate::binary::Binary;
use crate::files::{
    self, ancestors, human_size, Body, Entry, FileKind, Leads, Measures, Preview, Row, Seen,
    PREVIEW_BYTES,
};
use crate::git::{FileDiff, FileStatus};
use crate::scroll::At;
use crate::theme::Theme;
use crate::util;

const HEAD_GAP: usize = 3;
const FEWEST_PATH_COLUMNS: usize = 12;
const FACT_LABEL: usize = 10;
const FOLDER_NAME: usize = 24;
const FOLDER_COUNTS: usize = 10;
const FOLDER_BAR: usize = 8;
const INDENT: &str = "  ";
const FOLD_MARK: usize = 2;
const FEWEST_NAME_CELLS: usize = 12;
const FEWEST_MARK_CELLS: usize = 3;
const SHORT_COMMIT: usize = 7;

pub fn render(buf: &mut Buffer, a: &Areas, app: &mut App) {
    app.ensure_preview();
    let rows = app.file_rows();
    app.files.sel = app.files.sel.min(rows.len().saturating_sub(1));
    rail(buf, a.rail, app, &rows);
    let t = app.theme;
    let body = a.body;
    if body.width == 0 {
        return;
    }
    if let Some(said) = app.no_working_folder() {
        super::said(buf, body, "", &said, style(t.modified, t.body));
        return;
    }
    if !app.files.loaded {
        note(buf, body, &t, "reading files…");
        return;
    }
    let Some(row) = rows.get(app.files.sel) else {
        let empty = if app.files.filter.is_some() {
            "no file matches"
        } else {
            "no files here"
        };
        note(buf, body, &t, empty);
        return;
    };
    if row.dir {
        folder(buf, body, app, row);
    } else if let Some(preview) = app.files.preview.take() {
        file(buf, body, app, &preview);
        app.files.preview = Some(preview);
    }
}

fn note(buf: &mut Buffer, body: Rect, t: &Theme, text: &str) {
    put(
        buf,
        body.x,
        body.y,
        text,
        style(t.muted, t.body),
        body.width,
    );
}

const IN_CONFLICT: char = 'U';

fn mark_of(app: &App, d: &FileDiff, t: &Theme) -> (char, Color) {
    let same_path = |path: &str| path.trim_end_matches('/') == d.path.trim_end_matches('/');
    let untracked = app
        .status
        .unstaged
        .iter()
        .any(|f| f.status == FileStatus::Untracked && same_path(&f.path));
    let shown_as = match untracked {
        true => FileStatus::Untracked,
        false => d.status,
    };
    match app.status.conflict_of(&d.path) {
        Some(_) => (IN_CONFLICT, t.conflict),
        None => (shown_as.letter(), status_color(t, shown_as)),
    }
}

pub(super) fn status_color(t: &Theme, status: FileStatus) -> Color {
    match status {
        FileStatus::Added | FileStatus::Untracked => t.add,
        FileStatus::Deleted => t.del,
        FileStatus::Renamed | FileStatus::Copied => t.renamed,
        FileStatus::Modified | FileStatus::KindChanged => t.modified,
    }
}

fn kind_color(t: &Theme, kind: FileKind) -> Color {
    match kind {
        FileKind::Hidden => t.muted,
        FileKind::Folder => t.folder,
        FileKind::Code => t.text,
        FileKind::Document => t.document,
        FileKind::Config => t.config,
        FileKind::Media => t.media,
    }
}

pub(super) fn counts(line: Line<'static>, d: &FileDiff, t: &Theme, bg: Color) -> Line<'static> {
    let mut line = line;
    if d.adds() > 0 {
        line = line.push(format!(" +{}", d.adds()), style(t.add, bg));
    }
    if d.dels() > 0 {
        line = line.push(format!(" −{}", d.dels()), style(t.del, bg));
    }
    line
}

fn in_the_scope(noun: &str) -> String {
    match noun {
        "" => "in this scope".to_string(),
        since if since.starts_with("since ") => since.to_string(),
        noun => format!("in {noun}"),
    }
}

fn folder(buf: &mut Buffer, body: Rect, app: &App, row: &Row) {
    let t = app.theme;
    let total = app.files.tree.count_under(&row.path);
    let unread = match app.files.tree.unread_folders_under(&row.path) {
        0 => String::new(),
        1 => " · 1 folder cannot be read".to_string(),
        n => format!(" · {n} folders cannot be read"),
    };
    let width = usize::from(body.width);
    let named = format!("{}/", parts::shown_name(&row.path));
    let heading = match util::width(&named) <= width {
        true => Line::new().push(named, bold(style(t.text, t.body))).push(
            format!("   {}{unread}", util::plural(total, "file", "files")),
            style(t.muted, t.body),
        ),
        false => Line::new().push(
            util::path_within(&named, width),
            bold(style(t.text, t.body)),
        ),
    };
    heading.draw(buf, body.x, body.y, body.width);
    let changed = app.changed_under(&row.path);
    let within = in_the_scope(&app.scope_info.noun);
    if changed.is_empty() {
        put(
            buf,
            body.x,
            body.y + 2,
            &format!("nothing changed here {within}"),
            style(t.muted, t.body),
            body.width,
        );
        return;
    }
    let added = changed.iter().map(|d| d.adds()).sum();
    let removed = changed.iter().map(|d| d.dels()).sum();
    let mut title = Line::new().push(format!("changed {within}"), style(t.text, t.body));
    let totals = parts::counts(added, removed, &t, t.body);
    if !totals.is_empty() {
        title = title.push("   ", style(t.text, t.body)).extend(totals);
    }
    title.draw(buf, body.x, body.y + 2, body.width);
    let inside = |d: &FileDiff| parts::shown_name(d.path[row.path.len()..].trim_start_matches('/'));
    let longest = changed
        .iter()
        .map(|d| util::width(&inside(d)))
        .max()
        .unwrap_or(0);
    let widest_counts = changed
        .iter()
        .map(|d| parts::spans_width(&parts::counts(d.adds(), d.dels(), &t, t.body)))
        .max()
        .unwrap_or(0);
    let wanted = Wanted {
        name: (longest + 2).max(FOLDER_NAME),
        counts: FOLDER_COUNTS.max(widest_counts + 1),
        bar: FOLDER_BAR,
        after_bar: 0,
    };
    let room = body.height.saturating_sub(3) as usize;
    let listed = match changed.len() <= room {
        true => changed.len(),
        false => room.saturating_sub(1),
    };
    let shown: Vec<String> = changed.iter().take(listed).map(|d| inside(d)).collect();
    let columns = FileColumns::fit_paths(shown.iter().map(String::as_str), width, wanted);
    let largest = changed
        .iter()
        .map(|d| d.adds() + d.dels())
        .max()
        .unwrap_or(0);
    if listed < changed.len() && room > 0 {
        put(
            buf,
            body.x,
            body.y + 3 + listed as u16,
            &format!("and {} more", changed.len() - listed),
            style(t.muted, t.body),
            body.width,
        );
    }
    for (i, (d, inside)) in changed.iter().zip(&shown).enumerate() {
        let counts = parts::counts(d.adds(), d.dels(), &t, t.body);
        let path = util::path_within(inside, columns.name.saturating_sub(1));
        let (mark, mark_color) = mark_of(app, d, &t);
        let line = Line::new()
            .push(format!("{mark} "), style(mark_color, t.body))
            .push(util::pad(&path, columns.name), style(t.text, t.body));
        let line = match columns.counts {
            0 => line,
            cells => line.extend(parts::fill_to(counts, cells, style(t.text, t.body))),
        };
        let line = match columns.bar {
            0 => line,
            cells => line.extend(parts::bar(d.adds(), d.dels(), largest, cells, &t, t.body)),
        };
        line.draw(buf, body.x, body.y + 3 + i as u16, body.width);
    }
}

fn file(buf: &mut Buffer, body: Rect, app: &mut App, preview: &Preview) {
    let t = app.theme;
    let below = Rect::new(body.x, body.y + 2, body.width, 1);
    match &preview.body {
        Body::Text(lines) => text_file(buf, body, app, preview, lines),
        Body::Binary(binary) => {
            head(buf, body, app, preview, None);
            binary_page(buf, body, app, preview, binary);
        }
        Body::Empty => {
            head(buf, body, app, preview, None);
            note(buf, below, &t, "empty file");
        }
        Body::NotRegular => {
            head(buf, body, app, preview, None);
            note(buf, below, &t, "not a regular file");
        }
        Body::Unreadable(e) => {
            head(buf, body, app, preview, None);
            put(
                buf,
                below.x,
                below.y,
                &format!("cannot read this file: {e}"),
                style(t.del, t.body),
                below.width,
            );
        }
        Body::NotShown(entry) => {
            head(buf, body, app, preview, None);
            let look = style(entry_mark_color(&t, entry), t.body);
            let said = not_shown(entry, below.width as usize);
            put(buf, below.x, below.y, &said, look, below.width);
        }
    }
}

fn not_shown(entry: &Entry, room: usize) -> String {
    let (what, said) = match entry {
        Entry::Link(link) => {
            let what = match link.leads {
                Leads::Folder => "link to a folder",
                Leads::Nothing => "this link points at nothing",
                Leads::File | Leads::Other => "link to a file outside this folder",
            };
            (what, parts::shown_name(&link.target))
        }
        Entry::Submodule(at) => (
            "submodule",
            format!("at {}", at.get(..SHORT_COMMIT).unwrap_or(at)),
        ),
        Entry::Repository => ("a repository of its own", "not tracked here".to_string()),
        Entry::Unreadable(why) => ("folder", files::cannot_be_read(why)),
        Entry::File | Entry::Pipe | Entry::Socket | Entry::Device => (
            entry.noun().unwrap_or("not a file"),
            "nothing to show".to_string(),
        ),
    };
    const BETWEEN: &str = " · ";
    if !matches!(entry, Entry::Link(_)) {
        return util::truncate(&format!("{what}{BETWEEN}{said}"), room);
    }
    let left = room.saturating_sub(util::width(what) + util::width(BETWEEN));
    format!("{what}{BETWEEN}{}", util::path_within(&said, left))
}

fn head(buf: &mut Buffer, body: Rect, app: &App, preview: &Preview, place: Option<&str>) {
    let t = app.theme;
    let shown = parts::shown_name(&preview.path);
    let path = || Line::new().push(shown.clone(), bold(style(t.text, t.body)));
    let size = human_size(preview.size);
    let facts = match &preview.body {
        Body::Text(_) => format!("   {size} · {}", preview.total().said()),
        Body::NotShown(_) => String::new(),
        _ => format!("   {size}"),
    };
    let with_status = |line: Line<'static>| match app.file_diff(&preview.path) {
        Some(d) => {
            let (mark, mark_color) = mark_of(app, d, &t);
            counts(
                line.push(format!("   {mark}"), style(mark_color, t.body)),
                d,
                &t,
                t.body,
            )
        }
        None => line,
    };
    let width = usize::from(body.width);
    let place_width = place.map_or(0, util::width);
    let room_for_left = match place {
        Some(_) => width.saturating_sub(place_width + HEAD_GAP),
        None => width,
    };
    let candidates = [
        with_status(path().push(facts.clone(), style(t.muted, t.body))),
        with_status(path()),
        path(),
    ];
    let fitting = candidates
        .into_iter()
        .find(|line| line.width() <= room_for_left);
    let shown_path = |room: usize| {
        Line::new().push(util::path_within(&shown, room), bold(style(t.text, t.body)))
    };
    let (left, place) = match (fitting, place) {
        (Some(left), place) => (left, place),
        (None, Some(place)) if room_for_left >= FEWEST_PATH_COLUMNS => {
            (shown_path(room_for_left), Some(place))
        }
        (None, _) if util::width(&shown) > width => (shown_path(width), None),
        (None, _) => (
            with_status(path().push(facts, style(t.muted, t.body))),
            None,
        ),
    };
    left.draw(buf, body.x, body.y, body.width);
    if let Some(place) = place {
        let x = body.x + body.width - place_width as u16;
        put(
            buf,
            x,
            body.y,
            place,
            style(t.muted, t.body),
            place_width as u16,
        );
    }
}

struct ScreenRow {
    line: usize,
    first: bool,
    row: TextRow,
}

struct Screen {
    rows: Vec<ScreenRow>,
    reached_the_end: bool,
    longest: usize,
}

struct Window {
    top: usize,
    top_row: usize,
    height: usize,
    from: usize,
    room: usize,
}

fn cut_screen(preview: &Preview, measures: &mut Measures, at: &Window) -> Screen {
    let Window {
        top,
        height,
        from,
        room,
        ..
    } = *at;
    let mut rows = Vec::new();
    let mut longest = 0;
    for line in top..(top + height).min(preview.lines()) {
        let shown = preview.shown_line(line).unwrap_or_default();
        longest = longest.max(measures.columns(preview, line, room));
        rows.push(ScreenRow {
            line,
            first: true,
            row: text::cut(&shown, preview.colours_of_line(line), from, room),
        });
    }
    Screen {
        rows,
        reached_the_end: top + height >= preview.lines(),
        longest,
    }
}

fn wrapped_screen(preview: &Preview, measures: &mut Measures, at: &Window) -> Screen {
    let Window {
        top,
        top_row,
        height,
        room,
        ..
    } = *at;
    let mut rows = Vec::new();
    for line in top..preview.lines() {
        let shown = preview.shown_line(line).unwrap_or_default();
        let ranges = measures.wraps(preview, line, room);
        let skip = match line == top {
            true => top_row.min(ranges.len().saturating_sub(1)),
            false => 0,
        };
        for (k, range) in ranges.iter().cloned().enumerate().skip(skip) {
            if rows.len() == height {
                return Screen {
                    rows,
                    reached_the_end: false,
                    longest: 0,
                };
            }
            rows.push(ScreenRow {
                line,
                first: k == 0,
                row: text::piece(&shown, preview.colours_of_line(line), range, room),
            });
        }
    }
    Screen {
        rows,
        reached_the_end: true,
        longest: 0,
    }
}

fn lines_shown(first: usize, last: usize, total: &str) -> String {
    match first == last {
        true => format!("line {first} of {total}"),
        false => format!("lines {first}–{last} of {total}"),
    }
}

fn place_in_the_file(
    app: &App,
    screen: &Screen,
    total: &str,
    room: usize,
    wraps: bool,
) -> Option<String> {
    let top = app.files.preview_scroll;
    let mut facts = Vec::new();
    if wraps {
        facts.push("wrapped".to_string());
    }
    let columns = app.files.columns;
    if !wraps && columns > 0 {
        facts.push(format!("columns {}–{}", columns + 1, columns + room));
    }
    let everything = top == 0 && app.files.preview_row == 0 && screen.reached_the_end;
    if !everything {
        let last = screen.rows.last().map_or(top, |row| row.line);
        facts.push(lines_shown(top + 1, last + 1, total));
    }
    (!facts.is_empty()).then(|| facts.join(" · "))
}

fn text_file(buf: &mut Buffer, body: Rect, app: &mut App, preview: &Preview, lines: &[String]) {
    let t = app.theme;
    let height = usize::from(body.height.saturating_sub(1));
    let digits = lines.len().to_string().len().max(4);
    let gutter = digits + 3;
    let room = usize::from(body.width).saturating_sub(gutter);
    let wraps = app.files.wrapping.of(preview.reads_as_prose());
    let rows = height.saturating_sub(usize::from(preview.truncated));
    let wanted = At {
        line: app.files.preview_scroll,
        row: app.files.preview_row,
    };
    let settled = files::lines_of(preview, &mut app.files.measures, room, wraps).within(wanted);
    app.files.preview_scroll = settled.line;
    app.files.preview_row = settled.row;
    let top = settled.line;
    let at = Window {
        top,
        top_row: app.files.preview_row,
        height,
        from: app.files.columns,
        room,
    };
    let screen = match wraps {
        true => wrapped_screen(preview, &mut app.files.measures, &at),
        false => cut_screen(preview, &mut app.files.measures, &at),
    };
    app.files.seen = Seen {
        room,
        rows,
        longest: screen.longest,
    };
    let total = preview.total().number();
    let place = place_in_the_file(app, &screen, &total, room, wraps);
    head(buf, body, app, preview, place.as_deref());
    let added = app.added_lines(&preview.path);
    let focused = app.files.focus == Focus::Body;
    for (k, shown) in screen.rows.iter().enumerate() {
        let y = body.y + 1 + k as u16;
        let number = shown.line + 1;
        let is_added = added.contains(&(number as u32));
        let bg = match (focused && shown.line == top, is_added) {
            (true, _) => t.active_row,
            (false, true) => t.add_bg,
            (false, false) => t.body,
        };
        let (number_text, mark) = match (shown.first, is_added) {
            (true, true) => (format!("{number:>digits$}"), "+"),
            (true, false) => (format!("{number:>digits$}"), " "),
            (false, _) => (" ".repeat(digits), " "),
        };
        Line::new()
            .bg(bg)
            .push(number_text, style(t.muted, bg))
            .push(" ", style(t.text, bg))
            .push(mark, style(t.add, bg))
            .push(" ", style(t.text, bg))
            .draw(buf, body.x, y, body.width);
        if gutter > usize::from(body.width) {
            continue;
        }
        if shown.row.more_before {
            super::code::more_before(buf, body.x + gutter as u16 - 1, y, &t, bg);
        }
        let at = Rect::new(body.x + gutter as u16, y, room as u16, 1);
        super::code::draw(buf, at, &shown.row, &t, bg);
    }
    if preview.truncated && screen.reached_the_end && screen.rows.len() < height {
        let y = body.y + 1 + screen.rows.len() as u16;
        put(
            buf,
            body.x,
            y,
            &format!("… the first {} are shown", human_size(PREVIEW_BYTES)),
            style(t.muted, t.body),
            body.width,
        );
    }
}

fn changed_at(preview: &Preview) -> Option<String> {
    let secs = preview.modified?.duration_since(UNIX_EPOCH).ok()?.as_secs();
    let secs = i64::try_from(secs).ok()?;
    Some(format!(
        "{} · {}",
        util::date_time(secs),
        util::ago_in_words(secs, util::now_unix())
    ))
}

fn binary_page(buf: &mut Buffer, body: Rect, app: &App, preview: &Preview, binary: &Binary) {
    let t = app.theme;
    let fact = |label: &str, value: String| {
        Line::new()
            .push(util::pad(label, FACT_LABEL), style(t.muted, t.body))
            .push(value, style(t.text, t.body))
    };
    let kind = kind_color(&t, FileKind::of(preview.name(), false));
    let mut lines = vec![
        Some(Line::new().push(binary.kind, bold(style(kind, t.body)))),
        None,
    ];
    if let Some(pixels) = binary.pixels {
        lines.push(Some(fact(
            "Pixels",
            format!("{} × {}", pixels.width, pixels.height),
        )));
    }
    lines.push(Some(fact("Size", human_size(preview.size))));
    if let Some(changed) = changed_at(preview) {
        lines.push(Some(fact("Changed", changed)));
    }
    lines.push(None);
    lines.push(Some(
        Line::new().push("o opens it in its own application", style(t.muted, t.body)),
    ));
    let bottom = body.y + body.height;
    for (y, line) in (body.y + 2..bottom).zip(lines) {
        if let Some(line) = line {
            line.draw(buf, body.x, y, body.width);
        }
    }
}

fn indent(depth: usize, room: usize) -> String {
    let deepest = room.saturating_sub(FOLD_MARK + FEWEST_NAME_CELLS) / INDENT.len();
    INDENT.repeat(depth.min(deepest))
}

fn label(app: &App, row: &Row, filtering: bool, room: usize) -> String {
    if filtering {
        return util::path_within(&parts::shown_name(&row.path), room);
    }
    let name = parts::shown_name(row.name());
    let indent = indent(row.depth, room);
    let room_for_the_name = room.saturating_sub(util::width(&indent) + FOLD_MARK);
    if !row.dir {
        return format!("{indent}  {}", util::path_within(&name, room_for_the_name));
    }
    let arrow = match app.files.open.contains(&row.path) {
        true => "▾",
        false => "▸",
    };
    let folder = util::path_within(&format!("{name}/"), room_for_the_name);
    format!("{indent}{arrow} {folder}")
}

fn entry_mark_color(t: &Theme, entry: &Entry) -> Color {
    match entry.warns() {
        true => t.modified,
        false => t.muted,
    }
}

fn with_its_mark(label: String, look: Style, entry: &Entry, room: usize, t: &Theme) -> Vec<Span> {
    let label = util::truncate(&label, room);
    let left = room.saturating_sub(util::width(&label) + 1);
    let mut spans = vec![(label, look)];
    if let Some(mark) = entry.mark().filter(|_| left >= FEWEST_MARK_CELLS) {
        let bg = look.bg.unwrap_or(t.rail);
        spans.push((
            format!(" {}", util::truncate(&mark, left)),
            style(entry_mark_color(t, entry), bg),
        ));
    }
    spans
}

fn rail(buf: &mut Buffer, area: Rect, app: &mut App, rows: &[Row]) {
    if area.width == 0 {
        return;
    }
    let t = app.theme;
    let filtering = app.files.filter.as_deref().is_some_and(|q| !q.is_empty());
    let title = if filtering {
        format!("matches · {}", rows.len())
    } else if app.files.truncated {
        format!("files · first {}", app.files.tree.len())
    } else {
        format!("files · {}", app.files.tree.len())
    };
    let list_h = (area.height as usize).saturating_sub(1);
    let (shown, folders) = rows_in_view(rows, list_h, app.files.sel, app.files.scroll, filtering);
    app.files.scroll = shown.top;
    let changed_dirs: BTreeSet<&str> = app.diffs.iter().flat_map(|d| ancestors(&d.path)).collect();
    let focused = app.files.focus == Focus::Rail;
    let name_w = (area.width as usize).saturating_sub(4);
    let width = name_w + 2;
    let mut r = Rail::new(buf, area, t);
    let title_marked = shown.above && folders.is_none();
    r.line(parts::title_line(&title, title_marked, width, &t));
    if let Some(folders) = folders {
        r.line(folders_line(&folders, width, &t));
    }
    for (i, row) in rows.iter().enumerate().skip(shown.top).take(shown.shown) {
        let selected = i == app.files.sel;
        let bg = if selected { t.active_row } else { t.rail };
        let label = label(app, row, filtering, name_w);
        let name_style = match selected && focused {
            true => bold(style(kind_color(&t, row.kind()), bg)),
            false => style(kind_color(&t, row.kind()), bg),
        };
        let (mark, mark_color) = if row.dir {
            match changed_dirs.contains(row.path.as_str()) {
                true => ('●', t.modified),
                false => (' ', t.muted),
            }
        } else {
            match app.file_diff(&row.path) {
                Some(d) => mark_of(app, d, &t),
                None => (' ', t.muted),
            }
        };
        let named = with_its_mark(label, name_style, &row.entry, name_w, &t);
        r.line(
            Line::new()
                .bg(bg)
                .extend(parts::fill_to(named, name_w, style(t.text, bg)))
                .push(format!(" {mark}"), style(mark_color, bg)),
        );
    }
    if shown.below {
        r.line(parts::more_below_line(width, &t, t.rail));
    }
}

const FEWEST_ROWS_UNDER_THE_FOLDERS: usize = 2;

fn folders_above(rows: &[Row], top: usize) -> Option<String> {
    let row = rows.get(top).filter(|row| row.depth > 0)?;
    let (folders, _) = row.path.rsplit_once('/')?;
    Some(format!("{folders}/"))
}

fn rows_in_view(
    rows: &[Row],
    room: usize,
    chosen: usize,
    top: usize,
    filtering: bool,
) -> (parts::Window, Option<String>) {
    let fit = |room| parts::window(rows.len(), room, 1, chosen, top);
    let whole = fit(room);
    let pinned_folders = |shown: &parts::Window| {
        shown
            .above
            .then(|| folders_above(rows, shown.top))
            .flatten()
            .filter(|_| !filtering)
    };
    if room <= FEWEST_ROWS_UNDER_THE_FOLDERS || pinned_folders(&whole).is_none() {
        return (whole, None);
    }
    let under_the_folders = fit(room - 1);
    let folders = pinned_folders(&under_the_folders);
    (under_the_folders, folders)
}

fn folders_line(folders: &str, width: usize, t: &Theme) -> Line<'static> {
    let room = width.saturating_sub(util::width(parts::MORE_ABOVE) + parts::BESIDE_THE_MARK);
    let shown = util::path_within(&parts::shown_name(folders), room);
    let left = vec![(shown, style(t.folder, t.rail))];
    Line::new().extend(parts::with_mark(left, parts::MORE_ABOVE, width, t, t.rail))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_folder_sentence_reads_right_in_every_scope() {
        assert_eq!(in_the_scope("this turn"), "in this turn");
        assert_eq!(in_the_scope("this session"), "in this session");
        assert_eq!(in_the_scope("since HEAD"), "since HEAD");
        assert_eq!(in_the_scope(""), "in this scope");
    }

    #[test]
    fn one_line_is_named_alone_and_several_as_a_range() {
        assert_eq!(lines_shown(1, 1, "1"), "line 1 of 1");
        assert_eq!(lines_shown(106, 136, "439"), "lines 106–136 of 439");
    }
}

use std::borrow::Cow;
use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::ops::Range;
use std::path::Path;
use std::rc::Rc;
use std::time::SystemTime;

use crate::app::{App, Focus, Location};
use crate::binary::{self, Binary};
use crate::contents::{self, Unread};
use crate::git::{FileDiff, LineKind};
use crate::syntax::{self, Lang, Span};
use crate::ui::text;
use crate::util;

pub const MAX_FILES: usize = 20_000;
pub const PREVIEW_BYTES: u64 = 512 * 1024;
pub const MATCH_LIMIT: usize = 200;
pub const REVEAL_LIMIT: usize = 40;
pub const SIDEWAYS_STEP: usize = 16;
const REMEMBERED_FROM: usize = 1024;
const BINARY_PROBE: usize = 8_000;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Row {
    pub path: String,
    pub depth: usize,
    pub dir: bool,
}

impl Row {
    pub fn name(&self) -> &str {
        self.path.rsplit('/').next().unwrap_or(&self.path)
    }

    pub fn kind(&self) -> FileKind {
        FileKind::of(self.name(), self.dir)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FileKind {
    Hidden,
    Folder,
    Code,
    Document,
    Config,
    Media,
}

const KIND_BY_FILE_NAME: &[(FileKind, &str)] = &[
    (FileKind::Document, "readme license licence notice"),
    (FileKind::Document, "changelog authors contributors"),
    (FileKind::Document, "copying"),
    (FileKind::Config, "makefile gnumakefile justfile"),
    (FileKind::Config, "cmakelists.txt go.mod go.sum"),
    (FileKind::Config, "dockerfile containerfile"),
    (FileKind::Config, "procfile vagrantfile"),
    (FileKind::Config, "gemfile codeowners"),
];

const KIND_BY_EXTENSION: &[(FileKind, &str)] = &[
    (FileKind::Document, "md markdown mdx txt text"),
    (FileKind::Document, "rst adoc asciidoc org tex rtf"),
    (FileKind::Config, "toml yaml yml json jsonc json5"),
    (FileKind::Config, "ndjson lock ini cfg conf env"),
    (FileKind::Config, "properties xml plist csv tsv"),
    (FileKind::Media, "png jpg jpeg gif svg ico webp"),
    (FileKind::Media, "bmp tif tiff avif heic psd pdf"),
    (FileKind::Media, "zip tar gz tgz bz2 xz zst 7z rar"),
    (FileKind::Media, "jar wasm exe dll so dylib a o bin"),
    (FileKind::Media, "ttf otf woff woff2 eot"),
    (FileKind::Media, "db sqlite sqlite3 pyc class"),
    (FileKind::Media, "mp3 wav flac ogg m4a"),
    (FileKind::Media, "mp4 mov webm mkv avi"),
];

impl FileKind {
    pub fn of(name: &str, is_dir: bool) -> FileKind {
        if name.starts_with('.') {
            return FileKind::Hidden;
        }
        if is_dir {
            return FileKind::Folder;
        }
        let name = name.to_lowercase();
        let extension = name.rsplit_once('.').map_or("", |(_, ext)| ext);
        let listed = |table: &[(FileKind, &str)], key: &str| {
            table
                .iter()
                .find(|(_, words)| words.split_whitespace().any(|word| word == key))
                .map(|(kind, _)| *kind)
        };
        listed(KIND_BY_FILE_NAME, &name)
            .or_else(|| listed(KIND_BY_EXTENSION, extension))
            .unwrap_or(FileKind::Code)
    }
}

#[derive(Debug, Clone, Default)]
struct Children {
    dirs: BTreeSet<String>,
    files: Vec<String>,
}

#[derive(Debug, Clone, Default)]
pub struct Tree {
    files: Vec<String>,
    children: BTreeMap<String, Children>,
}

impl Tree {
    pub fn new(mut files: Vec<String>) -> Tree {
        files.sort();
        files.dedup();
        let mut children: BTreeMap<String, Children> = BTreeMap::new();
        for file in &files {
            let mut child = file.as_str();
            let mut is_file = true;
            loop {
                let parent = util::parent_dir(child);
                let entry = children.entry(parent.to_string()).or_default();
                if is_file {
                    entry.files.push(child.to_string());
                } else if !entry.dirs.insert(child.to_string()) {
                    break;
                }
                if parent.is_empty() {
                    break;
                }
                child = parent;
                is_file = false;
            }
        }
        Tree { files, children }
    }

    pub fn len(&self) -> usize {
        self.files.len()
    }

    pub fn is_empty(&self) -> bool {
        self.files.is_empty()
    }

    pub fn has_file(&self, file: &str) -> bool {
        self.files
            .binary_search_by(|f| f.as_str().cmp(file))
            .is_ok()
    }

    pub fn has_dir(&self, dir: &str) -> bool {
        !dir.is_empty() && self.children.contains_key(dir)
    }

    pub fn count_under(&self, dir: &str) -> usize {
        self.files.iter().filter(|f| in_dir(f, dir)).count()
    }

    pub fn rows(&self, open: &BTreeSet<String>) -> Vec<Row> {
        let mut rows = Vec::new();
        self.push_children("", 0, open, &mut rows);
        rows
    }

    fn push_children(&self, dir: &str, depth: usize, open: &BTreeSet<String>, rows: &mut Vec<Row>) {
        let Some(children) = self.children.get(dir) else {
            return;
        };
        for sub in &children.dirs {
            rows.push(Row {
                path: sub.clone(),
                depth,
                dir: true,
            });
            if open.contains(sub) {
                self.push_children(sub, depth + 1, open, rows);
            }
        }
        for file in &children.files {
            rows.push(Row {
                path: file.clone(),
                depth,
                dir: false,
            });
        }
    }

    pub fn matches(&self, query: &str) -> Vec<Row> {
        let mut scored: Vec<(i64, &String)> = self
            .files
            .iter()
            .filter_map(|f| {
                let name = f.rsplit('/').next().unwrap_or(f);
                let by_name = util::fuzzy_score(query, name).map(|s| s + 100);
                let by_path = util::fuzzy_score(query, f);
                by_name.max(by_path).map(|s| (s, f))
            })
            .collect();
        scored.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| a.1.cmp(b.1)));
        scored
            .into_iter()
            .take(MATCH_LIMIT)
            .map(|(_, f)| Row {
                path: f.clone(),
                depth: 0,
                dir: false,
            })
            .collect()
    }
}

pub fn in_dir(file: &str, dir: &str) -> bool {
    dir.is_empty()
        || (file.len() > dir.len() && file.starts_with(dir) && file.as_bytes()[dir.len()] == b'/')
}

pub fn ancestors(path: &str) -> Vec<&str> {
    let mut out = Vec::new();
    let mut cur = util::parent_dir(path);
    while !cur.is_empty() {
        out.push(cur);
        cur = util::parent_dir(cur);
    }
    out.reverse();
    out
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Body {
    Text(Vec<String>),
    Binary(Binary),
    Empty,
    NotRegular,
    Unreadable(String),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Preview {
    pub path: String,
    pub size: u64,
    pub modified: Option<SystemTime>,
    pub truncated: bool,
    pub body: Body,
    pub colours: Vec<Vec<Span>>,
}

impl Preview {
    pub fn lines(&self) -> usize {
        match &self.body {
            Body::Text(lines) => lines.len(),
            _ => 0,
        }
    }

    pub fn colours_of_line(&self, i: usize) -> &[Span] {
        self.colours.get(i).map_or(&[], Vec::as_slice)
    }

    pub fn name(&self) -> &str {
        self.path.rsplit('/').next().unwrap_or(&self.path)
    }

    pub fn reads_as_prose(&self) -> bool {
        FileKind::of(self.name(), false) == FileKind::Document
    }

    pub fn shown_line(&self, i: usize) -> Option<Cow<'_, str>> {
        match &self.body {
            Body::Text(lines) => lines.get(i).map(|line| shown(line)),
            _ => None,
        }
    }
}

fn shown(line: &str) -> Cow<'_, str> {
    match line.chars().any(char::is_control) {
        true => Cow::Owned(util::sanitize_line(line)),
        false => Cow::Borrowed(line),
    }
}

type Measured = (String, Option<SystemTime>, u64, usize);

#[derive(Debug, Default)]
pub struct Measures {
    of: Option<Measured>,
    wraps: HashMap<usize, Rc<[Range<usize>]>>,
    columns: HashMap<usize, usize>,
}

impl Measures {
    fn about(&mut self, preview: &Preview, room: usize) {
        let measured = (preview.path.clone(), preview.modified, preview.size, room);
        if self.of.as_ref() != Some(&measured) {
            *self = Measures {
                of: Some(measured),
                ..Measures::default()
            };
        }
    }

    pub fn wraps(&mut self, preview: &Preview, line: usize, room: usize) -> Rc<[Range<usize>]> {
        self.about(preview, room);
        let Some(text) = preview.shown_line(line) else {
            return std::iter::once(0..0).collect();
        };
        let wrapped = || text::wrap_ranges(&text, room).into();
        match text.len() < REMEMBERED_FROM {
            true => wrapped(),
            false => self.wraps.entry(line).or_insert_with(wrapped).clone(),
        }
    }

    pub fn rows(&mut self, preview: &Preview, line: usize, room: usize) -> usize {
        self.wraps(preview, line, room).len().max(1)
    }

    pub fn columns(&mut self, preview: &Preview, line: usize, room: usize) -> usize {
        self.about(preview, room);
        let Some(text) = preview.shown_line(line) else {
            return 0;
        };
        let counted = || text::columns(&text);
        match text.len() < REMEMBERED_FROM {
            true => counted(),
            false => *self.columns.entry(line).or_insert_with(counted),
        }
    }
}

pub fn colours_of(rel: &str, lines: &[String]) -> Vec<Vec<Span>> {
    let first = lines.first().map_or("", String::as_str);
    let Some(lang) = Lang::detect(rel, first) else {
        return Vec::new();
    };
    syntax::highlight(lang, lines.iter().map(|line| shown(line)))
}

fn without_a_cut_character(bytes: &[u8]) -> &[u8] {
    let tail = bytes.len().saturating_sub(4);
    for at in (tail..bytes.len()).rev() {
        let needed = match bytes[at] {
            0x80..=0xbf => continue,
            0x00..=0x7f => 1,
            0xc0..=0xdf => 2,
            0xe0..=0xef => 3,
            0xf0..=0xf7 => 4,
            _ => return bytes,
        };
        return match bytes.len() - at < needed {
            true => &bytes[..at],
            false => bytes,
        };
    }
    bytes
}

fn body_of(name: &str, bytes: &[u8], truncated: bool) -> Body {
    if bytes.is_empty() {
        return Body::Empty;
    }
    if bytes.iter().take(BINARY_PROBE).any(|b| *b == 0) {
        return Body::Binary(binary::describe(name, bytes));
    }
    let read = match truncated {
        true => without_a_cut_character(bytes),
        false => bytes,
    };
    let text = String::from_utf8_lossy(read);
    let mut lines: Vec<String> = text.lines().map(str::to_string).collect();
    let last_line_is_cut = truncated && !read.ends_with(b"\n");
    if last_line_is_cut && lines.len() > 1 {
        lines.pop();
    }
    Body::Text(lines)
}

pub fn preview(root: &Path, rel: &str) -> Preview {
    let full = root.join(rel);
    let modified = modified_at(root, rel);
    let name = rel.rsplit('/').next().unwrap_or(rel);
    let stat_size = || std::fs::metadata(&full).map(|m| m.len()).unwrap_or(0);
    let (size, truncated, body) = match contents::head(&full, PREVIEW_BYTES) {
        Ok(head) => (head.size, head.cut, body_of(name, &head.bytes, head.cut)),
        Err(Unread::NotRegular) => (stat_size(), false, Body::NotRegular),
        Err(Unread::Failed(why)) => (stat_size(), false, Body::Unreadable(why)),
        Err(why) => (stat_size(), false, Body::Unreadable(why.says())),
    };
    let colours = match &body {
        Body::Text(lines) => colours_of(rel, lines),
        _ => Vec::new(),
    };
    Preview {
        path: rel.to_string(),
        size,
        modified,
        truncated,
        body,
        colours,
    }
}

fn modified_at(root: &Path, rel: &str) -> Option<SystemTime> {
    std::fs::metadata(root.join(rel))
        .and_then(|m| m.modified())
        .ok()
}

pub fn human_size(n: u64) -> String {
    if n < 1024 {
        format!("{n} B")
    } else if n < 1024 * 1024 {
        format!("{} KB", n / 1024)
    } else {
        format!("{:.1} MB", n as f64 / (1024.0 * 1024.0))
    }
}

#[derive(Debug, Default)]
pub struct FilesState {
    pub tree: Tree,
    pub loaded: bool,
    pub truncated: bool,
    pub placed: bool,
    pub user_chose: bool,
    pub open: BTreeSet<String>,
    pub sel: usize,
    pub scroll: usize,
    pub focus: Focus,
    pub filter: Option<String>,
    pub before_filter: Option<String>,
    pub preview: Option<Preview>,
    pub preview_scroll: usize,
    pub preview_row: usize,
    pub columns: usize,
    pub wrapping: Wrapping,
    pub seen: Seen,
    pub measures: Measures,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Wrapping {
    pub prose: bool,
    pub code: bool,
}

impl Default for Wrapping {
    fn default() -> Self {
        Wrapping {
            prose: true,
            code: false,
        }
    }
}

impl Wrapping {
    pub fn of(&self, prose: bool) -> bool {
        match prose {
            true => self.prose,
            false => self.code,
        }
    }

    fn turn(&mut self, prose: bool) -> bool {
        let wraps = match prose {
            true => &mut self.prose,
            false => &mut self.code,
        };
        *wraps = !*wraps;
        *wraps
    }
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Seen {
    pub room: usize,
    pub rows: usize,
    pub longest: usize,
}

impl App {
    pub fn file_rows(&self) -> Vec<Row> {
        match self.files.filter.as_deref().filter(|q| !q.is_empty()) {
            Some(query) => self.files.tree.matches(query),
            None => self.files.tree.rows(&self.files.open),
        }
    }

    pub fn selected_file_row(&self) -> Option<Row> {
        self.file_rows().into_iter().nth(self.files.sel)
    }

    pub fn file_diff(&self, path: &str) -> Option<&FileDiff> {
        self.diffs.iter().find(|d| d.path == path)
    }

    pub fn changed_under(&self, dir: &str) -> Vec<&FileDiff> {
        self.diffs.iter().filter(|d| in_dir(&d.path, dir)).collect()
    }

    pub fn added_lines(&self, path: &str) -> BTreeSet<u32> {
        self.file_diff(path)
            .into_iter()
            .flat_map(|d| &d.hunks)
            .flat_map(|h| &h.lines)
            .filter(|l| l.kind == LineKind::Add)
            .filter_map(|l| l.new_no)
            .collect()
    }

    pub fn place_files(&mut self) {
        let waiting_for_diffs = self.repo.is_some() && !self.diffs_loaded;
        if self.files.placed || !self.files.loaded || waiting_for_diffs {
            return;
        }
        self.files.placed = true;
        let changed: Vec<String> = self
            .diffs
            .iter()
            .map(|d| d.path.clone())
            .filter(|p| self.files.tree.has_file(p))
            .take(REVEAL_LIMIT)
            .collect();
        if self.the_user_holds_the_files_selection() {
            self.open_folders_keeping_the_view(&changed);
            return;
        }
        self.open_folders_of(&changed);
        if let Some(first) = changed.first() {
            self.select_path(first);
        }
    }

    fn the_user_holds_the_files_selection(&self) -> bool {
        self.files.user_chose || self.files.focus == Focus::Body
    }

    fn open_folders_of(&mut self, paths: &[String]) {
        for path in paths {
            for dir in ancestors(path) {
                self.files.open.insert(dir.to_string());
            }
        }
    }

    fn open_folders_keeping_the_view(&mut self, paths: &[String]) {
        let path_at = |rows: &[Row], at: usize| rows.get(at).map(|r| r.path.clone());
        let before = self.file_rows();
        let selected = path_at(&before, self.files.sel);
        let top = path_at(&before, self.files.scroll);
        self.open_folders_of(paths);
        let after = self.file_rows();
        let row_of =
            |path: Option<String>| path.and_then(|p| after.iter().position(|r| r.path == p));
        if let Some(at) = row_of(selected) {
            self.files.sel = at;
        }
        if let Some(at) = row_of(top) {
            self.files.scroll = at;
        }
    }

    pub fn select_path(&mut self, path: &str) {
        for dir in ancestors(path) {
            self.files.open.insert(dir.to_string());
        }
        let at = self.file_rows().iter().position(|r| r.path == path);
        self.files.sel = at.unwrap_or(0);
        self.preview_from_the_top();
    }

    pub fn files_move(&mut self, delta: i32) {
        let count = self.file_rows().len();
        if count == 0 {
            return;
        }
        let next = (self.files.sel as i64 + delta as i64).clamp(0, count as i64 - 1) as usize;
        if next != self.files.sel {
            self.files.sel = next;
            self.preview_from_the_top();
            self.files.user_chose = true;
        }
    }

    pub fn files_toggle(&mut self) {
        let Some(row) = self.selected_file_row().filter(|r| r.dir) else {
            return;
        };
        if !self.files.open.remove(&row.path) {
            self.files.open.insert(row.path);
        }
        self.files.user_chose = true;
    }

    pub fn files_right(&mut self) {
        let Some(row) = self.selected_file_row() else {
            return;
        };
        if !row.dir {
            self.files.focus = Focus::Body;
        } else if self.files.open.insert(row.path) {
            self.files.user_chose = true;
        } else {
            self.files_move(1);
        }
    }

    pub fn files_left(&mut self) {
        let Some(row) = self.selected_file_row() else {
            return;
        };
        if row.dir && self.files.open.remove(&row.path) {
            self.files.user_chose = true;
            return;
        }
        let parent = util::parent_dir(&row.path).to_string();
        if !parent.is_empty() && self.files.filter.is_none() {
            self.select_path(&parent);
            self.files.user_chose = true;
        }
    }

    pub fn start_filter(&mut self) {
        self.files.before_filter = self.selected_file_row().map(|r| r.path);
        self.files.filter = Some(String::new());
        self.files.focus = Focus::Rail;
        self.files.user_chose = true;
    }

    pub fn update_filter(&mut self, text: &str) {
        self.files.filter = Some(text.to_string());
        self.files.sel = 0;
        self.files.scroll = 0;
        self.preview_from_the_top();
    }

    pub fn finish_filter(&mut self, accept: bool) {
        let picked = self
            .selected_file_row()
            .filter(|_| accept)
            .map(|r| r.path)
            .or_else(|| self.files.before_filter.take());
        self.files.filter = None;
        self.files.before_filter = None;
        self.files.scroll = 0;
        match picked {
            Some(path) => self.select_path(&path),
            None => self.files.sel = 0,
        }
    }

    pub fn ensure_preview(&mut self) {
        let Some(path) = self.selected_file_row().filter(|r| !r.dir).map(|r| r.path) else {
            self.files.preview = None;
            return;
        };
        let current = self
            .files
            .preview
            .as_ref()
            .is_some_and(|p| p.path == path && p.modified == modified_at(&self.root, &path));
        if !current {
            self.files.preview = Some(preview(&self.root, &path));
        }
    }

    fn preview_from_the_top(&mut self) {
        self.files.preview_scroll = 0;
        self.files.preview_row = 0;
        self.files.columns = 0;
    }

    pub fn preview_wraps(&self) -> bool {
        self.files
            .preview
            .as_ref()
            .is_some_and(|p| self.files.wrapping.of(p.reads_as_prose()))
    }

    pub fn toggle_wrap(&mut self) {
        let Some(prose) = self.files.preview.as_ref().map(Preview::reads_as_prose) else {
            return;
        };
        let wraps = self.files.wrapping.turn(prose);
        self.files.preview_row = 0;
        self.files.columns = 0;
        let kind = match prose {
            true => "documents",
            false => "code and configuration",
        };
        self.message = Some(match wraps {
            true => format!("wrapping long lines in {kind}"),
            false => format!("not wrapping long lines in {kind}"),
        });
    }

    fn furthest_column(&self) -> usize {
        self.files.seen.longest.saturating_sub(self.files.seen.room)
    }

    pub fn preview_right(&mut self) {
        let furthest = self.furthest_column().max(self.files.columns);
        self.files.columns = (self.files.columns + SIDEWAYS_STEP).min(furthest);
    }

    pub fn preview_left(&mut self) {
        self.files.columns = self.files.columns.saturating_sub(SIDEWAYS_STEP);
    }

    pub fn preview_first_column(&mut self) {
        self.files.columns = 0;
    }

    pub fn preview_last_column(&mut self) {
        self.files.columns = self.furthest_column();
    }

    pub fn preview_top(&mut self) {
        self.files.preview_scroll = 0;
        self.files.preview_row = 0;
    }

    pub fn preview_end(&mut self) {
        let wraps = self.preview_wraps();
        let files = &mut self.files;
        let Some(preview) = files.preview.as_ref() else {
            return;
        };
        let last = preview.lines().saturating_sub(1);
        files.preview_scroll = last;
        files.preview_row = match wraps {
            true => files.measures.rows(preview, last, files.seen.room) - 1,
            false => 0,
        };
    }

    pub fn preview_scroll_by(&mut self, delta: i32) {
        if self.preview_wraps() && self.files.seen.room > 0 {
            self.preview_rows_by(delta);
            return;
        }
        let lines = self.files.preview.as_ref().map(Preview::lines).unwrap_or(0);
        let last = lines.saturating_sub(1) as i64;
        self.files.preview_scroll =
            (self.files.preview_scroll as i64 + delta as i64).clamp(0, last) as usize;
    }

    fn preview_rows_by(&mut self, delta: i32) {
        let files = &mut self.files;
        let Some(preview) = files.preview.as_ref() else {
            return;
        };
        let lines = preview.lines();
        if lines == 0 {
            return;
        }
        let room = files.seen.room;
        let measures = &mut files.measures;
        let mut line = files.preview_scroll.min(lines - 1);
        let mut rows_here = measures.rows(preview, line, room);
        let mut row = files.preview_row.min(rows_here - 1);
        for _ in 0..delta.unsigned_abs() {
            if delta > 0 && row + 1 < rows_here {
                row += 1;
            } else if delta > 0 && line + 1 < lines {
                line += 1;
                row = 0;
                rows_here = measures.rows(preview, line, room);
            } else if delta < 0 && row > 0 {
                row -= 1;
            } else if delta < 0 && line > 0 {
                line -= 1;
                rows_here = measures.rows(preview, line, room);
                row = rows_here - 1;
            } else {
                break;
            }
        }
        files.preview_scroll = line;
        files.preview_row = row;
    }

    pub fn file_location(&self) -> Option<Location> {
        let row = self.selected_file_row()?;
        let line = if row.dir {
            None
        } else if self.files.focus == Focus::Body {
            Some(self.files.preview_scroll as u32 + 1)
        } else {
            self.added_lines(&row.path).into_iter().next()
        };
        Some(Location {
            path: row.path,
            line,
            dir: row.dir,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tree() -> Tree {
        Tree::new(
            [
                "src/ui/mod.rs",
                "README.md",
                "src/app.rs",
                "src/ui/files.rs",
                "Cargo.toml",
                "docs/assets/files.svg",
            ]
            .map(String::from)
            .to_vec(),
        )
    }

    fn shown(rows: &[Row]) -> Vec<String> {
        rows.iter()
            .map(|r| {
                format!(
                    "{}{}{}",
                    "  ".repeat(r.depth),
                    r.name(),
                    if r.dir { "/" } else { "" }
                )
            })
            .collect()
    }

    #[test]
    fn closed_tree_lists_folders_before_files() {
        let rows = tree().rows(&BTreeSet::new());
        assert_eq!(shown(&rows), ["docs/", "src/", "Cargo.toml", "README.md"]);
    }

    #[test]
    fn open_folders_show_their_children_indented() {
        let open: BTreeSet<String> = ["src", "src/ui"].map(String::from).into();
        let rows = tree().rows(&open);
        assert_eq!(
            shown(&rows),
            [
                "docs/",
                "src/",
                "  ui/",
                "    files.rs",
                "    mod.rs",
                "  app.rs",
                "Cargo.toml",
                "README.md"
            ]
        );
        assert_eq!(rows[3].path, "src/ui/files.rs");
    }

    #[test]
    fn a_folder_open_inside_a_closed_one_stays_hidden() {
        let open: BTreeSet<String> = ["src/ui"].map(String::from).into();
        assert_eq!(tree().rows(&open).len(), 4);
    }

    #[test]
    fn counts_and_folder_lookup() {
        let t = tree();
        assert_eq!(t.len(), 6);
        assert_eq!(t.count_under("src"), 3);
        assert_eq!(t.count_under(""), 6);
        assert!(t.has_file("src/app.rs"));
        assert!(!t.has_file("src"));
        assert!(t.has_dir("src/ui"));
        assert!(!t.has_dir("src/app.rs"));
        assert!(!t.has_dir(""));
    }

    #[test]
    fn matches_rank_file_names_above_folder_names() {
        let t = Tree::new(
            ["files/readme.md", "src/files.rs", "src/app.rs"]
                .map(String::from)
                .to_vec(),
        );
        let hits: Vec<String> = t.matches("files").into_iter().map(|r| r.path).collect();
        assert_eq!(hits, ["src/files.rs", "files/readme.md"]);
        assert!(t.matches("zzz").is_empty());
    }

    #[test]
    fn ancestors_run_from_the_top_down() {
        assert_eq!(ancestors("a/b/c.rs"), ["a", "a/b"]);
        assert!(ancestors("c.rs").is_empty());
        assert!(in_dir("a/b/c.rs", "a"));
        assert!(!in_dir("ab/c.rs", "a"));
    }

    fn kinds(names: &[(&str, bool)]) -> Vec<FileKind> {
        names
            .iter()
            .map(|(name, is_dir)| FileKind::of(name, *is_dir))
            .collect()
    }

    #[test]
    fn a_leading_dot_is_hidden_before_anything_else() {
        assert_eq!(
            kinds(&[
                (".git", true),
                (".github", true),
                (".gitignore", false),
                (".env", false),
                (".config.toml", false),
                (".README", false),
            ]),
            [FileKind::Hidden; 6]
        );
    }

    #[test]
    fn folders_are_folders_whatever_their_name() {
        assert_eq!(
            kinds(&[
                ("src", true),
                ("docs.md", true),
                ("assets.png", true),
                ("README", true)
            ]),
            [FileKind::Folder; 4]
        );
    }

    #[test]
    fn exact_file_names_win_over_extensions_in_any_case() {
        assert_eq!(
            kinds(&[
                ("README", false),
                ("License", false),
                ("NOTICE", false),
                ("CHANGELOG", false),
                ("Makefile", false),
                ("Dockerfile", false),
                ("CMakeLists.txt", false),
                ("go.sum", false),
            ]),
            [
                FileKind::Document,
                FileKind::Document,
                FileKind::Document,
                FileKind::Document,
                FileKind::Config,
                FileKind::Config,
                FileKind::Config,
                FileKind::Config,
            ]
        );
    }

    #[test]
    fn extensions_decide_the_rest_in_any_case() {
        assert_eq!(
            kinds(&[
                ("main.rs", false),
                ("README.md", false),
                ("notes.TXT", false),
                ("Cargo.toml", false),
                ("ci.YML", false),
                ("Cargo.lock", false),
                ("logo.PNG", false),
                ("dist.tar.gz", false),
                ("Inter.woff2", false),
                ("app.sqlite", false),
                ("mod.pyc", false),
            ]),
            [
                FileKind::Code,
                FileKind::Document,
                FileKind::Document,
                FileKind::Config,
                FileKind::Config,
                FileKind::Config,
                FileKind::Media,
                FileKind::Media,
                FileKind::Media,
                FileKind::Media,
                FileKind::Media,
            ]
        );
    }

    #[test]
    fn unknown_names_read_as_code() {
        assert_eq!(
            kinds(&[
                ("tool.py", false),
                ("data.weird", false),
                ("run", false),
                ("trailing.", false),
                ("Ünïcødé", false),
                ("Rakefile", false),
            ]),
            [FileKind::Code; 6]
        );
    }

    #[test]
    fn non_ascii_names_are_matched_by_their_extension() {
        assert_eq!(
            kinds(&[
                ("Résumé.MD", false),
                ("日本語.json", false),
                ("фото.JPG", false)
            ]),
            [FileKind::Document, FileKind::Config, FileKind::Media]
        );
    }

    #[test]
    fn a_row_takes_the_kind_of_its_own_name() {
        let row = |path: &str, dir: bool| Row {
            path: path.into(),
            depth: 0,
            dir,
        };
        assert_eq!(
            row(".github/workflows/ci.yml", false).kind(),
            FileKind::Config
        );
        assert_eq!(row(".github/workflows", true).kind(), FileKind::Folder);
        assert_eq!(row("src/.hidden", false).kind(), FileKind::Hidden);
        assert_eq!(row("docs/assets/files.svg", false).kind(), FileKind::Media);
    }

    #[test]
    fn previews_tell_text_from_binary_and_empty() {
        let dir = std::env::temp_dir().join(format!("codemap-preview-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("a.txt"), "one\ntwo\n").unwrap();
        std::fs::write(dir.join("b.bin"), [1u8, 0, 2]).unwrap();
        std::fs::write(dir.join("c.txt"), "").unwrap();
        let text = preview(&dir, "a.txt");
        assert_eq!(text.body, Body::Text(vec!["one".into(), "two".into()]));
        assert_eq!((text.size, text.truncated, text.lines()), (8, false, 2));
        assert_eq!(
            preview(&dir, "b.bin").body,
            Body::Binary(Binary {
                kind: binary::UNKNOWN_KIND,
                pixels: None
            })
        );
        assert_eq!(preview(&dir, "c.txt").body, Body::Empty);
        assert!(matches!(preview(&dir, "gone").body, Body::Unreadable(_)));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_cut_read_drops_only_a_last_line_that_is_cut_and_never_the_only_line() {
        let lines = |body: Body| match body {
            Body::Text(lines) => lines,
            other => panic!("{other:?}"),
        };
        assert_eq!(
            lines(body_of("a.js", b"one\ntwo\nthr", true)),
            ["one", "two"]
        );
        assert_eq!(
            lines(body_of("a.js", b"one\ntwo\n", true)),
            ["one", "two"],
            "a read that ends on a line break keeps its last line"
        );
        assert_eq!(
            lines(body_of("a.min.js", b"var a=1;var b", true)),
            ["var a=1;var b"]
        );
        let cut_in_a_letter = "aé".as_bytes();
        assert_eq!(
            lines(body_of("a.txt", &cut_in_a_letter[..2], true)),
            ["a"],
            "half a character at the cut is left out"
        );
        assert_eq!(lines(body_of("a.txt", "日本".as_bytes(), true)), ["日本"]);
        assert_eq!(lines(body_of("a.txt", b"x\xff", true)), ["x\u{fffd}"]);
    }

    #[test]
    fn a_minified_file_longer_than_the_cap_shows_what_was_read() {
        let dir = std::env::temp_dir().join(format!("codemap-minified-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let line = "var a=1;".repeat(PREVIEW_BYTES as usize / 8 + 100);
        std::fs::write(dir.join("app.min.js"), &line).unwrap();
        let shown = preview(&dir, "app.min.js");
        assert!(shown.truncated);
        assert_eq!(shown.lines(), 1);
        assert_eq!(
            shown.shown_line(0).map(|l| l.len()),
            Some(PREVIEW_BYTES as usize)
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn documents_start_wrapped_and_code_does_not_and_each_kind_keeps_its_choice() {
        let mut wrapping = Wrapping::default();
        assert!(wrapping.of(true) && !wrapping.of(false));
        assert!(wrapping.turn(false));
        assert!(wrapping.of(true) && wrapping.of(false));
        assert!(!wrapping.turn(true));
        assert!(!wrapping.of(true) && wrapping.of(false));
    }

    #[test]
    fn a_preview_opens_no_pipe_or_device() {
        let dir = std::env::temp_dir().join(format!("codemap-preview-odd-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let made = std::process::Command::new("mkfifo")
            .arg(dir.join("pipe"))
            .status()
            .unwrap();
        assert!(made.success());
        std::os::unix::fs::symlink(dir.join("pipe"), dir.join("pipe.txt")).unwrap();
        std::os::unix::fs::symlink("/dev/zero", dir.join("zero")).unwrap();
        let (tx, rx) = std::sync::mpsc::channel();
        let root = dir.clone();
        std::thread::spawn(move || {
            let _ = tx.send((preview(&root, "pipe.txt").body, preview(&root, "zero").body));
        });
        let (pipe, zero) = rx
            .recv_timeout(std::time::Duration::from_secs(20))
            .expect("the preview returns");
        assert_eq!((pipe, zero), (Body::NotRegular, Body::NotRegular));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn sizes_read_in_bytes_kilobytes_and_megabytes() {
        assert_eq!(human_size(512), "512 B");
        assert_eq!(human_size(24 * 1024), "24 KB");
        assert_eq!(human_size(3 * 1024 * 1024 / 2), "1.5 MB");
    }
}

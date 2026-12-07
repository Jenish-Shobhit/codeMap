mod blame;
mod branches;
mod changes;
mod code;
mod commit_page;
mod custom;
mod dialog;
mod diff;
mod files;
mod history;
pub mod parts;
mod status;
pub mod text;
mod worktrees;

use ratatui::buffer::Buffer;
use ratatui::layout::Rect;
use ratatui::style::{Color, Modifier, Style};
use ratatui::Frame;

use crate::app::{App, Focus, InputKind, View};
use crate::theme::Theme;
use crate::util;

#[derive(Debug, Clone, Copy)]
pub struct Areas {
    pub header: Rect,
    pub rail: Rect,
    pub body: Rect,
}

pub fn areas(area: Rect, view: View) -> Areas {
    let w = area.width;
    let rail_w = if w < 70 || view == View::Blame {
        0
    } else if view == View::History {
        ((w as u32 * 60 / 100) as u16).clamp(40, w.saturating_sub(30))
    } else if matches!(view, View::Branches | View::Worktrees) {
        ((w as u32 * 36 / 100) as u16).clamp(34, 56)
    } else if matches!(view, View::Files | View::Custom) {
        ((w as u32 * 32 / 100) as u16).clamp(30, 48)
    } else {
        ((w as u32 * 35 / 100) as u16).clamp(28, 58)
    };
    areas_with_rail(area, rail_w)
}

pub fn page_areas(area: Rect, app: &App) -> Areas {
    if app.page() == View::History && app.commit_is_open() && area.width >= 70 {
        let rail_w = ((area.width as u32 * 71 / 200) as u16).clamp(40, 64);
        return areas_with_rail(area, rail_w);
    }
    if app.page() == View::Custom && area.width >= 70 {
        return areas_with_rail(area, custom::rail_width(area.width, &app.custom));
    }
    areas(area, app.page())
}

fn areas_with_rail(area: Rect, rail_w: u16) -> Areas {
    let w = area.width;
    let content_y = area.y + 2.min(area.height);
    let content_h = area.height.saturating_sub(2);
    Areas {
        header: Rect::new(area.x, area.y, w, 1.min(area.height)),
        rail: Rect::new(area.x, content_y, rail_w, content_h),
        body: Rect::new(
            area.x + rail_w + if rail_w > 0 { 2 } else { 1 },
            content_y,
            w.saturating_sub(rail_w + if rail_w > 0 { 3 } else { 2 }),
            content_h,
        ),
    }
}

fn take_last_row(body: &mut Rect) -> Rect {
    body.height = body.height.saturating_sub(1);
    Rect::new(body.x, body.y + body.height, body.width, 1)
}

pub fn render(f: &mut Frame, app: &mut App) {
    let area = f.area();
    let buf = f.buffer_mut();
    render_buf(buf, area, app);
}

pub fn render_buf(buf: &mut Buffer, area: Rect, app: &mut App) {
    let t = app.theme;
    fill(buf, area, t.body);
    if area.width < 20 || area.height < 6 {
        put(
            buf,
            area.x,
            area.y,
            "codeMap: window too small",
            Style::default().fg(t.muted).bg(t.body),
            area.width,
        );
        return;
    }
    let page = app.page();
    let mut a = page_areas(area, app);
    let last_line = bottom_line(app, a.body.width);
    let last_row = last_line.as_ref().map(|_| take_last_row(&mut a.body));
    if a.rail.width > 0 {
        fill(
            buf,
            Rect::new(
                area.x,
                area.y + 1,
                a.rail.width + 1,
                area.height.saturating_sub(1),
            ),
            t.rail,
        );
    }
    header(buf, a.header, app);
    match page {
        View::Files => files::render(buf, &a, app),
        View::Custom => custom::render(buf, &a, app),
        View::Status => status::render(buf, &a, app),
        View::Changes => changes::render(buf, &a, app),
        View::History => history::render(buf, &a, app),
        View::Branches => branches::render(buf, &a, app),
        View::Worktrees => worktrees::render(buf, &a, app),
        View::Blame => blame::render(buf, &a, app),
    }
    if let (Some(line), Some(row)) = (last_line, last_row) {
        fill(buf, row, t.body);
        line.draw(buf, row.x, row.y, row.width);
    }
    if app.commit.open {
        dialog::commit_box(buf, area, app);
    }
    if let Some(asked) = &app.confirm {
        dialog::question(buf, area, asked, &t);
    }
    if app.show_help {
        help(buf, area, app);
    }
}

pub fn fill(buf: &mut Buffer, r: Rect, bg: Color) {
    let r = r.intersection(buf.area);
    for y in r.y..r.y + r.height {
        for x in r.x..r.x + r.width {
            let c = &mut buf[(x, y)];
            c.set_symbol(" ");
            c.set_style(Style::default().bg(bg));
        }
    }
}

pub fn put(buf: &mut Buffer, x: u16, y: u16, s: &str, style: Style, max: u16) -> u16 {
    if y >= buf.area.y + buf.area.height || max == 0 {
        return x;
    }
    let s = util::truncate(s, max as usize);
    let end = buf.area.x + buf.area.width;
    if x >= end {
        return x;
    }
    let (nx, _) = buf.set_stringn(x, y, &s, (end - x) as usize, style);
    nx
}

pub fn style(fg: Color, bg: Color) -> Style {
    Style::default().fg(fg).bg(bg)
}

pub fn bold(s: Style) -> Style {
    s.add_modifier(Modifier::BOLD)
}

pub struct Line<'a> {
    pub spans: Vec<(String, Style)>,
    pub bg: Option<Color>,
    pub fill: Option<Color>,
    _p: std::marker::PhantomData<&'a ()>,
}

impl<'a> Line<'a> {
    pub fn new() -> Self {
        Line {
            spans: Vec::new(),
            bg: None,
            fill: None,
            _p: std::marker::PhantomData,
        }
    }
    pub fn push(mut self, s: impl Into<String>, st: Style) -> Self {
        self.spans.push((s.into(), st));
        self
    }
    pub fn extend(mut self, spans: impl IntoIterator<Item = (String, Style)>) -> Self {
        self.spans.extend(spans);
        self
    }
    pub fn bg(mut self, c: Color) -> Self {
        self.bg = Some(c);
        self
    }
    pub fn fill(mut self, c: Color) -> Self {
        self.fill = Some(c);
        self
    }
    pub fn width(&self) -> usize {
        self.spans.iter().map(|(s, _)| util::width(s)).sum()
    }
    pub fn draw(&self, buf: &mut Buffer, x: u16, y: u16, w: u16) {
        if let Some(bg) = self.bg.or(self.fill) {
            fill(buf, Rect::new(x, y, w, 1), bg);
        }
        let mut cx = x;
        let end = x + w;
        for (s, st) in &self.spans {
            if cx >= end {
                break;
            }
            let st = match self.bg {
                Some(bg) => st.bg(bg),
                None => *st,
            };
            cx = put(buf, cx, y, s, st, end - cx);
        }
    }
}

impl Default for Line<'_> {
    fn default() -> Self {
        Self::new()
    }
}

pub struct Rail<'a> {
    pub buf: &'a mut Buffer,
    pub area: Rect,
    pub y: u16,
    pub t: Theme,
}

impl<'a> Rail<'a> {
    pub fn new(buf: &'a mut Buffer, area: Rect, t: Theme) -> Self {
        Rail {
            buf,
            y: area.y,
            area,
            t,
        }
    }

    pub fn room(&self) -> u16 {
        (self.area.y + self.area.height).saturating_sub(self.y)
    }

    pub fn section(&mut self, title: &str) {
        let t = self.t;
        self.line(Line::new().push(title.to_string(), bold(style(t.text2, t.rail))));
    }

    pub fn line(&mut self, line: Line) {
        if self.room() == 0 || self.area.width == 0 {
            return;
        }
        line.draw(
            self.buf,
            self.area.x + 1,
            self.y,
            self.area.width.saturating_sub(1),
        );
        self.y += 1;
    }

    pub fn blank(&mut self) {
        if self.room() > 0 {
            self.y += 1;
        }
    }

    pub fn footer(&mut self, line: Line) {
        if self.area.height == 0 {
            return;
        }
        let y = self.area.y + self.area.height - 1;
        line.draw(
            self.buf,
            self.area.x + 1,
            y,
            self.area.width.saturating_sub(1),
        );
    }
}

fn header(buf: &mut Buffer, r: Rect, app: &App) {
    let t = app.theme;
    let mut x = r.x + 1;
    let tabs: Vec<(&str, bool)> = if app.view == View::Custom {
        crate::custom::Scope::ALL
            .iter()
            .map(|s| (s.label(), *s == app.custom.scope))
            .collect()
    } else {
        app.view
            .tabs()
            .iter()
            .map(|v| (v.label(), *v == app.view))
            .collect()
    };
    for (name, current) in tabs {
        let st = if current {
            bold(style(t.on_accent, t.accent))
        } else {
            style(t.text2, t.body)
        };
        x = put(
            buf,
            x,
            r.y,
            &format!(" {name} "),
            st,
            r.width.saturating_sub(x - r.x),
        );
        x += 1;
    }
    let mut ctx = Line::new();
    if let Some(line) = blame::summary(app) {
        ctx = ctx.push(line, style(t.muted, t.body));
    } else if let Some(line) = history::file_summary(app) {
        ctx = ctx.push(line, style(t.muted, t.body));
    } else if app.view == View::History {
        if let Some(line) = history::header_summary(app) {
            ctx = ctx.push(line, style(t.muted, t.body));
        }
    } else if app.view == View::Custom {
        let folder = app
            .root
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_else(|| util::tilde(&app.root));
        ctx = ctx.push(folder, style(t.text, t.body));
    } else {
        if let Some(agent) = &app.agent {
            if agent.pane_id.is_some() {
                let (dot, tone) = if agent.is_working() {
                    ("● ", t.add)
                } else {
                    ("○ ", t.muted)
                };
                ctx = ctx.push(dot, style(tone, t.body));
                ctx = ctx.push(
                    agent.label().unwrap_or_else(|| util::tilde(&app.root)),
                    style(t.text, t.body),
                );
            } else {
                ctx = ctx.push(util::tilde(&app.root), style(t.text, t.body));
            }
        } else {
            ctx = ctx.push(util::tilde(&app.root), style(t.text, t.body));
        }
        if let Some(repo) = &app.repo {
            let b = repo
                .branch
                .clone()
                .or_else(|| repo.head.as_ref().map(|h| h[..7.min(h.len())].to_string()))
                .unwrap_or_else(|| "no commits".into());
            ctx = ctx
                .push("   ", style(t.muted, t.body))
                .push(b, style(t.branch, t.body));
        }
        let turn_shown = !matches!(app.view, View::Status | View::Branches | View::Worktrees);
        if turn_shown && !app.scope_info.header.is_empty() {
            ctx = ctx
                .push("   ", style(t.muted, t.body))
                .push(app.scope_info.header.clone(), style(t.muted, t.body));
        }
    }
    let w = ctx.width() as u16;
    let avail = (r.x + r.width).saturating_sub(x + 2);
    if w <= avail {
        ctx.draw(buf, r.x + r.width - w - 1, r.y, w);
    } else if avail > 8 {
        ctx.draw(buf, x + 2, r.y, avail);
    }
}

const CURSOR: &str = "█";
const KEYS_GAP: &str = "   ";
const FEWEST_TYPED: usize = 12;

fn bottom_line(app: &App, width: u16) -> Option<Line<'static>> {
    let t = app.theme;
    if let Some(input) = &app.input {
        let (prompt, keys) = typed_prompt(app, &input.kind);
        let fitted = fit_typed(prompt, &input.text, keys, width as usize);
        let line = Line::new()
            .push(fitted.prompt, style(t.text2, t.body))
            .push(fitted.text, style(t.text, t.body))
            .push(CURSOR, style(t.text, t.body));
        return Some(match fitted.keys {
            "" => line,
            keys => line.push(format!("{KEYS_GAP}{keys}"), style(t.muted, t.body)),
        });
    }
    app.message
        .as_ref()
        .map(|said| Line::new().push(util::plain_line(said), style(t.text2, t.body)))
}

fn typed_prompt(app: &App, kind: &InputKind) -> (String, &'static str) {
    match kind {
        InputKind::Filter | InputKind::FindCommit | InputKind::FindEntry => {
            ("/ ".to_string(), "↑ ↓ pick · enter go · esc cancel")
        }
        InputKind::Comment {
            path, start, end, ..
        } => {
            let path = parts::shown_name(path);
            let anchor = if end > start {
                format!("{path}:{start}-{end}")
            } else {
                format!("{path}:{start}")
            };
            (format!("comment on {anchor} › "), "enter save · esc cancel")
        }
        InputKind::BranchName => (
            format!("new branch from {} › ", app.head_label()),
            "enter create and switch · esc cancel",
        ),
    }
}

#[derive(Debug, PartialEq, Eq)]
struct Typed {
    prompt: String,
    text: String,
    keys: &'static str,
}

fn fit_typed(prompt: String, text: &str, keys: &'static str, width: usize) -> Typed {
    let cursor = util::width(CURSOR);
    let text_w = util::width(text);
    let typed_w = util::width(&prompt) + text_w + cursor;
    if typed_w + util::width(KEYS_GAP) + util::width(keys) <= width {
        return Typed {
            prompt,
            text: text.to_string(),
            keys,
        };
    }
    let prompt = util::truncate_left(
        &prompt,
        width.saturating_sub(cursor + text_w.min(FEWEST_TYPED)),
    );
    let room = width.saturating_sub(util::width(&prompt) + cursor);
    Typed {
        prompt,
        text: util::truncate_left(text, room),
        keys: "",
    }
}

type Keys = &'static [(&'static str, &'static str)];
type Sections = &'static [(&'static str, Keys)];

const GIT_TABS: (&str, &str) = ("1 2 3 4 5", "status, review, history, branches, worktrees");

const MOVING: Keys = &[
    ("j ↓   k ↑", "down, up one row"),
    ("ctrl d  ctrl u", "down, up 15 rows"),
    ("PgDn  PgUp", "down, up 30 rows"),
    ("g Home  G End", "first row, last row"),
];

const ON_A_FILE: Keys = &[
    ("e   E", "open in the editor beside the agent, in VS Code"),
    ("b   B", "open in the browser, on GitHub"),
    ("o", "open in its own application"),
    ("y", "copy path:line"),
    ("L   A", "history of the file, blame"),
];

const FILES: Sections = &[
    (
        "files",
        &[
            ("l →", "open a folder; on a file, step into the preview"),
            ("h ←", "close the folder, else go to its parent"),
            (
                "enter",
                "open or close a folder; a file opens in the editor",
            ),
            ("/", "find a file by name"),
            ("s", "what counts: last turn, session, since HEAD"),
            ("a", "the next agent"),
        ],
    ),
    (
        "preview",
        &[
            ("space", "down 30 rows"),
            ("l →", "scroll right"),
            ("h ←", "scroll left; at the left edge, back to the tree"),
            ("0   $", "first column, end of the longest line"),
            ("w", "wrap long lines, or unwrap"),
            ("backspace", "back to the tree"),
            ("enter", "open in the editor at the highlighted line"),
        ],
    ),
    ("on the selected file", ON_A_FILE),
    (
        "marks",
        &[
            ("M   A   D", "modified, added, deleted"),
            ("R   C   ?", "renamed, copied, not tracked yet"),
            ("●", "a folder with changes inside"),
            ("+", "in the preview, a line that was added"),
            ("", "they count what the header names; s switches it"),
        ],
    ),
    ("moving", MOVING),
];

const CUSTOMISATIONS: Sections = &[
    (
        "customisations",
        &[
            ("1 2 3 4", "project, global, tools, other agents"),
            ("h ←   l →", "previous, next scope"),
            ("j ↓   k ↑", "move through the list"),
            ("ctrl d  ctrl u", "down, up 10 rows"),
            ("g Home  G End", "first row, last row"),
            ("enter", "open the file in the editor"),
            ("tab", "into the file to read all of it, and back"),
            ("/", "find an entry by name"),
        ],
    ),
    (
        "reading the file (after tab)",
        &[
            ("j ↓   k ↑", "scroll the file"),
            ("ctrl d  ctrl u", "down, up 15 rows"),
            ("space PgDn PgUp", "down, up 30 rows"),
            ("g Home  G End", "first line, last line"),
            ("w", "wrap long lines, or unwrap"),
            ("l →", "scroll right when lines are not wrapped"),
            ("h ←", "scroll left; at the left edge, back to the list"),
            ("0   $", "first column, end of the longest line"),
            ("enter", "open in the editor at the highlighted line"),
            ("esc  backspace", "back to the list"),
        ],
    ),
    ("on the selected file", ON_A_FILE),
];

const STATUS: Sections = &[
    (
        "status",
        &[
            ("space", "stage or unstage the file; in the diff, the hunk"),
            ("]   [", "in the diff, next or previous hunk"),
            ("c", "commit what is staged"),
            ("x", "discard what is not staged, after a question"),
            ("l →", "in the list, step into the diff"),
        ],
    ),
    ("on the selected file", ON_A_FILE),
    (
        "long lines",
        &[
            ("l →   h ←", "in the diff, scroll sideways"),
            ("", "h at the left edge goes back to the files"),
            ("0   $", "first column, end of the longest line"),
            ("w", "wrap long lines, or unwrap"),
        ],
    ),
    ("moving", MOVING),
];

const REVIEW: Sections = &[
    (
        "review",
        &[
            ("]   [", "next or previous hunk"),
            ("}   {", "next or previous file"),
            ("space", "mark the hunk reviewed, or unmark it"),
            ("v", "select lines; v again or esc drops them"),
            ("c", "comment on the selected lines"),
            ("x", "delete the comment under the cursor"),
            ("P", "type the comments into the agent's prompt"),
            ("S", "send the comments to the agent"),
            ("s", "what counts: last turn, session, since HEAD"),
            ("a", "the next agent"),
            ("enter   l →", "in the file list, go to the file's diff"),
        ],
    ),
    ("on the selected file", ON_A_FILE),
    (
        "long lines",
        &[
            ("l →   h ←", "in the diff, scroll sideways"),
            ("", "h at the left edge goes back to the file list"),
            ("0   $", "first column, end of the longest line"),
            ("w", "wrap long lines, or unwrap"),
        ],
    ),
    ("moving", MOVING),
];

const HISTORY: Sections = &[
    (
        "history",
        &[
            ("enter →", "open the commit: its files and their diffs"),
            ("B", "open the commit on GitHub"),
            ("y", "copy the full sha"),
            ("/", "find a commit by words, author or sha"),
            ("a", "all branches, or only this one"),
        ],
    ),
    ("moving", MOVING),
];

const HISTORY_COMMIT: Sections = &[
    (
        "in a commit",
        &[
            ("j   k", "choose a file; in the diff, scroll"),
            (
                "tab   enter   l",
                "into the diff; tab again, back to the files",
            ),
            ("]   [", "next, previous hunk"),
            ("space", "in the diff: down 30 rows"),
            ("backspace ← esc", "back to the history"),
            ("B", "the commit on GitHub"),
            ("y", "copy the full sha"),
            ("e   E   b   o", "open the chosen file"),
            ("L   A", "history of the chosen file, blame"),
        ],
    ),
    (
        "long lines",
        &[
            ("l →   h ←", "in the diff, scroll sideways"),
            ("", "h at the left edge goes back to the history"),
            ("0   $", "first column, end of the longest line"),
            ("w", "wrap long lines, or unwrap"),
        ],
    ),
    ("moving", MOVING),
];

const FILE_HISTORY: Sections = &[
    (
        "history of a file",
        &[
            ("enter →", "show what the commit did to the file"),
            ("backspace ←", "in the diff, back to the commits"),
            ("space", "in the diff, down 30 rows"),
            ("esc", "back to where L was pressed"),
            ("B", "open the commit on GitHub"),
            ("y", "copy its full sha"),
            ("e   E   b   o", "open the file"),
            ("A", "blame the file"),
        ],
    ),
    (
        "long lines",
        &[
            ("l →   h ←", "in the diff, scroll sideways"),
            ("", "h at the left edge goes back to the commits"),
            ("0   $", "first column, end of the longest line"),
            ("w", "wrap long lines, or unwrap"),
        ],
    ),
    ("moving", MOVING),
];

const BLAME: Sections = &[
    (
        "blame",
        &[
            ("enter →", "what the line's commit did to the file"),
            ("B", "the line's commit on GitHub"),
            ("y", "copy the commit's full sha"),
            ("L", "history of the file"),
            ("e   E   b", "open the file at the selected line"),
            ("o", "open the file in its own application"),
            ("esc", "back to where A was pressed"),
        ],
    ),
    (
        "long lines",
        &[
            ("l   h", "scroll sideways"),
            ("0   $", "first column, end of the longest line"),
            ("w", "wrap long lines, or unwrap"),
        ],
    ),
    ("moving", MOVING),
];

const BLAME_COMMIT: Sections = &[
    (
        "in the commit of a line",
        &[
            ("backspace", "back to the same line of the blame"),
            ("enter", "back to the same line as well"),
            ("space", "down 30 rows"),
            ("B", "the commit on GitHub"),
            ("y", "copy the commit's full sha"),
            ("L", "history of the file"),
            ("e   E   b", "open the file at the selected line"),
            ("o", "open the file in its own application"),
            ("esc", "close the diff"),
        ],
    ),
    (
        "long lines",
        &[
            ("l →   h ←", "scroll sideways"),
            ("", "h ← at the left edge go back to the same line"),
            ("0   $", "first column, end of the longest line"),
            ("w", "wrap long lines, or unwrap"),
        ],
    ),
    ("moving", MOVING),
];

const BRANCHES: Sections = &[
    (
        "branches",
        &[
            (
                "enter",
                "switch to the branch; asks if the agent is working",
            ),
            ("n", "name a new branch from HEAD"),
            ("m", "merge it into the current branch, after a question"),
            ("D", "delete it, after a question"),
            ("B", "open its pull request, or its page on GitHub"),
            ("y", "copy the branch name"),
        ],
    ),
    ("moving", MOVING),
];

const WORKTREES: Sections = &[
    (
        "worktrees",
        &[
            ("enter", "show it in every tab and follow its agent"),
            ("r", "read the worktrees again"),
            ("e   E", "open the folder in the editor, in VS Code"),
            ("o", "open the folder in its own application"),
            ("y", "copy its path"),
        ],
    ),
    ("moving", MOVING),
];

fn frame(buf: &mut Buffer, r: Rect, st: Style) {
    if r.width < 2 || r.height < 2 {
        return;
    }
    let (right, bottom) = (r.x + r.width - 1, r.y + r.height - 1);
    let side = "─".repeat(r.width as usize - 2);
    put(buf, r.x, r.y, &format!("╭{side}╮"), st, r.width);
    put(buf, r.x, bottom, &format!("╰{side}╯"), st, r.width);
    for y in r.y + 1..bottom {
        put(buf, r.x, y, "│", st, 1);
        put(buf, right, y, "│", st, 1);
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum HelpRow {
    Section(&'static str),
    Key(&'static str, &'static str),
    Gap,
}

fn tab_does(page: View) -> Option<&'static str> {
    match page {
        View::Files => Some("into the preview, back to the tree"),
        View::Status => Some("into the diff, back to the files"),
        View::Changes => Some("into the file list, back to the diff"),
        View::Custom | View::History | View::Branches | View::Worktrees | View::Blame => None,
    }
}

fn every_page(page: View) -> Vec<(&'static str, &'static str)> {
    let mut keys = vec![
        ("?   q   esc", "this list, close, step back"),
        ("ctrl c", "close, even while typing"),
    ];
    keys.extend(tab_does(page).map(|does| ("tab", does)));
    keys.push(("p   T", "pin beside the agent, open in a tab"));
    keys
}

fn page_keys(app: &App) -> Sections {
    match app.page() {
        View::Files => FILES,
        View::Custom => CUSTOMISATIONS,
        View::Status => STATUS,
        View::Changes => REVIEW,
        View::History if app.file_history.is_some() => FILE_HISTORY,
        View::History if app.commit_is_open() => HISTORY_COMMIT,
        View::History => HISTORY,
        View::Branches => BRANCHES,
        View::Worktrees => WORKTREES,
        View::Blame if app.blame.as_ref().is_some_and(|page| page.diff.is_some()) => BLAME_COMMIT,
        View::Blame => BLAME,
    }
}

fn help_rows(app: &App) -> Vec<HelpRow> {
    let key = |&(k, says): &(&'static str, &'static str)| HelpRow::Key(k, says);
    let mut rows = vec![HelpRow::Section("every page")];
    rows.extend(every_page(app.page()).iter().map(key));
    let in_the_git_popup = app.view.tabs().len() > 1;
    for (i, (title, keys)) in page_keys(app).iter().enumerate() {
        rows.extend([HelpRow::Gap, HelpRow::Section(title)]);
        if i == 0 && in_the_git_popup {
            rows.push(key(&GIT_TABS));
        }
        rows.extend(keys.iter().map(key));
    }
    rows
}

const HELP_WIDTH: u16 = 72;
const HELP_KEY_X: u16 = 3;
const HELP_SAYS_X: u16 = 20;

fn corner_note(buf: &mut Buffer, r: Rect, y: u16, notes: &[&str], st: Style) {
    let fits = notes
        .iter()
        .map(|note| format!(" {note} "))
        .find(|note| util::width(note) as u16 + 12 <= r.width);
    if let Some(note) = fits {
        let w = util::width(&note) as u16;
        put(buf, r.x + r.width - w - 2, y, &note, st, w);
    }
}

fn help(buf: &mut Buffer, area: Rect, app: &mut App) {
    let t = app.theme;
    let rows = help_rows(app);
    let w = HELP_WIDTH.min(area.width.saturating_sub(4));
    let h = (rows.len() as u16 + 2).min(area.height.saturating_sub(2));
    if w < 4 || h < 3 {
        return;
    }
    let x = area.x + (area.width - w) / 2;
    let y = area.y + (area.height - h) / 2;
    let r = Rect::new(x, y, w, h);
    let room = (h - 2) as usize;
    let last_top = rows.len().saturating_sub(room);
    app.help_scroll = app.help_scroll.min(last_top);
    let top = app.help_scroll;
    fill(buf, r, t.rail);
    frame(buf, r, style(t.rule, t.rail));
    put(buf, x + 2, y, " keys ", bold(style(t.text, t.rail)), w - 4);
    let key_w = (HELP_SAYS_X - HELP_KEY_X - 1).min(w.saturating_sub(HELP_KEY_X + 1));
    let says_w = w.saturating_sub(HELP_SAYS_X + 2);
    for (yy, row) in (y + 1..).zip(rows.iter().skip(top).take(room)) {
        match row {
            HelpRow::Section(name) => {
                put(buf, x + 2, yy, name, bold(style(t.accent, t.rail)), w - 4);
            }
            HelpRow::Key(k, says) => {
                put(buf, x + HELP_KEY_X, yy, k, style(t.text, t.rail), key_w);
                put(
                    buf,
                    x + HELP_SAYS_X,
                    yy,
                    says,
                    style(t.muted, t.rail),
                    says_w,
                );
            }
            HelpRow::Gap => {}
        }
    }
    let note = style(t.text2, t.rail);
    if top > 0 {
        corner_note(buf, r, y, &["↑ more"], note);
    }
    if top < last_top {
        corner_note(buf, r, y + h - 1, &["↓ more · j k scroll", "↓ more"], note);
    }
}

impl App {
    pub fn focus(&self) -> Focus {
        match self.page() {
            View::Files => self.files.focus,
            View::Custom if self.custom.inside => Focus::Body,
            View::Custom => Focus::Rail,
            View::Status => self.status.focus,
            View::Changes => self.changes.focus,
            View::History if self.commit_is_open() => self.history.focus,
            View::History => Focus::Body,
            View::Branches | View::Worktrees => Focus::Rail,
            View::Blame => Focus::Body,
        }
    }
}

pub fn render_text(app: &mut App, w: u16, h: u16) -> String {
    let area = Rect::new(0, 0, w, h);
    let mut buf = Buffer::empty(area);
    render_buf(&mut buf, area, app);
    buffer_text(&buf)
}

pub fn buffer_text(buf: &Buffer) -> String {
    let area = buf.area;
    let mut out = String::new();
    for y in area.y..area.y + area.height {
        let mut line = String::new();
        let mut skip = 0;
        for x in area.x..area.x + area.width {
            if skip > 0 {
                skip -= 1;
                continue;
            }
            let sym = buf[(x, y)].symbol();
            line.push_str(sym);
            let w = util::width(sym);
            if w > 1 {
                skip = w - 1;
            }
        }
        out.push_str(line.trim_end());
        out.push('\n');
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    const EVERY_SECTION_LIST: [Sections; 11] = [
        FILES,
        CUSTOMISATIONS,
        STATUS,
        REVIEW,
        HISTORY,
        HISTORY_COMMIT,
        FILE_HISTORY,
        BLAME,
        BLAME_COMMIT,
        BRANCHES,
        WORKTREES,
    ];

    fn every_key_row() -> Vec<(&'static str, &'static str)> {
        let mut rows = vec![GIT_TABS];
        for page in View::ALL.into_iter().chain([View::Blame]) {
            rows.extend(every_page(page));
        }
        for sections in EVERY_SECTION_LIST {
            for (_, keys) in sections {
                rows.extend(keys.iter().copied());
            }
        }
        rows
    }

    #[test]
    fn every_key_and_what_it_does_fit_their_columns_in_a_full_width_box() {
        let key_w = (HELP_SAYS_X - HELP_KEY_X - 1) as usize;
        let says_w = (HELP_WIDTH - HELP_SAYS_X - 2) as usize;
        for (k, says) in every_key_row() {
            assert!(util::width(k) <= key_w, "{k:?}");
            assert!(util::width(says) <= says_w, "{says:?}");
        }
    }

    #[test]
    fn tab_is_listed_only_where_it_moves_between_two_panes() {
        for page in View::ALL.into_iter().chain([View::Blame]) {
            let listed = every_page(page).iter().any(|(k, _)| *k == "tab");
            let moves = matches!(page, View::Files | View::Status | View::Changes);
            assert_eq!(listed, moves, "{page:?}");
        }
    }

    fn typed(prompt: &str, text: &str, keys: &'static str) -> Typed {
        Typed {
            prompt: prompt.into(),
            text: text.into(),
            keys,
        }
    }

    #[test]
    fn a_typed_line_that_fits_keeps_its_keys() {
        assert_eq!(
            fit_typed("/ ".into(), "topo", "esc cancel", 40),
            typed("/ ", "topo", "esc cancel")
        );
    }

    #[test]
    fn a_typed_line_that_does_not_fit_drops_its_keys_first() {
        assert_eq!(
            fit_typed("/ ".into(), "topo", "esc cancel", 10),
            typed("/ ", "topo", "")
        );
    }

    #[test]
    fn a_long_prompt_gives_way_to_the_end_of_what_is_typed() {
        let fitted = fit_typed(
            "comment on src/a/very/long/path.rs:12 › ".into(),
            "the loop never ends",
            "enter save",
            30,
        );
        assert_eq!(fitted.keys, "");
        assert!(
            fitted.prompt.starts_with('…') && fitted.prompt.ends_with(":12 › "),
            "{fitted:?}"
        );
        assert_eq!(fitted.text, "… never ends");
        let used = util::width(&fitted.prompt) + util::width(&fitted.text) + util::width(CURSOR);
        assert_eq!(used, 30);
    }

    #[test]
    fn a_typed_line_never_grows_past_its_row() {
        for width in 0..60 {
            let fitted = fit_typed(
                "new branch from main › ".into(),
                "feat/a-long-name-that-goes-on",
                "enter create and switch · esc cancel",
                width,
            );
            let keys = match fitted.keys {
                "" => 0,
                keys => util::width(KEYS_GAP) + util::width(keys),
            };
            let used = util::width(&fitted.prompt)
                + util::width(&fitted.text)
                + util::width(CURSOR)
                + keys;
            assert!(used <= width.max(1), "{width}: {fitted:?}");
        }
    }
}

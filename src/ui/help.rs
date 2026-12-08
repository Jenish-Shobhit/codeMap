use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use ratatui::buffer::Buffer;
use ratatui::layout::Rect;
use ratatui::style::Style;

use super::parts::{MORE_ABOVE, MORE_BELOW};
use super::{bold, draw_box, put, style};
use crate::app::{App, Focus, View};
use crate::util;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Pane {
    List,
    Body,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Works {
    InBoth,
    In(Pane),
    Never,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct KeyLine {
    pub keys: &'static str,
    pub says: &'static str,
    works: Works,
}

impl KeyLine {
    pub fn works_in(&self, pane: Pane) -> bool {
        match self.works {
            Works::InBoth => true,
            Works::In(only) => only == pane,
            Works::Never => false,
        }
    }
}

const fn both(keys: &'static str, says: &'static str) -> KeyLine {
    KeyLine {
        keys,
        says,
        works: Works::InBoth,
    }
}

const fn list(keys: &'static str, says: &'static str) -> KeyLine {
    KeyLine {
        keys,
        says,
        works: Works::In(Pane::List),
    }
}

const fn body(keys: &'static str, says: &'static str) -> KeyLine {
    KeyLine {
        keys,
        says,
        works: Works::In(Pane::Body),
    }
}

const fn mark(marks: &'static str, says: &'static str) -> KeyLine {
    KeyLine {
        keys: marks,
        says,
        works: Works::Never,
    }
}

const fn note(says: &'static str) -> KeyLine {
    KeyLine {
        keys: "",
        says,
        works: Works::Never,
    }
}

type Lines = &'static [KeyLine];
type Sections = &'static [(&'static str, Lines)];

const GIT_TABS: KeyLine = both("1 2 3 4 5", "status, review, history, branches, worktrees");
const CUSTOM_SCOPES: KeyLine = both("1 2 3 4", "project, global, tools, other agents");

const MOVING: Lines = &[
    both("j ↓   k ↑", "down, up one row"),
    both("ctrl d  ctrl u", "down, up 15 rows"),
    both("PgDn  PgUp", "down, up 30 rows"),
    both("g Home  G End", "first row, last row"),
];

const ON_A_FILE: Lines = &[
    both("e   E", "open in the editor beside the agent, in VS Code"),
    both("b   B", "open in the browser, on GitHub"),
    both("o", "open in its own application"),
    both("y", "copy path:line"),
    both("L   A", "history of the file, blame"),
];

const FILES: Sections = &[
    (
        "files",
        &[
            list("l →", "open a folder; on a file, step into the preview"),
            list("h ←", "close the folder, else go to its parent"),
            list(
                "enter",
                "open or close a folder; a file opens in the editor",
            ),
            both("/", "find a file by name"),
            both("s", "what counts: last turn, session, since HEAD"),
            both("a", "the next agent"),
        ],
    ),
    (
        "preview",
        &[
            body("space", "down 30 rows"),
            body("backspace", "back to the tree"),
            body("enter", "open in the editor at the highlighted line"),
        ],
    ),
    ("on the selected file", ON_A_FILE),
    (
        "long lines",
        &[
            body("l →", "in the preview, scroll right"),
            body("h ←", "scroll left; at the left edge, back to the tree"),
            body("0   $", "first column, end of the longest line"),
            body("w", "wrap long lines, or unwrap"),
        ],
    ),
    (
        "marks",
        &[
            mark("M   A   D", "modified, added, deleted"),
            mark("R   C   ?", "renamed, copied, not tracked yet"),
            mark("U", "in conflict, as Status marks it"),
            mark("●", "a folder with changes inside"),
            mark("+", "in the preview, a line that was added"),
            note("they count what the header names; s switches it"),
        ],
    ),
    ("moving", MOVING),
];

const CUSTOMISATIONS: Sections = &[
    (
        "customisations",
        &[
            CUSTOM_SCOPES,
            list("h ←   l →", "previous, next scope"),
            list("j ↓   k ↑", "move through the list"),
            list("ctrl d  ctrl u", "down, up 10 rows"),
            list("PgDn  PgUp", "down, up 20 rows"),
            list("g Home  G End", "first row, last row"),
            list("enter", "open the file in the editor"),
            both("tab", "into the file to read all of it, and back"),
            both("/", "find an entry by name"),
        ],
    ),
    (
        "reading a file",
        &[
            body("j ↓   k ↑", "scroll the file"),
            body("ctrl d  ctrl u", "down, up 15 rows"),
            body("space PgDn PgUp", "down, up 30 rows"),
            body("g Home  G End", "first line, last line"),
            body("enter", "open in the editor at the highlighted line"),
            body("esc  backspace", "back to the list"),
        ],
    ),
    ("on the selected file", ON_A_FILE),
    (
        "long lines",
        &[
            body("l →", "in the file, scroll right"),
            body("h ←", "scroll left; at the left edge, back to the list"),
            body("0   $", "first column, end of the longest line"),
            body("w", "wrap long lines, or unwrap"),
        ],
    ),
];

const STATUS: Sections = &[
    (
        "status",
        &[
            both("space", "stage or unstage the file; in the diff, the hunk"),
            body("]   [", "in the diff, next or previous hunk"),
            both("c", "commit what is staged"),
            both("x", "discard what is not staged, after a question"),
            both("r", "read the status again"),
            list("l →", "in the list, step into the diff"),
        ],
    ),
    ("on the selected file", ON_A_FILE),
    (
        "long lines",
        &[
            body("l →   h ←", "in the diff, scroll sideways"),
            note("h at the left edge goes back to the files"),
            body("0   $", "first column, end of the longest line"),
            body("w", "wrap long lines, or unwrap"),
        ],
    ),
    ("moving", MOVING),
];

const REVIEW: Sections = &[
    (
        "review",
        &[
            body("]   [", "next or previous hunk"),
            body("}   {", "next or previous file"),
            body("space", "mark the hunk reviewed, or unmark it"),
            body("v", "select lines; v again or esc drops them"),
            body("c", "comment on the selected lines"),
            body("x", "delete the comment under the cursor"),
            body("P", "type the comments into the agent's prompt"),
            body("S", "send the comments to the agent"),
            both("s", "what counts: last turn, session, since HEAD"),
            both("a", "the next agent"),
            both("r", "read the changes again"),
            list("enter   l →", "in the file list, go to the file's diff"),
        ],
    ),
    ("on the selected file", ON_A_FILE),
    (
        "long lines",
        &[
            body("l →   h ←", "in the diff, scroll sideways"),
            note("h at the left edge goes back to the file list"),
            body("0   $", "first column, end of the longest line"),
            body("w", "wrap long lines, or unwrap"),
        ],
    ),
    ("moving", MOVING),
];

const HISTORY: Sections = &[
    (
        "history",
        &[
            both("enter →", "open the commit: its files and their diffs"),
            both("B", "open the commit on GitHub"),
            both("y", "copy the full sha"),
            both("/", "find a commit by words, author or sha"),
            both("a", "all branches, or only this one"),
            both("r", "read the history again"),
        ],
    ),
    ("moving", MOVING),
];

const HISTORY_COMMIT: Sections = &[
    (
        "in a commit",
        &[
            both("j   k", "choose the message or a file; in the diff, scroll"),
            list("enter   l →", "into the diff"),
            both("]   [", "next, previous hunk"),
            both("space", "down 30 rows of the diff"),
            both("backspace", "back to the history"),
            list("h ←", "in the files, back to the history"),
            both("B", "the commit on GitHub"),
            both("y", "copy the full sha"),
            both("e   E   b   o", "open the chosen file"),
            both("L   A", "history of the chosen file, blame"),
            both("r", "read the history again"),
        ],
    ),
    (
        "long lines",
        &[
            body("l →   h ←", "in the diff, scroll sideways"),
            note("h at the left edge goes back to the history"),
            body("0   $", "first column, end of the longest line"),
            body("w", "wrap long lines, or unwrap"),
        ],
    ),
    ("moving", MOVING),
];

const HISTORY_MESSAGE: Sections = &[
    (
        "in a commit",
        &[
            both("j   k", "choose the message or a file; scroll the message"),
            list("enter   l →", "into the message"),
            both("space", "down 30 rows of the message"),
            both("backspace   h ←", "back to the history"),
            both("B", "the commit on GitHub"),
            both("y", "copy the full sha"),
            both("e   E   b   o", "open the chosen file"),
            both("L   A", "history of the chosen file, blame"),
            both("r", "read the history again"),
        ],
    ),
    ("moving", MOVING),
];

const FILE_HISTORY: Sections = &[
    (
        "history of a file",
        &[
            list("enter →", "show what the commit did to the file"),
            body("enter  backspace", "in the diff, back to the commits"),
            body("space", "in the diff, down 30 rows"),
            list("esc", "back to where L was pressed"),
            both("B", "open the commit on GitHub"),
            both("y", "copy its full sha"),
            both("e   E   b   o", "open the file"),
            both("A", "blame the file"),
            both("r", "read the file's history again"),
        ],
    ),
    (
        "long lines",
        &[
            body("l →   h ←", "in the diff, scroll sideways"),
            note("h at the left edge goes back to the commits"),
            body("0   $", "first column, end of the longest line"),
            body("w", "wrap long lines, or unwrap"),
        ],
    ),
    ("moving", MOVING),
];

const BLAME: Sections = &[
    (
        "blame",
        &[
            both("enter →", "what the line's commit did to the file"),
            both("B", "the line's commit on GitHub"),
            both("y", "copy the commit's full sha"),
            both("L", "history of the file"),
            both("e   E   b", "open the file at the selected line"),
            both("o", "open the file in its own application"),
            both("esc", "back to where A was pressed"),
        ],
    ),
    (
        "long lines",
        &[
            both("l   h", "scroll sideways; → opens the commit"),
            both("0   $", "first column, end of the longest line"),
            both("w", "wrap long lines, or unwrap"),
        ],
    ),
    ("moving", MOVING),
];

const BLAME_COMMIT: Sections = &[
    (
        "in the commit of a line",
        &[
            both("backspace", "back to the same line of the blame"),
            both("enter", "back to the same line as well"),
            both("space", "down 30 rows"),
            both("B", "the commit on GitHub"),
            both("y", "copy the commit's full sha"),
            both("L", "history of the file"),
            both("e   E   b", "open the file at the selected line"),
            both("o", "open the file in its own application"),
            both("esc", "close the diff"),
        ],
    ),
    (
        "long lines",
        &[
            both("l →   h ←", "scroll sideways"),
            note("h ← at the left edge go back to the same line"),
            both("0   $", "first column, end of the longest line"),
            both("w", "wrap long lines, or unwrap"),
        ],
    ),
    ("moving", MOVING),
];

const BRANCHES: Sections = &[
    (
        "branches",
        &[
            both(
                "enter",
                "switch to the branch; asks if the agent is working",
            ),
            both("n", "name a new branch from HEAD"),
            both("m", "merge it into the current branch, after a question"),
            both("D", "delete it, after a question"),
            both("B", "open its pull request, or its page on GitHub"),
            both("y", "copy the branch name"),
            both("r", "read the branches again"),
            body("h ←", "back to the list"),
            note("in long details, the moving keys scroll them"),
        ],
    ),
    ("moving", MOVING),
];

const WORKTREES: Sections = &[
    (
        "worktrees",
        &[
            both("enter", "show it in every tab and follow its agent"),
            both("r", "read the worktrees again"),
            both("e   E", "open the folder in the editor, in VS Code"),
            both("o", "open the folder in the file manager"),
            both("y", "copy its path"),
            body("h ←", "back to the list"),
            note("in long details, the moving keys scroll them"),
        ],
    ),
    ("moving", MOVING),
];

const EVERY_BOX: [Sections; 12] = [
    FILES,
    CUSTOMISATIONS,
    STATUS,
    REVIEW,
    HISTORY,
    HISTORY_COMMIT,
    HISTORY_MESSAGE,
    FILE_HISTORY,
    BLAME,
    BLAME_COMMIT,
    BRANCHES,
    WORKTREES,
];

fn every_line_of_every_box() -> impl Iterator<Item = KeyLine> {
    let boxes = EVERY_BOX
        .into_iter()
        .flat_map(|sections| sections.iter())
        .flat_map(|(_, lines)| lines.iter().copied());
    every_page(None)
        .into_iter()
        .chain([GIT_TABS, CUSTOM_SCOPES])
        .chain(boxes)
}

pub fn is_held(key: &KeyEvent) -> bool {
    !key.modifiers.difference(KeyModifiers::SHIFT).is_empty()
}

fn listed_held_keys() -> Vec<KeyEvent> {
    let mut held: Vec<KeyEvent> = Vec::new();
    let listed = every_line_of_every_box()
        .filter(|line| line.works != Works::Never)
        .flat_map(|line| key_names(line.keys))
        .filter_map(|name| named_key(&name));
    for key in listed.filter(is_held) {
        if !held.contains(&key) {
            held.push(key);
        }
    }
    held
}

pub fn held_keys() -> &'static [KeyEvent] {
    static HELD: std::sync::OnceLock<Vec<KeyEvent>> = std::sync::OnceLock::new();
    HELD.get_or_init(listed_held_keys)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Shown {
    page: View,
    commit_is_open: bool,
    message: bool,
    file_history: bool,
    narrow: bool,
    long_details: bool,
}

impl Shown {
    fn of(app: &App) -> Shown {
        Shown {
            page: app.page(),
            commit_is_open: app.commit_is_open(),
            message: app.message_chosen(),
            file_history: app.file_history.is_some(),
            narrow: app.narrow,
            long_details: app.details_are_long(),
        }
    }
}

const CUSTOM_TAB_WHEN_NARROW: &str = "the file or its details, and back";

fn tab_does(at: Shown) -> Option<&'static str> {
    match at.page {
        View::Files => Some("into the preview, back to the tree"),
        View::Status => Some("into the diff, back to the files"),
        View::Changes => Some("into the file list, back to the diff"),
        View::History if at.message => Some("into the message, back to the files"),
        View::History if at.commit_is_open => Some("into the diff, back to the files"),
        View::History if at.narrow && at.file_history => Some("into the diff, back to the commits"),
        View::History | View::Branches | View::Worktrees if at.narrow => {
            Some("the details, back to the list")
        }
        View::Branches | View::Worktrees if at.long_details => {
            Some("into the details, back to the list")
        }
        View::Custom | View::History | View::Branches | View::Worktrees | View::Blame => None,
    }
}

fn as_said_here(line: KeyLine, at: Shown) -> KeyLine {
    match (at.page, at.narrow, line.keys) {
        (View::Custom, true, "tab") => KeyLine {
            says: CUSTOM_TAB_WHEN_NARROW,
            ..line
        },
        _ => line,
    }
}

const HELP_OR_LEAVE: [KeyLine; 2] = [
    both("?   q   esc", "this list, close, step back"),
    both("ctrl c", "close, even while typing"),
];

fn is_the_key(listed: &KeyEvent, key: &KeyEvent) -> bool {
    let ctrl = |key: &KeyEvent| key.modifiers.contains(KeyModifiers::CONTROL);
    listed.code == key.code && ctrl(listed) == ctrl(key)
}

pub fn helps_or_leaves(key: &KeyEvent) -> bool {
    HELP_OR_LEAVE
        .iter()
        .flat_map(|line| key_names(line.keys))
        .filter_map(|name| named_key(&name))
        .any(|listed| is_the_key(&listed, key))
}

pub fn name_here(app: &App, key: &KeyEvent) -> Option<String> {
    let here = pane(app);
    help_rows(app)
        .into_iter()
        .filter_map(|row| match row {
            HelpRow::Line(line) if line.works_in(here) => Some(line),
            _ => None,
        })
        .flat_map(|line| key_names(line.keys))
        .find(|name| named_key(name).is_some_and(|listed| is_the_key(&listed, key)))
}

fn every_page(tab: Option<&'static str>) -> Vec<KeyLine> {
    let mut lines = HELP_OR_LEAVE.to_vec();
    lines.extend(tab.map(|does| both("tab", does)));
    lines.push(both("p   T", "pin beside the agent, open in a tab"));
    lines
}

fn page_keys(app: &App) -> Sections {
    match app.page() {
        View::Files => FILES,
        View::Custom => CUSTOMISATIONS,
        View::Status => STATUS,
        View::Changes => REVIEW,
        View::History if app.file_history.is_some() => FILE_HISTORY,
        View::History if app.message_chosen() => HISTORY_MESSAGE,
        View::History if app.commit_is_open() => HISTORY_COMMIT,
        View::History => HISTORY,
        View::Branches => BRANCHES,
        View::Worktrees => WORKTREES,
        View::Blame if app.blame.as_ref().is_some_and(|page| page.diff.is_some()) => BLAME_COMMIT,
        View::Blame => BLAME,
    }
}

pub fn pane(app: &App) -> Pane {
    let of = |focus: Focus| match focus {
        Focus::Rail => Pane::List,
        Focus::Body => Pane::Body,
    };
    match app.page() {
        View::Files => of(app.files.focus),
        View::Custom if app.custom.inside => Pane::Body,
        View::Status => of(app.status.focus),
        View::Changes => of(app.changes.focus),
        View::History if app.file_history.is_some() && app.shown_history().show_diff => Pane::Body,
        View::History if app.commit_is_open() => of(app.history.focus),
        View::Branches | View::Worktrees if app.in_the_details() => Pane::Body,
        View::Custom | View::History | View::Branches | View::Worktrees | View::Blame => Pane::List,
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum HelpRow {
    Section(&'static str),
    Line(KeyLine),
    Gap,
}

fn popup_tabs(app: &App) -> Option<KeyLine> {
    match app.view {
        view if view.tabs().len() > 1 => Some(GIT_TABS),
        View::Custom if app.page() != View::Custom => Some(CUSTOM_SCOPES),
        _ => None,
    }
}

fn help_rows(app: &App) -> Vec<HelpRow> {
    let at = Shown::of(app);
    let mut rows = vec![HelpRow::Section("every page")];
    rows.extend(every_page(tab_does(at)).into_iter().map(HelpRow::Line));
    let tabs = popup_tabs(app);
    for (i, (title, lines)) in page_keys(app).iter().enumerate() {
        rows.extend([HelpRow::Gap, HelpRow::Section(title)]);
        if i == 0 {
            rows.extend(tabs.map(HelpRow::Line));
        }
        rows.extend(
            lines
                .iter()
                .map(|line| HelpRow::Line(as_said_here(*line, at))),
        );
    }
    rows
}

pub fn key_names(keys: &str) -> Vec<String> {
    let mut names = Vec::new();
    let mut words = keys.split_whitespace();
    while let Some(word) = words.next() {
        match (word, words.clone().next()) {
            ("ctrl", Some(held)) => {
                names.push(format!("ctrl {held}"));
                words.next();
            }
            _ => names.push(word.to_string()),
        }
    }
    names
}

pub fn named_key(name: &str) -> Option<KeyEvent> {
    let plain = |code| Some(KeyEvent::new(code, KeyModifiers::NONE));
    match name {
        "enter" => plain(KeyCode::Enter),
        "esc" => plain(KeyCode::Esc),
        "tab" => plain(KeyCode::Tab),
        "backspace" => plain(KeyCode::Backspace),
        "space" => plain(KeyCode::Char(' ')),
        "↓" => plain(KeyCode::Down),
        "↑" => plain(KeyCode::Up),
        "←" => plain(KeyCode::Left),
        "→" => plain(KeyCode::Right),
        "PgDn" => plain(KeyCode::PageDown),
        "PgUp" => plain(KeyCode::PageUp),
        "Home" => plain(KeyCode::Home),
        "End" => plain(KeyCode::End),
        _ => match name.strip_prefix("ctrl ") {
            Some(held) => {
                one_char(held).map(|c| KeyEvent::new(KeyCode::Char(c), KeyModifiers::CONTROL))
            }
            None => one_char(name).map(typed),
        },
    }
}

fn one_char(name: &str) -> Option<char> {
    let mut chars = name.chars();
    match (chars.next(), chars.next()) {
        (Some(c), None) if c.is_ascii_graphic() => Some(c),
        _ => None,
    }
}

fn typed(c: char) -> KeyEvent {
    let held = match c.is_ascii_uppercase() {
        true => KeyModifiers::SHIFT,
        false => KeyModifiers::NONE,
    };
    KeyEvent::new(KeyCode::Char(c), held)
}

pub fn keys_here(app: &App) -> Vec<KeyEvent> {
    let here = pane(app);
    let mut keys = Vec::new();
    for row in help_rows(app) {
        let HelpRow::Line(line) = row else {
            continue;
        };
        if !line.works_in(here) {
            continue;
        }
        for key in key_names(line.keys).iter().filter_map(|n| named_key(n)) {
            if !keys.contains(&key) {
                keys.push(key);
            }
        }
    }
    keys
}

const HELP_WIDTH: u16 = 72;
const HELP_KEY_X: u16 = 3;
const HELP_SAYS_X: u16 = 20;
const HELP_RIGHT: u16 = 2;
const BETWEEN_KEY_NAMES: &str = "  ";
const KEYS_TITLE: &str = " keys ";

#[derive(Debug, Clone, PartialEq, Eq)]
enum Drawn {
    Section(&'static str),
    Pair { keys: String, says: String },
    Gap,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Columns {
    keys: usize,
    says: usize,
}

fn columns(rows: &[HelpRow], box_width: u16) -> Columns {
    let text = usize::from(box_width.saturating_sub(HELP_KEY_X + HELP_RIGHT));
    let wide = usize::from(HELP_SAYS_X - HELP_KEY_X);
    let lines: Vec<&KeyLine> = rows
        .iter()
        .filter_map(|row| match row {
            HelpRow::Line(line) => Some(line),
            _ => None,
        })
        .collect();
    let fits_wide = lines
        .iter()
        .all(|line| util::width(line.keys) < wide && util::width(line.says) + wide <= text);
    let keys = match fits_wide {
        true => wide,
        false => {
            let longest = lines.iter().map(|l| util::width(l.keys)).max().unwrap_or(0);
            (longest + 1).min(usize::from(box_width) / 3).max(2)
        }
    };
    Columns {
        keys,
        says: text.saturating_sub(keys).max(1),
    }
}

fn key_rows(keys: &str, width: usize) -> Vec<String> {
    let width = width.max(1);
    if util::width(keys) <= width {
        return vec![keys.to_string()];
    }
    let names: Vec<String> = keys
        .split(BETWEEN_KEY_NAMES)
        .map(str::trim)
        .filter(|group| !group.is_empty())
        .flat_map(|group| match util::width(group) <= width {
            true => vec![group.to_string()],
            false => group
                .split(' ')
                .map(|name| util::truncate(name, width))
                .collect(),
        })
        .collect();
    super::parts::joined_lines(&names, BETWEEN_KEY_NAMES, width)
}

fn drawn_rows(rows: &[HelpRow], columns: Columns) -> Vec<Drawn> {
    let mut drawn = Vec::new();
    for row in rows {
        match row {
            HelpRow::Section(name) => drawn.push(Drawn::Section(name)),
            HelpRow::Gap => drawn.push(Drawn::Gap),
            HelpRow::Line(line) => {
                let keys = key_rows(line.keys, columns.keys - 1);
                let says = super::parts::wrap(line.says, columns.says);
                let tall = keys.len().max(says.len());
                for at in 0..tall {
                    drawn.push(Drawn::Pair {
                        keys: keys.get(at).cloned().unwrap_or_default(),
                        says: says.get(at).cloned().unwrap_or_default(),
                    });
                }
            }
        }
    }
    drawn
}

fn corner_note(buf: &mut Buffer, r: Rect, y: u16, notes: &[&str], beside: u16, st: Style) {
    let fits = notes
        .iter()
        .map(|note| format!(" {note} "))
        .find(|note| util::width(note) as u16 + beside + 6 <= r.width);
    if let Some(note) = fits {
        let w = util::width(&note) as u16;
        put(buf, r.x + r.width - w - 2, y, &note, st, w);
    }
}

pub fn render(buf: &mut Buffer, area: Rect, app: &mut App) {
    let t = app.theme;
    let w = HELP_WIDTH.min(area.width.saturating_sub(4));
    let columns = columns(&help_rows(app), w);
    let rows = drawn_rows(&help_rows(app), columns);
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
    draw_box(buf, r, t.rail, style(t.rule, t.rail));
    put(
        buf,
        x + 2,
        y,
        KEYS_TITLE,
        bold(style(t.text, t.rail)),
        w - 4,
    );
    let says_x = x + HELP_KEY_X + columns.keys as u16;
    for (yy, row) in (y + 1..).zip(rows.iter().skip(top).take(room)) {
        match row {
            Drawn::Section(name) => {
                put(buf, x + 2, yy, name, bold(style(t.accent, t.rail)), w - 4);
            }
            Drawn::Pair { keys, says } => {
                let keys_w = columns.keys.saturating_sub(1) as u16;
                put(buf, x + HELP_KEY_X, yy, keys, style(t.text, t.rail), keys_w);
                let says_w = columns.says as u16;
                put(buf, says_x, yy, says, style(t.muted, t.rail), says_w);
            }
            Drawn::Gap => {}
        }
    }
    let note = style(t.muted, t.rail);
    let title = util::width(KEYS_TITLE) as u16;
    if top > 0 {
        let notes = [MORE_ABOVE, arrow_of(MORE_ABOVE)];
        corner_note(buf, r, y, &notes, title, note);
    }
    if top < last_top {
        let with_keys = format!("{MORE_BELOW} · j k scroll");
        let notes = [with_keys.as_str(), MORE_BELOW, arrow_of(MORE_BELOW)];
        corner_note(buf, r, y + h - 1, &notes, 0, note);
    }
}

fn arrow_of(mark: &str) -> &str {
    mark.split(' ').next().unwrap_or(mark)
}

#[cfg(test)]
mod tests {
    use super::*;

    const EVERY_SECTION_LIST: [Sections; 12] = EVERY_BOX;

    const EVERY_PAGE: [View; 8] = [
        View::Files,
        View::Custom,
        View::Status,
        View::Changes,
        View::History,
        View::Branches,
        View::Worktrees,
        View::Blame,
    ];

    fn every_section() -> Vec<(&'static str, Vec<KeyLine>)> {
        let mut sections = vec![
            ("every page", every_page(Some("into the diff"))),
            ("git tabs", vec![GIT_TABS]),
        ];
        for page in EVERY_SECTION_LIST {
            sections.extend(page.iter().map(|(title, lines)| (*title, lines.to_vec())));
        }
        sections
    }

    fn every_line() -> Vec<KeyLine> {
        every_section()
            .into_iter()
            .flat_map(|(_, lines)| lines)
            .collect()
    }

    #[test]
    fn every_key_and_what_it_does_fit_their_columns_in_a_full_width_box() {
        let key_w = (HELP_SAYS_X - HELP_KEY_X - 1) as usize;
        let says_w = (HELP_WIDTH - HELP_SAYS_X - 2) as usize;
        for line in every_line() {
            assert!(util::width(line.keys) <= key_w, "{line:?}");
            assert!(util::width(line.says) <= says_w, "{line:?}");
        }
    }

    #[test]
    fn every_key_the_box_names_is_a_key_that_can_be_pressed() {
        for line in every_line().into_iter().filter(|l| l.works != Works::Never) {
            let names = key_names(line.keys);
            assert!(!names.is_empty(), "{line:?}");
            for name in names {
                assert!(named_key(&name).is_some(), "{name:?} in {line:?}");
            }
        }
    }

    #[test]
    fn the_box_names_keys_in_words_and_never_by_a_symbol() {
        for line in every_line() {
            for symbol in ["⏎", "⎋", "⌫", "⇥"] {
                assert!(!line.keys.contains(symbol), "{line:?}");
                assert!(!line.says.contains(symbol), "{line:?}");
            }
        }
    }

    #[test]
    fn ctrl_joins_the_key_held_with_it() {
        assert_eq!(key_names("ctrl d  ctrl u"), ["ctrl d", "ctrl u"]);
        assert_eq!(key_names("g Home  G End"), ["g", "Home", "G", "End"]);
        assert_eq!(
            named_key("ctrl d"),
            Some(KeyEvent::new(KeyCode::Char('d'), KeyModifiers::CONTROL))
        );
        assert_eq!(
            named_key("G"),
            Some(KeyEvent::new(KeyCode::Char('G'), KeyModifiers::SHIFT))
        );
        assert_eq!(named_key("enter key"), None);
    }

    #[test]
    fn the_keys_held_with_ctrl_or_alt_are_the_ones_the_boxes_list() {
        let ctrl = |c| KeyEvent::new(KeyCode::Char(c), KeyModifiers::CONTROL);
        assert_eq!(held_keys(), [ctrl('c'), ctrl('d'), ctrl('u')]);
        for line in every_line().into_iter().filter(|l| l.works != Works::Never) {
            for key in key_names(line.keys).iter().filter_map(|n| named_key(n)) {
                assert_eq!(is_held(&key), held_keys().contains(&key), "{line:?}");
            }
        }
    }

    #[test]
    fn tab_is_listed_only_where_it_moves_between_two_panes() {
        for page in EVERY_PAGE {
            for (commit_is_open, file_history, narrow) in every_way_a_page_is_shown() {
                for long_details in [false, true] {
                    let at = Shown {
                        page,
                        commit_is_open,
                        message: false,
                        file_history,
                        narrow,
                        long_details,
                    };
                    let listed = tab_does(at).is_some();
                    let details = matches!(page, View::Branches | View::Worktrees);
                    let moves = matches!(page, View::Files | View::Status | View::Changes)
                        || (page == View::History && commit_is_open)
                        || (narrow && (details || page == View::History))
                        || (long_details && details);
                    assert_eq!(listed, moves, "{at:?}");
                }
            }
        }
    }

    fn every_way_a_page_is_shown() -> Vec<(bool, bool, bool)> {
        let both = [false, true];
        both.iter()
            .flat_map(|&open| both.iter().map(move |&file| (open, file)))
            .flat_map(|(open, file)| both.iter().map(move |&narrow| (open, file, narrow)))
            .collect()
    }

    #[test]
    fn a_narrow_popup_says_what_tab_does_on_customisations() {
        let tab = both("tab", "into the file to read all of it, and back");
        let at = |narrow| Shown {
            page: View::Custom,
            commit_is_open: false,
            message: false,
            file_history: false,
            narrow,
            long_details: false,
        };
        assert_eq!(as_said_here(tab, at(false)), tab);
        assert_eq!(as_said_here(tab, at(true)).says, CUSTOM_TAB_WHEN_NARROW);
        let other = both("/", "find an entry by name");
        assert_eq!(as_said_here(other, at(true)), other);
    }

    #[test]
    fn a_long_lines_section_lists_scrolling_sideways_and_wrapping() {
        for page in EVERY_SECTION_LIST {
            let Some((_, lines)) = page.iter().find(|(title, _)| *title == "long lines") else {
                continue;
            };
            let names: Vec<String> = lines.iter().flat_map(|l| key_names(l.keys)).collect();
            for wanted in ["l", "h", "0", "$", "w"] {
                assert!(names.iter().any(|n| n == wanted), "{wanted} in {lines:?}");
            }
        }
    }

    #[test]
    fn only_pages_with_code_or_a_diff_have_a_long_lines_section() {
        let with = [
            FILES,
            CUSTOMISATIONS,
            STATUS,
            REVIEW,
            HISTORY_COMMIT,
            FILE_HISTORY,
            BLAME,
            BLAME_COMMIT,
        ];
        for page in EVERY_SECTION_LIST {
            let has = page.iter().any(|(title, _)| *title == "long lines");
            let shows_code = with.iter().any(|p| std::ptr::eq(*p, page));
            assert_eq!(has, shows_code, "{:?}", page[0].0);
        }
    }

    fn docs_section<'a>(docs: &'a str, title: &str) -> Option<&'a str> {
        let heading = docs.lines().find(|line| {
            line.strip_prefix("### ")
                .is_some_and(|name| name.eq_ignore_ascii_case(title))
        })?;
        let start = docs.find(heading)? + heading.len();
        let rest = &docs[start..];
        let end = rest.find("\n#").unwrap_or(rest.len());
        Some(&rest[..end])
    }

    #[test]
    fn docs_keys_names_every_key_of_every_section_of_the_box() {
        let docs = std::fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/docs/keys.md"))
            .expect("docs/keys.md");
        let mut missing = Vec::new();
        for (title, lines) in every_section() {
            let Some(section) = docs_section(&docs, title) else {
                missing.push(format!("no section ### {title}"));
                continue;
            };
            for line in lines.iter().filter(|l| l.works != Works::Never) {
                for name in key_names(line.keys) {
                    if !section.contains(&format!("`{name}`")) {
                        missing.push(format!("{title}: `{name}`"));
                    }
                }
            }
        }
        assert!(missing.is_empty(), "docs/keys.md misses {missing:#?}");
    }

    #[test]
    fn the_keys_that_help_or_leave_are_the_ones_every_page_lists_for_it() {
        let plain = |code| KeyEvent::new(code, KeyModifiers::NONE);
        let ctrl = |c| KeyEvent::new(KeyCode::Char(c), KeyModifiers::CONTROL);
        let shifted_question = KeyEvent::new(KeyCode::Char('?'), KeyModifiers::SHIFT);
        for key in [
            plain(KeyCode::Char('?')),
            plain(KeyCode::Char('q')),
            plain(KeyCode::Esc),
            ctrl('c'),
            shifted_question,
        ] {
            assert!(helps_or_leaves(&key), "{key:?}");
        }
        for key in [
            plain(KeyCode::Char('c')),
            plain(KeyCode::Char('x')),
            plain(KeyCode::Char('y')),
            plain(KeyCode::Enter),
            plain(KeyCode::Tab),
            ctrl('q'),
        ] {
            assert!(!helps_or_leaves(&key), "{key:?}");
        }
    }
}

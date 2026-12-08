mod blame;
mod branches;
pub(crate) mod changes;
mod code;
pub(crate) mod commit_page;
mod custom;
mod dialog;
pub(crate) mod diff;
mod files;
pub mod help;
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
use crate::details::Details;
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
    let rail_w = if w < TWO_PANES_FROM || view == View::Blame {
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

pub const TWO_PANES_FROM: u16 = 76;

pub fn page_areas(area: Rect, app: &App) -> Areas {
    if area.width < TWO_PANES_FROM {
        return match pane_alone(app) {
            help::Pane::List => list_alone(area),
            help::Pane::Body => areas_with_rail(area, 0),
        };
    }
    if app.page() == View::History && app.commit_is_open() {
        let rail_w = ((area.width as u32 * 71 / 200) as u16).clamp(40, 64);
        return areas_with_rail(area, rail_w);
    }
    if app.page() == View::Custom {
        return areas_with_rail(area, custom::rail_width(area.width, &app.custom));
    }
    areas(area, app.page())
}

fn pane_alone(app: &App) -> help::Pane {
    let body = !app.shows_a_list() || app.details_shown() || help::pane(app) == help::Pane::Body;
    match body {
        true => help::Pane::Body,
        false => help::Pane::List,
    }
}

fn lists_nothing(app: &App) -> bool {
    match app.page() {
        View::Files => !app.files.loaded || app.no_working_folder().is_some(),
        View::Custom => !app.custom.loaded,
        View::Status => status::notice(app).is_some(),
        View::Changes => changes::notice(app).is_some(),
        View::History => {
            app.not_a_repo()
                || !app.shown_history_loaded()
                || app.shown_history().commits.is_empty()
        }
        View::Branches => branches::notice(app).is_some(),
        View::Worktrees => worktrees::notice(app).is_some(),
        View::Blame => true,
    }
}

fn list_alone(area: Rect) -> Areas {
    let rail_w = area.width.saturating_sub(1);
    let both = areas_with_rail(area, rail_w);
    let text_starts = area.x + LIST_INSET;
    Areas {
        body: Rect::new(text_starts, both.body.y, 0, both.body.height),
        ..both
    }
}

const LIST_INSET: u16 = 1;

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

fn take_last_rows(body: &mut Rect, rows: u16) -> Rect {
    let rows = rows.min(body.height);
    body.height -= rows;
    Rect::new(body.x, body.y + body.height, body.width, rows)
}

const MOST_MESSAGE_ROWS: u16 = 6;

fn message_room(body: Rect) -> usize {
    usize::from(MOST_MESSAGE_ROWS.min(body.height / 2).max(1))
}

pub fn said(buf: &mut Buffer, at: Rect, lead: &str, text: &str, look: Style) -> u16 {
    let rows = parts::said_rows(
        lead,
        text,
        usize::from(at.width),
        usize::from(at.height),
        parts::Keep::First,
    );
    for (k, row) in rows.iter().enumerate() {
        put(buf, at.x, at.y + k as u16, row, look, at.width);
    }
    rows.len() as u16
}

struct BottomRows {
    painted: Rect,
    text: Rect,
}

impl Areas {
    fn bottom_width(&self) -> u16 {
        match self.body.width {
            0 => self.rail.width.saturating_sub(LIST_INSET),
            width => width,
        }
    }

    fn take_bottom_rows(&mut self, rows: u16) -> BottomRows {
        if self.body.width > 0 {
            let taken = take_last_rows(&mut self.body, rows);
            return BottomRows {
                painted: taken,
                text: taken,
            };
        }
        let taken = take_last_rows(&mut self.rail, rows);
        self.body.height = self.rail.height;
        BottomRows {
            painted: Rect::new(
                taken.x,
                taken.y,
                taken.width.saturating_add(1),
                taken.height,
            ),
            text: Rect::new(
                taken.x + LIST_INSET,
                taken.y,
                taken.width.saturating_sub(LIST_INSET),
                taken.height,
            ),
        }
    }
}

const TOO_SMALL: [&str; 2] = ["codeMap: the window is too small", "too small"];

fn too_small(buf: &mut Buffer, area: Rect, t: &Theme) {
    let fits = TOO_SMALL
        .iter()
        .find(|said| util::width(said) <= usize::from(area.width));
    if let Some(said) = fits {
        put(
            buf,
            area.x,
            area.y,
            said,
            style(t.muted, t.body),
            area.width,
        );
    }
}

pub fn render(f: &mut Frame, app: &mut App) {
    let area = f.area();
    let buf = f.buffer_mut();
    render_buf(buf, area, app);
}

pub fn render_buf(buf: &mut Buffer, area: Rect, app: &mut App) {
    let t = app.theme;
    fill(buf, area, t.body);
    app.narrow = area.width < TWO_PANES_FROM;
    if area.width < 20 || area.height < 6 {
        too_small(buf, area, &t);
        return;
    }
    app.open_review_on_the_list_when_narrow();
    let page = app.page();
    let mut a = page_areas(area, app);
    let last_lines = bottom_lines(app, a.bottom_width(), message_room(a.body));
    let last_rows = a.take_bottom_rows(last_lines.len() as u16);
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
    fill(buf, last_rows.painted, t.body);
    let text = last_rows.text;
    for (k, line) in last_lines.iter().enumerate() {
        line.draw(buf, text.x, text.y + k as u16, text.width);
    }
    if app.commit.open {
        dialog::commit_box(buf, area, app);
    }
    if let Some(asked) = &app.confirm {
        dialog::question(buf, area, asked, &t);
    }
    if app.show_help {
        help::render(buf, area, app);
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
    let names = fit_tabs(&tabs, usize::from(r.width.saturating_sub(1)));
    for (name, (_, current)) in names.iter().zip(tabs) {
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
    let avail = (r.x + r.width).saturating_sub(x + 2);
    let title = title(app);
    if title.width() > usize::from(avail) && avail <= FEWEST_TITLE_CELLS {
        return;
    }
    let ctx = Line::new().extend(title.fit(usize::from(avail)));
    let w = ctx.width() as u16;
    ctx.draw(buf, r.x + r.width - w - 1, r.y, w);
}

const FEWEST_TITLE_CELLS: u16 = 8;

const FEWEST_TAB_LETTERS: usize = 2;
const TAB_PADDING: usize = 2;
const BETWEEN_TABS: usize = 1;

fn tabs_width(names: &[String]) -> usize {
    let each = names
        .iter()
        .map(|name| util::width(name) + TAB_PADDING + BETWEEN_TABS)
        .sum::<usize>();
    each.saturating_sub(BETWEEN_TABS)
}

fn fit_tabs(tabs: &[(&str, bool)], room: usize) -> Vec<String> {
    let longest = tabs
        .iter()
        .map(|(name, _)| util::width(name))
        .max()
        .unwrap_or(0);
    let cut_to = |others: usize, selected: usize| -> Vec<String> {
        tabs.iter()
            .map(|(name, current)| match current {
                true => util::truncate(name, selected),
                false => util::truncate(name, others),
            })
            .collect()
    };
    let fewest = FEWEST_TAB_LETTERS.min(longest);
    let others_cut = (fewest..=longest)
        .rev()
        .map(|others| cut_to(others, longest));
    let selected_cut = (fewest..=longest)
        .rev()
        .map(|selected| cut_to(fewest, selected));
    others_cut
        .chain(selected_cut)
        .find(|names| tabs_width(names) <= room)
        .unwrap_or_else(|| cut_to(fewest, fewest))
}

struct Title {
    head: Vec<parts::Span>,
    path: Option<usize>,
    rest: Vec<parts::Span>,
    between: (&'static str, Style),
}

impl Title {
    fn spans(&self, kept: usize) -> Vec<parts::Span> {
        let (between, look) = self.between;
        let mut out = self.head.clone();
        for part in self.rest.iter().take(kept) {
            out.push((between.to_string(), look));
            out.push(part.clone());
        }
        out
    }

    fn width(&self) -> usize {
        parts::spans_width(&self.spans(self.rest.len()))
    }

    fn fit(self, room: usize) -> Vec<parts::Span> {
        for kept in (0..=self.rest.len()).rev() {
            let mut spans = self.spans(kept);
            let used = parts::spans_width(&spans);
            if used <= room {
                return spans;
            }
            let Some(at) = self.path else {
                continue;
            };
            let others = used - util::width(&spans[at].0);
            if let Some(cut) = util::path_end(&spans[at].0, room.saturating_sub(others)) {
                spans[at].0 = cut;
                return spans;
            }
        }
        let mut spans = self.spans(0);
        if let Some(at) = self.path {
            let others = parts::spans_width(&spans) - util::width(&spans[at].0);
            spans[at].0 = util::truncate_left(&spans[at].0, room.saturating_sub(others));
        }
        parts::clip(spans, room)
    }
}

const BETWEEN_TITLE_PARTS: &str = "   ";
const BETWEEN_FACTS: &str = " · ";

fn title(app: &App) -> Title {
    let t = app.theme;
    let muted = style(t.muted, t.body);
    let alone = |said: String, look: Style| Title {
        head: vec![(said, look)],
        path: None,
        rest: Vec::new(),
        between: (BETWEEN_TITLE_PARTS, muted),
    };
    if let Some(line) = blame::summary(app) {
        return alone(line, muted);
    }
    if let Some(line) = history::file_summary(app) {
        return alone(line, muted);
    }
    if app.view == View::History {
        let line = history::header_summary(app).unwrap_or_default();
        let mut facts = line
            .split(BETWEEN_FACTS)
            .map(|fact| (fact.to_string(), muted));
        return Title {
            head: facts.next().into_iter().collect(),
            path: None,
            rest: facts.collect(),
            between: (BETWEEN_FACTS, muted),
        };
    }
    if app.view == View::Custom {
        let folder = app
            .root
            .file_name()
            .map(|n| parts::shown_name(&n.to_string_lossy()))
            .unwrap_or_else(|| app.tilde(&app.root));
        return alone(folder, style(t.text, t.body));
    }
    let mut head = Vec::new();
    let mut path = Some(0);
    match app.agent.as_ref().filter(|agent| agent.pane_id.is_some()) {
        Some(agent) => {
            let (dot, tone) = if agent.is_working() {
                ("● ", t.add)
            } else {
                ("○ ", t.muted)
            };
            head.push((dot.to_string(), style(tone, t.body)));
            let label = agent.label();
            path = label.is_none().then_some(1);
            let named = label.unwrap_or_else(|| app.tilde(&app.root));
            head.push((named, style(t.text, t.body)));
        }
        None => head.push((app.tilde(&app.root), style(t.text, t.body))),
    }
    let mut rest = Vec::new();
    if let Some(repo) = &app.repo {
        let b = repo
            .branch
            .as_deref()
            .map(parts::shown_name)
            .or_else(|| repo.head.as_ref().map(|h| h[..7.min(h.len())].to_string()))
            .unwrap_or_else(|| "no commits".into());
        rest.push((b, style(t.branch, t.body)));
    }
    let turn_shown = !matches!(app.view, View::Status | View::Branches | View::Worktrees);
    if turn_shown && !app.scope_info.header.is_empty() {
        rest.push((app.scope_info.header.clone(), muted));
    }
    Title {
        head,
        path,
        rest,
        between: (BETWEEN_TITLE_PARTS, muted),
    }
}

const CURSOR: &str = "█";
const KEYS_GAP: &str = "   ";
const FEWEST_TYPED: usize = 12;

fn bottom_lines(app: &App, width: u16, room: usize) -> Vec<Line<'static>> {
    let t = app.theme;
    if let Some(input) = &app.input {
        let (prompt, keys) = typed_prompt(app, &input.kind);
        let fitted = fit_typed(prompt, &input.text, keys, width as usize);
        let line = Line::new()
            .push(fitted.prompt, style(t.text2, t.body))
            .push(fitted.text, style(t.text, t.body))
            .push(CURSOR, style(t.text, t.body));
        return vec![match fitted.keys {
            "" => line,
            keys => line.push(format!("{KEYS_GAP}{keys}"), style(t.muted, t.body)),
        }];
    }
    let Some(said) = app
        .message
        .as_ref()
        .filter(|said| !the_body_says(app, said))
    else {
        return Vec::new();
    };
    let text = util::rows_of_a_message(said);
    parts::said_rows("", &text, usize::from(width), room, parts::Keep::First)
        .into_iter()
        .map(|row| Line::new().push(row, style(t.text2, t.body)))
        .collect()
}

fn the_body_says(app: &App, said: &str) -> bool {
    let notice = match app.page() {
        View::Status => status::notice(app),
        View::Branches => branches::notice(app),
        View::Worktrees => worktrees::notice(app),
        _ => None,
    };
    let details_seen = !app.narrow || pane_alone(app) == help::Pane::Body;
    let in_the_details = branches::failed_in_the_details(app).filter(|_| details_seen);
    notice
        .map(|(_, in_the_body, _)| in_the_body)
        .into_iter()
        .chain(in_the_details)
        .any(|in_the_body| util::kept_apart(&in_the_body) == said)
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

fn is_wide(buf: &Buffer, x: u16, y: u16) -> bool {
    util::width(buf[(x, y)].symbol()) > 1
}

pub fn blank_wide_characters_cut_by(buf: &mut Buffer, r: Rect) {
    let r = r.intersection(buf.area);
    if r.width == 0 {
        return;
    }
    let area_end = buf.area.x + buf.area.width;
    let last = r.x + r.width - 1;
    for y in r.y..r.y + r.height {
        if r.x > buf.area.x && is_wide(buf, r.x - 1, y) {
            buf[(r.x - 1, y)].set_symbol(" ");
        }
        if is_wide(buf, last, y) {
            buf[(last, y)].set_symbol(" ");
            if last + 1 < area_end {
                buf[(last + 1, y)].set_symbol(" ");
            }
        }
    }
}

pub fn draw_box(buf: &mut Buffer, r: Rect, bg: Color, border: Style) {
    blank_wide_characters_cut_by(buf, r);
    fill(buf, r, bg);
    frame(buf, r, border);
}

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
            View::Branches | View::Worktrees if self.in_the_details() => Focus::Body,
            View::Branches | View::Worktrees => Focus::Rail,
            View::Blame => Focus::Body,
        }
    }

    pub fn details_pane(&mut self) -> Option<&mut Details> {
        match self.page() {
            View::Branches => Some(&mut self.branches.pane),
            View::Worktrees => Some(&mut self.worktrees.pane),
            _ => None,
        }
    }

    fn details_pane_now(&self) -> Option<Details> {
        match self.page() {
            View::Branches => Some(self.branches.pane),
            View::Worktrees => Some(self.worktrees.pane),
            _ => None,
        }
    }

    pub fn details_are_long(&self) -> bool {
        self.details_pane_now().is_some_and(|pane| pane.overflows)
    }

    pub fn in_the_details(&self) -> bool {
        match self.details_pane_now() {
            Some(_) if self.narrow => self.details_shown(),
            Some(pane) => pane.inside && pane.overflows,
            None => false,
        }
    }

    pub fn details_flag(&mut self) -> Option<&mut bool> {
        match self.page() {
            View::Custom if !self.custom.inside => Some(&mut self.custom.details),
            View::History if self.file_history.is_none() && !self.commit_is_open() => {
                Some(&mut self.history.details)
            }
            View::Branches => Some(&mut self.branches.details),
            View::Worktrees => Some(&mut self.worktrees.details),
            View::Files | View::Custom | View::Status | View::Changes | View::History => None,
            View::Blame => None,
        }
    }

    pub fn details_shown(&self) -> bool {
        let shown = match self.page() {
            View::Custom => !self.custom.inside && self.custom.details,
            View::History => {
                self.file_history.is_none() && !self.commit_is_open() && self.history.details
            }
            View::Branches => self.branches.details,
            View::Worktrees => self.worktrees.details,
            View::Files | View::Status | View::Changes | View::Blame => false,
        };
        self.narrow && shown
    }

    pub fn shows_a_list(&self) -> bool {
        self.page() != View::Blame && !lists_nothing(self)
    }

    pub fn hide_details(&mut self) -> bool {
        if !self.details_shown() {
            return false;
        }
        if let Some(shown) = self.details_flag() {
            *shown = false;
        }
        true
    }

    fn open_review_on_the_list_when_narrow(&mut self) {
        if self.page() != View::Changes || std::mem::replace(&mut self.review_opened, true) {
            return;
        }
        if self.narrow {
            self.changes.focus = Focus::Rail;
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

use std::path::Path;

use ratatui::buffer::Buffer;
use ratatui::layout::Rect;
use ratatui::style::Color;

use super::history::{self, Row as CommitRow};
use super::parts::{self, Span};
use super::worktrees::{change_columns, change_line};
use super::{bold, style, Areas, Line, Rail};
use crate::app::App;
use crate::branches::{Ahead, BranchesState, Pulls};
use crate::gh::{Ci, PullRequest, State};
use crate::git::branch::{short_sha, Branch, Remote, Unique, Upstream};
use crate::git::progress::Doing;
use crate::git::worktree::Change;
use crate::theme::Theme;
use crate::util;

const LABEL: usize = 14;
const MOST_REMOTES: usize = 4;
const MARK: usize = 2;
const GAP: usize = 2;
const AFTER_NAME: usize = 4;
const AGE_WIDTH: usize = 4;
const TRAILING: usize = 1;
const FEWEST_NAME_LETTERS: usize = 8;
const MAIN_BAR_CELLS: usize = 10;
const COMMITS_IN_THE_SIDE: usize = 8;
const FILES_IN_THE_SIDE: usize = 8;
const TITLES_AROUND_THE_LISTS: usize = 3;
const BETWEEN: &str = " · ";

pub fn render(buf: &mut Buffer, a: &Areas, app: &mut App) {
    let t = app.theme;
    let body = a.body;
    if let Some((lead, text, color)) = notice(app) {
        super::said(buf, body, lead, &text, style(color, t.body));
        return;
    }
    app.branches.scroll = list(buf, a.rail, app);
    if body.width == 0 {
        return;
    }
    let lines = match app.branches.selected() {
        Some(branch) => detail(app, branch, body),
        None => vec![Line::new().push(nothing(app), style(t.muted, t.body))],
    };
    for (row, line) in lines.iter().enumerate().take(body.height as usize) {
        line.draw(buf, body.x, body.y + row as u16, body.width);
    }
}

pub(super) fn notice(app: &App) -> Option<(&'static str, String, Color)> {
    let t = app.theme;
    if app.not_a_repo() {
        let text = format!("not a git repository · {}", app.tilde(&app.root));
        return Some(("", text, t.modified));
    }
    if !app.repo_known || !app.branches.loaded {
        return Some(("", "reading branches…".into(), t.muted));
    }
    app.branches
        .error
        .as_ref()
        .map(|e| ("git: ", e.clone(), t.del))
}

fn git_said(said: &str, width: usize, room: usize, t: &Theme) -> Vec<Line<'static>> {
    parts::said_rows("git: ", said, width, room.max(1), parts::Keep::First)
        .into_iter()
        .map(|row| Line::new().push(row, style(t.del, t.body)))
        .collect()
}

fn nothing(app: &App) -> &'static str {
    if app.repo.as_ref().is_some_and(|repo| repo.is_empty()) {
        "no commits yet"
    } else {
        "no local branches"
    }
}

fn track(upstream: &Option<Upstream>, t: &Theme, bg: Color) -> Vec<Span> {
    let Some(upstream) = upstream else {
        return vec![("no upstream".into(), style(t.muted, bg))];
    };
    if upstream.gone {
        return vec![("upstream gone".into(), style(t.modified, bg))];
    }
    if upstream.ahead == 0 && upstream.behind == 0 {
        return vec![("in step".into(), style(t.muted, bg))];
    }
    let mut spans = Vec::new();
    if upstream.ahead > 0 {
        spans.push((format!("↑{}", upstream.ahead), style(t.add, bg)));
    }
    if upstream.ahead > 0 && upstream.behind > 0 {
        spans.push((" ".into(), style(t.muted, bg)));
    }
    if upstream.behind > 0 {
        spans.push((format!("↓{}", upstream.behind), style(t.del, bg)));
    }
    spans
}

fn ci_color(ci: Ci, t: &Theme) -> Color {
    match ci {
        Ci::Passed => t.add,
        Ci::Failed => t.del,
        Ci::Running => t.modified,
    }
}

pub fn pull_fill(pull: &PullRequest, t: &Theme) -> Color {
    match (pull.state, pull.checks.ci()) {
        (State::Merged, _) => t.branch,
        (State::Closed, _) => t.rule,
        (State::Open, Some(ci)) => ci_color(ci, t),
        (State::Open, None) => t.text2,
    }
}

fn pull_chip(pull: &PullRequest, t: &Theme) -> Span {
    let label = match pull.checks.ci() {
        Some(ci) => format!("#{} {}", pull.number, ci.mark()),
        None => format!("#{}", pull.number),
    };
    parts::chip(&label, pull_fill(pull, t), t)
}

fn age(branch: &Branch, now: i64) -> String {
    match branch.time {
        time if time > 0 => util::ago(time, now),
        _ => String::new(),
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Columns {
    name: usize,
    track: usize,
    chip: usize,
    age: usize,
}

#[derive(Debug, Clone, Copy)]
enum Column {
    Track,
    Age,
    Chip,
}

const LEAST_NEEDED_FIRST: [Column; 3] = [Column::Track, Column::Age, Column::Chip];

impl Columns {
    fn beside_the_name(&self) -> usize {
        let shown: usize = [(self.track, AFTER_NAME), (self.chip, GAP), (self.age, GAP)]
            .iter()
            .filter(|(width, _)| *width > 0)
            .map(|(width, gap)| width + gap)
            .sum();
        MARK + shown + TRAILING
    }

    fn without(self, column: Column) -> Columns {
        match column {
            Column::Track => Columns { track: 0, ..self },
            Column::Age => Columns { age: 0, ..self },
            Column::Chip => Columns { chip: 0, ..self },
        }
    }
}

fn columns(widest: Columns, width: usize) -> Columns {
    let fewest = widest.name.min(FEWEST_NAME_LETTERS);
    let mut at = widest;
    for column in LEAST_NEEDED_FIRST {
        if at.beside_the_name() + fewest <= width {
            break;
        }
        at = at.without(column);
    }
    Columns {
        name: widest.name.min(width.saturating_sub(at.beside_the_name())),
        ..at
    }
}

struct Row {
    track: Vec<Span>,
    chip: Option<Span>,
    age: String,
}

fn row_of(state: &BranchesState, branch: &Branch, bg: Color, now: i64, t: &Theme) -> Row {
    Row {
        track: track(&branch.upstream, t, bg),
        chip: state.pull(&branch.name).map(|pull| pull_chip(pull, t)),
        age: age(branch, now),
    }
}

fn widest(state: &BranchesState, rows: &[Row]) -> Columns {
    let most = |of: &dyn Fn(&Row) -> usize| rows.iter().map(of).max().unwrap_or(0);
    Columns {
        name: state
            .local
            .iter()
            .map(|branch| util::width(&parts::shown(&branch.name)))
            .max()
            .unwrap_or(0),
        track: most(&|row| parts::spans_width(&row.track)),
        chip: most(&|row| row.chip.as_ref().map_or(0, |chip| util::width(&chip.0))),
        age: match rows.iter().any(|row| !row.age.is_empty()) {
            true => AGE_WIDTH,
            false => 0,
        },
    }
}

fn under_way_on(app: &App, branch: &Branch) -> Vec<String> {
    let doing = app.status.doing.as_ref();
    let here = match doing.and_then(Doing::rebased_branch) {
        Some(rebased) => rebased == branch.name,
        None => branch.current,
    };
    match here {
        true => parts::under_way_longest_first(doing, app.status.conflicts.len()),
        false => Vec::new(),
    }
}

fn branch_line(
    branch: &Branch,
    row: Row,
    at: &Columns,
    width: usize,
    selected: bool,
    under_way: &[String],
    t: &Theme,
) -> Line<'static> {
    let bg = if selected { t.active_row } else { t.rail };
    let plain = style(t.muted, bg);
    let gap = || (" ".repeat(GAP), plain);
    let name = if selected {
        bold(style(t.text, bg))
    } else {
        style(t.text, bg)
    };
    let mark = if branch.current { "● " } else { "  " };
    let mut left: Vec<Span> = vec![
        (mark.to_string(), style(t.add, bg)),
        (util::pad(&parts::shown(&branch.name), at.name), name),
    ];
    let mut track: Vec<Span> = Vec::new();
    if at.track > 0 {
        track.push((" ".repeat(AFTER_NAME), plain));
        track.extend(parts::fill_to(row.track, at.track, plain));
    }
    let mut right: Vec<Span> = Vec::new();
    if at.chip > 0 {
        right.push(gap());
        let chip: Vec<Span> = row.chip.into_iter().collect();
        right.extend(parts::fill_to(chip, at.chip, plain));
    }
    if at.age > 0 {
        right.push(gap());
        right.push((format!("{:>w$}", row.age, w = at.age), plain));
    }
    right.push((" ".repeat(TRAILING), plain));
    let fixed = parts::spans_width(&left) + parts::spans_width(&right);
    let beside_track = width.saturating_sub(fixed + parts::spans_width(&track) + GAP);
    let in_place_of_track = width.saturating_sub(fixed + AFTER_NAME);
    let warning = style(t.conflict, bg);
    if let Some(said) = parts::longest_that_fits(under_way, beside_track) {
        left.extend(track);
        left.push(gap());
        left.push((said.clone(), warning));
    } else if let Some(said) =
        parts::longest_that_fits(under_way, in_place_of_track).filter(|_| !track.is_empty())
    {
        left.push((" ".repeat(AFTER_NAME), plain));
        left.push((said.clone(), warning));
    } else {
        left.extend(track);
    }
    let between = width.saturating_sub(parts::spans_width(&left) + parts::spans_width(&right));
    Line::new()
        .fill(bg)
        .extend(left)
        .push(" ".repeat(between), plain)
        .extend(right)
}

fn top_showing(chosen: usize, top: usize, height: usize) -> usize {
    if chosen <= top {
        chosen.saturating_sub(1)
    } else if chosen >= top + height {
        chosen + 1 - height
    } else {
        top
    }
}

fn listed(total: usize, have: usize, cap: usize, room: usize) -> (usize, usize) {
    let fits = cap.min(room);
    let shown = match total <= fits {
        true => total,
        false => fits.saturating_sub(1).max(fits.min(1)),
    };
    let shown = shown.min(have);
    match shown < fits {
        true => (shown, total - shown),
        false => (shown, 0),
    }
}

fn remote_lines(remote: &Remote, room: usize, width: usize, t: &Theme) -> Vec<Line<'static>> {
    let look = style(t.muted, t.rail);
    let indent = " ".repeat(MARK);
    let names = &remote.branches;
    let (shown, more) = listed(names.len(), names.len(), usize::MAX, room);
    let room_for_name = width.saturating_sub(MARK);
    let mut lines: Vec<Line> = names
        .iter()
        .take(shown)
        .map(|name| {
            let full = parts::shown(&format!("{}/{name}", remote.name));
            Line::new()
                .push(indent.clone(), look)
                .push(util::truncate(&full, room_for_name), look)
        })
        .collect();
    if more > 0 {
        lines.push(
            Line::new()
                .push(indent, look)
                .push(format!("and {more} more"), look),
        );
    }
    lines
}

fn remote_title(remote: &Remote) -> String {
    format!(
        "{} · {}",
        parts::shown(&remote.name),
        util::plural(remote.branches.len(), "branch", "branches")
    )
}

fn list(buf: &mut Buffer, area: Rect, app: &App) -> usize {
    let state = &app.branches;
    if area.width == 0 || area.height == 0 {
        return state.scroll;
    }
    let t = app.theme;
    let now = util::now_unix();
    let remotes: Vec<&Remote> = state.remotes.iter().take(MOST_REMOTES).collect();
    let below = if remotes.is_empty() {
        0
    } else {
        remotes.len() + 1
    };
    let height = (area.height as usize).saturating_sub(below).max(1);
    let top = top_showing(state.sel + 1, state.scroll.min(state.local.len()), height);
    let width = (area.width as usize).saturating_sub(1);
    let measured: Vec<Row> = state
        .local
        .iter()
        .map(|branch| row_of(state, branch, t.rail, now, &t))
        .collect();
    let at = columns(widest(state, &measured), width);
    let mut rail = Rail::new(buf, area, t);
    if top == 0 {
        rail.section(&format!("local · {}", state.local.len()));
    }
    let first = top.saturating_sub(1);
    let room = height - usize::from(top == 0);
    for (i, branch) in state.local.iter().enumerate().skip(first).take(room) {
        let selected = i == state.sel;
        let bg = if selected { t.active_row } else { t.rail };
        let row = row_of(state, branch, bg, now, &t);
        let under_way = under_way_on(app, branch);
        rail.line(branch_line(
            branch, row, &at, width, selected, &under_way, &t,
        ));
    }
    if !remotes.is_empty() {
        rail.blank();
    }
    for (i, remote) in remotes.iter().enumerate() {
        rail.section(&remote_title(remote));
        let titles_after = remotes.len() - i - 1;
        let room = (rail.room() as usize).saturating_sub(titles_after);
        for line in remote_lines(remote, room, width, &t) {
            rail.line(line);
        }
    }
    top
}

fn labelled(label: &str, t: &Theme) -> Line<'static> {
    let width = LABEL.max(util::width(label) + GAP);
    Line::new().push(util::pad(label, width), style(t.text2, t.body))
}

fn muted(text: impl Into<String>, t: &Theme) -> Line<'static> {
    Line::new().push(text, style(t.muted, t.body))
}

fn fitted_after(
    line: Line<'static>,
    between: &str,
    under_way: &[String],
    width: usize,
    t: &Theme,
) -> Vec<Line<'static>> {
    let warning = style(t.conflict, t.body);
    let room = width.saturating_sub(line.width() + util::width(between));
    if let Some(said) = parts::longest_that_fits(under_way, room) {
        let beside = line
            .push(between.to_string(), style(t.muted, t.body))
            .push(said.clone(), warning);
        return vec![beside];
    }
    match parts::longest_that_fits(under_way, width).or(under_way.last()) {
        Some(said) => vec![line, Line::new().push(said.clone(), warning)],
        None => vec![line],
    }
}

fn heading(
    branch: &Branch,
    under_way: &[String],
    width: usize,
    t: &Theme,
    home: Option<&Path>,
) -> Vec<Line<'static>> {
    let name = Line::new().push(parts::shown(&branch.name), bold(style(t.text, t.body)));
    if branch.current {
        let current = name.push("   current branch", style(t.muted, t.body));
        return fitted_after(current, BETWEEN, under_way, width, t);
    }
    if !under_way.is_empty() {
        return fitted_after(name, "   ", under_way, width, t);
    }
    let Some(path) = &branch.elsewhere else {
        return vec![name];
    };
    let said = "   checked out in ";
    let room = width.saturating_sub(name.width() + util::width(said));
    vec![name.push(said, style(t.modified, t.body)).push(
        util::truncate_left(&parts::shown(&util::tilde(path, home)), room),
        style(t.modified, t.body),
    )]
}

pub fn upstream_words(upstream: &Upstream) -> String {
    let commits = |n: usize| util::plural(n, "commit", "commits");
    let how_far = match (upstream.ahead, upstream.behind) {
        _ if upstream.gone => "gone".to_string(),
        (0, 0) => "in step".to_string(),
        (ahead, 0) => format!("{} ahead", commits(ahead)),
        (0, behind) => format!("{} behind", commits(behind)),
        (ahead, behind) => format!("{} ahead, {behind} behind", commits(ahead)),
    };
    format!("{} · {how_far}", parts::shown(&upstream.name))
}

fn upstream_line(branch: &Branch, t: &Theme) -> Line<'static> {
    let line = labelled("upstream", t);
    match &branch.upstream {
        Some(upstream) => line.push(upstream_words(upstream), style(t.text, t.body)),
        None => line.push("none", style(t.muted, t.body)),
    }
}

pub fn side_cells(n: usize, largest: usize, cells: usize) -> usize {
    if n == 0 || cells == 0 {
        return 0;
    }
    let largest = largest.max(n) as u128;
    let scaled = (2 * n as u128 * cells as u128 + largest) / (2 * largest);
    (scaled as usize).clamp(1, cells)
}

fn against_spans(ahead: usize, behind: usize, room: usize, t: &Theme) -> Vec<Span> {
    let plain = style(t.muted, t.body);
    if ahead == 0 && behind == 0 {
        return vec![("in step".into(), plain)];
    }
    let up = format!("↑{ahead}");
    let down = format!("↓{behind}");
    let words = util::width(&up) + util::width(&down) + 5;
    let cells = MAIN_BAR_CELLS.min(room.saturating_sub(words) / 2);
    let largest = ahead.max(behind);
    let tone = |n: usize, color: Color| if n > 0 { color } else { t.muted };
    let bar = |n: usize, color: Color| -> Vec<Span> {
        match side_cells(n, largest, cells) {
            0 => Vec::new(),
            filled => vec![
                (parts::BAR_CELL.repeat(filled), style(color, t.body)),
                (" ".into(), plain),
            ],
        }
    };
    let mut spans = vec![(up, style(tone(ahead, t.add), t.body)), (" ".into(), plain)];
    spans.extend(bar(ahead, t.add));
    spans.push(("│".into(), style(t.rule, t.body)));
    spans.push((" ".into(), plain));
    spans.extend(bar(behind, t.del));
    spans.push((down, style(tone(behind, t.del), t.body)));
    spans
}

fn against_line(
    state: &BranchesState,
    branch: &Branch,
    width: usize,
    t: &Theme,
) -> Option<Line<'static>> {
    let default = state.default_name()?;
    if state.is_default(branch) {
        return None;
    }
    let label = labelled(&format!("against {}", parts::shown(default)), t);
    let room = width.saturating_sub(label.width());
    match state.ahead.get(&branch.name) {
        None | Some(Ahead::Reading) => Some(label.push("reading…", style(t.muted, t.body))),
        Some(Ahead::Failed(_)) => None,
        Some(Ahead::Known(unique)) => {
            Some(label.extend(against_spans(unique.total, unique.behind, room, t)))
        }
    }
}

fn state_color(state: State, t: &Theme) -> Color {
    match state {
        State::Open => t.add,
        State::Merged => t.branch,
        State::Closed => t.del,
    }
}

pub fn checks_words(pull: &PullRequest) -> String {
    match pull.checks.total() {
        0 => "no checks".into(),
        total => format!(
            "{} of {} passed",
            pull.checks.passed,
            util::plural(total, "check", "checks")
        ),
    }
}

fn pull_lines(state: &BranchesState, branch: &Branch, t: &Theme) -> Vec<Line<'static>> {
    let label = || labelled("pull request", t);
    let pulls = match &state.pulls {
        Pulls::NotAsked | Pulls::Reading => {
            return vec![label().push("reading…", style(t.muted, t.body))]
        }
        Pulls::Unknown(why) => {
            return vec![muted(
                format!("no pull request information · {}", parts::shown(why)),
                t,
            )]
        }
        Pulls::Known(pulls) => pulls,
    };
    let Some(pull) = pulls.get(&branch.name) else {
        return vec![label().push("none", style(t.muted, t.body))];
    };
    let title = label()
        .push(format!("#{} ", pull.number), style(t.text2, t.body))
        .push(parts::shown(&pull.title), style(t.text, t.body));
    let mut facts = labelled("", t)
        .push(pull.state.word(), style(state_color(pull.state, t), t.body))
        .push(
            format!(" · into {} · ", parts::shown(&pull.base)),
            style(t.muted, t.body),
        )
        .push(checks_words(pull), style(t.text2, t.body));
    if let Some(ci) = pull.checks.ci() {
        facts = facts.push(format!(" {}", ci.mark()), style(ci_color(ci, t), t.body));
    }
    vec![title, facts]
}

fn last_commit_line(branch: &Branch, now: i64, t: &Theme) -> Line<'static> {
    let mut facts = vec![short_sha(&branch.tip).to_string()];
    if !branch.author.is_empty() {
        facts.push(parts::shown(&branch.author));
    }
    if branch.time > 0 {
        facts.push(util::ago_in_words(branch.time, now));
    }
    labelled("last commit", t).push(facts.join(BETWEEN), style(t.text, t.body))
}

#[derive(Debug, Clone, Copy)]
struct Space {
    width: usize,
    room: usize,
    now: i64,
}

fn commit_lines(
    unique: &Unique,
    default: &str,
    room: usize,
    space: Space,
    t: &Theme,
) -> Vec<Line<'static>> {
    let title = format!(
        "{} not on {default}",
        util::plural(unique.total, "commit", "commits")
    );
    let mut lines = vec![Line::new().push(title, bold(style(t.text, t.body)))];
    let (shown, more) = listed(
        unique.total,
        unique.commits.len(),
        COMMITS_IN_THE_SIDE,
        room,
    );
    for commit in unique.commits.iter().take(shown) {
        let row = CommitRow {
            graph: history::plain_dot(t, t.body),
            commit,
            note: None,
            selected: false,
        };
        lines.push(history::commit_line(row, space.width, space.now, t, t.body));
    }
    if more > 0 {
        lines.push(muted(format!("and {more} more"), t));
    }
    lines
}

fn file_lines(
    files: &Result<Vec<Change>, String>,
    default: &str,
    room: usize,
    width: usize,
    t: &Theme,
) -> Vec<Line<'static>> {
    let files = match files {
        Ok(files) => files,
        Err(why) => return git_said(why, width, room, t),
    };
    if files.is_empty() {
        return vec![muted(format!("no files differ from {default}"), t)];
    }
    let added = files.iter().map(|f| f.adds).fold(0, usize::saturating_add);
    let removed = files.iter().map(|f| f.dels).fold(0, usize::saturating_add);
    let differ = match files.len() {
        1 => "1 file differs".to_string(),
        many => format!("{many} files differ"),
    };
    let title = Line::new()
        .push(
            format!("{differ} from {default}"),
            bold(style(t.text, t.body)),
        )
        .push("   ", style(t.text, t.body))
        .extend(parts::counts(added, removed, t, t.body));
    let (shown, more) = listed(files.len(), files.len(), FILES_IN_THE_SIDE, room);
    let rows: Vec<&Change> = files.iter().take(shown).collect();
    let at = change_columns(&rows, width);
    let mut lines = vec![title];
    lines.extend(rows.iter().map(|change| change_line(change, &at, t)));
    if more > 0 {
        lines.push(muted(format!("and {more} more"), t));
    }
    lines
}

fn compared_lines(unique: &Unique, default: &str, space: Space, t: &Theme) -> Vec<Line<'static>> {
    if unique.total == 0 {
        return vec![muted(format!("no commits that {default} does not have"), t)];
    }
    let files_wanted = match &unique.files {
        Ok(files) => files.len().clamp(1, FILES_IN_THE_SIDE),
        Err(_) => 1,
    };
    let commits_wanted = unique.total.min(COMMITS_IN_THE_SIDE);
    let lists = space.room.saturating_sub(TITLES_AROUND_THE_LISTS);
    let for_commits = match lists {
        0 => commits_wanted.min(space.room.saturating_sub(1)),
        _ => commits_wanted.min((lists / 2).max(lists.saturating_sub(files_wanted))),
    };
    let mut lines = commit_lines(unique, default, for_commits, space, t);
    lines.push(Line::new());
    lines.extend(file_lines(
        &unique.files,
        default,
        lists.saturating_sub(for_commits),
        space.width,
        t,
    ));
    lines
}

fn ahead_lines(
    state: &BranchesState,
    branch: &Branch,
    space: Space,
    t: &Theme,
) -> Vec<Line<'static>> {
    let Some(default) = state.default_name() else {
        return vec![muted("no default branch to compare with", t)];
    };
    let default = parts::shown(default);
    if state.is_default(branch) {
        return vec![Line::new().push(
            format!("{default} is the default branch"),
            style(t.text, t.body),
        )];
    }
    match state.ahead.get(&branch.name) {
        None | Some(Ahead::Reading) => vec![muted("reading commits…", t)],
        Some(Ahead::Failed(e)) => git_said(e, space.width, space.room, t),
        Some(Ahead::Known(unique)) => compared_lines(unique, &default, space, t),
    }
}

fn detail(app: &App, branch: &Branch, body: Rect) -> Vec<Line<'static>> {
    let t = app.theme;
    let state = &app.branches;
    let width = body.width as usize;
    let now = util::now_unix();
    let under_way = under_way_on(app, branch);
    let mut lines = heading(branch, &under_way, width, &t, app.settings.home.as_deref());
    lines.push(Line::new());
    lines.push(upstream_line(branch, &t));
    lines.extend(against_line(state, branch, width, &t));
    lines.extend(pull_lines(state, branch, &t));
    lines.push(last_commit_line(branch, now, &t));
    lines.push(Line::new());
    let space = Space {
        width,
        room: (body.height as usize).saturating_sub(lines.len()),
        now,
    };
    lines.extend(ahead_lines(state, branch, space, &t));
    lines
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::gh::Checks;
    use crate::git::{Commit, FileStatus};

    fn upstream(ahead: usize, behind: usize) -> Upstream {
        Upstream {
            name: "origin/feat/x".into(),
            ahead,
            behind,
            gone: false,
        }
    }

    fn pull(state: State, passed: usize, failed: usize, running: usize) -> PullRequest {
        PullRequest {
            number: 7,
            title: String::new(),
            state,
            base: "main".into(),
            url: String::new(),
            checks: Checks {
                passed,
                failed,
                running,
            },
        }
    }

    fn text(lines: &[Line]) -> Vec<String> {
        lines
            .iter()
            .map(|l| {
                let joined: String = l.spans.iter().map(|(s, _)| s.as_str()).collect();
                joined.trim_end().to_string()
            })
            .collect()
    }

    #[test]
    fn the_upstream_is_told_in_words() {
        assert_eq!(upstream_words(&upstream(0, 0)), "origin/feat/x · in step");
        assert_eq!(
            upstream_words(&upstream(1, 0)),
            "origin/feat/x · 1 commit ahead"
        );
        assert_eq!(
            upstream_words(&upstream(0, 3)),
            "origin/feat/x · 3 commits behind"
        );
        assert_eq!(
            upstream_words(&upstream(2, 1)),
            "origin/feat/x · 2 commits ahead, 1 behind"
        );
        let gone = Upstream {
            gone: true,
            ..upstream(0, 0)
        };
        assert_eq!(upstream_words(&gone), "origin/feat/x · gone");
    }

    #[test]
    fn checks_are_counted_as_passed_out_of_all() {
        assert_eq!(checks_words(&pull(State::Open, 0, 0, 0)), "no checks");
        assert_eq!(
            checks_words(&pull(State::Open, 3, 1, 2)),
            "3 of 6 checks passed"
        );
    }

    #[test]
    fn a_pull_request_chip_takes_the_colour_of_its_checks_or_of_its_end() {
        let t = Theme::from_config_text("");
        assert_eq!(pull_fill(&pull(State::Open, 3, 0, 0), &t), t.add);
        assert_eq!(pull_fill(&pull(State::Open, 3, 1, 0), &t), t.del);
        assert_eq!(pull_fill(&pull(State::Open, 3, 0, 1), &t), t.modified);
        assert_eq!(pull_fill(&pull(State::Open, 0, 0, 0), &t), t.text2);
        assert_eq!(pull_fill(&pull(State::Merged, 1, 0, 0), &t), t.branch);
        assert_eq!(pull_fill(&pull(State::Closed, 0, 2, 0), &t), t.rule);
        assert_eq!(pull_chip(&pull(State::Open, 1, 1, 0), &t).0, " #7 ✗ ");
        assert_eq!(pull_chip(&pull(State::Open, 0, 0, 0), &t).0, " #7 ");
    }

    #[test]
    fn the_list_scrolls_to_keep_the_selection_and_its_title_in_view() {
        assert_eq!(top_showing(1, 0, 5), 0);
        assert_eq!(top_showing(5, 0, 5), 1, "down past the last row");
        assert_eq!(top_showing(4, 1, 5), 1, "already in view");
        assert_eq!(top_showing(2, 4, 5), 1, "up");
        assert_eq!(top_showing(1, 4, 5), 0, "the first branch brings the title");
    }

    #[test]
    fn a_narrow_row_cuts_the_name_then_drops_the_least_needed_column() {
        let widest = Columns {
            name: 10,
            track: 11,
            chip: 7,
            age: AGE_WIDTH,
        };
        assert_eq!(columns(widest, 55), widest);
        assert_eq!(
            columns(widest, 42),
            Columns { name: 9, ..widest },
            "the name is cut first"
        );
        assert_eq!(
            columns(widest, 33),
            Columns {
                name: 10,
                track: 0,
                ..widest
            }
        );
        assert_eq!(
            columns(widest, 20),
            Columns {
                name: 8,
                track: 0,
                age: 0,
                ..widest
            }
        );
        assert_eq!(
            columns(widest, 6),
            Columns {
                name: 3,
                track: 0,
                chip: 0,
                age: 0
            }
        );
        for width in 0..80 {
            let at = columns(widest, width);
            assert!(at.name + at.beside_the_name() <= width.max(MARK + TRAILING));
        }
    }

    #[test]
    fn ahead_and_behind_share_one_scale_and_any_commit_gets_a_cell() {
        assert_eq!(side_cells(3, 3, 10), 10);
        assert_eq!(side_cells(2, 3, 10), 7);
        assert_eq!(side_cells(1, 1000, 10), 1);
        assert_eq!(side_cells(0, 5, 10), 0);
        assert_eq!(side_cells(5, 5, 0), 0);
        assert_eq!(side_cells(usize::MAX, usize::MAX, 10), 10);
        let t = Theme::from_config_text("");
        let words = |ahead, behind, room| -> String {
            against_spans(ahead, behind, room, &t)
                .iter()
                .map(|(s, _)| s.as_str())
                .collect()
        };
        assert_eq!(words(3, 2, 80), "↑3 ██████████ │ ███████ ↓2");
        assert_eq!(words(0, 2, 80), "↑0 │ ██████████ ↓2");
        assert_eq!(words(0, 0, 80), "in step");
        assert_eq!(words(3, 2, 12), "↑3 █ │ █ ↓2");
        assert_eq!(words(3, 2, 10), "↑3 │ ↓2", "no room for the bars");
    }

    #[test]
    fn a_list_past_its_room_or_its_cap_ends_with_how_many_more() {
        assert_eq!(listed(3, 3, 8, 10), (3, 0));
        assert_eq!(listed(12, 12, 8, 20), (7, 5));
        assert_eq!(listed(12, 12, 8, 4), (3, 9));
        assert_eq!(listed(40, 30, 8, 50), (7, 33));
        assert_eq!(listed(2, 2, 8, 2), (2, 0), "an exact fit");
        assert_eq!(listed(5, 5, usize::MAX, 3), (2, 3));
        assert_eq!(listed(5, 5, 8, 1), (1, 0), "the title already counts them");
        assert_eq!(listed(5, 5, 8, 0), (0, 0));
    }

    fn commit(n: usize) -> Commit {
        Commit {
            sha: format!("{n:07x}{}", "a".repeat(33)),
            author: "Jenish Shobhit".into(),
            time: 1_790_000_000,
            subject: format!("fix: step {n}"),
            ..Commit::default()
        }
    }

    fn change(path: &str, adds: usize, dels: usize) -> Change {
        Change {
            path: path.into(),
            status: FileStatus::Modified,
            adds,
            dels,
            binary: false,
        }
    }

    #[test]
    fn the_commits_and_files_not_on_main_share_the_room_and_count_the_rest() {
        let t = Theme::from_config_text("");
        let space = |room| Space {
            width: 60,
            room,
            now: 1_790_027_160,
        };
        let unique = Unique {
            total: 12,
            behind: 1,
            commits: (0..12).map(commit).collect(),
            files: Ok((0..10).map(|n| change(&format!("f{n}.py"), 1, 0)).collect()),
        };
        let lines = text(&compared_lines(&unique, "main", space(40), &t));
        assert_eq!(lines[0], "12 commits not on main");
        assert!(lines[1].starts_with("● 0000000 fix: step 0"), "{lines:?}");
        assert!(lines[1].ends_with("Jenish       7h"), "{lines:?}");
        assert_eq!(lines[8], "and 5 more");
        assert_eq!(lines[9], "");
        assert_eq!(lines[10], "10 files differ from main   +10");
        assert_eq!(lines[18], "and 3 more");
        assert_eq!(lines.len(), 19);
        let short = text(&compared_lines(&unique, "main", space(9), &t));
        assert_eq!(short.len(), 9, "{short:?}");
        assert_eq!(short[3], "and 10 more");
        assert_eq!(short[8], "and 8 more");
        let merged = Unique::default();
        assert_eq!(
            text(&compared_lines(&merged, "main", space(10), &t)),
            ["no commits that main does not have"]
        );
        let unrelated = Unique {
            files: Err("fatal: main...x: no merge base\n".into()),
            ..unique
        };
        let lines = text(&compared_lines(&unrelated, "main", space(40), &t));
        assert_eq!(lines.last().unwrap(), "git: main...x: no merge base");
    }
}

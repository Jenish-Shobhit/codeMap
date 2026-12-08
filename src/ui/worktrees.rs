use ratatui::buffer::Buffer;
use ratatui::layout::Rect;
use ratatui::style::{Color, Style};

use super::branches::{labelled_rows, upstream_words};
use super::files::status_color;
use super::history::BAR_CELLS;
use super::parts::{self, Span};
use super::{bold, style, Areas, Line, Rail};
use crate::app::App;
use crate::git::branch::short_sha;
use crate::git::conflict::Unmerged;
use crate::git::worktree::{Change, Changes, Checkout, Uncommitted};
use crate::git::FileStatus;
use crate::theme::Theme;
use crate::util;
use crate::worktrees::{shown_path, Agent, Entry, WorktreesState};

const LABEL: usize = 14;
const ROWS_EACH: usize = 2;
const INDENT: &str = "    ";
const GAP: &str = "  ";
const AFTER_AGENTS: &str = "   ";
const BETWEEN_FACTS: &str = " · ";
const FEWEST_CHIP_LETTERS: usize = 10;
const CHIP_PADDING: usize = 2;
const FILES_EACH_GROUP_KEEPS: usize = 8;
const GROUPS_KEEP: usize = 3 * FILES_EACH_GROUP_KEEPS + 5;
const FEWEST_SUBJECT_LETTERS: usize = 4;
const COUNTS_WIDTH: usize = 11;
const FEWEST_NAME_WIDTH: usize = 26;

pub fn render(buf: &mut Buffer, a: &Areas, app: &mut App) {
    let t = app.theme;
    let body = a.body;
    if let Some((lead, text, color)) = notice(app) {
        super::said(buf, body, lead, &text, style(color, t.body));
        return;
    }
    app.worktrees.scroll = list(buf, a.rail, app);
    if body.width == 0 {
        return;
    }
    let lines = match app.worktrees.selected() {
        Some(entry) => detail(app, entry, body),
        None => vec![muted("no worktrees", &t)],
    };
    parts::draw_scrolled(buf, body, &lines, &mut app.worktrees.pane, &t);
}

pub(super) fn notice(app: &App) -> Option<(&'static str, String, Color)> {
    let t = app.theme;
    if app.not_a_repo() {
        let text = format!("not a git repository · {}", app.tilde(&app.root));
        return Some(("", text, t.modified));
    }
    if let Some(text) = app.no_working_folder() {
        return Some(("", text, t.modified));
    }
    if !app.worktrees.loaded {
        return Some(("", "reading worktrees…".into(), t.muted));
    }
    app.worktrees
        .error
        .as_ref()
        .map(|e| (crate::git::lead_for(e), e.clone(), t.del))
}

fn muted(text: impl Into<String>, t: &Theme) -> Line<'static> {
    Line::new().push(text, style(t.muted, t.body))
}

fn labelled(label: &str, t: &Theme) -> Line<'static> {
    Line::new().push(util::pad(label, LABEL), style(t.text2, t.body))
}

fn dot(agent: &Agent, t: &Theme) -> (&'static str, Color) {
    if agent.is_working() {
        ("● ", t.add)
    } else {
        ("○ ", t.muted)
    }
}

fn path_line(
    checkout: &Checkout,
    shown: bool,
    chosen: parts::Chosen,
    width: usize,
    t: &Theme,
    home: Option<&std::path::Path>,
) -> Line<'static> {
    let bg = if chosen.is_selected() {
        t.active_row
    } else {
        t.rail
    };
    let path = chosen.name_look(style(t.text, bg));
    let mark = if shown { "● " } else { "  " };
    let room = width.saturating_sub(util::width(mark));
    Line::new().bg(bg).push(mark, style(t.add, bg)).push(
        util::path_within(&shown_path(&checkout.path, home), room),
        path,
    )
}

pub fn steady_color(name: &str, t: &Theme) -> Color {
    let palette = [t.renamed, t.config, t.modified];
    palette[(util::fnv64(name.as_bytes()) % palette.len() as u64) as usize]
}

pub fn chip_fill(checkout: &Checkout, shown: bool, t: &Theme) -> Color {
    match &checkout.branch {
        None => t.muted,
        Some(_) if shown => t.branch,
        Some(name) => steady_color(name, t),
    }
}

fn branch_chip(checkout: &Checkout, shown: bool, letters: usize, t: &Theme) -> Span {
    let label = util::truncate_middle(&parts::shown(&checkout.head_label()), letters);
    parts::chip(&label, chip_fill(checkout, shown, t), t)
}

fn files_said(uncommitted: &Uncommitted) -> String {
    util::plural(uncommitted.files(), "file", "files")
}

fn counts_spans(uncommitted: &Uncommitted, t: &Theme, bg: Color) -> Vec<Span> {
    let counts = parts::counts(uncommitted.adds(), uncommitted.dels(), t, bg);
    match counts.is_empty() {
        true => counts,
        false => std::iter::once((" ".to_string(), style(t.muted, bg)))
            .chain(counts)
            .collect(),
    }
}

fn state_said(checkout: &Checkout, t: &Theme, bg: Color) -> (Vec<String>, Style) {
    let uncommitted = match &checkout.changes {
        Changes::Missing => return (vec!["folder missing".into()], style(t.modified, bg)),
        Changes::Unreadable(_) => return (vec!["unreadable".into()], style(t.del, bg)),
        Changes::Read(uncommitted) => uncommitted,
    };
    if uncommitted.is_clean() {
        return (vec!["clean".into()], style(t.muted, bg));
    }
    let said =
        parts::under_way_longest_first(uncommitted.doing.as_ref(), uncommitted.conflicts.len());
    (said, style(t.conflict, bg))
}

fn changed(checkout: &Checkout) -> Option<&Uncommitted> {
    match &checkout.changes {
        Changes::Read(uncommitted) if uncommitted.has_changes() => Some(uncommitted),
        _ => None,
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Fact {
    Counts,
    Files,
    Locked,
    Agents,
}

const FIRST_FACTS_TO_GIVE_WAY: [Fact; 4] = [Fact::Counts, Fact::Files, Fact::Locked, Fact::Agents];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Facts {
    counts: bool,
    files: bool,
    locked: bool,
    agents: bool,
}

impl Facts {
    const NONE: Facts = Facts {
        counts: false,
        files: false,
        locked: false,
        agents: false,
    };

    fn without(self, fact: Fact) -> Facts {
        match fact {
            Fact::Counts => Facts {
                counts: false,
                ..self
            },
            Fact::Files => Facts {
                files: false,
                ..self
            },
            Fact::Locked => Facts {
                locked: false,
                ..self
            },
            Fact::Agents => Facts {
                agents: false,
                ..self
            },
        }
    }

    fn giving_way(self) -> Vec<Facts> {
        let fewer = FIRST_FACTS_TO_GIVE_WAY.iter().scan(self, |kept, fact| {
            *kept = kept.without(*fact);
            Some(*kept)
        });
        std::iter::once(self).chain(fewer).collect()
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct Widths {
    label: usize,
    agents: usize,
    said: Vec<usize>,
    files: usize,
    counts: usize,
    locked: usize,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct RowFit {
    facts: Facts,
    said: Option<usize>,
    label: usize,
}

fn facts_width(widths: &Widths, facts: Facts, said: Option<usize>) -> usize {
    let counts = if facts.counts { widths.counts } else { 0 };
    let kept: Vec<usize> = [
        (facts.agents, widths.agents),
        (true, said.map_or(0, |at| widths.said[at])),
        (facts.files, widths.files + counts),
        (facts.locked, widths.locked),
    ]
    .into_iter()
    .filter(|&(on, cells)| on && cells > 0)
    .map(|(_, cells)| cells)
    .collect();
    kept.iter().sum::<usize>() + util::width(BETWEEN_FACTS) * kept.len().saturating_sub(1)
}

fn row_fit(widths: &Widths, width: usize) -> RowFit {
    let all = Facts {
        counts: widths.counts > 0,
        files: widths.files > 0,
        locked: widths.locked > 0,
        agents: widths.agents > 0,
    };
    let ways = all.giving_way();
    let bare = ways.last().copied().unwrap_or(all);
    let around = util::width(INDENT) + CHIP_PADDING + util::width(GAP);
    let forms: Vec<Option<usize>> = match widths.said.len() {
        0 => vec![None],
        forms => (0..forms).map(Some).collect(),
    };
    for said in forms {
        let whole = ways
            .iter()
            .find(|facts| around + widths.label + facts_width(widths, **facts, said) <= width);
        if let Some(facts) = whole {
            return RowFit {
                facts: *facts,
                said,
                label: widths.label,
            };
        }
        let room = width.saturating_sub(around + facts_width(widths, bare, said));
        if room >= widths.label.min(FEWEST_CHIP_LETTERS) {
            return RowFit {
                facts: bare,
                said,
                label: room.min(widths.label),
            };
        }
    }
    RowFit {
        facts: Facts::NONE,
        said: None,
        label: width.saturating_sub(around).min(widths.label),
    }
}

fn agent_spans(state: &WorktreesState, entry: &Entry, t: &Theme, bg: Color) -> Vec<Span> {
    if !state.agents_known {
        return Vec::new();
    }
    if entry.agents.is_empty() {
        return vec![("no agent".into(), style(t.muted, bg))];
    }
    let mut spans = Vec::new();
    for (i, agent) in entry.agents.iter().enumerate() {
        if i > 0 {
            spans.push((GAP.into(), style(t.muted, bg)));
        }
        let (mark, tone) = dot(agent, t);
        spans.push((mark.into(), style(tone, bg)));
        spans.push((parts::shown(&agent.name), style(t.text, bg)));
    }
    spans
}

fn after_agents(entry: &Entry) -> &'static str {
    match entry.agents.is_empty() {
        true => BETWEEN_FACTS,
        false => AFTER_AGENTS,
    }
}

fn detail_line(
    state: &WorktreesState,
    entry: &Entry,
    shown: bool,
    selected: bool,
    width: usize,
    t: &Theme,
) -> Line<'static> {
    let bg = if selected { t.active_row } else { t.rail };
    let checkout = &entry.checkout;
    let plain = style(t.muted, bg);
    let agents = agent_spans(state, entry, t, bg);
    let (said, said_look) = state_said(checkout, t, bg);
    let uncommitted = changed(checkout);
    let files = uncommitted.map(files_said).unwrap_or_default();
    let counts = uncommitted
        .map(|uncommitted| counts_spans(uncommitted, t, bg))
        .unwrap_or_default();
    let locked = if checkout.locked.is_some() {
        "locked"
    } else {
        ""
    };
    let widths = Widths {
        label: util::width(&parts::shown(&checkout.head_label())),
        agents: parts::spans_width(&agents),
        said: said.iter().map(|words| util::width(words)).collect(),
        files: util::width(&files),
        counts: parts::spans_width(&counts),
        locked: util::width(locked),
    };
    let fit = row_fit(&widths, width);
    let mut kept: Vec<(Vec<Span>, &str)> = Vec::new();
    if fit.facts.agents && !agents.is_empty() {
        kept.push((agents, after_agents(entry)));
    }
    if let Some(words) = fit.said.and_then(|at| said.get(at)) {
        kept.push((vec![(words.clone(), said_look)], BETWEEN_FACTS));
    }
    if fit.facts.files && !files.is_empty() {
        let mut spans = vec![(files, plain)];
        if fit.facts.counts {
            spans.extend(counts);
        }
        kept.push((spans, BETWEEN_FACTS));
    }
    if fit.facts.locked && !locked.is_empty() {
        kept.push((vec![(locked.to_string(), plain)], BETWEEN_FACTS));
    }
    let mut facts: Vec<Span> = Vec::new();
    let mut between = "";
    for (spans, after) in kept {
        if !between.is_empty() {
            facts.push((between.to_string(), plain));
        }
        facts.extend(spans);
        between = after;
    }
    Line::new()
        .fill(bg)
        .push(INDENT, plain)
        .extend([branch_chip(checkout, shown, fit.label, t)])
        .push(GAP, plain)
        .extend(facts)
}

fn list(buf: &mut Buffer, area: Rect, app: &App) -> usize {
    let state = &app.worktrees;
    if area.width == 0 || area.height == 0 {
        return state.scroll;
    }
    let t = app.theme;
    let width = (area.width as usize).saturating_sub(1);
    let room = (area.height as usize).saturating_sub(1);
    let window = parts::window(
        state.entries.len(),
        room,
        ROWS_EACH,
        state.sel,
        state.scroll,
    );
    let mut rail = Rail::new(buf, area, t);
    let title = format!("worktrees · {}", state.entries.len());
    rail.line(parts::title_line(&title, window.above, width, &t));
    let home = app.settings.home.as_deref();
    let listed = state.entries.iter().enumerate().skip(window.top);
    for (i, entry) in listed.take(window.shown) {
        let selected = i == state.sel;
        let shown = app.shows(&entry.checkout);
        let chosen = parts::Chosen::of(selected, !app.in_the_details());
        rail.line(path_line(&entry.checkout, shown, chosen, width, &t, home));
        rail.line(detail_line(state, entry, shown, selected, width, &t));
    }
    if window.below {
        rail.line(parts::more_below_line(width, &t, t.rail));
    }
    window.top
}

fn standing(app: &App, checkout: &Checkout, width: usize, t: &Theme) -> Vec<Line<'static>> {
    let (said, look) = if checkout.is_missing() {
        let said = if checkout.locked.is_some() {
            "the folder is missing · locked, so git worktree prune keeps it"
        } else {
            "the folder is missing · git worktree prune forgets it"
        };
        (said, style(t.modified, t.body))
    } else if !app.shows(checkout) {
        (
            "enter shows this worktree in every tab",
            style(t.muted, t.body),
        )
    } else if app.worktrees.entries.len() == 1 {
        (
            "every tab shows this worktree · the repository has no other",
            style(t.branch, t.body),
        )
    } else {
        ("every tab shows this worktree", style(t.branch, t.body))
    };
    parts::in_parts(said, width.max(1))
        .into_iter()
        .map(|row| Line::new().push(row, look))
        .collect()
}

fn branch_lines(checkout: &Checkout, width: usize, t: &Theme) -> Vec<Line<'static>> {
    let (words, look) = match (&checkout.branch, &checkout.head) {
        (Some(branch), Some(_)) => (parts::shown(branch), style(t.branch, t.body)),
        (Some(branch), None) => (
            format!("{} · no commits yet", parts::shown(branch)),
            style(t.branch, t.body),
        ),
        (None, Some(head)) => (
            format!("none · HEAD is detached at {}", short_sha(head)),
            style(t.text, t.body),
        ),
        (None, None) => ("none".to_string(), style(t.muted, t.body)),
    };
    labelled_rows("branch", &words, width, look, t)
}

fn upstream_lines(checkout: &Checkout, width: usize, t: &Theme) -> Vec<Line<'static>> {
    match &checkout.upstream {
        Some(upstream) => labelled_rows(
            "upstream",
            &upstream_words(upstream),
            width,
            style(t.text, t.body),
            t,
        ),
        None => vec![labelled("upstream", t).push("none", style(t.muted, t.body))],
    }
}

fn agent_lines(state: &WorktreesState, entry: &Entry, t: &Theme) -> Vec<Line<'static>> {
    if !state.agents_known {
        return Vec::new();
    }
    if entry.agents.is_empty() {
        return vec![labelled("agents", t).push("none", style(t.muted, t.body))];
    }
    let longest = entry
        .agents
        .iter()
        .map(|agent| util::width(&parts::shown(&agent.name)))
        .max()
        .unwrap_or(0);
    entry
        .agents
        .iter()
        .enumerate()
        .map(|(i, agent)| {
            let (mark, tone) = dot(agent, t);
            let status = agent.status.as_deref().unwrap_or("unknown");
            labelled(if i == 0 { "agents" } else { "" }, t)
                .push(mark, style(tone, t.body))
                .push(
                    util::pad(&parts::shown(&agent.name), longest),
                    style(t.text, t.body),
                )
                .push(
                    format!("  {}", parts::shown(status)),
                    style(t.muted, t.body),
                )
        })
        .collect()
}

fn last_commit_line(
    checkout: &Checkout,
    width: usize,
    now: i64,
    t: &Theme,
) -> Option<Line<'static>> {
    let commit = checkout.last.as_ref()?;
    let text = style(t.text, t.body);
    let mut facts = vec![commit.short().to_string()];
    let age = (commit.time > 0).then(|| util::ago_in_words(commit.time, now));
    let around: usize = facts
        .iter()
        .chain(age.iter())
        .map(|fact| util::width(fact) + util::width(BETWEEN_FACTS))
        .sum();
    let room = width.saturating_sub(LABEL + around);
    if room >= FEWEST_SUBJECT_LETTERS && !commit.subject.is_empty() {
        facts.push(util::truncate(&parts::shown(&commit.subject), room));
    }
    facts.extend(age);
    Some(labelled("last commit", t).push(facts.join(BETWEEN_FACTS), text))
}

fn said_by_git(label: &str, why: &Option<String>, width: usize, t: &Theme) -> Vec<Line<'static>> {
    let Some(why) = why.as_ref() else {
        return Vec::new();
    };
    let said = if why.is_empty() {
        "yes".to_string()
    } else {
        util::plain_line(why)
    };
    labelled_rows(label, &said, width, style(t.modified, t.body), t)
}

pub struct ChangeColumns {
    pub name: usize,
    pub largest: usize,
}

fn has_bar(change: &Change) -> bool {
    change.status != FileStatus::Untracked && !change.binary
}

pub fn change_columns(listed: &[&Change], width: usize) -> ChangeColumns {
    let longest = listed
        .iter()
        .map(|change| util::width(&parts::shown_name(&change.path)))
        .max()
        .unwrap_or(0);
    let largest = listed
        .iter()
        .filter(|change| has_bar(change))
        .map(|change| change.adds.saturating_add(change.dels))
        .max()
        .unwrap_or(0);
    let room = width.saturating_sub(2 + COUNTS_WIDTH + BAR_CELLS + 1);
    ChangeColumns {
        name: (longest + 2).max(FEWEST_NAME_WIDTH).min(room),
        largest,
    }
}

pub fn change_line(change: &Change, columns: &ChangeColumns, t: &Theme) -> Line<'static> {
    let name = util::path_within(
        &parts::shown_name(&change.path),
        columns.name.saturating_sub(1),
    );
    let counts = match change.binary {
        true => vec![("binary".to_string(), style(t.modified, t.body))],
        false => parts::counts(change.adds, change.dels, t, t.body),
    };
    let line = Line::new()
        .push(
            format!("{} ", change.status.letter()),
            style(status_color(t, change.status), t.body),
        )
        .push(util::pad(&name, columns.name), style(t.text, t.body));
    if !has_bar(change) {
        return line.extend(counts);
    }
    line.extend(parts::fill_to(counts, COUNTS_WIDTH, style(t.muted, t.body)))
        .extend(parts::bar(
            change.adds,
            change.dels,
            columns.largest,
            BAR_CELLS,
            t,
            t.body,
        ))
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Group {
    InConflict,
    Staged,
    NotStaged,
}

impl Group {
    fn title(self) -> &'static str {
        match self {
            Group::InConflict => "in conflict",
            Group::Staged => "staged",
            Group::NotStaged => "not staged",
        }
    }

    fn color(self, t: &Theme) -> Color {
        match self {
            Group::InConflict => t.conflict,
            Group::Staged => t.add,
            Group::NotStaged => t.modified,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Row<'a> {
    Title(Group, usize),
    File(&'a Change),
    Conflict(&'a Unmerged),
    Gap,
    More(usize),
}

fn shares_of(sizes: &[usize], room: usize) -> Vec<usize> {
    let mut shares: Vec<usize> = sizes
        .iter()
        .map(|&files| files.min(FILES_EACH_GROUP_KEEPS))
        .collect();
    let mut left = room.saturating_sub(shares.iter().sum());
    for (share, &files) in shares.iter_mut().zip(sizes) {
        let more = (files - *share).min(left);
        *share += more;
        left -= more;
    }
    shares
}

fn change_rows(uncommitted: &Uncommitted, room: usize) -> Vec<Row<'_>> {
    let mut groups: Vec<(Group, Vec<Row>)> = Vec::new();
    if !uncommitted.conflicts.is_empty() {
        let files = uncommitted.conflicts.iter().map(Row::Conflict).collect();
        groups.push((Group::InConflict, files));
    }
    groups.push((
        Group::Staged,
        uncommitted.staged.iter().map(Row::File).collect(),
    ));
    groups.push((
        Group::NotStaged,
        uncommitted.unstaged.iter().map(Row::File).collect(),
    ));
    let titles_and_gaps = 2 * groups.len() - 1;
    let sizes: Vec<usize> = groups.iter().map(|(_, files)| files.len()).collect();
    let shares = shares_of(&sizes, room.saturating_sub(titles_and_gaps));
    let mut rows = Vec::new();
    for (i, ((group, files), share)) in groups.into_iter().zip(shares).enumerate() {
        if i > 0 {
            rows.push(Row::Gap);
        }
        let total = files.len();
        rows.push(Row::Title(group, total));
        let shown = match total <= share {
            true => total,
            false => share.saturating_sub(1).max(1),
        };
        rows.extend(files.into_iter().take(shown));
        if shown < total {
            rows.push(Row::More(total - shown));
        }
    }
    rows
}

fn conflict_name_width(rows: &[Row], columns: &ChangeColumns, width: usize) -> usize {
    let conflicts = rows.iter().filter_map(|row| match row {
        Row::Conflict(entry) => Some(*entry),
        _ => None,
    });
    let (longest, words) = conflicts.fold((0, 0), |(longest, words), entry| {
        let name = util::width(&parts::shown_name(&entry.path));
        (
            longest.max(name),
            words.max(util::width(entry.conflict.words())),
        )
    });
    let room = width.saturating_sub(2 + words);
    (longest + 2).max(columns.name).min(room)
}

fn conflict_line(entry: &Unmerged, name_width: usize, t: &Theme) -> Line<'static> {
    let name = util::path_within(
        &parts::shown_name(&entry.path),
        name_width.saturating_sub(1),
    );
    Line::new()
        .push("U ", style(t.conflict, t.body))
        .push(util::pad(&name, name_width), style(t.text, t.body))
        .push(entry.conflict.words(), style(t.text2, t.body))
}

fn under_way_lines(checkout: &Checkout, width: usize, t: &Theme) -> Vec<Line<'static>> {
    let Changes::Read(uncommitted) = &checkout.changes else {
        return Vec::new();
    };
    let Some(said) = uncommitted.under_way() else {
        return Vec::new();
    };
    parts::in_parts(&parts::shown(&said), width.max(1))
        .into_iter()
        .map(|row| Line::new().push(row, style(t.conflict, t.body)))
        .collect()
}

fn changes_lines(checkout: &Checkout, width: usize, room: usize, t: &Theme) -> Vec<Line<'static>> {
    let uncommitted = match &checkout.changes {
        Changes::Missing => return Vec::new(),
        Changes::Unreadable(why) => {
            let said = format!("{}{}", crate::git::lead_for(why), parts::shown(why));
            return vec![Line::new().push(said, style(t.del, t.body))];
        }
        Changes::Read(uncommitted) => uncommitted,
    };
    if uncommitted.is_clean() {
        return vec![muted("nothing to commit, working tree clean", t)];
    }
    if !uncommitted.has_changes() && uncommitted.conflicts.is_empty() {
        return Vec::new();
    }
    let rows = change_rows(uncommitted, room.max(GROUPS_KEEP));
    let listed: Vec<&Change> = rows
        .iter()
        .filter_map(|row| match row {
            Row::File(change) => Some(*change),
            _ => None,
        })
        .collect();
    let columns = change_columns(&listed, width);
    let conflict_names = conflict_name_width(&rows, &columns, width);
    rows.iter()
        .map(|row| match row {
            Row::Title(group, files) => Line::new().push(
                format!("{} · {files}", group.title()),
                bold(style(group.color(t), t.body)),
            ),
            Row::File(change) => change_line(change, &columns, t),
            Row::Conflict(entry) => conflict_line(entry, conflict_names, t),
            Row::Gap => Line::new(),
            Row::More(files) => muted(format!("and {files} more"), t),
        })
        .collect()
}

fn detail(app: &App, entry: &Entry, body: Rect) -> Vec<Line<'static>> {
    let t = app.theme;
    let checkout = &entry.checkout;
    let width = body.width as usize;
    let path = util::path_within(
        &shown_path(&checkout.path, app.settings.home.as_deref()),
        width,
    );
    let mut lines = vec![Line::new().push(path, bold(style(t.text, t.body)))];
    lines.extend(under_way_lines(checkout, width, &t));
    lines.extend(standing(app, checkout, width, &t));
    lines.push(Line::new());
    lines.extend(branch_lines(checkout, width, &t));
    lines.extend(upstream_lines(checkout, width, &t));
    lines.extend(agent_lines(&app.worktrees, entry, &t));
    lines.extend(last_commit_line(checkout, width, util::now_unix(), &t));
    lines.extend(said_by_git("locked", &checkout.locked, width, &t));
    lines.extend(said_by_git("prunable", &checkout.prunable, width, &t));
    let left = (body.height as usize).saturating_sub(lines.len() + 1);
    let changes = changes_lines(checkout, width, left, &t);
    if !changes.is_empty() {
        lines.push(Line::new());
        lines.extend(changes);
    }
    lines
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::git::Commit;
    use std::path::PathBuf;

    fn change(path: &str) -> Change {
        Change {
            path: path.into(),
            status: FileStatus::Modified,
            adds: 1,
            dels: 0,
            binary: false,
        }
    }

    fn uncommitted(staged: &[&str], unstaged: &[&str]) -> Uncommitted {
        Uncommitted {
            staged: staged.iter().map(|p| change(p)).collect(),
            unstaged: unstaged.iter().map(|p| change(p)).collect(),
            ..Uncommitted::default()
        }
    }

    fn told(rows: &[Row]) -> Vec<String> {
        rows.iter()
            .map(|row| match row {
                Row::Title(group, files) => format!("{} · {files}", group.title()),
                Row::File(change) => change.path.clone(),
                Row::Conflict(entry) => format!("U {}", entry.path),
                Row::Gap => String::new(),
                Row::More(files) => format!("and {files} more"),
            })
            .collect()
    }

    fn words(line: &Line) -> String {
        line.spans.iter().map(|(s, _)| s.as_str()).collect()
    }

    fn checkout(branch: Option<&str>) -> Checkout {
        Checkout {
            path: PathBuf::from("/code/repo"),
            head: Some("580bef7c9a1d2e3f4a5b6c7d8e9f0a1b2c3d4e5f".into()),
            branch: branch.map(str::to_string),
            upstream: None,
            locked: None,
            prunable: None,
            changes: Changes::Read(Uncommitted::default()),
            last: None,
        }
    }

    #[test]
    fn changed_files_are_grouped_as_staged_and_not_staged() {
        let both = uncommitted(&["a.py"], &["b.py", "c.py"]);
        assert_eq!(
            told(&change_rows(&both, 10)),
            ["staged · 1", "a.py", "", "not staged · 2", "b.py", "c.py"]
        );
        assert_eq!(told(&change_rows(&both, 6)).len(), 6, "an exact fit");
        let only_unstaged = uncommitted(&[], &["b.py"]);
        assert_eq!(
            told(&change_rows(&only_unstaged, 10)),
            ["staged · 0", "", "not staged · 1", "b.py"]
        );
    }

    fn named(prefix: &str, count: usize) -> Vec<String> {
        (0..count).map(|n| format!("{prefix}{n}.py")).collect()
    }

    #[test]
    fn each_group_lists_files_before_it_counts_the_rest() {
        let staged = named("s", 3);
        let unstaged = named("u", 20);
        let staged: Vec<&str> = staged.iter().map(String::as_str).collect();
        let unstaged: Vec<&str> = unstaged.iter().map(String::as_str).collect();
        let many = uncommitted(&staged, &unstaged);
        let rows = told(&change_rows(&many, 0));
        assert_eq!(rows[..5], ["staged · 3", "s0.py", "s1.py", "s2.py", ""]);
        assert_eq!(rows[5], "not staged · 20");
        assert_eq!(rows[6..13], unstaged[..7]);
        assert_eq!(rows[13], "and 13 more");
        assert_eq!(rows.len(), 14, "{rows:?}");
        let roomy = told(&change_rows(&many, 18));
        assert_eq!(
            roomy[6..17],
            unstaged[..11],
            "room past what each keeps lists more"
        );
        assert_eq!(roomy[17], "and 9 more");
        let all = told(&change_rows(&many, 100));
        assert_eq!(all.len(), 3 + 20 + 3, "{all:?}");
        assert!(!all.iter().any(|row| row.starts_with("and ")));
        for room in 0..40 {
            let rows = change_rows(&many, room);
            for (i, row) in rows.iter().enumerate() {
                if let Row::More(_) = row {
                    assert!(
                        matches!(rows[i - 1], Row::File(_) | Row::Conflict(_)),
                        "{room}: {:?}",
                        told(&rows)
                    );
                }
            }
        }
    }

    #[test]
    fn the_room_left_goes_to_the_groups_in_order() {
        assert_eq!(shares_of(&[3, 20], 0), [3, 8]);
        assert_eq!(shares_of(&[3, 20], 14), [3, 11]);
        assert_eq!(shares_of(&[12, 20], 20), [12, 8]);
        assert_eq!(shares_of(&[0, 0], 5), [0, 0]);
    }

    fn merging(conflicts: &[&str], staged: &[&str]) -> Uncommitted {
        use crate::git::conflict::Conflict;
        use crate::git::progress::Doing;
        Uncommitted {
            conflicts: conflicts
                .iter()
                .map(|path| Unmerged {
                    path: path.to_string(),
                    conflict: Conflict::BothChanged,
                })
                .collect(),
            doing: Some(Doing::Merging {
                with: vec!["other".into()],
            }),
            ..uncommitted(staged, &[])
        }
    }

    #[test]
    fn files_in_conflict_come_first_in_a_group_of_their_own() {
        let stopped = merging(&["f.txt", "g.txt"], &["h.txt"]);
        assert_eq!(
            told(&change_rows(&stopped, 20)),
            [
                "in conflict · 2",
                "U f.txt",
                "U g.txt",
                "",
                "staged · 1",
                "h.txt",
                "",
                "not staged · 0"
            ]
        );
        assert_eq!(
            told(&change_rows(&stopped, 4)),
            told(&change_rows(&stopped, 20)),
            "a short pane scrolls rather than hide a file"
        );
        assert_eq!(
            told(&change_rows(&merging(&[], &[]), 20)),
            ["staged · 0", "", "not staged · 0"],
            "no empty conflict group"
        );
        assert_eq!(
            told(&change_rows(&merging(&["f.txt"], &[]), 3)),
            [
                "in conflict · 1",
                "U f.txt",
                "",
                "staged · 0",
                "",
                "not staged · 0"
            ],
            "every group is told, so nothing is left to count"
        );
    }

    fn row_text(state: &WorktreesState, entry: &Entry, width: usize, t: &Theme) -> String {
        words(&detail_line(state, entry, false, false, width, t))
            .trim_end()
            .to_string()
    }

    fn rebasing(conflicts: usize) -> Uncommitted {
        use crate::git::conflict::Conflict;
        use crate::git::progress::{Doing, Step};
        Uncommitted {
            conflicts: named("c", conflicts)
                .into_iter()
                .map(|path| Unmerged {
                    path,
                    conflict: Conflict::BothChanged,
                })
                .collect(),
            doing: Some(Doing::Rebasing {
                branch: Some("topic".into()),
                onto: Some("main".into()),
                step: Some(Step { at: 25, of: 50 }),
            }),
            ..uncommitted(&[], &["h.txt"])
        }
    }

    #[test]
    fn a_worktree_row_gives_up_counts_files_lock_agents_and_chip_before_what_is_under_way() {
        let t = Theme::from_config_text("");
        let state = WorktreesState {
            agents_known: true,
            ..WorktreesState::default()
        };
        let entry = Entry {
            checkout: Checkout {
                changes: Changes::Read(rebasing(1)),
                locked: Some(String::new()),
                ..checkout(Some("feature/a-long-branch-name"))
            },
            agents: Vec::new(),
        };
        let row = |width| row_text(&state, &entry, width, &t);
        let wide = row(140);
        assert_eq!(
            wide,
            "     feature/a-long-branch-name   no agent · rebasing topic onto main · 25 of 50 · 1 file in conflict · 1 file +1 · locked"
        );
        let mut seen: Vec<String> = Vec::new();
        for width in (10..140).rev() {
            let shown = row(width);
            assert!(util::width(&shown) <= width.max(16), "{width}: {shown:?}");
            assert!(!shown.ends_with('·'), "{width}: {shown:?}");
            let words = shown.split("   ").last().unwrap_or("").to_string();
            if !seen.contains(&words) {
                seen.push(words);
            }
        }
        let gone_before = |first: &str, then: &str| {
            let last_with = |part: &str| seen.iter().rposition(|row| row.contains(part));
            last_with(first) <= last_with(then)
        };
        assert!(gone_before("+1", "1 file"), "{seen:#?}");
        assert!(gone_before("1 file +1", "locked"), "{seen:#?}");
        assert!(gone_before("locked", "no agent"), "{seen:#?}");
        assert!(
            gone_before(
                "no agent",
                "rebasing topic onto main · 25 of 50 · 1 file in conflict"
            ),
            "{seen:#?}"
        );
        let alone = "rebasing · 1 conflict";
        let room_for_it = util::width(INDENT)
            + CHIP_PADDING
            + FEWEST_CHIP_LETTERS
            + util::width(GAP)
            + util::width(alone);
        for width in room_for_it..140 {
            let shown = row(width);
            assert!(shown.contains("rebasing"), "{width}: {shown:?}");
        }
        for width in 10..140 {
            let shown = row(width);
            assert!(
                !shown.contains("rebasing") || shown.contains(" conflict"),
                "the file in conflict is named whenever the rebase is: {width}: {shown:?}"
            );
        }
        let narrowest_words = util::width(INDENT)
            + CHIP_PADDING
            + FEWEST_CHIP_LETTERS
            + util::width(GAP)
            + util::width("1 conflict");
        for width in narrowest_words..room_for_it {
            let shown = row(width);
            assert!(
                shown.ends_with("1 in conflict") || shown.ends_with("1 conflict"),
                "the file in conflict is the last to go: {width}: {shown:?}"
            );
        }
        let at_33 = row(33);
        assert!(
            at_33.contains(" featur…-name ") && at_33.ends_with("   1 in conflict"),
            "the chip is cut in its middle: {at_33:?}"
        );
    }

    #[test]
    fn a_clean_or_missing_worktree_says_so_before_its_agents() {
        let t = Theme::from_config_text("");
        let state = WorktreesState {
            agents_known: true,
            ..WorktreesState::default()
        };
        let missing = Entry {
            checkout: Checkout {
                changes: Changes::Missing,
                ..checkout(Some("nlb"))
            },
            agents: Vec::new(),
        };
        assert_eq!(
            row_text(&state, &missing, 60, &t),
            "     nlb   no agent · folder missing"
        );
        assert_eq!(
            row_text(&state, &missing, 30, &t),
            "     nlb   folder missing"
        );
        let clean = Entry {
            checkout: checkout(Some("main")),
            agents: Vec::new(),
        };
        assert_eq!(
            row_text(&state, &clean, 60, &t),
            "     main   no agent · clean"
        );
    }

    #[test]
    fn the_details_say_what_is_under_way_in_full_on_rows_of_their_own() {
        let t = Theme::from_config_text("");
        let stopped = Checkout {
            changes: Changes::Read(merging(&["f.txt"], &[])),
            ..checkout(Some("linkedb"))
        };
        let said = |width| -> Vec<String> {
            under_way_lines(&stopped, width, &t)
                .iter()
                .map(words)
                .collect()
        };
        assert_eq!(said(80), ["merging other · 1 file in conflict"]);
        assert_eq!(said(20), ["merging other", "1 file in conflict"]);
        assert_eq!(said(12), ["merging", "other", "1 file in", "conflict"]);
        assert_eq!(
            under_way_lines(&stopped, 80, &t)[0].spans[0].1.fg,
            Some(t.conflict)
        );
        let details: Vec<String> = changes_lines(&stopped, 80, 20, &t)
            .iter()
            .map(|line| words(line).trim_end().to_string())
            .collect();
        assert_eq!(
            details,
            [
                "in conflict · 1",
                "U f.txt                     both changed",
                "",
                "staged · 0",
                "",
                "not staged · 0"
            ]
        );
        let nothing_but_a_merge = Checkout {
            changes: Changes::Read(merging(&[], &[])),
            ..checkout(Some("linkedb"))
        };
        assert!(changes_lines(&nothing_but_a_merge, 80, 20, &t).is_empty());
        assert_eq!(
            under_way_lines(&nothing_but_a_merge, 80, &t)
                .iter()
                .map(words)
                .collect::<Vec<_>>(),
            ["merging other"]
        );
    }

    #[test]
    fn a_changed_file_has_a_bar_and_an_untracked_or_binary_one_does_not() {
        let t = Theme::from_config_text("");
        let edited = Change {
            adds: 4,
            dels: 2,
            ..change("src/app.rs")
        };
        let new = Change {
            status: FileStatus::Untracked,
            adds: 3,
            ..change("notes.md")
        };
        let picture = Change {
            binary: true,
            adds: 0,
            ..change("logo.png")
        };
        let columns = change_columns(&[&edited, &new, &picture], 80);
        assert_eq!((columns.name, columns.largest), (26, 6));
        let bar = parts::BAR_CELL.repeat(BAR_CELLS);
        assert_eq!(
            words(&change_line(&edited, &columns, &t)),
            format!("M {:<26}{:<11}{bar}", "src/app.rs", "+4 −2")
        );
        assert_eq!(
            words(&change_line(&new, &columns, &t)),
            format!("? {:<26}+3", "notes.md")
        );
        assert_eq!(
            words(&change_line(&picture, &columns, &t)),
            format!("M {:<26}binary", "logo.png")
        );
        let narrow = change_columns(&[&edited], 30);
        assert_eq!(narrow.name, 30 - 2 - COUNTS_WIDTH - BAR_CELLS - 1);
    }

    #[test]
    fn a_changed_file_is_cut_at_a_folder_or_in_its_middle_and_never_at_its_start() {
        let t = Theme::from_config_text("");
        let listed = [
            change("a-rather-long-file-name-with-no-folder-CHANGELOG.md"),
            change("docs/guides/deep/inside/a-long-guide-name-for-the-path.md"),
            change("aa.txt"),
            change("docs/日本語のファイル名.md"),
            change("re\u{301}sume\u{301}-de\u{301}taille\u{301}-for-the-list.txt"),
        ];
        let rows: Vec<&Change> = listed.iter().collect();
        for width in 20..120 {
            let columns = change_columns(&rows, width);
            for change in &listed {
                let line = change_line(change, &columns, &t);
                let row = words(&line);
                assert!(util::width(row.trim_end()) <= width, "{row:?} at {width}");
                let name = line.spans[1].0.trim_end();
                let cut_inside = name
                    .strip_prefix('…')
                    .is_some_and(|rest| !rest.is_empty() && !rest.starts_with('/'));
                assert!(!cut_inside, "{name:?} at {width}");
                let ending = util::extension_of(&change.path).unwrap_or_default();
                let room_for_an_ending = columns.name > 12;
                assert!(
                    name.ends_with(&ending) || !room_for_an_ending,
                    "{name:?} at {width}"
                );
            }
        }
        let shown = |change, width| words(&change_line(change, &change_columns(&rows, width), &t));
        assert_eq!(
            shown(&listed[0], 40).trim_end(),
            format!(
                "M a-rather-l…NGELOG.md +1{:9}{}",
                "",
                parts::BAR_CELL.repeat(BAR_CELLS)
            )
        );
        assert_eq!(
            shown(&listed[1], 55).trim_end(),
            format!(
                "M …/a-long-guide-name-for-the-path.md +1{:9}{}",
                "",
                parts::BAR_CELL.repeat(BAR_CELLS)
            )
        );
        assert!(
            shown(&listed[3], 40).starts_with("M docs/日本…イル名.md  +1"),
            "{}",
            shown(&listed[3], 40)
        );
        assert!(
            shown(&listed[4], 40).starts_with("M re\u{301}sume\u{301}-de\u{301}t…-list.txt +1"),
            "{}",
            shown(&listed[4], 40)
        );
    }

    #[test]
    fn the_last_commit_gives_way_to_its_sha_and_age() {
        let t = Theme::from_config_text("");
        let now = 1_790_027_160;
        let mut on_main = checkout(Some("main"));
        assert!(last_commit_line(&on_main, 100, now, &t).is_none());
        on_main.last = Some(Commit {
            sha: "580bef7c9a1d2e3f4a5b6c7d8e9f0a1b2c3d4e5f".into(),
            subject: "docs: bring CLAUDE.md and the help text up to date".into(),
            time: now - 2 * 86_400,
            ..Commit::default()
        });
        let line = |width| words(&last_commit_line(&on_main, width, now, &t).unwrap());
        assert_eq!(
            line(100),
            "last commit   580bef7 · docs: bring CLAUDE.md and the help text up to date · 2 days ago"
        );
        assert_eq!(
            line(50),
            "last commit   580bef7 · docs: bring … · 2 days ago"
        );
        assert_eq!(line(20), "last commit   580bef7 · 2 days ago");
    }

    #[test]
    fn the_shown_worktree_has_the_branch_colour_and_a_detached_one_is_muted() {
        let t = Theme::from_config_text("");
        let on_main = checkout(Some("main"));
        assert_eq!(chip_fill(&on_main, true, &t), t.branch);
        let other = chip_fill(&on_main, false, &t);
        assert_ne!(other, t.branch);
        assert_eq!(other, steady_color("main", &t), "the same every time");
        assert_eq!(chip_fill(&checkout(None), false, &t), t.muted);
        assert_eq!(chip_fill(&checkout(None), true, &t), t.muted);
        for name in ["docs/keys", "feat/graph", "fix/x", "a", ""] {
            let fill = steady_color(name, &t);
            assert!([t.renamed, t.config, t.modified].contains(&fill), "{name}");
        }
    }
}

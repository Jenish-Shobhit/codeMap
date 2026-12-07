use ratatui::buffer::Buffer;
use ratatui::layout::Rect;
use ratatui::style::Color;

use super::branches::upstream_words;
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
    if let Some(text) = app.no_working_folder() {
        return Some(("", text, t.modified));
    }
    if !app.worktrees.loaded {
        return Some(("", "reading worktrees…".into(), t.muted));
    }
    app.worktrees
        .error
        .as_ref()
        .map(|e| ("git: ", e.clone(), t.del))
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

fn first_shown(selected: usize, top: usize, fit: usize) -> usize {
    let fit = fit.max(1);
    if selected < top {
        selected
    } else if selected >= top + fit {
        selected + 1 - fit
    } else {
        top
    }
}

fn path_line(
    checkout: &Checkout,
    shown: bool,
    selected: bool,
    width: usize,
    t: &Theme,
    home: Option<&std::path::Path>,
) -> Line<'static> {
    let bg = if selected { t.active_row } else { t.rail };
    let path = if selected {
        bold(style(t.text, bg))
    } else {
        style(t.text, bg)
    };
    let mark = if shown { "● " } else { "  " };
    let room = width.saturating_sub(util::width(mark));
    Line::new().bg(bg).push(mark, style(t.add, bg)).push(
        util::truncate_left(&shown_path(&checkout.path, home), room),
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
    let label = util::truncate(&parts::shown(&checkout.head_label()), letters);
    parts::chip(&label, chip_fill(checkout, shown, t), t)
}

fn changed_spans(uncommitted: &Uncommitted, t: &Theme, bg: Color) -> Vec<Span> {
    let mut spans = vec![(
        util::plural(uncommitted.files(), "file", "files"),
        style(t.muted, bg),
    )];
    let counts = parts::counts(uncommitted.adds(), uncommitted.dels(), t, bg);
    if !counts.is_empty() {
        spans.push((" ".into(), style(t.muted, bg)));
        spans.extend(counts);
    }
    spans
}

fn under_way_in(uncommitted: &Uncommitted, room: usize) -> Option<String> {
    let said =
        parts::under_way_longest_first(uncommitted.doing.as_ref(), uncommitted.conflicts.len());
    parts::longest_that_fits(&said, room)
        .or(said.last())
        .cloned()
}

fn state_spans(checkout: &Checkout, room: usize, t: &Theme, bg: Color) -> Vec<Span> {
    let uncommitted = match &checkout.changes {
        Changes::Missing => return vec![("folder missing".into(), style(t.modified, bg))],
        Changes::Unreadable(_) => return vec![("unreadable".into(), style(t.del, bg))],
        Changes::Read(uncommitted) => uncommitted,
    };
    if uncommitted.is_clean() {
        return vec![("clean".into(), style(t.muted, bg))];
    }
    let mut spans = Vec::new();
    if let Some(said) = under_way_in(uncommitted, room) {
        spans.push((said, style(t.conflict, bg)));
    }
    if uncommitted.has_changes() {
        if !spans.is_empty() {
            spans.push((BETWEEN_FACTS.into(), style(t.muted, bg)));
        }
        spans.extend(changed_spans(uncommitted, t, bg));
    }
    spans
}

fn agent_spans(state: &WorktreesState, entry: &Entry, t: &Theme, bg: Color) -> Vec<Span> {
    if !state.agents_known {
        return Vec::new();
    }
    if entry.agents.is_empty() {
        return vec![
            ("no agent".into(), style(t.muted, bg)),
            (BETWEEN_FACTS.into(), style(t.muted, bg)),
        ];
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
    spans.push((AFTER_AGENTS.into(), style(t.muted, bg)));
    spans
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
    let letters = (width / 2).max(FEWEST_CHIP_LETTERS);
    let chip = branch_chip(checkout, shown, letters, t);
    let used = util::width(INDENT) + util::width(&chip.0) + util::width(GAP);
    let mut facts = agent_spans(state, entry, t, bg);
    let room = width.saturating_sub(used + parts::spans_width(&facts));
    facts.extend(state_spans(checkout, room, t, bg));
    if checkout.locked.is_some() {
        facts.push((BETWEEN_FACTS.into(), plain));
        facts.push(("locked".into(), plain));
    }
    Line::new()
        .fill(bg)
        .push(INDENT, plain)
        .extend([chip])
        .push(GAP, plain)
        .extend(parts::clip(facts, width.saturating_sub(used)))
}

fn list(buf: &mut Buffer, area: Rect, app: &App) -> usize {
    let state = &app.worktrees;
    if area.width == 0 || area.height == 0 {
        return state.scroll;
    }
    let t = app.theme;
    let fit = (area.height as usize).saturating_sub(1) / ROWS_EACH;
    let top = first_shown(state.sel, state.scroll.min(state.entries.len()), fit);
    let width = (area.width as usize).saturating_sub(1);
    let mut rail = Rail::new(buf, area, t);
    rail.section(&format!("worktrees · {}", state.entries.len()));
    for (i, entry) in state.entries.iter().enumerate().skip(top).take(fit.max(1)) {
        let selected = i == state.sel;
        let shown = app.shows(&entry.checkout);
        let home = app.settings.home.as_deref();
        rail.line(path_line(&entry.checkout, shown, selected, width, &t, home));
        rail.line(detail_line(state, entry, shown, selected, width, &t));
    }
    top
}

fn standing(app: &App, checkout: &Checkout, t: &Theme) -> Line<'static> {
    if checkout.is_missing() {
        let said = if checkout.locked.is_some() {
            "the folder is missing · locked, so git worktree prune keeps it"
        } else {
            "the folder is missing · git worktree prune forgets it"
        };
        return Line::new().push(said, style(t.modified, t.body));
    }
    if !app.shows(checkout) {
        return muted("enter shows this worktree in every tab", t);
    }
    let said = if app.worktrees.entries.len() == 1 {
        "every tab shows this worktree · the repository has no other"
    } else {
        "every tab shows this worktree"
    };
    Line::new().push(said, style(t.branch, t.body))
}

fn branch_line(checkout: &Checkout, t: &Theme) -> Line<'static> {
    let line = labelled("branch", t);
    match (&checkout.branch, &checkout.head) {
        (Some(branch), Some(_)) => line.push(parts::shown(branch), style(t.branch, t.body)),
        (Some(branch), None) => line
            .push(parts::shown(branch), style(t.branch, t.body))
            .push(" · no commits yet", style(t.muted, t.body)),
        (None, Some(head)) => line.push(
            format!("none · HEAD is detached at {}", short_sha(head)),
            style(t.text, t.body),
        ),
        (None, None) => line.push("none", style(t.muted, t.body)),
    }
}

fn upstream_line(checkout: &Checkout, t: &Theme) -> Line<'static> {
    let line = labelled("upstream", t);
    match &checkout.upstream {
        Some(upstream) => line.push(upstream_words(upstream), style(t.text, t.body)),
        None => line.push("none", style(t.muted, t.body)),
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

fn said_by_git(label: &str, why: &Option<String>, t: &Theme) -> Option<Line<'static>> {
    let why = why.as_ref()?;
    let said = if why.is_empty() {
        "yes".to_string()
    } else {
        util::plain_line(why)
    };
    Some(labelled(label, t).push(said, style(t.modified, t.body)))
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
    let name = util::truncate_left(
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

fn is_file(row: &Row) -> bool {
    matches!(row, Row::File(_) | Row::Conflict(_))
}

fn change_rows(uncommitted: &Uncommitted, room: usize) -> Vec<Row<'_>> {
    let mut rows = Vec::new();
    if !uncommitted.conflicts.is_empty() {
        rows.push(Row::Title(Group::InConflict, uncommitted.conflicts.len()));
        rows.extend(uncommitted.conflicts.iter().map(Row::Conflict));
        rows.push(Row::Gap);
    }
    rows.push(Row::Title(Group::Staged, uncommitted.staged.len()));
    rows.extend(uncommitted.staged.iter().map(Row::File));
    rows.push(Row::Gap);
    rows.push(Row::Title(Group::NotStaged, uncommitted.unstaged.len()));
    rows.extend(uncommitted.unstaged.iter().map(Row::File));
    if rows.len() <= room {
        return rows;
    }
    let files = rows.iter().filter(|row| is_file(row)).count();
    rows.truncate(room.saturating_sub(1));
    while rows.last().is_some_and(|row| !is_file(row)) {
        rows.pop();
    }
    let listed = rows.iter().filter(|row| is_file(row)).count();
    if room > 0 && listed < files {
        rows.push(Row::More(files - listed));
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
    let name = util::truncate_left(
        &parts::shown_name(&entry.path),
        name_width.saturating_sub(1),
    );
    Line::new()
        .push("U ", style(t.conflict, t.body))
        .push(util::pad(&name, name_width), style(t.text, t.body))
        .push(entry.conflict.words(), style(t.text2, t.body))
}

fn under_way_lines(uncommitted: &Uncommitted, t: &Theme) -> Vec<Line<'static>> {
    let Some(said) = uncommitted.under_way() else {
        return Vec::new();
    };
    let line = Line::new().push(parts::shown(&said), style(t.conflict, t.body));
    match uncommitted.has_changes() || !uncommitted.conflicts.is_empty() {
        true => vec![line, Line::new()],
        false => vec![line],
    }
}

fn changes_lines(checkout: &Checkout, width: usize, room: usize, t: &Theme) -> Vec<Line<'static>> {
    let uncommitted = match &checkout.changes {
        Changes::Missing => return Vec::new(),
        Changes::Unreadable(why) => {
            let said = format!("git: {}", parts::shown(why));
            return vec![Line::new().push(said, style(t.del, t.body))];
        }
        Changes::Read(uncommitted) => uncommitted,
    };
    if uncommitted.is_clean() {
        return vec![muted("nothing to commit, working tree clean", t)];
    }
    let mut lines = under_way_lines(uncommitted, t);
    if !uncommitted.has_changes() && uncommitted.conflicts.is_empty() {
        return lines;
    }
    let rows = change_rows(uncommitted, room.saturating_sub(lines.len()));
    let listed: Vec<&Change> = rows
        .iter()
        .filter_map(|row| match row {
            Row::File(change) => Some(*change),
            _ => None,
        })
        .collect();
    let columns = change_columns(&listed, width);
    let conflict_names = conflict_name_width(&rows, &columns, width);
    lines.extend(rows.iter().map(|row| match row {
        Row::Title(group, files) => Line::new().push(
            format!("{} · {files}", group.title()),
            bold(style(group.color(t), t.body)),
        ),
        Row::File(change) => change_line(change, &columns, t),
        Row::Conflict(entry) => conflict_line(entry, conflict_names, t),
        Row::Gap => Line::new(),
        Row::More(files) => muted(format!("and {files} more"), t),
    }));
    lines
}

fn detail(app: &App, entry: &Entry, body: Rect) -> Vec<Line<'static>> {
    let t = app.theme;
    let checkout = &entry.checkout;
    let width = body.width as usize;
    let path = util::truncate_left(
        &shown_path(&checkout.path, app.settings.home.as_deref()),
        width,
    );
    let mut lines = vec![
        Line::new().push(path, bold(style(t.text, t.body))),
        standing(app, checkout, &t),
        Line::new(),
        branch_line(checkout, &t),
        upstream_line(checkout, &t),
    ];
    lines.extend(agent_lines(&app.worktrees, entry, &t));
    lines.extend(last_commit_line(checkout, width, util::now_unix(), &t));
    lines.extend(said_by_git("locked", &checkout.locked, &t));
    lines.extend(said_by_git("prunable", &checkout.prunable, &t));
    lines.push(Line::new());
    let room = (body.height as usize).saturating_sub(lines.len());
    lines.extend(changes_lines(checkout, width, room, &t));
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
    fn the_list_scrolls_to_keep_the_selected_worktree_in_view() {
        assert_eq!(first_shown(0, 0, 3), 0);
        assert_eq!(first_shown(2, 0, 3), 0, "already in view");
        assert_eq!(first_shown(3, 0, 3), 1, "down past the last one");
        assert_eq!(first_shown(1, 4, 3), 1, "up");
        assert_eq!(first_shown(5, 4, 0), 5, "a rail with room for none");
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

    #[test]
    fn files_past_the_room_are_counted_not_listed() {
        let many = uncommitted(&["a.py", "b.py"], &["c.py", "d.py", "e.py"]);
        assert_eq!(
            told(&change_rows(&many, 7)),
            [
                "staged · 2",
                "a.py",
                "b.py",
                "",
                "not staged · 3",
                "c.py",
                "and 2 more"
            ]
        );
        assert_eq!(
            told(&change_rows(&many, 6)),
            ["staged · 2", "a.py", "b.py", "and 3 more"],
            "a title with no file under it is not left hanging"
        );
        assert_eq!(told(&change_rows(&many, 2)), ["and 5 more"]);
        assert_eq!(told(&change_rows(&many, 1)), ["and 5 more"]);
        assert!(change_rows(&many, 0).is_empty());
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
            ["in conflict · 2", "U f.txt", "U g.txt", "and 1 more"]
        );
        assert_eq!(
            told(&change_rows(&merging(&[], &[]), 20)),
            ["staged · 0", "", "not staged · 0"],
            "no empty conflict group"
        );
        assert_eq!(
            told(&change_rows(&merging(&["f.txt"], &[]), 3)),
            ["in conflict · 1", "U f.txt"],
            "every file is listed, so nothing is left to count"
        );
    }

    #[test]
    fn a_worktree_in_the_middle_of_a_merge_says_so_in_its_row_and_its_details() {
        let t = Theme::from_config_text("");
        let row_in = |uncommitted: Uncommitted, room: usize| {
            let stopped = Checkout {
                changes: Changes::Read(uncommitted),
                ..checkout(Some("linkedb"))
            };
            state_spans(&stopped, room, &t, t.rail)
                .iter()
                .map(|(text, _)| text.as_str())
                .collect::<String>()
        };
        let row = |uncommitted: Uncommitted| row_in(uncommitted, 60);
        assert_eq!(
            row_in(merging(&["f.txt"], &["h.txt"]), 30),
            "merging · 1 file in conflict · 1 file +1",
            "a narrow row says it in fewer words"
        );
        assert_eq!(
            row_in(merging(&["f.txt"], &["h.txt"]), 25),
            "merging · 1 in conflict · 1 file +1",
            "and fewer still"
        );
        assert_eq!(
            row_in(merging(&["f.txt"], &[]), 15),
            "1 in conflict",
            "and keeps the count when there is no room for more"
        );
        assert_eq!(row_in(merging(&[], &[]), 0), "merging");
        assert_eq!(
            row(merging(&["f.txt"], &[])),
            "merging other · 1 file in conflict"
        );
        assert_eq!(
            row(merging(&["f.txt"], &["h.txt"])),
            "merging other · 1 file in conflict · 1 file +1"
        );
        assert_eq!(row(merging(&[], &["f.txt"])), "merging other · 1 file +1");
        assert_eq!(row(merging(&[], &[])), "merging other");
        assert_eq!(row(Uncommitted::default()), "clean");
        let stopped = Checkout {
            changes: Changes::Read(merging(&["f.txt"], &[])),
            ..checkout(Some("linkedb"))
        };
        let details: Vec<String> = changes_lines(&stopped, 80, 20, &t)
            .iter()
            .map(|line| words(line).trim_end().to_string())
            .collect();
        assert_eq!(
            details,
            [
                "merging other · 1 file in conflict",
                "",
                "in conflict · 1",
                "U f.txt                     both changed",
                "",
                "staged · 0",
                "",
                "not staged · 0"
            ]
        );
        let first = &changes_lines(&stopped, 80, 20, &t)[0];
        assert_eq!(first.spans[0].1.fg, Some(t.conflict));
        let nothing_but_a_merge = Checkout {
            changes: Changes::Read(merging(&[], &[])),
            ..checkout(Some("linkedb"))
        };
        let details: Vec<String> = changes_lines(&nothing_but_a_merge, 80, 20, &t)
            .iter()
            .map(words)
            .collect();
        assert_eq!(details, ["merging other"]);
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

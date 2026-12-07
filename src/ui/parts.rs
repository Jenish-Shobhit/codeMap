use std::collections::HashSet;

use ratatui::style::{Color, Style};

use super::{bold, style};
use crate::git::graph::{Label, RefKind};
use crate::theme::Theme;
use crate::util;

pub type Span = (String, Style);

pub const BAR_CELL: &str = "█";

pub fn shown(outside_text: &str) -> String {
    util::plain_line(&util::sanitize_line(outside_text))
}

pub fn shown_name(file_name: &str) -> String {
    util::plain_line(file_name)
}

pub fn chip(name: &str, fill: Color, t: &Theme) -> Span {
    (format!(" {} ", shown(name)), style(t.on_accent, fill))
}

pub fn chip_width(name: &str) -> usize {
    util::width(&shown(name)) + CHIP_PADDING
}

fn ref_look(label: &Label, t: &Theme) -> Style {
    let fill = match label.kind {
        RefKind::Local => t.branch,
        RefKind::Remote => t.rule,
        RefKind::Tag => t.modified,
        RefKind::Other => t.muted,
    };
    let look = style(t.on_accent, fill);
    match label.current {
        true => bold(look),
        false => look,
    }
}

fn ref_chip_showing(label: &Label, text: &str, t: &Theme) -> Span {
    (format!(" {text} "), ref_look(label, t))
}

pub fn ref_chip(label: &Label, t: &Theme) -> Span {
    ref_chip_showing(label, &shown(&label.name), t)
}

fn ref_chip_cut_to(label: &Label, name_cells: usize, t: &Theme) -> Span {
    ref_chip_showing(label, &util::truncate(&shown(&label.name), name_cells), t)
}

const BETWEEN_CHIPS: &str = " ";
const SHORTEST_CUT_NAME: usize = 8;
const CHIP_PADDING: usize = 2;

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Place {
    Head,
    Local,
    Tag,
    Remote,
    Other,
    RemoteOfALocalBeside,
}

fn place(label: &Label, locals_beside: &HashSet<&str>) -> Place {
    match label.kind {
        _ if label.current => Place::Head,
        RefKind::Local => Place::Local,
        RefKind::Tag => Place::Tag,
        RefKind::Remote if repeats_a_local(label, locals_beside) => Place::RemoteOfALocalBeside,
        RefKind::Remote => Place::Remote,
        RefKind::Other => Place::Other,
    }
}

fn repeats_a_local(remote: &Label, locals_beside: &HashSet<&str>) -> bool {
    remote
        .name
        .split_once('/')
        .is_some_and(|(_, branch)| locals_beside.contains(branch))
}

pub fn in_chip_order(labels: &[Label]) -> Vec<Label> {
    let locals: HashSet<&str> = labels
        .iter()
        .filter(|label| label.kind == RefKind::Local)
        .map(|label| label.name.as_str())
        .collect();
    let mut ordered = labels.to_vec();
    ordered.sort_by_key(|label| place(label, &locals));
    ordered
}

fn gap(t: &Theme, bg: Color) -> Span {
    (BETWEEN_CHIPS.to_string(), style(t.muted, bg))
}

fn more_chip(hidden: usize, t: &Theme) -> Span {
    chip(&format!("+{hidden}"), t.muted, t)
}

fn more_chip_width(hidden: usize) -> usize {
    match hidden {
        0 => 0,
        n => util::width(BETWEEN_CHIPS) + chip_width(&format!("+{n}")),
    }
}

fn fitted_chips(labels: &[Label], room: usize, t: &Theme, bg: Color) -> Vec<Span> {
    let ordered = in_chip_order(labels);
    let gap_w = util::width(BETWEEN_CHIPS);
    let whole: usize = ordered.iter().map(|l| gap_w + chip_width(&l.name)).sum();
    let mut out = Vec::new();
    let mut used = 0;
    let mut hidden = ordered.len();
    for (i, label) in ordered.iter().enumerate() {
        let after = ordered.len() - i - 1;
        let kept_for_more = if whole <= room {
            0
        } else {
            more_chip_width(after)
        };
        let left = room.saturating_sub(used + kept_for_more + gap_w);
        let whole_chip = chip_width(&label.name) <= left;
        let chip = match whole_chip {
            true => ref_chip(label, t),
            false if left >= SHORTEST_CUT_NAME + CHIP_PADDING => {
                ref_chip_cut_to(label, left - CHIP_PADDING, t)
            }
            false => break,
        };
        used += gap_w + util::width(&chip.0);
        out.push(gap(t, bg));
        out.push(chip);
        hidden = after;
        if !whole_chip {
            break;
        }
    }
    if hidden > 0 && used + more_chip_width(hidden) <= room {
        out.push(gap(t, bg));
        out.push(more_chip(hidden, t));
    }
    out
}

pub fn subject_beside_chips(
    subject: Vec<Span>,
    labels: &[Label],
    note: Option<Span>,
    room: usize,
    t: &Theme,
    bg: Color,
) -> Vec<Span> {
    let subject_keeps = spans_width(&subject).min(room.div_ceil(2));
    let beside = room - subject_keeps;
    let note = note.map_or_else(Vec::new, |note| clip(vec![note], beside));
    let chips = fitted_chips(labels, beside.saturating_sub(spans_width(&note)), t, bg);
    let subject_room = room.saturating_sub(spans_width(&chips) + spans_width(&note));
    let mut out = clip(subject, subject_room);
    out.extend(chips);
    out.extend(note);
    out
}

struct ChipRows {
    rows: Vec<Vec<Span>>,
    room: usize,
    used: usize,
    width: usize,
    gap: Span,
}

impl ChipRows {
    fn place(&mut self, chip: Span) {
        let gap_w = util::width(BETWEEN_CHIPS);
        let chip_w = util::width(&chip.0);
        let on_a_fresh_full_row = self.used == 0 && self.room >= self.width;
        let needed = chip_w + if self.used > 0 { gap_w } else { 0 };
        if self.used + needed > self.room && !on_a_fresh_full_row {
            self.rows.push(Vec::new());
            self.room = self.width;
            self.used = 0;
        }
        let Some(row) = self.rows.last_mut() else {
            return;
        };
        if self.used > 0 {
            row.push(self.gap.clone());
            self.used += gap_w;
        }
        row.push(chip);
        self.used += chip_w;
    }
}

pub fn chip_rows(
    labels: &[Label],
    first_row: usize,
    width: usize,
    t: &Theme,
    bg: Color,
) -> Vec<Vec<Span>> {
    if labels.is_empty() {
        return Vec::new();
    }
    let mut rows = ChipRows {
        rows: vec![Vec::new()],
        room: first_row,
        used: 0,
        width,
        gap: gap(t, bg),
    };
    for label in in_chip_order(labels) {
        for piece in pieces(&shown(&label.name), width.saturating_sub(CHIP_PADDING)) {
            rows.place(ref_chip_showing(&label, &piece, t));
        }
    }
    rows.rows
}

pub fn commit_kind(subject: &str) -> Option<&str> {
    let end = subject
        .find(|c: char| !c.is_ascii_alphabetic())
        .filter(|&end| end > 0)?;
    let (kind, rest) = subject.split_at(end);
    let after_scope = match rest.strip_prefix('(') {
        Some(scoped) => &scoped[scoped.find(')')? + 1..],
        None => rest,
    };
    let after_bang = after_scope.strip_prefix('!').unwrap_or(after_scope);
    after_bang.starts_with(':').then_some(kind)
}

pub fn kind_color(kind: &str, t: &Theme) -> Color {
    match kind.to_ascii_lowercase().as_str() {
        "feat" => t.add,
        "fix" => t.del,
        "docs" => t.renamed,
        "test" | "tests" => t.document,
        _ => t.muted,
    }
}

pub fn subject_spans(subject: &str, t: &Theme, bg: Color, selected: bool) -> Vec<Span> {
    let subject = shown(subject);
    let rest_look = match selected {
        true => bold(style(t.text, bg)),
        false => style(t.text, bg),
    };
    match commit_kind(&subject) {
        Some(kind) => {
            let look = style(kind_color(kind, t), bg);
            let rest = subject[kind.len()..].to_string();
            vec![(kind.to_string(), look), (rest, rest_look)]
        }
        None => vec![(subject, rest_look)],
    }
}

pub fn short_author(author: &str, width: usize) -> String {
    let name = shown(author);
    let first = name.split_whitespace().next().unwrap_or("");
    let first = first.strip_suffix("[bot]").unwrap_or(first);
    util::truncate(first, width)
}

pub fn bar_cells(added: usize, removed: usize, largest: usize, cells: usize) -> (usize, usize) {
    let changed = added.saturating_add(removed);
    if changed == 0 || cells == 0 {
        return (0, 0);
    }
    let largest = largest.max(changed) as u128;
    let width = ((changed as u128 * cells as u128).div_ceil(largest) as usize).clamp(1, cells);
    let green = match (added, removed) {
        (_, 0) => width,
        (0, _) => 0,
        _ if width == 1 => usize::from(added >= removed),
        _ => {
            let share = (added as u128 * width as u128 + changed as u128 / 2) / changed as u128;
            (share as usize).clamp(1, width - 1)
        }
    };
    (green, width - green)
}

pub fn bar(
    added: usize,
    removed: usize,
    largest: usize,
    cells: usize,
    t: &Theme,
    bg: Color,
) -> Vec<Span> {
    let (green, red) = bar_cells(added, removed, largest, cells);
    [(green, t.add), (red, t.del)]
        .into_iter()
        .filter(|(n, _)| *n > 0)
        .map(|(n, color)| (BAR_CELL.repeat(n), style(color, bg)))
        .collect()
}

pub fn counts(added: usize, removed: usize, t: &Theme, bg: Color) -> Vec<Span> {
    let mut out = Vec::new();
    if added > 0 {
        out.push((format!("+{added}"), style(t.add, bg)));
    }
    if removed > 0 {
        let gap = if out.is_empty() { "" } else { " " };
        out.push((format!("{gap}−{removed}"), style(t.del, bg)));
    }
    out
}

pub fn spans_width(spans: &[Span]) -> usize {
    spans.iter().map(|(s, _)| util::width(s)).sum()
}

pub fn clip(spans: Vec<Span>, width: usize) -> Vec<Span> {
    let mut out = Vec::new();
    let mut left = width;
    for (text, look) in spans {
        if left == 0 {
            break;
        }
        let w = util::width(&text);
        if w <= left {
            left -= w;
            out.push((text, look));
        } else {
            out.push((util::truncate(&text, left), look));
            break;
        }
    }
    out
}

pub fn fill_to(spans: Vec<Span>, width: usize, look: Style) -> Vec<Span> {
    let mut out = clip(spans, width);
    let used = spans_width(&out);
    if used < width {
        out.push((" ".repeat(width - used), look));
    }
    out
}

pub fn wrap(line: &str, width: usize) -> Vec<String> {
    let width = width.max(1);
    let mut out: Vec<String> = Vec::new();
    let mut current = String::new();
    for word in line.split(' ').filter(|w| !w.is_empty()) {
        let needed = util::width(&current) + usize::from(!current.is_empty()) + util::width(word);
        if needed > width && !current.is_empty() {
            out.push(std::mem::take(&mut current));
        }
        if util::width(word) > width {
            for piece in pieces(word, width) {
                if !current.is_empty() {
                    out.push(std::mem::take(&mut current));
                }
                current = piece;
            }
            continue;
        }
        if !current.is_empty() {
            current.push(' ');
        }
        current.push_str(word);
    }
    if !current.is_empty() || out.is_empty() {
        out.push(current);
    }
    out
}

pub fn joined_lines(pieces: &[String], separator: &str, width: usize) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for piece in pieces {
        match out.last_mut() {
            Some(line)
                if util::width(line) + util::width(separator) + util::width(piece) <= width =>
            {
                line.push_str(separator);
                line.push_str(piece);
            }
            _ => out.push(piece.clone()),
        }
    }
    out
}

fn pieces(word: &str, width: usize) -> Vec<String> {
    let mut out = Vec::new();
    let mut piece = String::new();
    for c in word.chars() {
        if !piece.is_empty() && util::width(&piece) + util::char_width(c) > width {
            out.push(std::mem::take(&mut piece));
        }
        piece.push(c);
    }
    if !piece.is_empty() {
        out.push(piece);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_bar_grows_with_the_change_and_splits_added_from_removed() {
        assert_eq!(bar_cells(29, 9, 38, 5), (4, 1));
        assert_eq!(bar_cells(5, 0, 38, 5), (1, 0));
        assert_eq!(bar_cells(0, 7, 7, 5), (0, 5));
        assert_eq!(bar_cells(1, 1, 400, 5), (1, 0));
        assert_eq!(bar_cells(1, 3, 400, 5), (0, 1));
        assert_eq!(bar_cells(0, 0, 10, 5), (0, 0));
        assert_eq!(bar_cells(3, 3, 6, 0), (0, 0));
        assert_eq!(bar_cells(usize::MAX, usize::MAX, usize::MAX, 5), (4, 1));
        for added in 0..30 {
            for removed in 0..30 {
                for largest in 0..60 {
                    let (green, red) = bar_cells(added, removed, largest, 5);
                    assert!(green + red <= 5);
                    assert_eq!(
                        green == 0,
                        added == 0 || (green + red == 1 && removed > added)
                    );
                    assert_eq!(green + red == 0, added + removed == 0);
                }
            }
        }
    }

    #[test]
    fn wrapping_keeps_words_whole_and_splits_only_words_too_long_for_a_line() {
        assert_eq!(
            wrap("docs: bring the help up to date", 12),
            ["docs: bring", "the help up", "to date"]
        );
        assert_eq!(wrap("", 10), [""]);
        assert_eq!(wrap("abcdefghij", 4), ["abcd", "efgh", "ij"]);
        assert_eq!(
            wrap("a 日本語のテキスト", 5),
            ["a", "日本", "語の", "テキ", "スト"]
        );
        for width in 0..12 {
            for line in wrap("one two three 日本語 ⚠️ fix", width) {
                assert!(util::width(&line) <= width.max(2), "{width}: {line:?}");
            }
        }
    }

    #[test]
    fn joined_pieces_break_between_pieces_not_inside_them() {
        let facts: Vec<String> = [
            "580bef7",
            "Jenish Shobhit",
            "4 Dec 2026, 9:38 PM",
            "2 days ago",
        ]
        .map(String::from)
        .to_vec();
        assert_eq!(
            joined_lines(&facts, " · ", 80),
            ["580bef7 · Jenish Shobhit · 4 Dec 2026, 9:38 PM · 2 days ago"]
        );
        assert_eq!(
            joined_lines(&facts, " · ", 40),
            [
                "580bef7 · Jenish Shobhit",
                "4 Dec 2026, 9:38 PM · 2 days ago"
            ]
        );
        assert_eq!(joined_lines(&facts, " · ", 1).len(), 4);
        assert!(joined_lines(&[], " · ", 10).is_empty());
    }

    #[test]
    fn clipping_cuts_the_span_that_does_not_fit_with_an_ellipsis() {
        let look = Style::default();
        let spans = vec![("docs".to_string(), look), (": bring it".to_string(), look)];
        let clipped: Vec<String> = clip(spans.clone(), 8).into_iter().map(|(s, _)| s).collect();
        assert_eq!(clipped, ["docs", ": b…"]);
        assert_eq!(spans_width(&fill_to(spans, 20, look)), 20);
    }

    #[test]
    fn the_kind_of_a_conventional_commit_is_the_word_before_its_colon() {
        assert_eq!(commit_kind("feat(git): add blame (#18)"), Some("feat"));
        assert_eq!(commit_kind("refactor!: remove the Map"), Some("refactor"));
        assert_eq!(commit_kind("fix: harden"), Some("fix"));
        assert_eq!(commit_kind("feat(scope)!: big"), Some("feat"));
        assert_eq!(commit_kind("Merge branch 'docs'"), None);
        assert_eq!(commit_kind("feat(unclosed: x"), None);
        assert_eq!(commit_kind(": nothing"), None);
        assert_eq!(commit_kind("wip"), None);
        assert_eq!(commit_kind("日本(x): y"), None);
    }

    #[test]
    fn an_author_is_shown_by_a_short_first_name() {
        assert_eq!(short_author("Jenish Shobhit", 10), "Jenish");
        assert_eq!(short_author("dependabot[bot]", 10), "dependabot");
        assert_eq!(short_author("Bartholomew-Alexander", 10), "Bartholom…");
        assert_eq!(short_author("", 10), "");
        assert_eq!(short_author("\u{202e}evil name", 10), "·evil");
    }

    #[test]
    fn outside_text_is_shown_without_controls_or_hidden_marks() {
        assert_eq!(shown("a\x1b[31mb\tc\u{202e}d"), "a·[31mb c·d");
    }

    fn label(name: &str, kind: RefKind) -> Label {
        Label {
            name: name.to_string(),
            kind,
            current: false,
        }
    }

    fn head(name: &str) -> Label {
        Label {
            current: true,
            ..label(name, RefKind::Local)
        }
    }

    fn texts(spans: &[Span]) -> String {
        spans.iter().map(|(s, _)| s.as_str()).collect()
    }

    fn agents_on_one_commit() -> Vec<Label> {
        vec![
            label("origin/main", RefKind::Remote),
            label("worktree-agent-a4922c0ffee1", RefKind::Local),
            label("worktree-agent-a0f27beef00a", RefKind::Local),
        ]
    }

    fn subject(text: &str, t: &Theme) -> Vec<Span> {
        subject_spans(text, t, t.rail, false)
    }

    #[test]
    fn chips_put_head_then_branches_then_tags_then_remotes_and_repeated_remotes_last() {
        let labels = [
            label("origin/main", RefKind::Remote),
            label("v0.2.0", RefKind::Tag),
            label("origin/spike", RefKind::Remote),
            label("docs", RefKind::Local),
            head("main"),
            label("stash", RefKind::Other),
            label("origin/docs", RefKind::Remote),
            label("v0.1.0", RefKind::Tag),
        ];
        let names: Vec<String> = in_chip_order(&labels).into_iter().map(|l| l.name).collect();
        assert_eq!(
            names,
            [
                "main",
                "docs",
                "v0.2.0",
                "v0.1.0",
                "origin/spike",
                "stash",
                "origin/main",
                "origin/docs"
            ]
        );
        let lone_remote = [label("origin/main", RefKind::Remote), head("feature")];
        let names: Vec<String> = in_chip_order(&lone_remote)
            .into_iter()
            .map(|l| l.name)
            .collect();
        assert_eq!(names, ["feature", "origin/main"]);
    }

    #[test]
    fn a_long_subject_keeps_half_the_room_and_the_names_left_over_are_counted() {
        let t = Theme::from_config_text("");
        let row = subject_beside_chips(
            subject(
                "fix: harden what codeMap sends to agents, reads and shows (#42)",
                &t,
            ),
            &agents_on_one_commit(),
            None,
            65,
            &t,
            t.rail,
        );
        assert_eq!(
            texts(&row),
            "fix: harden what codeMap sends t…  worktree-agent-a4922c0f…   +2 "
        );
        assert_eq!(spans_width(&row), 65);
        let more = row.last().unwrap();
        assert_eq!(more.0, " +2 ");
        assert_eq!(more.1.bg, Some(t.muted), "the count is a muted chip");
        assert_eq!(more.1.fg, Some(t.on_accent));
    }

    #[test]
    fn a_short_subject_gives_its_spare_room_to_the_names() {
        let t = Theme::from_config_text("");
        let row = subject_beside_chips(
            subject("fix: x", &t),
            &agents_on_one_commit(),
            None,
            65,
            &t,
            t.rail,
        );
        assert_eq!(
            texts(&row),
            "fix: x  worktree-agent-a4922c0ffee1   worktree-agent-a0f27…   +1 "
        );
        let roomy = subject_beside_chips(
            subject("fix: x", &t),
            &agents_on_one_commit(),
            None,
            90,
            &t,
            t.rail,
        );
        assert_eq!(
            texts(&roomy),
            "fix: x  worktree-agent-a4922c0ffee1   worktree-agent-a0f27beef00a   origin/main "
        );
    }

    #[test]
    fn with_no_names_the_subject_takes_the_whole_room() {
        let t = Theme::from_config_text("");
        let long = "docs: bring CLAUDE.md and the help text up to date (#46)";
        let row = subject_beside_chips(subject(long, &t), &[], None, 40, &t, t.rail);
        assert_eq!(texts(&row), util::truncate(long, 40));
        let row = subject_beside_chips(subject(long, &t), &[], None, 80, &t, t.rail);
        assert_eq!(texts(&row), long);
    }

    #[test]
    fn one_very_long_name_is_cut_and_the_subject_keeps_its_half() {
        let t = Theme::from_config_text("");
        let name = "a".repeat(80);
        let row = subject_beside_chips(
            subject("feat: implement pane and tab workflows (#12)", &t),
            &[label(&name, RefKind::Local)],
            None,
            60,
            &t,
            t.rail,
        );
        assert_eq!(
            texts(&row),
            format!("feat: implement pane and tab …  {}… ", "a".repeat(26))
        );
        assert_eq!(spans_width(&row), 60);
    }

    #[test]
    fn a_rename_note_comes_before_the_names_in_the_room_beside_the_subject() {
        let t = Theme::from_config_text("");
        let note = (
            "  renamed from src/old.rs".to_string(),
            style(t.renamed, t.rail),
        );
        let row = subject_beside_chips(
            subject("refactor: move the parser into its own file", &t),
            &agents_on_one_commit(),
            Some(note),
            60,
            &t,
            t.rail,
        );
        assert_eq!(
            texts(&row),
            "refactor: move the parser int…  +3   renamed from src/old.rs"
        );
    }

    #[test]
    fn the_row_fits_any_room_and_the_subject_keeps_its_share() {
        let t = Theme::from_config_text("");
        let mark = Style::default().fg(Color::Indexed(201));
        let many: Vec<Label> = agents_on_one_commit()
            .into_iter()
            .chain([
                head("main"),
                label("v1.0.0-日本語", RefKind::Tag),
                label("origin/👩\u{200d}👡-⚠\u{fe0f}", RefKind::Remote),
            ])
            .collect();
        let label_lists: [&[Label]; 3] = [&[], &many[..1], &many];
        for room in 0..=90 {
            for text in [
                "",
                "fix",
                "feat: 日本語のテキスト and more words",
                "fix: 👩\u{200d}👡 and ⚠\u{fe0f} 👩\u{200d}👡👩\u{200d}👡👩\u{200d}👡 words",
                &"x".repeat(120),
            ] {
                for labels in label_lists {
                    let row = subject_beside_chips(
                        vec![(text.to_string(), mark)],
                        labels,
                        None,
                        room,
                        &t,
                        t.rail,
                    );
                    assert!(spans_width(&row) <= room, "{room} {text:?} {row:?}");
                    let beside_the_subject: usize = row
                        .iter()
                        .filter(|(_, look)| *look != mark)
                        .map(|(s, _)| util::width(s))
                        .sum();
                    let share = util::width(text).min(room.div_ceil(2));
                    assert!(
                        beside_the_subject + share <= room,
                        "{room} {text:?}: {beside_the_subject} + {share} > {room}"
                    );
                    let chips: Vec<&Span> = row
                        .iter()
                        .filter(|(_, look)| look.fg == Some(t.on_accent))
                        .collect();
                    let counted = chips
                        .last()
                        .and_then(|(s, _)| s.trim().strip_prefix('+'))
                        .and_then(|n| n.parse::<usize>().ok());
                    match counted {
                        Some(hidden) => assert_eq!(chips.len() - 1 + hidden, labels.len()),
                        None => assert!(chips.is_empty() || chips.len() == labels.len()),
                    }
                }
            }
        }
    }

    #[test]
    fn the_side_lists_every_name_in_full_over_as_many_rows_as_it_needs() {
        let t = Theme::from_config_text("");
        let labels: Vec<Label> = agents_on_one_commit()
            .into_iter()
            .chain([label("v0.2.0", RefKind::Tag), head("main")])
            .collect();
        let rows = chip_rows(&labels, 40, 40, &t, t.body);
        let shown: Vec<String> = rows.iter().map(|row| texts(row)).collect();
        assert_eq!(
            shown,
            [
                " main   worktree-agent-a4922c0ffee1 ",
                " worktree-agent-a0f27beef00a   v0.2.0 ",
                " origin/main "
            ]
        );
        assert!(chip_rows(&[], 40, 40, &t, t.body).is_empty());
        let beside_a_sha = chip_rows(&labels, 4, 40, &t, t.body);
        assert!(beside_a_sha[0].is_empty(), "no name fits beside the sha");
        assert_eq!(beside_a_sha.len(), 4);
        let short_first = chip_rows(&labels, 8, 40, &t, t.body);
        assert_eq!(texts(&short_first[0]), " main ");
        for width in 0..50 {
            let rows = chip_rows(&labels, width, width, &t, t.body);
            let pieces: String = rows
                .iter()
                .flatten()
                .filter(|(_, look)| look.fg == Some(t.on_accent))
                .map(|(s, _)| &s[1..s.len() - 1])
                .collect();
            let names: String = in_chip_order(&labels)
                .iter()
                .map(|l| l.name.as_str())
                .collect();
            assert_eq!(pieces, names, "{width}");
            if width >= 3 {
                for row in &rows {
                    assert!(spans_width(row) <= width, "{width}: {row:?}");
                }
            }
        }
    }
}

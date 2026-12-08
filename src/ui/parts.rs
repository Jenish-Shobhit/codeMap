use std::collections::HashSet;

use ratatui::buffer::Buffer;
use ratatui::layout::Rect;
use ratatui::style::{Color, Style};

use super::{bold, style, Line};
use crate::details::Details;
use crate::git::graph::{Label, RefKind};
use crate::git::progress::{self, Doing};
use crate::theme::Theme;
use crate::util;

pub type Span = (String, Style);

pub const BAR_CELL: &str = "█";

pub fn shown(outside_text: &str) -> String {
    util::plain_line(&util::sanitize_line(outside_text))
}

pub fn shown_text(file_text: &str) -> String {
    util::plain_line(&util::file_text_line(file_text))
}

pub fn returns_muted(text: &str, look: Style, muted: Style) -> Vec<Span> {
    let mut spans = Vec::new();
    for (k, piece) in text.split(util::CARRIAGE_RETURN).enumerate() {
        if k > 0 {
            spans.push((util::CARRIAGE_RETURN.to_string(), muted));
        }
        if !piece.is_empty() {
            spans.push((piece.to_string(), look));
        }
    }
    spans
}

pub fn shown_name(file_name: &str) -> String {
    util::shown_name(file_name)
}

pub fn under_way_longest_first(doing: Option<&Doing>, in_conflict: usize) -> Vec<String> {
    progress::under_way_longest_first(doing, in_conflict)
        .iter()
        .map(|words| shown(words))
        .collect()
}

pub fn longest_that_fits(said: &[String], room: usize) -> Option<&String> {
    said.iter().find(|words| util::width(words) <= room)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Chosen {
    Not,
    WithTheKeys,
    BesideTheKeys,
}

impl Chosen {
    pub fn of(selected: bool, list_has_the_keys: bool) -> Chosen {
        match (selected, list_has_the_keys) {
            (false, _) => Chosen::Not,
            (true, true) => Chosen::WithTheKeys,
            (true, false) => Chosen::BesideTheKeys,
        }
    }

    pub fn is_selected(self) -> bool {
        self != Chosen::Not
    }

    pub fn name_look(self, look: Style) -> Style {
        match self {
            Chosen::WithTheKeys => bold(look),
            Chosen::Not | Chosen::BesideTheKeys => look,
        }
    }
}

pub const MORE_ABOVE: &str = "↑ more";
pub const MORE_BELOW: &str = "↓ more";
pub const BESIDE_THE_MARK: usize = 2;

pub fn with_mark(left: Vec<Span>, mark: &str, width: usize, t: &Theme, bg: Color) -> Vec<Span> {
    let right = vec![(mark.to_string(), style(t.text2, bg))];
    super::diff::spread(left, right, width, style(t.text, bg))
}

pub fn title_line(title: &str, more_above: bool, width: usize, t: &Theme) -> Line<'static> {
    let look = bold(style(t.text2, t.rail));
    if !more_above {
        return Line::new().push(title.to_string(), look);
    }
    let room = width.saturating_sub(util::width(MORE_ABOVE) + BESIDE_THE_MARK);
    let left = vec![(util::truncate(title, room), look)];
    Line::new().extend(with_mark(left, MORE_ABOVE, width, t, t.rail))
}

pub fn more_below_line(width: usize, t: &Theme, bg: Color) -> Line<'static> {
    Line::new().extend(with_mark(Vec::new(), MORE_BELOW, width, t, bg))
}

pub fn more_above_line(width: usize, t: &Theme, bg: Color) -> Line<'static> {
    Line::new().extend(with_mark(Vec::new(), MORE_ABOVE, width, t, bg))
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Window {
    pub top: usize,
    pub shown: usize,
    pub above: bool,
    pub below: bool,
}

pub fn window(total: usize, room: usize, rows_each: usize, chosen: usize, top: usize) -> Window {
    let rows_each = rows_each.max(1);
    if total.saturating_mul(rows_each) <= room {
        return Window {
            top: 0,
            shown: total,
            above: false,
            below: false,
        };
    }
    let fit_above_the_mark = (room.saturating_sub(1) / rows_each).max(1);
    let fit_to_the_end = (room / rows_each).max(1);
    let chosen = chosen.min(total - 1);
    let top = top
        .min(chosen)
        .max((chosen + 1).saturating_sub(fit_above_the_mark));
    let last_top = total.saturating_sub(fit_to_the_end);
    if top >= last_top {
        return Window {
            top: last_top,
            shown: total - last_top,
            above: last_top > 0,
            below: false,
        };
    }
    Window {
        top,
        shown: fit_above_the_mark,
        above: top > 0,
        below: true,
    }
}

pub fn draw_scrolled(
    buf: &mut Buffer,
    body: Rect,
    lines: &[Line<'static>],
    details: &mut Details,
    t: &Theme,
) {
    let width = body.width as usize;
    let showing = details.fit(lines.len(), body.height as usize);
    let above = showing.above.then(|| more_above_line(width, t, t.body));
    let below = showing.below.then(|| more_below_line(width, t, t.body));
    let shown = lines.iter().skip(showing.top).take(showing.rows);
    let rows = above.iter().chain(shown).chain(below.iter());
    for (row, line) in rows.enumerate() {
        line.draw(buf, body.x, body.y + row as u16, body.width);
    }
}

pub const BETWEEN_PARTS: &str = " · ";

pub fn in_parts(words: &str, width: usize) -> Vec<String> {
    let pieces: Vec<String> = words.split(BETWEEN_PARTS).map(str::to_string).collect();
    joined_lines(&pieces, BETWEEN_PARTS, width)
        .iter()
        .flat_map(|line| wrap(line, width))
        .collect()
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

const BEFORE_WHAT_FOLLOWS: usize = 1;

pub fn name_column(name: &str, width: usize) -> String {
    let room = width.saturating_sub(BEFORE_WHAT_FOLLOWS);
    util::pad(&util::path_within(name, room), width)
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

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Keep {
    First,
    Last { dropped_before: usize },
}

const LABELS: [&str; 3] = ["error:", "fatal:", "hint:"];
const HINT: &str = "hint:";
const MOST_INDENT: usize = 8;

struct SaidLine {
    rows: Vec<String>,
    hint: bool,
    advice: bool,
}

fn says_what_to_do(indent: usize, label: Option<&str>, words: &str) -> bool {
    indent == 0 && label != Some(HINT) && words.split_whitespace().nth(1).is_some()
}

fn rows_in(lines: &[&SaidLine]) -> usize {
    lines.iter().map(|line| line.rows.len()).sum()
}

fn every_row(lines: &[&SaidLine]) -> Vec<String> {
    lines.iter().flat_map(|line| line.rows.clone()).collect()
}

fn start_of(line: &SaidLine, rows: usize, width: usize) -> Vec<String> {
    let mut start: Vec<String> = line.rows.iter().take(rows).cloned().collect();
    if rows < line.rows.len() {
        if let Some(last) = start.last_mut() {
            *last = util::truncate(&format!("{last}{}", super::text::MORE), width);
        }
    }
    start
}

fn lines_counted(hidden: usize, after: &str, width: usize) -> String {
    let lines = util::plural(hidden, "line", "lines");
    util::truncate(&format!("… {lines} {after}"), width)
}

fn indent_of(line: &str) -> (usize, &str) {
    let words = line.trim_start_matches([' ', '\t']);
    let lead = &line[..line.len() - words.len()];
    let columns = lead.chars().map(|c| if c == '\t' { 2 } else { 1 }).sum();
    (MOST_INDENT.min(columns), words)
}

fn broken_in_place(rows: &mut Vec<String>, word: &str, width: usize) {
    for c in word.chars() {
        let full = rows
            .last()
            .is_some_and(|row| !row.is_empty() && util::width(row) + util::char_width(c) > width);
        if full || rows.is_empty() {
            rows.push(String::new());
        }
        if let Some(row) = rows.last_mut() {
            row.push(c);
        }
    }
}

fn wrapped_words(text: &str, width: usize) -> Vec<String> {
    let mut rows = vec![String::new()];
    for piece in text.split_inclusive(' ') {
        let word = piece.trim_end_matches(' ');
        let used = rows.last().map_or(0, |row| util::width(row));
        if used + util::width(word) <= width {
            rows.last_mut()
                .into_iter()
                .for_each(|row| row.push_str(piece));
        } else if util::width(word) <= width {
            rows.push(piece.to_string());
        } else {
            broken_in_place(&mut rows, piece, width);
        }
    }
    rows.into_iter()
        .map(|row| row.trim_end().to_string())
        .filter(|row| !row.is_empty())
        .collect()
}

fn said_lines(lead: &str, said: &str, width: usize) -> Vec<SaidLine> {
    let mut lines: Vec<SaidLine> = Vec::new();
    for line in said
        .split(['\n', '\r', util::BETWEEN_ROWS])
        .map(str::trim_end)
    {
        let label = LABELS.into_iter().find(|label| line.starts_with(label));
        let (indent, words) = match label {
            Some(label) => (0, line[label.len()..].trim_start()),
            None => indent_of(line),
        };
        if words.is_empty() {
            continue;
        }
        let mut words = util::plain_line(&words.replace('\t', "  "));
        let advice = says_what_to_do(indent, label, &words);
        if lines.is_empty() {
            words.insert_str(0, lead);
        }
        let indent = indent.min(width.saturating_sub(1));
        let pad = " ".repeat(indent);
        let rows = wrapped_words(&words, width - indent)
            .into_iter()
            .map(|piece| util::truncate(&format!("{pad}{piece}"), width))
            .collect();
        lines.push(SaidLine {
            rows,
            hint: label == Some(HINT),
            advice,
        });
    }
    lines
}

fn lines_from_the_top(
    lines: &[&SaidLine],
    stop: Option<usize>,
    mut room: usize,
    width: usize,
) -> (Vec<String>, usize) {
    let mut shown = Vec::new();
    let mut begun = 0;
    for (at, line) in lines.iter().enumerate() {
        if Some(at) == stop || room == 0 || (at > 0 && line.rows.len() > room) {
            break;
        }
        let rows = line.rows.len().min(room);
        shown.extend(start_of(line, rows, width));
        room -= rows;
        begun += 1;
    }
    (shown, begun)
}

fn first_lines(lines: &[&SaidLine], total: usize, width: usize, most: usize) -> Vec<String> {
    if let ([only], 1) = (lines, total) {
        return start_of(only, most, width);
    }
    let advice = (1..lines.len())
        .rev()
        .find(|at| lines[*at].advice)
        .filter(|at| lines[*at].rows.len() + 2 <= most);
    let advice_rows = advice.map_or(0, |at| lines[at].rows.len());
    let given = usize::from(advice.is_some());
    let (mut shown, mut begun) = lines_from_the_top(lines, advice, most - advice_rows, width);
    if total > begun + given {
        (shown, begun) = lines_from_the_top(lines, advice, most - advice_rows - 1, width);
        shown.push(lines_counted(total - begun - given, "more", width));
    }
    if let Some(at) = advice {
        shown.extend(lines[at].rows.iter().cloned());
    }
    shown
}

fn whole_lines_from_the_end(lines: &[&SaidLine], others: usize, most: usize) -> (usize, usize) {
    let (mut taken, mut used) = (0, 0);
    for line in lines.iter().rev() {
        let hidden = others + lines.len() - taken - 1;
        if used + line.rows.len() + usize::from(hidden > 0) > most {
            break;
        }
        used += line.rows.len();
        taken += 1;
    }
    (taken, used)
}

fn last_line_alone(last: &SaidLine, hidden: usize, width: usize, most: usize) -> Vec<String> {
    if last.rows.len() <= most || hidden == 0 || most < 2 {
        return start_of(last, most, width);
    }
    std::iter::once(lines_counted(hidden, "before", width))
        .chain(start_of(last, most - 1, width))
        .collect()
}

fn last_lines(
    lines: &[&SaidLine],
    total: usize,
    before: usize,
    width: usize,
    most: usize,
) -> Vec<String> {
    let Some(last) = lines.last() else {
        return Vec::new();
    };
    let others = before + total - lines.len();
    let (taken, used) = whole_lines_from_the_end(lines, others, most);
    if taken == 0 {
        return last_line_alone(last, others + lines.len() - 1, width, most);
    }
    let above = lines.len() - taken;
    let room = most - used;
    let mut shown = Vec::new();
    match above
        .checked_sub(1)
        .map(|next| (lines[next], others + next))
    {
        Some((next, 0)) => shown.extend(start_of(next, room, width)),
        Some((next, hidden)) if room >= 2 => {
            shown.push(lines_counted(hidden, "before", width));
            shown.extend(start_of(next, room - 1, width));
        }
        _ if others + above > 0 => shown.push(lines_counted(others + above, "before", width)),
        _ => {}
    }
    shown.extend(every_row(&lines[above..]));
    shown
}

pub fn said_rows(lead: &str, said: &str, width: usize, most: usize, keep: Keep) -> Vec<String> {
    let width = width.max(1);
    let lines = said_lines(lead, said, width);
    let total = lines.len();
    let before = match keep {
        Keep::First => 0,
        Keep::Last { dropped_before } => dropped_before,
    };
    let every: Vec<&SaidLine> = lines.iter().collect();
    if before == 0 && rows_in(&every) <= most {
        return every_row(&every);
    }
    let without_hints: Vec<&SaidLine> = lines.iter().filter(|line| !line.hint).collect();
    let kept = match without_hints.is_empty() {
        true => every,
        false => without_hints,
    };
    if before == 0 && rows_in(&kept) <= most {
        return every_row(&kept);
    }
    match (most, keep) {
        (0, _) => Vec::new(),
        (1, Keep::First) => kept
            .first()
            .map(|line| start_of(line, 1, width))
            .unwrap_or_default(),
        (1, Keep::Last { .. }) => kept
            .last()
            .map(|line| start_of(line, 1, width))
            .unwrap_or_default(),
        (_, Keep::First) => first_lines(&kept, total, width, most),
        (_, Keep::Last { .. }) => last_lines(&kept, total, before, width, most),
    }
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
    fn the_chosen_name_is_bold_only_while_its_list_has_the_keys() {
        use ratatui::style::Modifier;
        let plain = Style::default();
        let bold_in = |chosen: Chosen| chosen.name_look(plain).add_modifier == Modifier::BOLD;
        assert!(bold_in(Chosen::of(true, true)));
        assert!(!bold_in(Chosen::of(true, false)));
        assert!(!bold_in(Chosen::of(false, true)));
        assert!(Chosen::of(true, false).is_selected());
        assert!(!Chosen::of(false, false).is_selected());
    }

    const REFUSED: &str = "error: Committing is not possible because you have unmerged files.\nhint: Fix them up in the work tree, and then use 'git add/rm <file>'\nhint: as appropriate to mark resolution and make a commit.\nfatal: Exiting because of an unresolved conflict.\n";

    #[test]
    fn what_git_said_keeps_its_lines_apart_and_drops_its_labels() {
        assert_eq!(
            said_rows("", REFUSED, 80, 9, Keep::First),
            [
                "Committing is not possible because you have unmerged files.",
                "Fix them up in the work tree, and then use 'git add/rm <file>'",
                "as appropriate to mark resolution and make a commit.",
                "Exiting because of an unresolved conflict.",
            ]
        );
        assert_eq!(
            said_rows(
                "git: ",
                "error: pipe: unsupported file type\nfatal: cannot hash pipe",
                80,
                9,
                Keep::First
            ),
            ["git: pipe: unsupported file type", "cannot hash pipe"],
            "two lines never run together"
        );
    }

    #[test]
    fn hints_go_first_when_what_git_said_does_not_fit() {
        assert_eq!(
            said_rows("", REFUSED, 80, 2, Keep::First),
            [
                "Committing is not possible because you have unmerged files.",
                "Exiting because of an unresolved conflict.",
            ]
        );
    }

    #[test]
    fn long_words_wrap_and_too_many_rows_say_how_many_are_left_out() {
        let said = "error: Your local changes to the following files would be overwritten by checkout:\n\tf.txt\n\tsrc/g.rs\nAborting\n";
        assert_eq!(
            said_rows("", said, 40, 9, Keep::First),
            [
                "Your local changes to the following",
                "files would be overwritten by checkout:",
                "  f.txt",
                "  src/g.rs",
                "Aborting",
            ]
        );
        assert_eq!(
            said_rows("", said, 40, 3, Keep::First),
            [
                "Your local changes to the following",
                "files would be overwritten by checkout:",
                "… 3 lines more",
            ]
        );
        let noise: String = (0..200).map(|n| format!("noise line {n}\n")).collect();
        let last = Keep::Last { dropped_before: 0 };
        assert_eq!(
            said_rows("", &noise, 40, 4, last),
            [
                "… 197 lines before",
                "noise line 197",
                "noise line 198",
                "noise line 199"
            ]
        );
        assert_eq!(said_rows("", &noise, 40, 1, last), ["noise line 199"]);
        assert_eq!(
            said_rows("", &noise, 40, 0, Keep::First),
            Vec::<String>::new()
        );
    }

    #[test]
    fn a_word_longer_than_a_row_starts_where_the_row_has_room() {
        let path = format!("/private/var/folders/{}/editor", "d1".repeat(30));
        let said = format!("the editor {path} exited with signal: 2 (SIGINT)");
        let rows = said_rows("", &said, 40, 9, Keep::First);
        assert!(rows[0].starts_with("the editor /private/var/"), "{rows:?}");
        assert!(rows.iter().all(|row| util::width(row) <= 40), "{rows:?}");
        assert_eq!(rows.concat().replace(' ', ""), said.replace(' ', ""));
        assert_eq!(
            said_rows(
                "",
                "short words then averyveryverylongword",
                12,
                9,
                Keep::First
            ),
            ["short words", "then averyve", "ryverylongwo", "rd"]
        );
    }

    #[test]
    fn what_git_said_is_cleaned_and_never_wider_than_its_room() {
        let said = "\u{1b}[31mred\u{7}\tbell\u{202e}\r\n\r\n";
        assert_eq!(
            said_rows("", said, 80, 4, Keep::First),
            ["·[31mred·  bell·"]
        );
        for width in 0..30 {
            for keep in [
                Keep::First,
                Keep::Last { dropped_before: 0 },
                Keep::Last { dropped_before: 9 },
            ] {
                for most in 0..8 {
                    let rows = said_rows("git: ", REFUSED, width, most, keep);
                    assert!(rows.len() <= most, "{width} {most}: {rows:?}");
                    for row in rows {
                        assert!(util::width(&row) <= width.max(1), "{width}: {row:?}");
                        assert!(!row.chars().any(char::is_control), "{row:?}");
                    }
                }
            }
        }
    }

    const LOCKED: &str = "fatal: Unable to create '/home/someone/projects/a-repository-with-a-long-name/.git/index.lock': File exists.\n\nAnother git process seems to be running in this repository, e.g.\nan editor opened by 'git commit'. Please make sure all processes\nare terminated then try again. If it still fails, a git process\nmay have crashed in this repository earlier:\nremove the file manually to continue.\n";

    #[test]
    fn a_cut_keeps_the_first_lines_and_the_last_that_says_what_to_do() {
        let rows = said_rows("", LOCKED, 76, 6, Keep::First);
        assert_eq!(
            rows,
            [
                "Unable to create",
                "'/home/someone/projects/a-repository-with-a-long-name/.git/index.lock': File",
                "exists.",
                "Another git process seems to be running in this repository, e.g.",
                "… 3 lines more",
                "remove the file manually to continue.",
            ]
        );
        assert_eq!(said_rows("", LOCKED, 160, 6, Keep::First).len(), 6);
        assert_eq!(
            said_rows("", LOCKED, 160, 6, Keep::First)[5],
            "remove the file manually to continue.",
            "it all fits: nothing is cut"
        );
        let checkout = "error: Your local changes to the following files would be overwritten by checkout:\n\ta.txt\n\tb.txt\n\tc.txt\n\td.txt\n\te.txt\nPlease commit your changes or stash them before you switch branches.\nAborting\n";
        assert_eq!(
            said_rows("", checkout, 100, 4, Keep::First),
            [
                "Your local changes to the following files would be overwritten by checkout:",
                "  a.txt",
                "… 5 lines more",
                "Please commit your changes or stash them before you switch branches.",
            ],
            "a word alone is not what to do, and a listed name is not either"
        );
    }

    #[test]
    fn the_count_is_of_lines_not_rows_and_takes_in_the_hints_left_out() {
        let merge = "error: Merging is not possible because you have unmerged files.\nhint: Fix them up in the work tree, and then use 'git add/rm <file>'\nhint: as appropriate to mark resolution and make a commit.\nfatal: Exiting because of an unresolved conflict.\n";
        assert_eq!(
            said_rows("", merge, 30, 4, Keep::First),
            [
                "Merging is not possible…",
                "… 2 lines more",
                "Exiting because of an",
                "unresolved conflict.",
            ]
        );
        let words = "aaaaaaaaaa bbbbbbbbbb cccccccccc dddddddddd eeeeeeeeee ffffffffff gggggggggg hhhhhhhhhh iiiiiiiiii";
        let wide: String = (1..=5)
            .map(|n| format!("wide line {n} of 5: {words}\n"))
            .collect();
        let last_words = format!("wide line 5 of 5: {words}");
        for width in [30, 50, 70, 74] {
            let rows = said_rows("", &wide, width, 4, Keep::Last { dropped_before: 0 });
            let counted: usize = rows[0]
                .strip_prefix("… ")
                .and_then(|rest| rest.strip_suffix(" lines before"))
                .and_then(|n| n.parse().ok())
                .unwrap_or_else(|| panic!("{width}: {rows:?}"));
            let begun = rows.iter().filter(|r| r.starts_with("wide line")).count();
            assert_eq!(counted + begun, 5, "{width}: {rows:?}");
            let from_five = rows.iter().position(|r| r.starts_with("wide line 5"));
            let fits = from_five.is_some_and(|at| rows[at..].join(" ") == last_words);
            assert_eq!(fits, width > 30, "{width}: {rows:?}");
        }
        assert_eq!(
            said_rows("", &wide, 74, 4, Keep::Last { dropped_before: 0 }),
            [
                "… 3 lines before",
                "wide line 4 of 5: aaaaaaaaaa bbbbbbbbbb cccccccccc dddddddddd eeeeeeeeee…",
                "wide line 5 of 5: aaaaaaaaaa bbbbbbbbbb cccccccccc dddddddddd eeeeeeeeee",
                "ffffffffff gggggggggg hhhhhhhhhh iiiiiiiiii",
            ]
        );
        let short: String = (1..=5).map(|n| format!("short line {n}\n")).collect();
        for width in [36, 50, 74, 154] {
            let dropped = Keep::Last {
                dropped_before: 3001,
            };
            assert_eq!(
                said_rows("", &short, width, 4, dropped),
                [
                    "… 3003 lines before",
                    "short line 3",
                    "short line 4",
                    "short line 5"
                ],
                "{width}"
            );
        }
        assert_eq!(
            said_rows("", &short, 40, 5, Keep::Last { dropped_before: 0 }),
            [
                "short line 1",
                "short line 2",
                "short line 3",
                "short line 4",
                "short line 5"
            ]
        );
        assert_eq!(
            said_rows("", &short, 40, 2, Keep::Last { dropped_before: 0 }),
            ["… 4 lines before", "short line 5"]
        );
        assert_eq!(
            said_rows("", "one line\n", 40, 4, Keep::Last { dropped_before: 0 }),
            ["one line"]
        );
        let huge = format!("{}\n", "x".repeat(400));
        let rows = said_rows("", &huge, 40, 4, Keep::Last { dropped_before: 0 });
        assert_eq!(rows.len(), 4);
        assert!(rows[3].ends_with('…'), "{rows:?}");
    }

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

    #[test]
    fn a_list_window_keeps_the_choice_in_view_and_marks_what_is_hidden() {
        let all = window(4, 10, 1, 3, 0);
        assert_eq!(
            all,
            Window {
                top: 0,
                shown: 4,
                above: false,
                below: false
            }
        );
        let first = window(20, 6, 1, 0, 0);
        assert_eq!(
            (first.top, first.shown, first.above, first.below),
            (0, 5, false, true)
        );
        let down = window(20, 6, 1, 7, 0);
        assert_eq!(
            (down.top, down.shown, down.above, down.below),
            (3, 5, true, true)
        );
        let back_up = window(20, 6, 1, 2, 3);
        assert_eq!(back_up.top, 2);
        let last = window(20, 6, 1, 19, 3);
        assert_eq!(
            (last.top, last.shown, last.above, last.below),
            (14, 6, true, false)
        );
        let pairs = window(9, 9, 2, 8, 0);
        assert_eq!((pairs.top, pairs.shown, pairs.below), (5, 4, false));
        for total in 1..12 {
            for room in 0..12 {
                for chosen in 0..total {
                    for top in 0..total {
                        let at = window(total, room, 2, chosen, top);
                        assert!(at.top <= chosen && chosen < at.top + at.shown, "{at:?}");
                        assert_eq!(at.above, at.top > 0);
                        assert_eq!(at.below, at.top + at.shown < total);
                        let rows = 2 * at.shown + usize::from(at.below);
                        assert!(rows <= room.max(3), "{total} {room}: {at:?}");
                    }
                }
            }
        }
    }

    #[test]
    fn words_in_parts_wrap_between_their_parts_and_never_end_on_a_dot() {
        let said = "rebasing topic onto main · 25 of 50 · 1 file in conflict";
        assert_eq!(in_parts(said, 80), [said]);
        assert_eq!(
            in_parts(said, 30),
            ["rebasing topic onto main", "25 of 50 · 1 file in conflict"]
        );
        for width in 1..60 {
            for row in in_parts(said, width) {
                assert!(
                    !row.ends_with('·') && !row.starts_with('·'),
                    "{width}: {row:?}"
                );
                assert!(util::width(&row) <= width, "{width}: {row:?}");
            }
        }
    }
}

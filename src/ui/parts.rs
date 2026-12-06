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

pub fn chip(name: &str, fill: Color, t: &Theme) -> Span {
    (format!(" {} ", shown(name)), style(t.on_accent, fill))
}

pub fn chip_width(name: &str) -> usize {
    util::width(&shown(name)) + 2
}

pub fn ref_chip(label: &Label, t: &Theme) -> Span {
    let fill = match label.kind {
        RefKind::Local => t.branch,
        RefKind::Remote => t.rule,
        RefKind::Tag => t.modified,
        RefKind::Other => t.muted,
    };
    let (text, look) = chip(&label.name, fill, t);
    match label.current {
        true => (text, bold(look)),
        false => (text, look),
    }
}

pub fn chips_line(labels: &[Label], t: &Theme, bg: Color) -> Vec<Span> {
    let mut out = Vec::new();
    for (i, label) in labels.iter().enumerate() {
        if i > 0 {
            out.push((" ".to_string(), style(t.text, bg)));
        }
        out.push(ref_chip(label, t));
    }
    out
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
}

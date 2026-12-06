use std::ops::Range;

use crate::git::LineKind;
use crate::util;

const MOST_TOKENS: usize = 200;
const DEEPEST: usize = 8;
const SHORTEST_ANCHOR: usize = 3;

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Changed {
    pub old: Vec<Range<usize>>,
    pub new: Vec<Range<usize>>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Class {
    Word,
    Space,
    Other,
}

fn class_of(c: char) -> Class {
    if c.is_alphanumeric() || c == '_' {
        Class::Word
    } else if c.is_whitespace() {
        Class::Space
    } else {
        Class::Other
    }
}

#[derive(Debug, Clone)]
struct Token {
    range: Range<usize>,
    class: Class,
}

fn tokens(line: &str) -> Vec<Token> {
    let mut out: Vec<Token> = Vec::new();
    for (at, c) in line.char_indices() {
        let end = at + c.len_utf8();
        let class = class_of(c);
        if let Some(last) = out.last_mut() {
            let joins_the_last = util::char_width(c) == 0 && !c.is_whitespace();
            let grows = class != Class::Other && class == last.class;
            if joins_the_last || grows {
                last.range.end = end;
                continue;
            }
        }
        out.push(Token {
            range: at..end,
            class,
        });
    }
    out
}

struct Side<'a> {
    line: &'a str,
    tokens: Vec<Token>,
}

impl Side<'_> {
    fn text(&self, i: usize) -> &str {
        &self.line[self.tokens[i].range.clone()]
    }

    fn span(&self, from: usize, to: usize) -> Range<usize> {
        if from >= to {
            let at = self
                .tokens
                .get(from)
                .map_or(self.line.len(), |t| t.range.start);
            return at..at;
        }
        self.tokens[from].range.start..self.tokens[to - 1].range.end
    }
}

fn longest_common_run(
    old: &Side,
    new: &Side,
    a: Range<usize>,
    b: Range<usize>,
) -> Option<(usize, usize, usize)> {
    let width = b.len() + 1;
    let mut previous = vec![0usize; width];
    let mut current = vec![0usize; width];
    let mut best: Option<(usize, usize, usize)> = None;
    for i in a.clone() {
        for (k, j) in b.clone().enumerate() {
            current[k + 1] = if old.text(i) == new.text(j) {
                previous[k] + 1
            } else {
                0
            };
            let run = current[k + 1];
            if run > best.map_or(0, |(_, _, n)| n) {
                best = Some((i + 1 - run, j + 1 - run, run));
            }
        }
        std::mem::swap(&mut previous, &mut current);
    }
    best.filter(|&(i, _, n)| {
        n >= SHORTEST_ANCHOR && old.tokens[i..i + n].iter().any(|t| t.class == Class::Word)
    })
}

fn refine(
    old: &Side,
    new: &Side,
    a: Range<usize>,
    b: Range<usize>,
    depth: usize,
    out: &mut Changed,
) {
    if a.is_empty() && b.is_empty() {
        return;
    }
    let small = a.len() <= MOST_TOKENS && b.len() <= MOST_TOKENS;
    let anchor = match (small && depth < DEEPEST, a.is_empty() || b.is_empty()) {
        (true, false) => longest_common_run(old, new, a.clone(), b.clone()),
        _ => None,
    };
    let Some((i, j, n)) = anchor else {
        out.old.push(old.span(a.start, a.end));
        out.new.push(new.span(b.start, b.end));
        return;
    };
    refine(old, new, a.start..i, b.start..j, depth + 1, out);
    refine(old, new, i + n..a.end, j + n..b.end, depth + 1, out);
}

fn trimmed(line: &str, range: Range<usize>) -> Option<Range<usize>> {
    let part = line.get(range.clone())?;
    if part.is_empty() {
        return None;
    }
    if part.trim().is_empty() {
        return Some(range);
    }
    let start = range.start + (part.len() - part.trim_start().len());
    let end = range.end - (part.len() - part.trim_end().len());
    Some(start..end)
}

fn tidy(line: &str, ranges: Vec<Range<usize>>) -> Vec<Range<usize>> {
    let mut out: Vec<Range<usize>> = Vec::new();
    for range in ranges.into_iter().filter_map(|r| trimmed(line, r)) {
        match out.last_mut() {
            Some(last) if last.end >= range.start => last.end = last.end.max(range.end),
            _ => out.push(range),
        }
    }
    out
}

fn solid(text: &str) -> usize {
    text.chars().filter(|c| !c.is_whitespace()).count()
}

fn unchanged(line: &str, marks: &[Range<usize>]) -> usize {
    let marked: usize = marks.iter().map(|r| solid(&line[r.clone()])).sum();
    solid(line) - marked
}

pub fn changed(old: &str, new: &str) -> Option<Changed> {
    if old == new || old.trim().is_empty() || new.trim().is_empty() {
        return None;
    }
    let old_side = Side {
        line: old,
        tokens: tokens(old),
    };
    let new_side = Side {
        line: new,
        tokens: tokens(new),
    };
    let (na, nb) = (old_side.tokens.len(), new_side.tokens.len());
    let mut before = 0;
    while before < na.min(nb) && old_side.text(before) == new_side.text(before) {
        before += 1;
    }
    let mut after = 0;
    while after < (na - before).min(nb - before)
        && old_side.text(na - 1 - after) == new_side.text(nb - 1 - after)
    {
        after += 1;
    }
    let mut found = Changed::default();
    refine(
        &old_side,
        &new_side,
        before..na - after,
        before..nb - after,
        0,
        &mut found,
    );
    let marks = Changed {
        old: tidy(old, found.old),
        new: tidy(new, found.new),
    };
    let shorter = solid(old).min(solid(new));
    let kept = unchanged(old, &marks.old);
    if kept * 2 < shorter || (marks.old.is_empty() && marks.new.is_empty()) {
        return None;
    }
    Some(marks)
}

pub fn pairs(kinds: &[LineKind]) -> Vec<(usize, usize)> {
    let mut out = Vec::new();
    let mut removed = Vec::new();
    let mut added = Vec::new();
    let mut close = |removed: &mut Vec<usize>, added: &mut Vec<usize>| {
        out.extend(removed.iter().copied().zip(added.iter().copied()));
        removed.clear();
        added.clear();
    };
    for (i, kind) in kinds.iter().enumerate() {
        match kind {
            LineKind::Del => removed.push(i),
            LineKind::Add => added.push(i),
            LineKind::Context => close(&mut removed, &mut added),
        }
    }
    close(&mut removed, &mut added);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn marked<'a>(line: &'a str, ranges: &[Range<usize>]) -> Vec<&'a str> {
        ranges.iter().map(|r| &line[r.clone()]).collect()
    }

    fn both<'a>(old: &'a str, new: &'a str) -> (Vec<&'a str>, Vec<&'a str>) {
        let found = changed(old, new).expect("a pair with words in common");
        (marked(old, &found.old), marked(new, &found.new))
    }

    fn kept(line: &str, ranges: &[Range<usize>]) -> String {
        let mut out = String::new();
        let mut at = 0;
        for r in ranges {
            out.push_str(&line[at..r.start]);
            at = r.end;
        }
        out.push_str(&line[at..]);
        out.chars().filter(|c| !c.is_whitespace()).collect()
    }

    #[test]
    fn a_new_argument_marks_the_words_around_it() {
        let (old, new) = both(
            "    r.section(\"history\");",
            "    r.section(&format!(\"history · {}\", shown));",
        );
        assert_eq!(old, ["\"history\""]);
        assert_eq!(new, ["&format!(\"history · {}\", shown)"]);
    }

    #[test]
    fn two_changes_in_one_line_are_marked_apart() {
        let (old, new) = both(
            "    [t.accent, t.renamed, t.add, t.modified][i % 4]",
            "    [t.accent, t.renamed, t.add, t.modified, t.conflict, t.branch][i % 6]",
        );
        assert_eq!(old, ["4"]);
        assert_eq!(new, [", t.conflict, t.branch", "6"]);
    }

    #[test]
    fn words_in_prose_are_marked_whole() {
        let (old, new) = both(
            "Run `codemap map` to open the popup; q closes it.",
            "Run `codemap --view custom` to open the popup; q or esc closes it.",
        );
        assert_eq!(old, ["map"]);
        assert_eq!(new, ["--view custom", "or esc"]);
    }

    #[test]
    fn lines_with_almost_nothing_in_common_are_not_marked() {
        assert_eq!(changed("let x = compute(a, b);", "}"), None);
        assert_eq!(changed("fn main() {", "    return total_of(items);"), None);
        assert_eq!(changed("same", "same"), None);
        assert_eq!(changed("   ", "let a = 1;"), None);
        assert_eq!(changed("let a = 1;", ""), None);
    }

    #[test]
    fn a_change_in_indent_alone_marks_the_blanks() {
        let found = changed("  x = 1", "    x = 1").unwrap();
        assert!(found.old.is_empty() || marked("  x = 1", &found.old) == ["  "]);
        assert_eq!(marked("    x = 1", &found.new), ["    "]);
    }

    #[test]
    fn no_character_is_split_and_the_rest_reads_the_same_on_both_sides() {
        let cases = [
            ("naïve café = 1", "naïve cafe\u{301} = 2"),
            ("let 名前 = \"東京\";", "let 名前 = \"大阪\";"),
            ("emoji 👩‍👩‍👧 here", "emoji 👨‍👩‍👧 here"),
            ("a\tb\tc", "a\tB\tc"),
            ("x+y", "x-y"),
        ];
        for (old, new) in cases {
            if let Some(found) = changed(old, new) {
                for (line, ranges) in [(old, &found.old), (new, &found.new)] {
                    for r in ranges.iter() {
                        assert!(line.is_char_boundary(r.start) && line.is_char_boundary(r.end));
                        assert!(r.start < r.end, "{line:?} {ranges:?}");
                    }
                }
                assert_eq!(kept(old, &found.old), kept(new, &found.new), "{old:?}");
            }
        }
    }

    #[test]
    fn a_mark_never_cuts_a_letter_from_its_accent() {
        let found = changed("cafe\u{301} x", "cafe\u{301} y").unwrap();
        assert_eq!(marked("cafe\u{301} y", &found.new), ["y"]);
        let found = changed("let name = cafe\u{301};", "let name = cafe;").unwrap();
        assert_eq!(
            marked("let name = cafe\u{301};", &found.old),
            ["cafe\u{301}"]
        );
    }

    #[test]
    fn removed_and_added_lines_pair_in_order_within_a_run() {
        use LineKind::{Add, Context, Del};
        assert_eq!(
            pairs(&[Context, Del, Del, Del, Add, Context, Del, Add, Add]),
            [(1, 4), (6, 7)]
        );
        assert_eq!(pairs(&[Del, Del, Context, Add, Add]), []);
        assert_eq!(pairs(&[Add, Del]), [(1, 0)]);
        assert_eq!(pairs(&[]), []);
    }

    #[test]
    fn very_long_lines_are_marked_without_searching_every_pair() {
        let old = "word ".repeat(2_000);
        let new = format!("{old}more");
        let found = changed(&old, &new).unwrap();
        assert!(found.old.is_empty());
        assert_eq!(marked(&new, &found.new), ["more"]);
        let old = (0..3_000).map(|i| format!("a{i} ")).collect::<String>();
        let new = (0..3_000).map(|i| format!("b{i} ")).collect::<String>();
        assert_eq!(changed(&old, &new), None);
    }
}

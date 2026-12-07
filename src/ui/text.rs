use std::ops::Range;

use crate::syntax::{Kind, Span};
use crate::util;

pub const MORE: &str = "…";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Fit {
    From(usize),
    Wrap,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Run {
    pub column: usize,
    pub width: usize,
    pub text: String,
    pub kind: Kind,
    pub marked: bool,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Row {
    pub runs: Vec<Run>,
    pub more_before: bool,
    pub more_after: bool,
}

impl Row {
    pub fn end(&self) -> usize {
        self.runs.last().map_or(0, |run| run.column + run.width)
    }

    pub fn plain(&self) -> String {
        let mut out = String::new();
        let mut column = 0;
        for run in &self.runs {
            out.push_str(&" ".repeat(run.column.saturating_sub(column)));
            out.push_str(&run.text);
            column = run.column + run.width;
        }
        out
    }
}

pub fn rows(line: &str, spans: &[Span], width: usize, fit: Fit) -> Vec<Row> {
    match fit {
        Fit::From(from) => vec![cut(line, spans, from, width)],
        Fit::Wrap => wrap_ranges(line, width)
            .into_iter()
            .map(|range| piece(line, spans, range, width))
            .collect(),
    }
}

pub fn columns(line: &str) -> usize {
    Clusters::of(line).map(|cluster| cluster.width).sum()
}

pub fn cut(line: &str, spans: &[Span], from: usize, width: usize) -> Row {
    cut_marked(line, spans, &[], from, width)
}

pub fn cut_marked(
    line: &str,
    spans: &[Span],
    marks: &[Range<usize>],
    from: usize,
    width: usize,
) -> Row {
    let limit = from.saturating_add(width);
    let mut row = Row::default();
    let mut inside: Vec<(usize, Cluster)> = Vec::new();
    let mut column = 0;
    for cluster in Clusters::of(line) {
        let end = column + cluster.width;
        if cluster.width == 0 {
            if (from..limit).contains(&column) {
                inside.push((column, cluster));
            }
        } else if column < from {
            row.more_before |= !cluster.blank;
        } else if end <= limit {
            inside.push((column, cluster));
        } else if !cluster.blank {
            row.more_after = true;
            break;
        }
        column = end;
    }
    let room = if row.more_after {
        width.saturating_sub(1)
    } else {
        width
    };
    let edge = from + room;
    let mut kinds = Kinds::new(spans);
    let mut marked = Marks::new(marks);
    let mut runs = Runs::default();
    for (column, cluster) in inside {
        let fits = column + cluster.width <= edge && (cluster.width > 0 || column < edge);
        if fits {
            let look = Look {
                kind: kinds.at(cluster.start),
                marked: marked.at(cluster.start),
            };
            runs.push(column - from, cluster.text(line), look, cluster.width);
        }
    }
    row.runs = runs.done();
    row
}

pub fn piece(line: &str, spans: &[Span], range: Range<usize>, width: usize) -> Row {
    piece_marked(line, spans, &[], range, width)
}

pub fn piece_marked(
    line: &str,
    spans: &[Span],
    marks: &[Range<usize>],
    range: Range<usize>,
    width: usize,
) -> Row {
    let mut row = Row::default();
    let Some(part) = line.get(range.clone()) else {
        return row;
    };
    let mut kinds = Kinds::new(spans);
    let mut marked = Marks::new(marks);
    let mut runs = Runs::default();
    let mut column = 0;
    for cluster in Clusters::of(part) {
        let end = column + cluster.width;
        if end > width || (cluster.width == 0 && column >= width) {
            row.more_after |= !cluster.blank;
            continue;
        }
        let byte = range.start + cluster.start;
        let look = Look {
            kind: kinds.at(byte),
            marked: marked.at(byte),
        };
        runs.push(column, cluster.text(part), look, cluster.width);
        column = end;
    }
    row.runs = runs.done();
    row
}

#[derive(Debug, Clone, Copy)]
struct Opening {
    end: usize,
    next: usize,
    carried: usize,
}

#[derive(Debug, Default)]
struct Wrapping {
    rows: Vec<Range<usize>>,
    start: usize,
    used: usize,
    worded: bool,
    in_blanks: bool,
    opening: Option<Opening>,
    after_letter: bool,
    after_hyphen: bool,
}

impl Wrapping {
    fn end_row(&mut self, end: usize, next: usize, used: usize) {
        self.rows.push(self.start..end);
        self.start = next;
        self.used = used;
        self.worded = used > 0;
        self.in_blanks = false;
        self.opening = None;
        if used == 0 {
            self.after_letter = false;
            self.after_hyphen = false;
        }
    }

    fn blank(&mut self, cluster: &Cluster, width: usize) {
        if self.worded {
            match (self.in_blanks, self.opening.as_mut()) {
                (true, Some(opening)) => opening.next = cluster.end,
                _ => {
                    self.opening = Some(Opening {
                        end: cluster.start,
                        next: cluster.end,
                        carried: 0,
                    })
                }
            }
            self.in_blanks = true;
        }
        if self.used + cluster.width <= width {
            self.used += cluster.width;
        }
        self.after_letter = false;
        self.after_hyphen = false;
    }

    fn word(&mut self, cluster: &Cluster, first: char, width: usize) {
        self.in_blanks = false;
        if first.is_alphabetic() && self.after_hyphen {
            self.opening = Some(Opening {
                end: cluster.start,
                next: cluster.start,
                carried: 0,
            });
        }
        if self.used > 0 && self.used + cluster.width > width {
            match self.opening {
                Some(opening) => self.end_row(opening.end, opening.next, opening.carried),
                None => self.end_row(cluster.start, cluster.start, 0),
            }
            if self.used > 0 && self.used + cluster.width > width {
                self.end_row(cluster.start, cluster.start, 0);
            }
        }
        self.used += cluster.width;
        self.worded = true;
        if let Some(opening) = self.opening.as_mut() {
            if cluster.start >= opening.next {
                opening.carried += cluster.width;
            }
        }
        self.after_hyphen = first == '-' && self.after_letter;
        self.after_letter = first.is_alphanumeric();
    }
}

pub fn wrap_ranges(line: &str, width: usize) -> Vec<Range<usize>> {
    if width == 0 {
        return std::iter::once(0..line.len()).collect();
    }
    let mut wrapping = Wrapping::default();
    for cluster in Clusters::of(line) {
        if cluster.blank {
            wrapping.blank(&cluster, width);
        } else {
            let first = cluster.text(line).chars().next().unwrap_or(' ');
            wrapping.word(&cluster, first, width);
        }
    }
    let mut rows = wrapping.rows;
    rows.push(wrapping.start..line.len());
    rows
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Spot {
    pub row: usize,
    pub column: usize,
}

pub fn spot_of(line: &str, rows: &[Range<usize>], caret: usize) -> Spot {
    let row = rows
        .partition_point(|range| range.start <= caret)
        .saturating_sub(1);
    let start = rows.get(row).map_or(0, |range| range.start);
    let column = line.get(start..caret.min(line.len())).map_or(0, columns);
    Spot { row, column }
}

pub fn caret_at(line: &str, rows: &[Range<usize>], spot: Spot) -> usize {
    let Some(range) = rows.get(spot.row) else {
        return line.len();
    };
    let Some(part) = line.get(range.clone()) else {
        return range.start.min(line.len());
    };
    let mut column = 0;
    let mut last = range.start;
    for cluster in Clusters::of(part) {
        if column + cluster.width > spot.column {
            return range.start + cluster.start;
        }
        column += cluster.width;
        last = range.start + cluster.start;
    }
    let next_row_starts_here = rows
        .get(spot.row + 1)
        .is_some_and(|next| next.start <= range.end);
    match next_row_starts_here {
        true => last,
        false => range.end,
    }
}

pub fn cluster_before(line: &str, caret: usize) -> usize {
    Clusters::of(line)
        .find(|cluster| cluster.end >= caret)
        .map_or(0, |cluster| cluster.start.min(caret))
}

pub fn cluster_after(line: &str, caret: usize) -> usize {
    Clusters::of(line)
        .map(|cluster| cluster.end)
        .find(|&end| end > caret)
        .unwrap_or(line.len())
}

#[derive(Debug, Clone, Copy)]
struct Cluster {
    start: usize,
    end: usize,
    width: usize,
    blank: bool,
}

impl Cluster {
    fn text<'a>(&self, line: &'a str) -> &'a str {
        line.get(self.start..self.end).unwrap_or_default()
    }
}

const JOINER: char = '\u{200d}';

fn is_regional_indicator(c: char) -> bool {
    ('\u{1f1e6}'..='\u{1f1ff}').contains(&c)
}

struct Clusters<'a> {
    line: &'a str,
    at: usize,
}

impl<'a> Clusters<'a> {
    fn of(line: &'a str) -> Self {
        Clusters { line, at: 0 }
    }
}

struct Growing {
    start: usize,
    end: usize,
    last: char,
    chars: usize,
}

impl Growing {
    fn takes(&self, line: &str, c: char) -> bool {
        if self.last == JOINER {
            return true;
        }
        if c.is_ascii() {
            return false;
        }
        let alone = util::char_width(c);
        if alone == 0 {
            return true;
        }
        if self.chars == 1 && is_regional_indicator(self.last) && is_regional_indicator(c) {
            return true;
        }
        let so_far = line.get(self.start..self.end).map_or(0, util::width);
        let joined = line
            .get(self.start..self.end + c.len_utf8())
            .map_or(so_far + alone, util::width);
        joined < so_far + alone
    }
}

impl Iterator for Clusters<'_> {
    type Item = Cluster;

    fn next(&mut self) -> Option<Cluster> {
        let line = self.line;
        let start = self.at;
        let mut chars = line.get(start..)?.chars();
        let first = chars.next()?;
        let mut growing = Growing {
            start,
            end: start + first.len_utf8(),
            last: first,
            chars: 1,
        };
        for c in chars {
            if !growing.takes(line, c) {
                break;
            }
            growing.end += c.len_utf8();
            growing.last = c;
            growing.chars += 1;
        }
        self.at = growing.end;
        let text = line.get(start..growing.end).unwrap_or_default();
        Some(Cluster {
            start,
            end: growing.end,
            width: util::width(text),
            blank: text.bytes().all(|b| b == b' '),
        })
    }
}

struct Kinds<'a> {
    spans: &'a [Span],
    next: usize,
}

impl<'a> Kinds<'a> {
    fn new(spans: &'a [Span]) -> Self {
        Kinds { spans, next: 0 }
    }

    fn at(&mut self, byte: usize) -> Kind {
        if self.next == 0 {
            self.next = self.spans.partition_point(|span| span.end <= byte);
        }
        while self
            .spans
            .get(self.next)
            .is_some_and(|span| span.end <= byte)
        {
            self.next += 1;
        }
        match self.spans.get(self.next) {
            Some(span) if span.start <= byte => span.kind,
            _ => Kind::Plain,
        }
    }
}

struct Marks<'a> {
    ranges: &'a [Range<usize>],
    next: usize,
}

impl<'a> Marks<'a> {
    fn new(ranges: &'a [Range<usize>]) -> Self {
        Marks { ranges, next: 0 }
    }

    fn at(&mut self, byte: usize) -> bool {
        if self.next == 0 {
            self.next = self.ranges.partition_point(|range| range.end <= byte);
        }
        while self
            .ranges
            .get(self.next)
            .is_some_and(|range| range.end <= byte)
        {
            self.next += 1;
        }
        self.ranges
            .get(self.next)
            .is_some_and(|range| range.start <= byte)
    }
}

#[derive(Clone, Copy)]
struct Look {
    kind: Kind,
    marked: bool,
}

#[derive(Default)]
struct Runs {
    runs: Vec<Run>,
}

impl Runs {
    fn push(&mut self, column: usize, text: &str, look: Look, width: usize) {
        let Look { kind, marked } = look;
        if let Some(last) = self.runs.last_mut() {
            if last.kind == kind && last.marked == marked && last.column + last.width == column {
                last.text.push_str(text);
                last.width += width;
                return;
            }
        }
        self.runs.push(Run {
            column,
            width,
            text: text.to_string(),
            kind,
            marked,
        });
    }

    fn done(self) -> Vec<Run> {
        self.runs
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn span(start: usize, end: usize, kind: Kind) -> Span {
        Span { start, end, kind }
    }

    fn shown(row: &Row) -> String {
        format!(
            "{}{}{}",
            if row.more_before { MORE } else { "" },
            row.plain(),
            if row.more_after { MORE } else { "" }
        )
    }

    fn wrapped(line: &str, width: usize) -> Vec<String> {
        rows(line, &[], width, Fit::Wrap)
            .iter()
            .map(Row::plain)
            .collect()
    }

    #[test]
    fn a_line_that_fits_is_shown_whole_with_nothing_marked() {
        let row = cut("let x = 1;", &[], 0, 20);
        assert_eq!(shown(&row), "let x = 1;");
        assert_eq!(row.end(), 10);
    }

    #[test]
    fn a_long_line_gives_its_last_column_to_the_mark() {
        let row = cut("abcdefghij", &[], 0, 6);
        assert_eq!(row.plain(), "abcde");
        assert!(row.more_after && !row.more_before);
        assert_eq!(cut("abcdef", &[], 0, 6).plain(), "abcdef");
    }

    #[test]
    fn scrolled_sideways_the_line_shows_its_middle_and_marks_both_sides() {
        let row = cut("0123456789abcdefghij", &[], 4, 8);
        assert_eq!(row.plain(), "456789a");
        assert!(row.more_before && row.more_after);
        let end = cut("0123456789abcdefghij", &[], 12, 8);
        assert_eq!(end.plain(), "cdefghij");
        assert!(end.more_before && !end.more_after);
        let past = cut("short", &[], 16, 8);
        assert_eq!(shown(&past), "…");
    }

    #[test]
    fn spaces_alone_are_not_more_to_see() {
        let row = cut("abc      ", &[], 0, 4);
        assert_eq!(shown(&row), "abc ");
        let empty = cut("", &[], 16, 8);
        assert_eq!(empty, Row::default());
        let indent = cut("        x", &[], 4, 8);
        assert_eq!(shown(&indent), "    x");
    }

    #[test]
    fn a_wide_character_on_either_edge_is_left_out_whole_and_keeps_the_columns() {
        let line = "ab日本語cd";
        assert_eq!(columns(line), 10);
        let left = cut(line, &[], 3, 7);
        assert_eq!(left.runs[0].column, 1, "本 starts at column 4");
        assert_eq!(left.plain(), " 本語cd");
        assert!(left.more_before);
        let right = cut(line, &[], 0, 4);
        assert_eq!(right.plain(), "ab");
        assert!(right.more_after);
        assert!(right.end() <= 3);
    }

    #[test]
    fn combining_marks_and_emoji_sequences_move_with_their_letter() {
        let line = "e\u{301}te\u{301} ⚠️ 👩\u{200d}👩\u{200d}👧 🇯🇵 👍🏽 1\u{fe0f}\u{20e3}";
        let from_one = cut(line, &[], 1, 40);
        assert!(from_one.plain().starts_with("te\u{301}"), "{from_one:?}");
        let pieces: Vec<&str> = Clusters::of(line).map(|c| c.text(line)).collect();
        for whole in [
            "e\u{301}",
            "⚠️",
            "👩\u{200d}👩\u{200d}👧",
            "🇯🇵",
            "👍🏽",
            "1\u{fe0f}\u{20e3}",
        ] {
            assert!(pieces.contains(&whole), "{whole:?} in {pieces:?}");
        }
        assert_eq!(columns(line), util::width(line));
        let sequence_cut = cut("ab⚠️cd", &[], 3, 4);
        assert_eq!(sequence_cut.plain(), " cd");
    }

    #[test]
    fn colours_stay_on_their_characters_at_any_offset() {
        let line = "let s = \"hi\";";
        let spans = [span(0, 3, Kind::Keyword), span(8, 12, Kind::String)];
        let row = cut(line, &spans, 2, 9);
        let kinds: Vec<(&str, Kind)> = row
            .runs
            .iter()
            .map(|run| (run.text.as_str(), run.kind))
            .collect();
        assert_eq!(
            kinds,
            [
                ("t", Kind::Keyword),
                (" s = ", Kind::Plain),
                ("\"h", Kind::String)
            ]
        );
        assert!(row.more_after);
        let cjk = "日本 \"語\"";
        let cjk_spans = [span(7, 12, Kind::String)];
        let row = cut(cjk, &cjk_spans, 2, 10);
        assert_eq!(row.runs.last().unwrap().text, "\"語\"");
        assert_eq!(row.runs.last().unwrap().kind, Kind::String);
        assert_eq!(row.runs.last().unwrap().column, 3);
    }

    #[test]
    fn wrapping_breaks_at_spaces_and_drops_them_at_the_break() {
        assert_eq!(
            wrapped("the quick brown fox jumps", 10),
            ["the quick", "brown fox", "jumps"]
        );
        assert_eq!(wrapped("", 10), [""]);
        assert_eq!(wrapped("fits", 10), ["fits"]);
        assert_eq!(
            wrapped("    indented words here", 12),
            ["    indented", "words here"]
        );
    }

    #[test]
    fn a_word_longer_than_the_row_is_broken_inside() {
        assert_eq!(
            wrapped("abcdefghijklmnopqrstuvwxyz", 10),
            ["abcdefghij", "klmnopqrst", "uvwxyz"]
        );
        assert_eq!(
            wrapped("ab abcdefghijkl", 5),
            ["ab", "abcde", "fghij", "kl"]
        );
    }

    #[test]
    fn wrapping_may_break_after_a_hyphen_between_letters() {
        assert_eq!(
            wrapped("see github.com/Jenish-Shobhit/codeMap now", 22),
            ["see github.com/Jenish-", "Shobhit/codeMap now"]
        );
        assert_eq!(wrapped("x --flag-y", 7), ["x", "--flag-", "y"]);
        assert_eq!(wrapped("v-1.2.3", 3), ["v-1", ".2.", "3"]);
    }

    #[test]
    fn wrapped_rows_never_split_a_wide_character_and_carry_the_colours_over() {
        assert_eq!(
            wrapped("日本語のテキスト", 5),
            ["日本", "語の", "テキ", "スト"]
        );
        let line = "aa \"bbbb cccc\" dd";
        let spans = [span(3, 14, Kind::String)];
        let rows = rows(line, &spans, 9, Fit::Wrap);
        assert_eq!(
            rows.iter().map(Row::plain).collect::<Vec<_>>(),
            ["aa \"bbbb", "cccc\" dd"]
        );
        assert_eq!(rows[1].runs[0].text, "cccc\"");
        assert_eq!(rows[1].runs[0].kind, Kind::String);
        assert_eq!(rows[1].runs[1].kind, Kind::Plain);
    }

    #[test]
    fn a_character_wider_than_the_row_is_marked_not_drawn() {
        let rows = rows("日x", &[], 1, Fit::Wrap);
        assert_eq!(rows.len(), 2);
        assert!(rows[0].runs.is_empty() && rows[0].more_after);
        assert_eq!(rows[1].plain(), "x");
        assert_eq!(
            wrap_ranges("abc", 0),
            std::iter::once(0..3).collect::<Vec<_>>()
        );
    }

    #[test]
    fn a_mark_with_no_letter_before_it_takes_no_column() {
        let line = "\u{fe0f} fix";
        let row = cut(line, &[], 0, 10);
        assert_eq!((row.end(), row.plain()), (4, line.to_string()));
        let alone = cut("\u{fe0f}", &[], 0, 10);
        assert_eq!((alone.end(), alone.plain()), (0, "\u{fe0f}".to_string()));
        assert_eq!(wrap_ranges(line, 3).len(), 2);
    }

    const AWKWARD: [&str; 16] = [
        "⚠️ fix the build",
        "✔️✔️✔️✔️✔️✔️",
        "1️⃣ first",
        "日本語のテキスト and some words",
        "👩‍👩‍👧 family 👍🏽 ok",
        "🇯🇵🇺🇸🇫🇷",
        "⌚︎ text style",
        "e\u{301}te\u{301}",
        "\u{301}leading mark",
        "a\u{200d}b",
        "\u{1b}[31mred\u{1b}[0m",
        "لا لا لا",
        "                    ",
        "a-b-c-d-e-f-g-h",
        "x",
        "",
    ];

    #[test]
    fn every_row_fits_its_width_at_every_offset() {
        let spans = [span(0, 1, Kind::Keyword)];
        for line in AWKWARD {
            let total = columns(line);
            for width in 0..=total + 2 {
                for from in 0..=total + 1 {
                    let row = cut(line, &spans, from, width);
                    let room = width - usize::from(row.more_after && width > 0);
                    assert!(
                        row.end() <= room,
                        "{line:?} from {from} in {width}: {row:?}"
                    );
                    assert!(from > 0 || !row.more_before, "{line:?} {row:?}");
                    assert!(!row.more_before || !line.trim().is_empty(), "{line:?}");
                }
                let rows = rows(line, &spans, width, Fit::Wrap);
                assert!(!rows.is_empty(), "{line:?} {width}");
                for row in &rows {
                    assert!(
                        width == 0 || row.end() <= width,
                        "{line:?} in {width}: {row:?}"
                    );
                }
            }
        }
    }

    fn boundaries(line: &str) -> Vec<usize> {
        let mut at = vec![0];
        while let Some(&last) = at.last().filter(|&&last| last < line.len()) {
            at.push(cluster_after(line, last));
        }
        at
    }

    #[test]
    fn a_caret_sits_on_the_row_and_column_of_a_wrapped_line() {
        let line = "hello world again";
        let rows = wrap_ranges(line, 8);
        assert_eq!(rows, [0..5, 6..11, 12..17]);
        let spot = |caret| spot_of(line, &rows, caret);
        assert_eq!(spot(0), Spot { row: 0, column: 0 });
        assert_eq!(spot(5), Spot { row: 0, column: 5 }, "before the space");
        assert_eq!(spot(6), Spot { row: 1, column: 0 }, "after the space");
        assert_eq!(spot(17), Spot { row: 2, column: 5 }, "the end of the line");
        assert_eq!(caret_at(line, &rows, Spot { row: 1, column: 3 }), 9);
        assert_eq!(caret_at(line, &rows, Spot { row: 0, column: 40 }), 5);
        assert_eq!(caret_at(line, &rows, Spot { row: 2, column: 40 }), 17);
        assert_eq!(caret_at(line, &rows, Spot { row: 9, column: 0 }), 17);
        let long = "abcdefghij";
        let rows = wrap_ranges(long, 4);
        assert_eq!(rows, [0..4, 4..8, 8..10]);
        assert_eq!(spot_of(long, &rows, 4), Spot { row: 1, column: 0 });
        assert_eq!(
            caret_at(long, &rows, Spot { row: 1, column: 9 }),
            7,
            "a row broken inside a word keeps the caret on its own row"
        );
    }

    #[test]
    fn a_caret_counts_wide_characters_as_two_columns_and_never_splits_a_cluster() {
        let line = "日本語 e\u{301}t\u{e9} 👩‍👩‍👧 ok";
        let rows = wrap_ranges(line, 6);
        for caret in boundaries(line) {
            let spot = spot_of(line, &rows, caret);
            assert!(spot.row < rows.len(), "{caret} {spot:?}");
            assert_eq!(caret_at(line, &rows, spot), caret, "{caret} {spot:?}");
        }
        let three = "日本語";
        let rows = wrap_ranges(three, 6);
        assert_eq!(spot_of(three, &rows, 3), Spot { row: 0, column: 2 });
        assert_eq!(caret_at(three, &rows, Spot { row: 0, column: 3 }), 3);
        assert_eq!(caret_at(three, &rows, Spot { row: 0, column: 4 }), 6);
        let mark = "e\u{301}x";
        assert_eq!(
            cluster_after(mark, 0),
            3,
            "the letter and its mark move together"
        );
        assert_eq!(cluster_before(mark, 3), 0);
        assert_eq!(cluster_after(mark, 3), 4);
        let family = "a👩‍👩‍👧b";
        let after_a = cluster_after(family, 0);
        assert_eq!(cluster_after(family, after_a), family.len() - 1);
        assert_eq!(cluster_before(family, family.len() - 1), 1);
        assert_eq!(cluster_before("", 0), 0);
        assert_eq!(cluster_after("", 0), 0);
    }

    #[test]
    fn every_caret_of_every_awkward_line_goes_to_a_row_and_back() {
        for line in AWKWARD {
            for width in 0..=12 {
                let rows = wrap_ranges(line, width);
                for caret in boundaries(line) {
                    let spot = spot_of(line, &rows, caret);
                    assert!(spot.row < rows.len(), "{line:?} {width} {caret}");
                    let back = caret_at(line, &rows, spot);
                    assert!(line.is_char_boundary(back), "{line:?} {width} {caret}");
                    let again = spot_of(line, &rows, back);
                    assert_eq!(again.row, spot.row, "{line:?} {width} {caret}");
                    assert!(again.column <= spot.column, "{line:?} {width} {caret}");
                    if caret < line.len() {
                        let stepped = cluster_after(line, caret);
                        assert!(stepped > caret, "{line:?} {caret}");
                        assert_eq!(cluster_before(line, stepped), caret, "{line:?}");
                    }
                }
            }
        }
    }

    #[test]
    fn wrapped_rows_hold_every_character_but_the_spaces_at_a_break() {
        for line in AWKWARD {
            for width in 2..=12 {
                let ranges = wrap_ranges(line, width);
                let kept: String = ranges.iter().map(|range| &line[range.clone()]).collect();
                let squeezed = |s: &str| s.replace(' ', "");
                assert_eq!(squeezed(&kept), squeezed(line), "{line:?} in {width}");
                for pair in ranges.windows(2) {
                    assert!(pair[0].end <= pair[1].start, "{line:?} {ranges:?}");
                }
            }
        }
    }
}

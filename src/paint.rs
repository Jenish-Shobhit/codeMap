use std::collections::HashMap;
use std::ops::Range;

use crate::git::diff::gains_a_carriage_return;
use crate::git::{Hunk, LineKind};
use crate::syntax::{self, Highlighter, Kind, Lang, Span};
use crate::ui::text::columns;
use crate::util;
use crate::words;

const MOST_HUNKS: usize = 256;
const MOST_LINES: usize = 400_000;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
struct Key {
    lines: usize,
    len: usize,
    old_start: u32,
    old_lines: u32,
    new_start: u32,
    new_lines: u32,
}

impl Key {
    fn of(hunk: &Hunk) -> Key {
        Key {
            lines: hunk.lines.as_ptr() as usize,
            len: hunk.lines.len(),
            old_start: hunk.old_start,
            old_lines: hunk.old_lines,
            new_start: hunk.new_start,
            new_lines: hunk.new_lines,
        }
    }
}

fn edge_of(path: &str, hunk: &Hunk) -> u64 {
    let mut bytes = Vec::new();
    bytes.extend_from_slice(path.as_bytes());
    bytes.push(0);
    bytes.extend_from_slice(hunk.section.as_bytes());
    for line in [hunk.lines.first(), hunk.lines.last()]
        .into_iter()
        .flatten()
    {
        bytes.push(0);
        bytes.extend_from_slice(line.text.as_bytes());
    }
    util::fnv64(&bytes)
}

struct Side {
    highlighter: Option<Highlighter>,
    fed: usize,
    takes: LineKind,
}

impl Side {
    fn new(lang: Option<Lang>, takes: LineKind) -> Side {
        Side {
            highlighter: lang.map(Highlighter::new),
            fed: 0,
            takes,
        }
    }
}

pub use crate::util::CARRIAGE_RETURN;

struct Painted {
    edge: u64,
    kinds: Vec<LineKind>,
    shown: Vec<String>,
    ending: Vec<Option<usize>>,
    spans: Vec<Option<Vec<Span>>>,
    widths: Vec<Option<usize>>,
    partner: Vec<Option<usize>>,
    marks: Vec<Option<Vec<Range<usize>>>>,
    old: Side,
    new: Side,
}

fn language(path: &str, hunk: &Hunk) -> Option<Lang> {
    let first = match hunk.new_start {
        0 | 1 => hunk
            .lines
            .iter()
            .find(|l| l.kind != LineKind::Del)
            .map_or("", |l| l.text.as_str()),
        _ => "",
    };
    Lang::detect(path, first)
}

fn without_mark(shown: &str, ending: Option<usize>) -> &str {
    &shown[..ending.unwrap_or(shown.len())]
}

fn with_mark(shown: &str, spans: Vec<Span>, ending: Option<usize>) -> Vec<Span> {
    let mut spans = syntax::with_returns_marked(without_mark(shown, ending), spans);
    if let Some(start) = ending {
        spans.push(Span {
            start,
            end: start + CARRIAGE_RETURN.len(),
            kind: Kind::Marker,
        });
    }
    spans
}

impl Painted {
    fn new(path: &str, hunk: &Hunk, edge: u64) -> Painted {
        let lang = language(path, hunk);
        let kinds: Vec<LineKind> = hunk.lines.iter().map(|l| l.kind).collect();
        let mut partner = vec![None; kinds.len()];
        let mut shown: Vec<String> = hunk
            .lines
            .iter()
            .map(|l| util::file_text_line(&l.text))
            .collect();
        let mut ending = vec![None; kinds.len()];
        for (removed, added) in words::pairs(&kinds) {
            partner[removed] = Some(added);
            partner[added] = Some(removed);
            let (old, new) = (&hunk.lines[removed].text, &hunk.lines[added].text);
            let marked = if gains_a_carriage_return(old, new) {
                added
            } else if gains_a_carriage_return(new, old) {
                removed
            } else {
                continue;
            };
            ending[marked] = Some(shown[marked].len());
            shown[marked].push_str(CARRIAGE_RETURN);
        }
        let count = kinds.len();
        Painted {
            edge,
            shown,
            ending,
            kinds,
            spans: vec![None; count],
            widths: vec![None; count],
            partner,
            marks: vec![None; count],
            old: Side::new(lang, LineKind::Del),
            new: Side::new(lang, LineKind::Add),
        }
    }

    fn colour_up_to(&mut self, i: usize) {
        let side = match self.kinds[i] {
            LineKind::Del => &mut self.old,
            _ => &mut self.new,
        };
        let takes = side.takes;
        let Some(highlighter) = side.highlighter.as_mut() else {
            self.spans[i] = Some(with_mark(&self.shown[i], Vec::new(), self.ending[i]));
            return;
        };
        while side.fed <= i {
            let at = side.fed;
            side.fed += 1;
            let kind = self.kinds[at];
            if kind != LineKind::Context && kind != takes {
                continue;
            }
            let spans = highlighter.line(without_mark(&self.shown[at], self.ending[at]));
            let keeps = takes != LineKind::Del || kind == LineKind::Del;
            if keeps && self.spans[at].is_none() {
                self.spans[at] = Some(with_mark(&self.shown[at], spans, self.ending[at]));
            }
        }
        if self.spans[i].is_none() {
            self.spans[i] = Some(with_mark(&self.shown[i], Vec::new(), self.ending[i]));
        }
    }

    fn mark(&mut self, i: usize) {
        if self.marks[i].is_some() {
            return;
        }
        let Some(other) = self.partner[i] else {
            self.marks[i] = Some(Vec::new());
            return;
        };
        let (old, new) = match self.kinds[i] {
            LineKind::Del => (i, other),
            _ => (other, i),
        };
        let found = words::changed(
            without_mark(&self.shown[old], self.ending[old]),
            without_mark(&self.shown[new], self.ending[new]),
        )
        .unwrap_or_default();
        self.marks[old] = Some(found.old);
        self.marks[new] = Some(found.new);
    }

    fn line(&mut self, i: usize) -> Line<'_> {
        if self.spans[i].is_none() {
            self.colour_up_to(i);
        }
        self.mark(i);
        if self.widths[i].is_none() {
            self.widths[i] = Some(columns(&self.shown[i]));
        }
        Line {
            text: &self.shown[i],
            spans: self.spans[i].as_deref().unwrap_or_default(),
            marks: self.marks[i].as_deref().unwrap_or_default(),
            width: self.widths[i].unwrap_or_default(),
        }
    }
}

pub struct Line<'a> {
    pub text: &'a str,
    pub spans: &'a [Span],
    pub marks: &'a [Range<usize>],
    pub width: usize,
}

#[derive(Default)]
pub struct Paint {
    hunks: HashMap<Key, Painted>,
    lines: usize,
}

impl Paint {
    pub fn forget(&mut self) {
        self.hunks.clear();
        self.lines = 0;
    }

    pub fn held(&self) -> usize {
        self.hunks.len()
    }

    fn painted(&mut self, path: &str, hunk: &Hunk) -> Option<&mut Painted> {
        let key = Key::of(hunk);
        let edge = edge_of(path, hunk);
        let fresh = self.hunks.get(&key).is_none_or(|p| p.edge != edge);
        if fresh {
            let too_many = self.hunks.len() >= MOST_HUNKS;
            if too_many || self.lines + hunk.lines.len() > MOST_LINES {
                self.forget();
            }
            if let Some(gone) = self.hunks.insert(key, Painted::new(path, hunk, edge)) {
                self.lines = self.lines.saturating_sub(gone.kinds.len());
            }
            self.lines += hunk.lines.len();
        }
        self.hunks.get_mut(&key)
    }

    pub fn line(&mut self, path: &str, hunk: &Hunk, i: usize) -> Option<Line<'_>> {
        if i >= hunk.lines.len() {
            return None;
        }
        self.painted(path, hunk).map(|p| p.line(i))
    }

    pub fn text(&mut self, path: &str, hunk: &Hunk, i: usize) -> Option<&str> {
        if i >= hunk.lines.len() {
            return None;
        }
        self.painted(path, hunk).map(|p| p.shown[i].as_str())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::git::diff;
    use crate::syntax::Kind;

    const STRING_ACROSS_LINES: &str = "diff --git a/a.rs b/a.rs
--- a/a.rs
+++ b/a.rs
@@ -1,4 +1,4 @@
 fn main() {
-    let s = \"old
+    let s = r#\"new
     still inside\";
 }
";

    fn kinds_of(line: &Line) -> Vec<(String, Kind)> {
        line.spans
            .iter()
            .map(|s| (line.text[s.range()].to_string(), s.kind))
            .collect()
    }

    #[test]
    fn each_side_is_coloured_as_its_own_file() {
        let files = diff::parse(STRING_ACROSS_LINES);
        let hunk = &files[0].hunks[0];
        let mut paint = Paint::default();
        let removed = paint.line("a.rs", hunk, 1).map(|l| kinds_of(&l)).unwrap();
        assert!(
            removed.contains(&("let".to_string(), Kind::Keyword)),
            "{removed:?}"
        );
        let inside = paint.line("a.rs", hunk, 3).map(|l| kinds_of(&l)).unwrap();
        assert_eq!(inside[0].1, Kind::String, "{inside:?}");
        let first = paint.line("a.rs", hunk, 0).map(|l| kinds_of(&l)).unwrap();
        assert!(
            first.contains(&("fn".to_string(), Kind::Keyword)),
            "{first:?}"
        );
    }

    #[test]
    fn changed_words_sit_on_the_drawn_text() {
        let text = "diff --git a/a.py b/a.py\n--- a/a.py\n+++ b/a.py\n@@ -1,2 +1,2 @@\n-x\t= compute(1)\n+x\t= compute(2)\n same\n";
        let files = diff::parse(text);
        let hunk = &files[0].hunks[0];
        let mut paint = Paint::default();
        let line = paint.line("a.py", hunk, 1).unwrap();
        assert_eq!(line.text, "x   = compute(2)");
        let marked: Vec<&str> = line.marks.iter().map(|r| &line.text[r.clone()]).collect();
        assert_eq!(marked, ["2"]);
        assert_eq!(line.width, 16);
        assert!(paint.line("a.py", hunk, 9).is_none());
    }

    #[test]
    fn a_hunk_is_coloured_once_and_forgotten_on_request() {
        let files = diff::parse(STRING_ACROSS_LINES);
        let hunk = &files[0].hunks[0];
        let mut paint = Paint::default();
        paint.line("a.rs", hunk, 4);
        paint.line("a.rs", hunk, 2);
        assert_eq!(paint.held(), 1);
        let other = diff::parse(STRING_ACROSS_LINES);
        paint.line("a.rs", &other[0].hunks[0], 0);
        assert_eq!(paint.held(), 2);
        paint.forget();
        assert_eq!(paint.held(), 0);
    }

    #[test]
    fn the_text_of_a_line_is_the_text_it_is_drawn_with() {
        let files = diff::parse(STRING_ACROSS_LINES);
        let hunk = &files[0].hunks[0];
        let mut paint = Paint::default();
        let text = paint.text("a.rs", hunk, 3).map(str::to_string);
        assert_eq!(text.as_deref(), Some("    still inside\";"));
        let drawn = paint.line("a.rs", hunk, 3).map(|l| l.text.to_string());
        assert_eq!(drawn, text);
        assert!(paint.text("a.rs", hunk, 9).is_none());
    }

    #[test]
    fn a_file_without_a_known_language_still_has_its_words_marked() {
        let text = "diff --git a/notes b/notes\n--- a/notes\n+++ b/notes\n@@ -1 +1 @@\n-the old way to go\n+the new way to go\n";
        let files = diff::parse(text);
        let mut paint = Paint::default();
        let line = paint.line("notes", &files[0].hunks[0], 0).unwrap();
        assert!(line.spans.is_empty());
        assert_eq!(&line.text[line.marks[0].clone()], "old");
    }
}

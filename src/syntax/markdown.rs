use std::collections::HashMap;

use super::scan::{at, byte, find, is_blank, run_end, skip_blanks, Positions};
use super::yaml::Yaml;
use super::{Highlighter, Kind, Lang, Out};

enum State {
    Start,
    Text,
    FrontMatter(Yaml),
    Fence {
        mark: u8,
        length: usize,
        inner: Option<Box<Highlighter>>,
    },
    Comment,
}

pub(super) struct Markdown {
    state: State,
}

impl Markdown {
    pub fn new() -> Markdown {
        Markdown {
            state: State::Start,
        }
    }

    pub fn line(&mut self, t: &str, out: &mut Out) {
        let b = t.as_bytes();
        match std::mem::replace(&mut self.state, State::Text) {
            State::Start if t.trim_end() == "---" => {
                out.push(0, 3, Kind::Marker);
                self.state = State::FrontMatter(Yaml::default());
            }
            State::Start | State::Text => self.block(t, out),
            State::FrontMatter(mut yaml) => {
                if matches!(t.trim_end(), "---" | "...") {
                    out.push(0, 3, Kind::Marker);
                } else {
                    yaml.line(t, out);
                    self.state = State::FrontMatter(yaml);
                }
            }
            State::Fence {
                mark,
                length,
                mut inner,
            } => {
                if closes_fence(b, mark, length) {
                    out.push(0, b.len(), Kind::Marker);
                    return;
                }
                match inner.as_mut() {
                    Some(inner) => inner.feed(t, out),
                    None => out.push(skip_blanks(b, 0), b.len(), Kind::Code),
                }
                self.state = State::Fence {
                    mark,
                    length,
                    inner,
                };
            }
            State::Comment => {
                let end = find(b, 0, b"-->").map(|k| k + 3);
                out.push(0, end.unwrap_or(b.len()), Kind::Comment);
                match end {
                    Some(end) => Inline::new(b).scan(self, end, out),
                    None => self.state = State::Comment,
                }
            }
        }
    }

    fn block(&mut self, t: &str, out: &mut Out) {
        let b = t.as_bytes();
        let indent = skip_blanks(b, 0);
        if indent == b.len() {
            return;
        }
        if indent < 4 {
            if let Some(fence) = opens_fence(t, indent) {
                out.push(indent, b.len(), Kind::Marker);
                self.state = fence;
                return;
            }
            if is_heading(b, indent) || is_underline(b, indent) {
                out.push(indent, b.len(), Kind::Heading);
                return;
            }
            if is_rule(b, indent, b'-') || is_rule(b, indent, b'*') || is_rule(b, indent, b'_') {
                out.push(indent, b.len(), Kind::Marker);
                return;
            }
            if is_table_delimiter(b, indent) {
                out.push(indent, b.len(), Kind::Marker);
                return;
            }
            if let Some(end) = reference_definition(b, indent) {
                out.push(indent, end, Kind::Link);
                Inline::new(b).scan(self, end, out);
                return;
            }
        }
        let mut i = indent;
        loop {
            if byte(b, i) == b'>' {
                out.push(i, i + 1, Kind::Marker);
                i = skip_blanks(b, i + 1);
                continue;
            }
            if let Some(end) = list_mark(b, i) {
                out.push(i, end, Kind::Marker);
                i = skip_blanks(b, end);
                continue;
            }
            break;
        }
        if is_heading(b, i) {
            out.push(i, b.len(), Kind::Heading);
            return;
        }
        let pipes = byte(b, i) == b'|';
        let mut inline = Inline::new(b);
        inline.pipes = pipes;
        inline.scan(self, i, out);
    }
}

fn opens_fence(t: &str, indent: usize) -> Option<State> {
    let b = t.as_bytes();
    let mark = byte(b, indent);
    if mark != b'`' && mark != b'~' {
        return None;
    }
    let length = run_end(b, indent, mark) - indent;
    if length < 3 {
        return None;
    }
    let info = t.get(indent + length..).unwrap_or("").trim();
    if mark == b'`' && info.contains('`') {
        return None;
    }
    let inner = Lang::from_name(info)
        .filter(|lang| *lang != Lang::Markdown)
        .map(|lang| Box::new(Highlighter::new(lang)));
    Some(State::Fence {
        mark,
        length,
        inner,
    })
}

fn closes_fence(b: &[u8], mark: u8, length: usize) -> bool {
    let indent = skip_blanks(b, 0);
    let end = run_end(b, indent, mark);
    indent < 4 && end - indent >= length && skip_blanks(b, end) == b.len()
}

fn is_heading(b: &[u8], i: usize) -> bool {
    let end = run_end(b, i, b'#');
    (1..=6).contains(&(end - i)) && (end == b.len() || is_blank(b[end]))
}

fn is_underline(b: &[u8], i: usize) -> bool {
    let end = run_end(b, i, b'=');
    end > i && skip_blanks(b, end) == b.len()
}

fn is_rule(b: &[u8], i: usize, mark: u8) -> bool {
    let rest = &b[i.min(b.len())..];
    let marks = rest.iter().filter(|c| **c == mark).count();
    marks >= 3 && rest.iter().all(|c| *c == mark || is_blank(*c))
}

fn is_table_delimiter(b: &[u8], i: usize) -> bool {
    let row = &b[i..];
    let has_dash = row.contains(&b'-');
    let has_pipe = row.contains(&b'|');
    has_dash
        && has_pipe
        && row
            .iter()
            .all(|c| matches!(c, b'|' | b'-' | b':') || is_blank(*c))
}

fn reference_definition(b: &[u8], i: usize) -> Option<usize> {
    if byte(b, i) != b'[' || byte(b, i + 1) == b'^' {
        return None;
    }
    let close = find(b, i + 1, b"]")?;
    if byte(b, close + 1) != b':' || close == i + 1 {
        return None;
    }
    let target = skip_blanks(b, close + 2);
    if target == b.len() {
        return None;
    }
    let mut end = target;
    while end < b.len() && !is_blank(b[end]) {
        end += 1;
    }
    Some(end)
}

fn list_mark(b: &[u8], i: usize) -> Option<usize> {
    let after_mark = match byte(b, i) {
        b'-' | b'*' | b'+' => i + 1,
        c if c.is_ascii_digit() => {
            let digits_end = (i..b.len().min(i + 9))
                .find(|&k| !b[k].is_ascii_digit())
                .unwrap_or(b.len().min(i + 9));
            if !matches!(byte(b, digits_end), b'.' | b')') {
                return None;
            }
            digits_end + 1
        }
        _ => return None,
    };
    if after_mark != b.len() && !is_blank(b[after_mark]) {
        return None;
    }
    let boxed = skip_blanks(b, after_mark);
    let checkbox = at(b, boxed, b"[ ]") || at(b, boxed, b"[x]") || at(b, boxed, b"[X]");
    if checkbox && (boxed + 3 == b.len() || is_blank(byte(b, boxed + 3))) {
        return Some(boxed + 3);
    }
    Some(after_mark)
}

struct Runs {
    starts: Vec<usize>,
    lengths: Vec<usize>,
    next_same: Vec<Option<usize>>,
    next_double: Vec<Option<usize>>,
}

impl Runs {
    fn of(b: &[u8], mark: u8) -> Runs {
        let mut starts = Vec::new();
        let mut lengths = Vec::new();
        let mut i = 0;
        while i < b.len() {
            if b[i] == mark {
                let end = run_end(b, i, mark);
                starts.push(i);
                lengths.push(end - i);
                i = end;
            } else {
                i += 1;
            }
        }
        let mut next_same = vec![None; starts.len()];
        let mut next_double = vec![None; starts.len()];
        let mut last_of_length: HashMap<usize, usize> = HashMap::new();
        let mut last_double = None;
        for r in (0..starts.len()).rev() {
            next_same[r] = last_of_length.insert(lengths[r], r);
            next_double[r] = last_double;
            if lengths[r] >= 2 {
                last_double = Some(r);
            }
        }
        Runs {
            starts,
            lengths,
            next_same,
            next_double,
        }
    }

    fn starting_at(&self, i: usize) -> Option<usize> {
        self.starts.binary_search(&i).ok()
    }

    fn span_of(&self, run: usize) -> (usize, usize) {
        (self.starts[run], self.starts[run] + self.lengths[run])
    }
}

struct Inline<'b> {
    b: &'b [u8],
    pipes: bool,
    brackets: Option<Positions>,
    parens: Option<Positions>,
    angles: Option<Positions>,
    spaces: Option<Positions>,
    ticks: Option<Runs>,
    stars: Option<Runs>,
    unders: Option<Runs>,
}

impl<'b> Inline<'b> {
    fn new(b: &'b [u8]) -> Inline<'b> {
        Inline {
            b,
            pipes: false,
            brackets: None,
            parens: None,
            angles: None,
            spaces: None,
            ticks: None,
            stars: None,
            unders: None,
        }
    }

    fn scan(&mut self, markdown: &mut Markdown, from: usize, out: &mut Out) {
        let b = self.b;
        let mut i = from;
        while i < b.len() {
            let c = b[i];
            let next = match c {
                b'\\' if byte(b, i + 1).is_ascii_punctuation() => Some(i + 2),
                b'`' => Some(self.code(i, out)),
                b'*' | b'_' => Some(self.bold(i, c, out)),
                b'!' if byte(b, i + 1) == b'[' => self.link(i, i + 1, out),
                b'[' => self.link(i, i, out),
                b'<' => self.angle(markdown, i, out),
                b'h' if i == 0 || !b[i - 1].is_ascii_alphanumeric() => self.bare_url(i, out),
                b'|' if self.pipes => {
                    out.push(i, i + 1, Kind::Marker);
                    Some(i + 1)
                }
                _ => None,
            };
            i = next.unwrap_or(i + 1);
        }
    }

    fn code(&mut self, i: usize, out: &mut Out) -> usize {
        let b = self.b;
        let length = run_end(b, i, b'`') - i;
        let ticks = self.ticks.get_or_insert_with(|| Runs::of(b, b'`'));
        let closer = ticks
            .starting_at(i)
            .and_then(|run| ticks.next_same[run])
            .map(|run| ticks.span_of(run));
        match closer {
            Some((_, end)) => {
                out.push(i, end, Kind::Code);
                end
            }
            None => i + length,
        }
    }

    fn bold(&mut self, i: usize, mark: u8, out: &mut Out) -> usize {
        let b = self.b;
        let length = run_end(b, i, mark) - i;
        let word_inside = mark == b'_' && i > 0 && b[i - 1].is_ascii_alphanumeric();
        if length < 2 || word_inside || matches!(byte(b, i + length), b' ' | 0) {
            return i + length;
        }
        let runs = match mark {
            b'*' => self.stars.get_or_insert_with(|| Runs::of(b, b'*')),
            _ => self.unders.get_or_insert_with(|| Runs::of(b, b'_')),
        };
        let closer = runs
            .starting_at(i)
            .and_then(|run| runs.next_double[run])
            .map(|run| runs.span_of(run));
        match closer {
            Some((start, end)) if b[start - 1] != b' ' => {
                out.push(i, end, Kind::Bold);
                end
            }
            _ => i + length,
        }
    }

    fn link(&mut self, start: usize, open: usize, out: &mut Out) -> Option<usize> {
        let b = self.b;
        let text_end = if at(b, open + 1, b"![") {
            let image_end = self.destination_end(open + 2)?;
            (byte(b, image_end) == b']').then_some(image_end)?
        } else {
            self.brackets
                .get_or_insert_with(|| Positions::of(b, b']'))
                .next(open + 1)?
        };
        let end = match byte(b, text_end + 1) {
            b'(' => self
                .parens
                .get_or_insert_with(|| Positions::of(b, b')'))
                .next(text_end + 2)?,
            b'[' => self
                .brackets
                .get_or_insert_with(|| Positions::of(b, b']'))
                .next(text_end + 2)?,
            _ => return None,
        };
        out.push(start, end + 1, Kind::Link);
        Some(end + 1)
    }

    fn destination_end(&mut self, open: usize) -> Option<usize> {
        let b = self.b;
        let text_end = self
            .brackets
            .get_or_insert_with(|| Positions::of(b, b']'))
            .next(open + 1)?;
        if byte(b, text_end + 1) != b'(' {
            return None;
        }
        let close = self
            .parens
            .get_or_insert_with(|| Positions::of(b, b')'))
            .next(text_end + 2)?;
        Some(close + 1)
    }

    fn angle(&mut self, markdown: &mut Markdown, i: usize, out: &mut Out) -> Option<usize> {
        let b = self.b;
        if at(b, i, b"<!--") {
            return Some(match find(b, i + 4, b"-->") {
                Some(k) => {
                    out.push(i, k + 3, Kind::Comment);
                    k + 3
                }
                None => {
                    out.push(i, b.len(), Kind::Comment);
                    markdown.state = State::Comment;
                    b.len()
                }
            });
        }
        let scheme_end = (i + 1..b.len().min(i + 34)).find(|&k| !b[k].is_ascii_alphanumeric())?;
        if scheme_end == i + 1 || byte(b, scheme_end) != b':' {
            return None;
        }
        let close = self
            .angles
            .get_or_insert_with(|| Positions::of(b, b'>'))
            .next(scheme_end)?;
        let space = self
            .spaces
            .get_or_insert_with(|| Positions::of(b, b' '))
            .next(scheme_end);
        if space.is_some_and(|space| space < close) {
            return None;
        }
        out.push(i, close + 1, Kind::Link);
        Some(close + 1)
    }

    fn bare_url(&mut self, i: usize, out: &mut Out) -> Option<usize> {
        let b = self.b;
        let scheme = if at(b, i, b"https://") {
            8
        } else if at(b, i, b"http://") {
            7
        } else {
            return None;
        };
        let mut end = i + scheme;
        while end < b.len() && !is_blank(b[end]) && b[end] != b'<' {
            end += 1;
        }
        while end > i + scheme
            && matches!(
                b[end - 1],
                b'.' | b',' | b':' | b';' | b'!' | b'?' | b')' | b'*' | b'_' | b'"' | b'\''
            )
        {
            end -= 1;
        }
        if end == i + scheme {
            return None;
        }
        out.push(i, end, Kind::Link);
        Some(end)
    }
}

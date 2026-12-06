use super::super::scan::{at, byte, close_of, is_blank, skip_blanks};
use super::super::{Kind, Out};
use super::{Before, Code};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Jsx {
    Children,
    Tag { closing: bool, named: bool },
    Expression { depth: u32 },
}

const DEEPEST: usize = 1024;

fn is_name_byte(c: u8) -> bool {
    c.is_ascii_alphanumeric() || matches!(c, b'_' | b'$' | b'-' | b'.' | b':')
}

fn name_end(b: &[u8], mut i: usize) -> usize {
    while i < b.len() && is_name_byte(b[i]) {
        i += 1;
    }
    i
}

impl Code {
    pub(super) fn jsx_step(
        &mut self,
        t: &str,
        i: usize,
        top: Jsx,
        first: usize,
        out: &mut Out,
    ) -> usize {
        match top {
            Jsx::Children => self.children(t.as_bytes(), i, out),
            Jsx::Tag { closing, named } => self.tag(t.as_bytes(), i, closing, named, out),
            Jsx::Expression { depth } => self.expression(t, i, depth, first, out),
        }
    }

    pub(super) fn jsx_start(&mut self, b: &[u8], i: usize, out: &mut Out) -> Option<usize> {
        let next = byte(b, i + 1);
        if next == b'>' {
            out.push(i, i + 2, Kind::Marker);
            self.enter(Jsx::Children);
            return Some(i + 2);
        }
        if !next.is_ascii_alphabetic() {
            return None;
        }
        let after = skip_blanks(b, name_end(b, i + 1));
        if byte(b, after) == b',' || at(b, after, b"extends ") {
            return None;
        }
        out.push(i, i + 1, Kind::Marker);
        self.enter(Jsx::Tag {
            closing: false,
            named: false,
        });
        Some(i + 1)
    }

    pub(super) fn leave_jsx_at_top_level(&mut self, t: &str) {
        let b = t.as_bytes();
        let word = b.iter().take_while(|c| c.is_ascii_alphabetic()).count();
        let starts_code = word > 0
            && t.get(..word)
                .is_some_and(|w| self.spec.keywords.contains(&w));
        if starts_code {
            self.jsx.clear();
        }
    }

    fn enter(&mut self, part: Jsx) {
        if self.jsx.len() < DEEPEST {
            self.jsx.push(part);
        }
    }

    fn set_top(&mut self, part: Jsx) {
        if let Some(top) = self.jsx.last_mut() {
            *top = part;
        }
    }

    fn leave(&mut self) {
        self.jsx.pop();
        if self.jsx.is_empty() {
            self.before = Before::Value;
        }
    }

    fn children(&mut self, b: &[u8], i: usize, out: &mut Out) -> usize {
        match (b[i], byte(b, i + 1)) {
            (b'{', _) => {
                self.enter(Jsx::Expression { depth: 1 });
                self.before = Before::Operator;
                i + 1
            }
            (b'<', b'/') => {
                out.push(i, i + 2, Kind::Marker);
                self.enter(Jsx::Tag {
                    closing: true,
                    named: false,
                });
                i + 2
            }
            (b'<', b'>') => {
                out.push(i, i + 2, Kind::Marker);
                self.enter(Jsx::Children);
                i + 2
            }
            (b'<', next) if next.is_ascii_alphabetic() => {
                out.push(i, i + 1, Kind::Marker);
                self.enter(Jsx::Tag {
                    closing: false,
                    named: false,
                });
                i + 1
            }
            _ => b[i + 1..]
                .iter()
                .position(|c| matches!(c, b'<' | b'{'))
                .map_or(b.len(), |k| i + 1 + k),
        }
    }

    fn tag(&mut self, b: &[u8], i: usize, closing: bool, named: bool, out: &mut Out) -> usize {
        let c = b[i];
        if is_blank(c) {
            return i + 1;
        }
        if c == b'/' && byte(b, i + 1) == b'>' {
            out.push(i, i + 2, Kind::Marker);
            self.leave();
            return i + 2;
        }
        if c == b'>' {
            out.push(i, i + 1, Kind::Marker);
            self.jsx.pop();
            if closing {
                self.leave();
            } else {
                self.enter(Jsx::Children);
            }
            return i + 1;
        }
        if c == b'{' {
            self.enter(Jsx::Expression { depth: 1 });
            self.before = Before::Operator;
            return i + 1;
        }
        if c == b'"' || c == b'\'' {
            let end = close_of(b, i + 1, &[c], false).unwrap_or(b.len());
            out.push(i, end, Kind::String);
            return end;
        }
        if !is_name_byte(c) {
            return i + 1;
        }
        let end = name_end(b, i);
        let kind = match (named, c.is_ascii_uppercase()) {
            (false, true) => Kind::Type,
            (false, false) => Kind::Keyword,
            (true, _) => Kind::Key,
        };
        out.push(i, end, kind);
        self.set_top(Jsx::Tag {
            closing,
            named: true,
        });
        end
    }

    fn expression(&mut self, t: &str, i: usize, depth: u32, first: usize, out: &mut Out) -> usize {
        match t.as_bytes()[i] {
            b'{' => {
                self.set_top(Jsx::Expression {
                    depth: depth.saturating_add(1),
                });
                self.before = Before::Operator;
                i + 1
            }
            b'}' if depth <= 1 => {
                self.jsx.pop();
                i + 1
            }
            b'}' => {
                self.set_top(Jsx::Expression { depth: depth - 1 });
                self.before = Before::Value;
                i + 1
            }
            _ => self.token(t, i, first, out),
        }
    }
}

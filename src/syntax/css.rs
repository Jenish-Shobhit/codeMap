use super::scan::{at, at_ignoring_case, byte, close_of, find, skip_blanks, Positions};
use super::{Kind, Out};

#[derive(Debug, Default)]
pub(super) struct Css {
    depth: u32,
    in_comment: bool,
}

fn is_name_start(c: u8) -> bool {
    c.is_ascii_alphabetic() || c == b'_' || c >= 0x80
}

fn is_name_byte(c: u8) -> bool {
    c.is_ascii_alphanumeric() || c == b'_' || c == b'-' || c >= 0x80
}

fn names_after(mark: u8, next: u8) -> bool {
    match mark {
        b'#' => is_name_byte(next),
        _ => is_name_start(next) || next == b'-',
    }
}

fn name_end(b: &[u8], mut i: usize) -> usize {
    while i < b.len() && is_name_byte(b[i]) {
        i += 1;
    }
    i
}

impl Css {
    pub fn line(&mut self, t: &str, out: &mut Out) {
        let b = t.as_bytes();
        let mut i = 0;
        if self.in_comment {
            i = self.comment(b, 0, 0, out);
        }
        let mut ends: Option<Ends> = None;
        while i < b.len() {
            let c = b[i];
            i = match c {
                b'/' if at(b, i, b"/*") => self.comment(b, i, i + 2, out),
                b'"' | b'\'' => {
                    let end = close_of(b, i + 1, &[c], true).unwrap_or(b.len());
                    out.push(i, end, Kind::String);
                    end
                }
                b'{' => {
                    self.depth = self.depth.saturating_add(1);
                    i + 1
                }
                b'}' => {
                    self.depth = self.depth.saturating_sub(1);
                    i + 1
                }
                b'@' if is_name_start(byte(b, i + 1)) || byte(b, i + 1) == b'-' => {
                    let end = name_end(b, i + 1);
                    out.push(i, end, Kind::Keyword);
                    end
                }
                b'!' if at_ignoring_case(b, skip_blanks(b, i + 1), b"important") => {
                    let end = skip_blanks(b, i + 1) + "important".len();
                    out.push(i, end, Kind::Keyword);
                    end
                }
                b'#' | b'.' if names_after(c, byte(b, i + 1)) => {
                    let end = name_end(b, i + 1);
                    let selects = self.depth == 0
                        || ends
                            .get_or_insert_with(|| Ends::of(b))
                            .selector_continues(i);
                    let kind = match (selects, c) {
                        (true, _) => Kind::Type,
                        (false, b'#') => Kind::Number,
                        (false, _) => Kind::Plain,
                    };
                    out.push(i, end, kind);
                    end
                }
                b'0'..=b'9' => self.number(b, i, out),
                b'.' | b'-' | b'+' if byte(b, i + 1).is_ascii_digit() => self.number(b, i, out),
                c if is_name_start(c) || (c == b'-' && is_name_byte(byte(b, i + 1))) => {
                    let end = name_end(b, i + 1);
                    let after = skip_blanks(b, end);
                    let kind = if byte(b, after) == b'(' {
                        Kind::Call
                    } else if self.depth > 0
                        && byte(b, after) == b':'
                        && !ends
                            .get_or_insert_with(|| Ends::of(b))
                            .selector_continues(after)
                    {
                        Kind::Key
                    } else {
                        Kind::Plain
                    };
                    out.push(i, end, kind);
                    end
                }
                _ => i + 1,
            };
        }
    }

    fn number(&mut self, b: &[u8], i: usize, out: &mut Out) -> usize {
        let mut end = i + 1;
        while end < b.len() && (b[end].is_ascii_digit() || b[end] == b'.') {
            end += 1;
        }
        while end < b.len() && (b[end].is_ascii_alphabetic() || b[end] == b'%') {
            end += 1;
        }
        out.push(i, end, Kind::Number);
        end
    }

    fn comment(&mut self, b: &[u8], start: usize, from: usize, out: &mut Out) -> usize {
        match find(b, from, b"*/") {
            Some(k) => {
                out.push(start, k + 2, Kind::Comment);
                self.in_comment = false;
                k + 2
            }
            None => {
                out.push(start, b.len(), Kind::Comment);
                self.in_comment = true;
                b.len()
            }
        }
    }
}

struct Ends {
    opens: Positions,
    semicolons: Positions,
    closes: Positions,
}

impl Ends {
    fn of(b: &[u8]) -> Ends {
        Ends {
            opens: Positions::of(b, b'{'),
            semicolons: Positions::of(b, b';'),
            closes: Positions::of(b, b'}'),
        }
    }

    fn selector_continues(&self, from: usize) -> bool {
        let Some(open) = self.opens.next(from) else {
            return false;
        };
        let before = |end: Option<usize>| end.is_none_or(|end| open < end);
        before(self.semicolons.next(from)) && before(self.closes.next(from))
    }
}

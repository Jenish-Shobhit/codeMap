use super::scan::{at, byte, close_of, find, is_blank, skip_blanks};
use super::{Kind, Out};

#[derive(Debug, Default)]
pub(super) struct Toml {
    open_string: Option<(&'static str, bool)>,
    open_arrays: u32,
}

impl Toml {
    pub fn line(&mut self, t: &str, out: &mut Out) {
        let b = t.as_bytes();
        let mut i = 0;
        if let Some((close, escapes)) = self.open_string.take() {
            match close_of(b, 0, close.as_bytes(), escapes) {
                Some(end) => {
                    out.push(0, end, Kind::String);
                    i = end;
                }
                None => {
                    out.push(0, b.len(), Kind::String);
                    self.open_string = Some((close, escapes));
                    return;
                }
            }
        } else {
            i = skip_blanks(b, i);
            if byte(b, i) == b'[' && (self.open_arrays == 0 || is_plain_header(b, i)) {
                self.open_arrays = 0;
                let close: &[u8] = if byte(b, i + 1) == b'[' { b"]]" } else { b"]" };
                let end = find(b, i + 1, close).map_or(b.len(), |k| k + close.len());
                out.push(i, end, Kind::Heading);
                i = end;
            } else if self.open_arrays == 0 {
                i = key(b, i, out);
            }
        }
        self.values(b, i, out);
    }

    fn values(&mut self, b: &[u8], from: usize, out: &mut Out) {
        let mut i = from;
        while i < b.len() {
            let c = b[i];
            i = match c {
                b' ' | b'\t' => i + 1,
                b'#' => {
                    out.push(i, b.len(), Kind::Comment);
                    b.len()
                }
                b'"' if at(b, i, b"\"\"\"") => self.string(b, i, 3, "\"\"\"", true, out),
                b'\'' if at(b, i, b"'''") => self.string(b, i, 3, "'''", false, out),
                b'"' => self.string(b, i, 1, "\"", true, out),
                b'\'' => self.string(b, i, 1, "'", false, out),
                b'{' | b',' => key(b, i + 1, out),
                b'[' => {
                    self.open_arrays = self.open_arrays.saturating_add(1);
                    i + 1
                }
                b']' => {
                    self.open_arrays = self.open_arrays.saturating_sub(1);
                    i + 1
                }
                b'+' | b'-' | b'0'..=b'9' => {
                    let end = value_end(b, i);
                    out.push(i, end, Kind::Number);
                    end.max(i + 1)
                }
                c if c.is_ascii_alphabetic() => {
                    let end = value_end(b, i);
                    let kind = match &b[i..end] {
                        b"true" | b"false" => Kind::Constant,
                        b"inf" | b"nan" => Kind::Number,
                        _ => Kind::Plain,
                    };
                    out.push(i, end, kind);
                    end
                }
                _ => i + 1,
            };
        }
    }

    fn string(
        &mut self,
        b: &[u8],
        i: usize,
        quotes: usize,
        close: &'static str,
        escapes: bool,
        out: &mut Out,
    ) -> usize {
        match close_of(b, i + quotes, close.as_bytes(), escapes) {
            Some(end) => {
                out.push(i, end, Kind::String);
                end
            }
            None => {
                out.push(i, b.len(), Kind::String);
                if quotes == 3 {
                    self.open_string = Some((close, escapes));
                }
                b.len()
            }
        }
    }
}

fn key(b: &[u8], from: usize, out: &mut Out) -> usize {
    let i = skip_blanks(b, from);
    let mut k = i;
    let mut end = i;
    while k < b.len() {
        match b[k] {
            b'=' if end > i => {
                out.push(i, end, Kind::Key);
                return k;
            }
            b'"' | b'\'' => {
                let Some(close) = close_of(b, k + 1, &b[k..k + 1], b[k] == b'"') else {
                    return i;
                };
                k = close;
                end = close;
            }
            c if c.is_ascii_alphanumeric() || c == b'_' || c == b'-' || c >= 0x80 => {
                k += 1;
                end = k;
            }
            b'.' => {
                k += 1;
                end = k;
            }
            c if is_blank(c) => k += 1,
            _ => return i,
        }
    }
    i
}

fn is_plain_header(b: &[u8], i: usize) -> bool {
    let open = if byte(b, i + 1) == b'[' { i + 2 } else { i + 1 };
    let mut end = open;
    while end < b.len() && (b[end].is_ascii_alphanumeric() || matches!(b[end], b'_' | b'-' | b'.'))
    {
        end += 1;
    }
    let name = &b[open..end];
    let starts_with_letter = name
        .first()
        .is_some_and(|c| c.is_ascii_alphabetic() || *c == b'_');
    let closed = run_end_of_close(b, end) == open - i;
    let rest = skip_blanks(b, end + (open - i));
    starts_with_letter
        && closed
        && !matches!(name, b"true" | b"false" | b"inf" | b"nan")
        && (rest == b.len() || b[rest] == b'#')
}

fn run_end_of_close(b: &[u8], from: usize) -> usize {
    let mut k = from;
    while byte(b, k) == b']' {
        k += 1;
    }
    k - from
}

fn value_end(b: &[u8], mut i: usize) -> usize {
    while i < b.len()
        && (b[i].is_ascii_alphanumeric() || matches!(b[i], b'_' | b':' | b'.' | b'+' | b'-'))
    {
        i += 1;
    }
    i
}

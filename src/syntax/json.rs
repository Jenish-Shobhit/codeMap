use super::scan::{at, close_of, find, skip_blanks};
use super::{Kind, Out};

#[derive(Debug, Default)]
pub(super) struct Json {
    in_comment: bool,
}

impl Json {
    pub fn line(&mut self, t: &str, out: &mut Out) {
        let b = t.as_bytes();
        let mut i = 0;
        if self.in_comment {
            i = self.comment(b, 0, 0, out);
        }
        while i < b.len() {
            let c = b[i];
            i = match c {
                b'/' if at(b, i, b"//") => {
                    out.push(i, b.len(), Kind::Comment);
                    b.len()
                }
                b'/' if at(b, i, b"/*") => self.comment(b, i, i + 2, out),
                b'"' => {
                    let end = close_of(b, i + 1, b"\"", true).unwrap_or(b.len());
                    let after = skip_blanks(b, end);
                    let kind = if b.get(after) == Some(&b':') {
                        Kind::Key
                    } else {
                        Kind::String
                    };
                    out.push(i, end, kind);
                    end
                }
                b'-' | b'0'..=b'9' => {
                    let mut end = i + 1;
                    while end < b.len()
                        && (b[end].is_ascii_digit()
                            || matches!(b[end], b'.' | b'e' | b'E' | b'+' | b'-'))
                    {
                        end += 1;
                    }
                    out.push(i, end, Kind::Number);
                    end
                }
                c if c.is_ascii_alphabetic() => {
                    let mut end = i + 1;
                    while end < b.len() && b[end].is_ascii_alphanumeric() {
                        end += 1;
                    }
                    let kind = match &b[i..end] {
                        b"true" | b"false" | b"null" => Kind::Constant,
                        b"NaN" | b"Infinity" => Kind::Number,
                        _ => Kind::Plain,
                    };
                    out.push(i, end, kind);
                    end
                }
                _ => i + 1,
            };
        }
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

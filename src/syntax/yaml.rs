use super::scan::{at, byte, close_of, is_blank, skip_blanks};
use super::{Kind, Out};

#[derive(Debug, Default)]
pub(super) struct Yaml {
    block_above: Option<usize>,
}

const INDICATORS: &[u8] = b"[]{},#&*!|>%@`";

impl Yaml {
    pub fn line(&mut self, t: &str, out: &mut Out) {
        let b = t.as_bytes();
        let indent = skip_blanks(b, 0);
        if let Some(parent) = self.block_above {
            if indent == b.len() {
                return;
            }
            if indent > parent {
                out.push(indent, b.len(), Kind::String);
                return;
            }
            self.block_above = None;
        }
        if indent == b.len() {
            return;
        }
        if indent == 0 && (at(b, 0, b"---") || at(b, 0, b"...")) && matches!(byte(b, 3), 0 | b' ') {
            out.push(0, 3, Kind::Marker);
            self.value(b, 3, 0, out);
            return;
        }
        if indent == 0 && b[0] == b'%' {
            out.push(0, b.len(), Kind::Comment);
            return;
        }
        let mut i = indent;
        let mut node = indent;
        while matches!(b[i], b'-' | b'?') && matches!(byte(b, i + 1), 0 | b' ' | b'\t') {
            out.push(i, i + 1, Kind::Marker);
            node = i;
            i = skip_blanks(b, i + 1);
            if i == b.len() {
                return;
            }
        }
        if let Some((key_end, colon)) = key(b, i, false) {
            out.push(i, key_end, Kind::Key);
            node = i;
            i = colon + 1;
        }
        self.value(b, i, node, out);
    }

    fn value(&mut self, b: &[u8], from: usize, node: usize, out: &mut Out) {
        let mut i = from;
        let mut flow = 0u32;
        while i < b.len() {
            let c = b[i];
            if is_blank(c) {
                i += 1;
                continue;
            }
            if c == b'#' && (i == 0 || is_blank(b[i - 1])) {
                out.push(i, b.len(), Kind::Comment);
                return;
            }
            i = match c {
                b'|' | b'>' if flow == 0 => {
                    let mut end = i + 1;
                    while matches!(byte(b, end), b'+' | b'-' | b'0'..=b'9') {
                        end += 1;
                    }
                    let after = skip_blanks(b, end);
                    if after == b.len() || b[after] == b'#' {
                        out.push(i, end, Kind::Marker);
                        self.block_above = Some(node);
                        end
                    } else {
                        self.scalar(b, i, flow, out)
                    }
                }
                b'"' => {
                    let end = close_of(b, i + 1, b"\"", true).unwrap_or(b.len());
                    out.push(i, end, Kind::String);
                    end
                }
                b'\'' => {
                    let end = close_of(b, i + 1, b"'", false).unwrap_or(b.len());
                    out.push(i, end, Kind::String);
                    end
                }
                b'&' | b'*' if !matches!(byte(b, i + 1), 0 | b' ') => {
                    let end = token_end(b, i + 1, flow);
                    out.push(i, end, Kind::Type);
                    end
                }
                b'!' => {
                    let end = token_end(b, i + 1, flow);
                    out.push(i, end, Kind::Keyword);
                    end
                }
                b'[' | b'{' => {
                    flow = flow.saturating_add(1);
                    self.flow_key(b, i + 1, out)
                }
                b']' | b'}' => {
                    flow = flow.saturating_sub(1);
                    i + 1
                }
                b',' if flow > 0 => self.flow_key(b, i + 1, out),
                _ => self.scalar(b, i, flow, out),
            };
        }
    }

    fn flow_key(&mut self, b: &[u8], from: usize, out: &mut Out) -> usize {
        let i = skip_blanks(b, from);
        match key(b, i, true) {
            Some((key_end, colon)) => {
                out.push(i, key_end, Kind::Key);
                colon + 1
            }
            None => i,
        }
    }

    fn scalar(&mut self, b: &[u8], i: usize, flow: u32, out: &mut Out) -> usize {
        let mut end = i;
        while end < b.len() {
            let c = b[end];
            if flow > 0 && matches!(c, b',' | b']' | b'}') {
                break;
            }
            if c == b'#' && end > i && is_blank(b[end - 1]) {
                break;
            }
            end += 1;
        }
        let shown_end = b[..end]
            .iter()
            .rposition(|c| !is_blank(*c))
            .map_or(i, |p| (p + 1).max(i));
        let word = &b[i..shown_end];
        let kind = if is_number(word) {
            Kind::Number
        } else if is_constant(word) {
            Kind::Constant
        } else {
            Kind::Plain
        };
        out.push(i, shown_end, kind);
        end.max(i + 1)
    }
}

fn key(b: &[u8], i: usize, in_flow: bool) -> Option<(usize, usize)> {
    let first = *b.get(i)?;
    let colon_follows = |k: usize| byte(b, k) == b':' && matches!(byte(b, k + 1), 0 | b' ' | b'\t');
    if first == b'"' || first == b'\'' {
        let close = close_of(b, i + 1, &[first], first == b'"')?;
        let colon = skip_blanks(b, close);
        return colon_follows(colon).then_some((close, colon));
    }
    if INDICATORS.contains(&first) {
        return None;
    }
    let mut k = i;
    while k < b.len() {
        if colon_follows(k) {
            let end = b[..k]
                .iter()
                .rposition(|c| !is_blank(*c))
                .map_or(i, |p| p + 1);
            return (end > i).then_some((end, k));
        }
        if b[k] == b'#' && k > i && is_blank(b[k - 1]) {
            return None;
        }
        if in_flow && matches!(b[k], b',' | b']' | b'}' | b'[' | b'{') {
            return None;
        }
        k += 1;
    }
    None
}

fn token_end(b: &[u8], mut i: usize, flow: u32) -> usize {
    while i < b.len() && !is_blank(b[i]) && !(flow > 0 && matches!(b[i], b',' | b']' | b'}')) {
        i += 1;
    }
    i
}

fn unsigned(word: &[u8]) -> &[u8] {
    word.strip_prefix(b"-")
        .or(word.strip_prefix(b"+"))
        .unwrap_or(word)
}

fn digits(part: &[u8], dots_allowed: usize) -> bool {
    let dots = part.iter().filter(|c| **c == b'.').count();
    dots <= dots_allowed
        && part.iter().any(u8::is_ascii_digit)
        && part
            .iter()
            .all(|c| c.is_ascii_digit() || matches!(c, b'_' | b'.'))
}

fn is_number(word: &[u8]) -> bool {
    let word = unsigned(word);
    if matches!(
        word,
        b".inf" | b".Inf" | b".INF" | b".nan" | b".NaN" | b".NAN"
    ) {
        return true;
    }
    if let Some(rest) = word
        .strip_prefix(b"0x")
        .or_else(|| word.strip_prefix(b"0o"))
    {
        return !rest.is_empty() && rest.iter().all(|c| c.is_ascii_hexdigit() || *c == b'_');
    }
    match word.iter().position(|c| matches!(c, b'e' | b'E')) {
        Some(k) => digits(&word[..k], 1) && digits(unsigned(&word[k + 1..]), 0),
        None => digits(word, 1),
    }
}

fn is_constant(word: &[u8]) -> bool {
    const CONSTANTS: &[&[u8]] = &[
        b"true", b"false", b"yes", b"no", b"on", b"off", b"null", b"~",
    ];
    CONSTANTS
        .iter()
        .any(|constant| word.eq_ignore_ascii_case(constant))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn numbers_are_told_from_versions_and_words() {
        for number in [
            "1", "-2", "3.10", "1e5", "6.02E+23", "0x1F", "0o17", ".inf", "-.Inf", "1_000",
        ] {
            assert!(is_number(number.as_bytes()), "{number}");
        }
        for word in [
            "1.2.3",
            "v1",
            "1e",
            "e5",
            "",
            "-",
            "0x",
            "2024-01-01",
            "1e+",
        ] {
            assert!(!is_number(word.as_bytes()), "{word}");
        }
    }
}

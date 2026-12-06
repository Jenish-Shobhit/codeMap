use std::cmp::Ordering;

pub fn is_word_start(b: u8) -> bool {
    b == b'_' || b.is_ascii_alphabetic() || b >= 0x80
}

pub fn is_word_byte(b: u8) -> bool {
    b == b'_' || b.is_ascii_alphanumeric() || b >= 0x80
}

pub fn is_blank(b: u8) -> bool {
    b == b' ' || b == b'\t'
}

pub fn at(b: &[u8], i: usize, pattern: &[u8]) -> bool {
    b.get(i..i.saturating_add(pattern.len())) == Some(pattern)
}

pub fn at_ignoring_case(b: &[u8], i: usize, pattern: &[u8]) -> bool {
    b.get(i..i.saturating_add(pattern.len()))
        .is_some_and(|got| got.eq_ignore_ascii_case(pattern))
}

pub fn byte(b: &[u8], i: usize) -> u8 {
    b.get(i).copied().unwrap_or(0)
}

pub fn skip_blanks(b: &[u8], mut i: usize) -> usize {
    while i < b.len() && is_blank(b[i]) {
        i += 1;
    }
    i
}

pub fn word_end(b: &[u8], mut i: usize) -> usize {
    while i < b.len() && is_word_byte(b[i]) {
        i += 1;
    }
    i
}

pub fn run_end(b: &[u8], mut i: usize, of: u8) -> usize {
    while i < b.len() && b[i] == of {
        i += 1;
    }
    i
}

pub fn find(b: &[u8], from: usize, pattern: &[u8]) -> Option<usize> {
    if pattern.is_empty() || from >= b.len() {
        return None;
    }
    let first = pattern[0];
    (from..=b.len().saturating_sub(pattern.len())).find(|&i| b[i] == first && at(b, i, pattern))
}

pub fn find_ignoring_case(b: &[u8], from: usize, pattern: &[u8]) -> Option<usize> {
    if pattern.is_empty() || from >= b.len() {
        return None;
    }
    (from..=b.len().saturating_sub(pattern.len())).find(|&i| at_ignoring_case(b, i, pattern))
}

pub fn close_of(b: &[u8], from: usize, close: &[u8], escapes: bool) -> Option<usize> {
    let mut i = from;
    while i < b.len() {
        if escapes && b[i] == b'\\' {
            i += 2;
            continue;
        }
        if at(b, i, close) {
            return Some(i + close.len());
        }
        i += 1;
    }
    None
}

pub fn number_end(b: &[u8], i: usize) -> usize {
    let digits = |mut j: usize| {
        while j < b.len() && (b[j].is_ascii_digit() || b[j] == b'_') {
            j += 1;
        }
        j
    };
    let suffix = |mut j: usize| {
        while j < b.len() && (b[j].is_ascii_alphanumeric() || b[j] == b'_') {
            j += 1;
        }
        j
    };
    if byte(b, i) == b'0' && matches!(byte(b, i + 1), b'x' | b'X' | b'b' | b'B' | b'o' | b'O') {
        return suffix(i + 2);
    }
    let mut j = digits(i);
    if byte(b, j) == b'.' && byte(b, j + 1).is_ascii_digit() {
        j = digits(j + 1);
    }
    if matches!(byte(b, j), b'e' | b'E') {
        let sign = usize::from(matches!(byte(b, j + 1), b'+' | b'-'));
        if byte(b, j + 1 + sign).is_ascii_digit() {
            j = digits(j + 1 + sign);
        }
    }
    suffix(j)
}

fn compare_ignoring_case(listed: &str, word: &str) -> Ordering {
    let lower = |c: &u8| c.to_ascii_lowercase();
    listed.bytes().cmp(word.as_bytes().iter().map(lower))
}

pub fn listed(words: &[&str], word: &str, ignore_case: bool) -> bool {
    if ignore_case {
        words
            .binary_search_by(|listed| compare_ignoring_case(listed, word))
            .is_ok()
    } else {
        words.binary_search(&word).is_ok()
    }
}

pub fn starts_upper(word: &str) -> bool {
    word.chars().next().is_some_and(char::is_uppercase)
}

pub struct Positions {
    at: Vec<usize>,
}

impl Positions {
    pub fn of(b: &[u8], wanted: u8) -> Positions {
        Positions {
            at: b
                .iter()
                .enumerate()
                .filter(|(_, c)| **c == wanted)
                .map(|(i, _)| i)
                .collect(),
        }
    }

    pub fn next(&self, from: usize) -> Option<usize> {
        let k = self.at.partition_point(|&p| p < from);
        self.at.get(k).copied()
    }
}

#![no_main]

use std::ops::Range;

use codemap::git::LineKind;
use codemap::util::sanitize_line;
use codemap::words::{changed, pairs};
use libfuzzer_sys::fuzz_target;

fn fits(line: &str, ranges: &[Range<usize>]) {
    let mut last = 0;
    for range in ranges {
        assert!(range.start >= last, "{line:?} {ranges:?}");
        assert!(range.start < range.end, "{line:?} {ranges:?}");
        assert!(range.end <= line.len(), "{line:?} {ranges:?}");
        assert!(line.is_char_boundary(range.start) && line.is_char_boundary(range.end));
        last = range.end;
    }
}

fn kept(line: &str, ranges: &[Range<usize>]) -> String {
    let mut out = String::new();
    let mut at = 0;
    for range in ranges {
        out.push_str(&line[at..range.start]);
        at = range.end;
    }
    out.push_str(&line[at..]);
    out.chars().filter(|c| !c.is_whitespace()).collect()
}

fn kinds(bytes: &[u8]) -> Vec<LineKind> {
    bytes
        .iter()
        .map(|b| match b % 3 {
            0 => LineKind::Context,
            1 => LineKind::Add,
            _ => LineKind::Del,
        })
        .collect()
}

fuzz_target!(|data: &[u8]| {
    let text = String::from_utf8_lossy(data);
    let mut lines = text.split('\n');
    let old = sanitize_line(lines.next().unwrap_or_default());
    let new = sanitize_line(lines.next().unwrap_or_default());
    if let Some(found) = changed(&old, &new) {
        fits(&old, &found.old);
        fits(&new, &found.new);
        assert!(!found.old.is_empty() || !found.new.is_empty());
        assert_eq!(kept(&old, &found.old), kept(&new, &found.new));
    }
    assert_eq!(changed(&old, &old), None);
    let shape = kinds(data);
    for (removed, added) in pairs(&shape) {
        assert_eq!(shape[removed], LineKind::Del);
        assert_eq!(shape[added], LineKind::Add);
        let between = removed.min(added)..removed.max(added);
        assert!(shape[between].iter().all(|k| *k != LineKind::Context));
    }
});

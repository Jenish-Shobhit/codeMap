#![no_main]

use codemap::herdr::{paste_payload, Outgoing};
use codemap::store::{format_comments, Comment};
use codemap::util::is_hidden_or_control;
use libfuzzer_sys::fuzz_target;

const START: &str = "\x1b[200~";
const END: &str = "\x1b[201~";

fn comments(text: &str) -> Vec<Comment> {
    let mut parts = text.split('\0');
    let mut out = Vec::new();
    while let Some(path) = parts.next() {
        let said = parts.next().unwrap_or_default();
        let start = path.len() as u32 % 500;
        out.push(Comment {
            path: path.to_string(),
            start,
            end: start + said.len() as u32 % 3,
            text: said.to_string(),
            hunk: String::new(),
        });
    }
    out
}

fn forbidden_by_hand(c: char) -> bool {
    (c.is_control() && c != '\n')
        || matches!(
            c,
            '\x1b'
                | '\r'
                | '\u{2028}'
                | '\u{2029}'
                | '\u{061c}'
                | '\u{200e}'
                | '\u{200f}'
                | '\u{202a}'..='\u{202e}'
                | '\u{2066}'..='\u{2069}'
        )
}

fn only_line_breaks(text: &str) {
    assert!(!text.chars().any(forbidden_by_hand), "{text:?}");
    assert!(
        !text.chars().any(|c| c != '\n' && is_hidden_or_control(c)),
        "{text:?}"
    );
}

fn inside_one_paste(payload: &str) -> &str {
    assert_eq!(payload.matches(START).count(), 1, "{payload:?}");
    assert_eq!(payload.matches(END).count(), 1, "{payload:?}");
    payload
        .strip_prefix(START)
        .and_then(|p| p.strip_suffix(END))
        .expect("one bracketed paste")
}

fuzz_target!(|data: &[u8]| {
    let text = String::from_utf8_lossy(data);
    let comments = comments(&text);
    let inserted = comments.len() + 1;
    let draft = format_comments(&comments);
    assert_eq!(draft.matches('\n').count(), inserted);
    let pasted = paste_payload(&draft);
    let inner = inside_one_paste(&pasted);
    only_line_breaks(inner);
    assert_eq!(inner.matches('\n').count(), inserted);
    let prompt = Outgoing::prompt(&draft);
    only_line_breaks(prompt.as_str());
    assert_eq!(prompt.as_str().matches('\n').count(), inserted);
    let raw = paste_payload(&text);
    if raw.contains('\n') {
        only_line_breaks(inside_one_paste(&raw));
    } else {
        only_line_breaks(&raw);
    }
});

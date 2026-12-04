#![no_main]

use codemap::herdr::{paste_payload, Outgoing, PASTE_END, PASTE_START};
use codemap::store::{format_comments, Comment};
use codemap::util::is_hidden_or_control;
use libfuzzer_sys::fuzz_target;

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

fn only_line_breaks(text: &str) {
    assert!(
        !text.chars().any(|c| c != '\n' && is_hidden_or_control(c)),
        "{text:?}"
    );
}

fn inside_one_paste(payload: &str) -> &str {
    payload
        .strip_prefix(PASTE_START)
        .and_then(|p| p.strip_suffix(PASTE_END))
        .expect("one bracketed paste")
}

fuzz_target!(|data: &[u8]| {
    let text = String::from_utf8_lossy(data);
    let comments = comments(&text);
    let draft = format_comments(&comments);
    assert_eq!(draft.matches('\n').count(), comments.len() + 1);
    only_line_breaks(inside_one_paste(&paste_payload(&draft)));
    only_line_breaks(Outgoing::prompt(&draft).as_str());
    let raw = paste_payload(&text);
    if raw.contains('\n') {
        only_line_breaks(inside_one_paste(&raw));
    } else {
        only_line_breaks(&raw);
    }
});

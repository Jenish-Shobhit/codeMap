#![no_main]

use codemap::util::{fuzzy_score, sanitize_line};
use libfuzzer_sys::fuzz_target;

fuzz_target!(|data: &[u8]| {
    let text = String::from_utf8_lossy(data);
    let line = sanitize_line(&text);
    assert!(!line.chars().any(char::is_control), "{line:?}");
    let (needle, hay) = text.split_once('\0').unwrap_or((&text, "src/main.rs"));
    let _ = fuzzy_score(needle, hay);
    assert_eq!(fuzzy_score("", hay), Some(0));
    assert!(fuzzy_score(hay, hay).is_some());
});

#![no_main]

use codemap::syntax::{highlight, spans_fit, Lang};
use codemap::util::sanitize_line;
use libfuzzer_sys::fuzz_target;

fn colours_fit(lang: Lang, lines: &[&str]) {
    let spans = highlight(lang, lines);
    assert_eq!(spans.len(), lines.len());
    for (line, spans) in lines.iter().zip(&spans) {
        assert!(spans_fit(line, spans), "{lang:?} {line:?} {spans:?}");
    }
}

fuzz_target!(|data: &[u8]| {
    let text = String::from_utf8_lossy(data);
    let raw: Vec<&str> = text.split('\n').collect();
    let shown: Vec<String> = raw.iter().map(|line| sanitize_line(line)).collect();
    let shown: Vec<&str> = shown.iter().map(String::as_str).collect();
    let first = raw.first().copied().unwrap_or_default();
    let _ = Lang::detect(first, first);
    let _ = Lang::from_name(first);
    for lang in Lang::ALL {
        colours_fit(lang, &raw);
        colours_fit(lang, &shown);
    }
});

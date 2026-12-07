#![no_main]

use codemap::syntax::{highlight, spans_fit, with_returns_marked, Kind, Lang};
use codemap::util::{file_text_line, sanitize_line, CARRIAGE_RETURN};
use libfuzzer_sys::fuzz_target;

fn colours_fit(lang: Lang, lines: &[&str]) {
    let spans = highlight(lang, lines);
    assert_eq!(spans.len(), lines.len());
    for (line, spans) in lines.iter().zip(&spans) {
        assert!(spans_fit(line, spans), "{lang:?} {line:?} {spans:?}");
    }
}

fn returns_marked(lang: Lang, lines: &[&str]) {
    for (line, spans) in lines.iter().zip(highlight(lang, lines)) {
        let marked = with_returns_marked(line, spans);
        assert!(spans_fit(line, &marked), "{lang:?} {line:?} {marked:?}");
        for (at, _) in line.match_indices(CARRIAGE_RETURN) {
            let covered = marked
                .iter()
                .any(|span| span.start == at && span.kind == Kind::Marker);
            assert!(covered, "{lang:?} {line:?} {marked:?}");
        }
    }
}

fuzz_target!(|data: &[u8]| {
    let text = String::from_utf8_lossy(data);
    let raw: Vec<&str> = text.split('\n').collect();
    let shown: Vec<String> = raw.iter().map(|line| sanitize_line(line)).collect();
    let shown: Vec<&str> = shown.iter().map(String::as_str).collect();
    let file_text: Vec<String> = raw.iter().map(|line| file_text_line(line)).collect();
    let file_text: Vec<&str> = file_text.iter().map(String::as_str).collect();
    for line in &file_text {
        assert!(!line.chars().any(char::is_control), "{line:?}");
    }
    let first = raw.first().copied().unwrap_or_default();
    let _ = Lang::detect(first, first);
    let _ = Lang::from_name(first);
    for lang in Lang::ALL {
        colours_fit(lang, &raw);
        colours_fit(lang, &shown);
        returns_marked(lang, &file_text);
    }
});

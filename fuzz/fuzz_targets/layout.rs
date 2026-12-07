#![no_main]

use codemap::commit::{char_after, char_before};
use codemap::syntax::{highlight, Lang};
use codemap::ui::text::{
    caret_at, cluster_after, cluster_before, columns, cut, cut_marked, piece, piece_marked, rows,
    spot_of, wrap_ranges, Fit, Row, Spot,
};
use codemap::util::sanitize_line;
use codemap::words::changed;
use libfuzzer_sys::fuzz_target;

fn text_of(row: &Row) -> String {
    row.runs.iter().map(|run| run.text.as_str()).collect()
}

fn runs_fit(row: &Row, width: usize, line: &str) {
    let mut column = 0;
    for run in &row.runs {
        assert!(run.column >= column, "{line:?} {row:?}");
        assert!(!run.text.is_empty(), "{line:?} {row:?}");
        column = run.column + run.width;
    }
    assert!(
        width == 0 || row.end() <= width,
        "{line:?} in {width}: {row:?}"
    );
}

fn every_caret_finds_its_row_and_back(line: &str, ranges: &[std::ops::Range<usize>], f: u8) {
    let mut caret = 0;
    loop {
        let spot = spot_of(line, ranges, caret);
        assert!(spot.row < ranges.len(), "{line:?} {caret} {ranges:?}");
        let back = caret_at(line, ranges, spot);
        assert!(line.is_char_boundary(back), "{line:?} {caret} {spot:?}");
        let again = spot_of(line, ranges, back);
        assert_eq!(again.row, spot.row, "{line:?} {caret} {ranges:?}");
        assert!(again.column <= spot.column, "{line:?} {caret} {ranges:?}");
        if caret == line.len() {
            break;
        }
        let next = cluster_after(line, caret);
        assert!(
            next > caret && line.is_char_boundary(next),
            "{line:?} {caret}"
        );
        assert_eq!(cluster_before(line, next), caret, "{line:?} {caret}");
        caret = next;
    }
    let anywhere = Spot {
        row: usize::from(f) % (ranges.len() + 1),
        column: usize::from(f),
    };
    assert!(line.is_char_boundary(caret_at(line, ranges, anywhere)));
    let _ = spot_of(line, ranges, usize::from(f));
}

fn stops_of(text: &str) -> Vec<usize> {
    let mut stops = vec![0];
    let mut at = 0;
    while at < text.len() {
        let next = char_after(text, at);
        assert!(
            next > at && text.is_char_boundary(next),
            "{text:?} {at} {next}"
        );
        assert_eq!(char_before(text, next), at, "{text:?} {at}");
        at = next;
        stops.push(at);
    }
    stops
}

fn backspace_and_delete_take_whole_characters(text: &str, f: u8) {
    let stops = stops_of(text);
    if let Some((_, before_the_last)) = stops.split_last().filter(|_| !text.is_empty()) {
        let erased = &text[..char_before(text, text.len())];
        assert_eq!(stops_of(erased), before_the_last, "{text:?}");
    }
    let caret = usize::from(f).min(text.len());
    let (back, on) = (char_before(text, caret), char_after(text, caret));
    assert!(text.is_char_boundary(back) && text.is_char_boundary(on));
    assert!(back <= caret && caret <= on, "{text:?} {caret}");
}

fuzz_target!(|data: &[u8]| {
    let Some((&[w, f], rest)) = data.split_first_chunk::<2>().map(|(a, b)| (a, b)) else {
        return;
    };
    let width = usize::from(w % 160);
    let text = String::from_utf8_lossy(rest);
    let line = sanitize_line(text.lines().next().unwrap_or_default());
    let spans = highlight(Lang::Rust, &[line.as_str()]).remove(0);
    let total = columns(&line);
    let from = usize::from(f) * total.max(1) / 255;
    let shown = cut(&line, &spans, from, width);
    let room = width - usize::from(shown.more_after && width > 0);
    assert!(
        shown.end() <= room,
        "{line:?} from {from} in {width}: {shown:?}"
    );
    assert!(from > 0 || !shown.more_before, "{line:?} {shown:?}");
    runs_fit(&shown, width, &line);
    assert_eq!(
        rows(&line, &spans, width, Fit::From(from)),
        vec![shown.clone()]
    );

    let ranges = wrap_ranges(&line, width);
    assert!(!ranges.is_empty(), "{line:?}");
    let mut last = 0;
    for range in &ranges {
        assert!(
            range.start >= last && range.end <= line.len(),
            "{line:?} {ranges:?}"
        );
        assert!(line.is_char_boundary(range.start) && line.is_char_boundary(range.end));
        last = range.end;
        runs_fit(&piece(&line, &spans, range.clone(), width), width, &line);
    }
    let kept: String = ranges.iter().map(|range| &line[range.clone()]).collect();
    let squeezed = |s: &str| s.replace(' ', "");
    if width > 1 {
        assert_eq!(squeezed(&kept), squeezed(&line), "{line:?} in {width}");
    }
    for row in rows(&line, &spans, width, Fit::Wrap) {
        runs_fit(&row, width, &line);
    }
    every_caret_finds_its_row_and_back(&line, &ranges, f);
    backspace_and_delete_take_whole_characters(&text, f);

    let other = sanitize_line(text.lines().nth(1).unwrap_or_default());
    let Some(found) = changed(&line, &other) else {
        return;
    };
    let marked = cut_marked(&line, &spans, &found.old, from, width);
    runs_fit(&marked, width, &line);
    assert_eq!(text_of(&marked), text_of(&shown), "{line:?} {found:?}");
    assert_eq!(
        (marked.more_before, marked.more_after),
        (shown.more_before, shown.more_after)
    );
    for range in &ranges {
        let plain = piece(&line, &spans, range.clone(), width);
        let lit = piece_marked(&line, &spans, &found.old, range.clone(), width);
        runs_fit(&lit, width, &line);
        assert_eq!(text_of(&lit), text_of(&plain), "{line:?} {found:?}");
    }
});

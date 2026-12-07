#![no_main]

use codemap::git::refusal::would_be_overwritten;
use codemap::ui::parts::{said_rows, Keep};
use codemap::util::{self, BETWEEN_ROWS};
use libfuzzer_sys::fuzz_target;

const MOST_FILES: usize = 1_000;

fuzz_target!(|data: &[u8]| {
    let said = String::from_utf8_lossy(data);

    for block in would_be_overwritten(&said) {
        assert!(!block.files.is_empty() && block.files.len() <= MOST_FILES);
        for file in &block.files {
            assert!(!file.trim().is_empty());
            let shown = util::plain_line(file);
            assert!(!shown.chars().any(char::is_control), "{shown:?}");
        }
    }

    let kept = util::kept_apart(&said);
    assert!(!kept.contains('\n'));
    assert_eq!(util::kept_apart(&kept), kept, "a second time changes nothing");
    let lines = said
        .split(['\n', BETWEEN_ROWS])
        .filter(|line| !line.trim().is_empty())
        .count();
    let rows = match kept.is_empty() {
        true => 0,
        false => kept.split(BETWEEN_ROWS).count(),
    };
    assert_eq!(rows, lines, "{kept:?}");
    let shown = util::rows_of_a_message(&kept);
    assert!(!shown.chars().any(|c| c != '\n' && c.is_control()), "{shown:?}");

    let width = data.first().map_or(1, |b| usize::from(*b % 90));
    let most = data.get(1).map_or(1, |b| usize::from(*b % 12));
    let dropped_before = data.get(2).map_or(0, |b| usize::from(*b % 4) * 1_000);
    for keep in [Keep::First, Keep::Last { dropped_before }] {
        let rows = said_rows("git: ", &said, width, most, keep);
        assert!(rows.len() <= most, "{rows:?}");
        for row in &rows {
            assert!(!row.chars().any(char::is_control), "{row:?}");
            assert!(util::width(row) <= width.max(1), "{width} {row:?}");
        }
    }
});

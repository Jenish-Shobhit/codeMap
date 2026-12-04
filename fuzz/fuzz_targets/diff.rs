#![no_main]

use codemap::git::diff;
use codemap::git::write::{lone_hunk_patch, takes_hunks, Onto};
use codemap::git::{FileDiff, LineKind};
use codemap::status;
use libfuzzer_sys::fuzz_target;

fn check_numbers(file: &FileDiff) {
    for line in file.hunks.iter().flat_map(|h| &h.lines) {
        match line.kind {
            LineKind::Add => assert!(line.old_no.is_none() && line.new_no.is_some()),
            LineKind::Del => assert!(line.old_no.is_some() && line.new_no.is_none()),
            LineKind::Context => assert!(line.old_no.is_some() && line.new_no.is_some()),
        }
    }
}

fn check_views(file: &FileDiff, lines: usize) {
    let _ = file.touched_lines();
    let _ = file.added_lines();
    for hunk in &file.hunks {
        let _ = hunk.hash();
        let _ = file.mark_for_range(hunk.new_start.max(1), hunk.new_end().max(1));
    }
    let rows = status::diff_rows(file);
    assert_eq!(rows.len(), file.hunks.len() + lines);
    for from in [0, rows.len() / 2, rows.len(), rows.len() + 1] {
        let _ = status::first_changed_line(file, from);
    }
}

fn check_patches(file: &FileDiff, raw: &[u8]) {
    if !takes_hunks(file) {
        return;
    }
    for hunk in &file.hunks {
        for onto in [Onto::OldSide, Onto::NewSide] {
            if let Some(patch) = lone_hunk_patch(raw, hunk, onto) {
                assert!(patch.ends_with(b"\n"));
            }
        }
    }
}

fuzz_target!(|data: &[u8]| {
    let text = String::from_utf8_lossy(data);
    let files = diff::parse(&text);
    assert!(files.len() <= text.matches("diff --git ").count());
    for file in &files {
        let lines: usize = file.hunks.iter().map(|h| h.lines.len()).sum();
        assert!(file.adds() + file.dels() <= lines);
        check_numbers(file);
        check_views(file, lines);
        check_patches(file, data);
    }
});

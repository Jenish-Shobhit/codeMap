#![no_main]

use codemap::git::diff::{self, Kind};
use codemap::git::write::{lone_hunk_patch, takes_hunks, Onto};
use codemap::git::{FileDiff, FileStatus, LineKind};
use codemap::paint::{Paint, CARRIAGE_RETURN};
use codemap::status;
use codemap::ui::text::columns;
use codemap::words::pairs;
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

fn check_kinds(file: &FileDiff) {
    const HIGHEST_MODE: u32 = 0o777777;
    for mode in [file.modes.old, file.modes.new].into_iter().flatten() {
        assert!(mode <= HIGHEST_MODE, "{mode:o}");
    }
    if let Some((old, new)) = file.mode_change() {
        assert_ne!(old, new);
    }
    if file.link_target().is_some() {
        assert!(file.is_link() && file.modes.new == Some(diff::LINK));
    }
    if file.line_endings().is_some() {
        assert!(file.adds() > 0 && file.adds() == file.dels());
    }
    if file.status == FileStatus::KindChanged {
        let change = file.kind_change().expect("a change of kind names both kinds");
        assert_ne!(change.was, change.now);
        assert!(file.old_path.is_none() && !takes_hunks(file));
    }
}

fn check_renamed_only_when_git_says_so(file: &FileDiff) {
    if let Some(old) = &file.old_path {
        assert!(
            matches!(file.status, FileStatus::Renamed | FileStatus::Copied),
            "{old:?} -> {:?} is {:?}",
            file.path,
            file.status
        );
    }
}

fn check_joined_halves(files: &[FileDiff]) {
    for pair in files.windows(2) {
        let (gone, came) = (&pair[0], &pair[1]);
        let kinds = (
            gone.modes.old.and_then(Kind::of),
            came.modes.new.and_then(Kind::of),
        );
        let halves = gone.status == FileStatus::Deleted
            && came.status == FileStatus::Added
            && gone.path == came.path;
        if let (true, (Some(was), Some(now))) = (halves, kinds) {
            assert_eq!(was, now, "two halves of one change of kind were left apart");
        }
    }
}

fn fits(text: &str, range: std::ops::Range<usize>) {
    assert!(
        range.start <= range.end && range.end <= text.len(),
        "{text:?} {range:?}"
    );
    assert!(text.is_char_boundary(range.start) && text.is_char_boundary(range.end));
}

fn check_painting(file: &FileDiff) {
    const MOST_LINES: usize = 400;
    let endings_alone = file.line_endings().is_some();
    for hunk in &file.hunks {
        let mut paint = Paint::default();
        let mut shown = Vec::new();
        for i in 0..hunk.lines.len().min(MOST_LINES) {
            let line = paint.line(&file.path, hunk, i).expect("a line of the hunk");
            for span in line.spans {
                fits(line.text, span.range());
            }
            for mark in line.marks {
                fits(line.text, mark.clone());
            }
            assert_eq!(line.width, columns(line.text));
            shown.push(line.text.to_string());
        }
        if !endings_alone || hunk.lines.len() > MOST_LINES {
            continue;
        }
        let kinds: Vec<LineKind> = hunk.lines.iter().map(|l| l.kind).collect();
        for (removed, added) in pairs(&kinds) {
            let (old, new) = (&shown[removed], &shown[added]);
            let one_more = |a: &str, b: &str| a.strip_suffix(CARRIAGE_RETURN) == Some(b);
            assert!(one_more(old, new) || one_more(new, old), "{old:?} {new:?}");
        }
    }
}

fuzz_target!(|data: &[u8]| {
    let text = String::from_utf8_lossy(data);
    let files = diff::parse(&text);
    assert!(files.len() <= text.matches("diff --git ").count());
    check_joined_halves(&files);
    for file in &files {
        let lines: usize = file.hunks.iter().map(|h| h.lines.len()).sum();
        assert!(file.adds() + file.dels() <= lines);
        check_numbers(file);
        check_views(file, lines);
        check_patches(file, data);
        check_kinds(file);
        check_renamed_only_when_git_says_so(file);
        check_painting(file);
    }
});

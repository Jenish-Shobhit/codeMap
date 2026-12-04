#![no_main]

use codemap::git::graph::{self, is_object_id};
use libfuzzer_sys::fuzz_target;

fuzz_target!(|data: &[u8]| {
    let out = String::from_utf8_lossy(data);
    let commits = graph::parse_log(&out);
    for commit in &commits {
        assert!(is_object_id(&commit.sha));
        assert_eq!(commit.short().len(), 7);
        let _ = commit.is_head();
        let _ = commit.labels();
    }
    let rows = graph::layout(&commits);
    let placed: Vec<usize> = rows.iter().filter_map(|row| row.commit).collect();
    assert_eq!(placed, (0..commits.len()).collect::<Vec<_>>());
    for row in &rows {
        assert_eq!(row.cells.len(), row.colors.len());
        let _ = row.text();
    }
});

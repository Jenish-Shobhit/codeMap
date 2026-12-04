#![no_main]

use codemap::git::blame;
use codemap::git::graph::is_object_id;
use libfuzzer_sys::fuzz_target;

fuzz_target!(|data: &[u8]| {
    let out = String::from_utf8_lossy(data);
    let blamed = blame::parse_porcelain(&out);
    for commit in &blamed.commits {
        assert!(is_object_id(&commit.sha));
        assert_eq!(commit.short().len(), 7);
        let _ = commit.paths();
    }
    for line in &blamed.lines {
        assert!(line.number > 0);
        assert_eq!(blamed.commit_of(line).is_some(), line.commit.is_some());
    }
});

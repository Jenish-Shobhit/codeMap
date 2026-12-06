#![no_main]

use codemap::blame::{age_steps, Blocks, AGE_STEPS};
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
        assert!(line.original > 0);
        assert_eq!(blamed.commit_of(line).is_some(), line.commit.is_some());
    }
    let ages = age_steps(&blamed.commits);
    assert_eq!(ages.len(), blamed.commits.len());
    assert!(ages.iter().all(|&step| step < AGE_STEPS));
    let blocks = Blocks::of(&blamed);
    let list = blocks.as_slice();
    assert_eq!(list.is_empty(), blamed.lines.is_empty());
    assert!(list.first().is_none_or(|block| block.start == 0));
    for pair in list.windows(2) {
        assert!(pair[0].start < pair[1].start);
        assert_ne!(pair[0].commit, pair[1].commit);
    }
    for (at, line) in blamed.lines.iter().enumerate() {
        let block = blocks.holding(at).expect("every line is in a block");
        assert_eq!(block.commit, line.commit);
        let starts = at == 0 || blamed.lines[at - 1].commit != line.commit;
        assert_eq!(blocks.starts_at(at), starts);
    }
});

#![no_main]

use codemap::git::conflict::{has_conflict_marks, is_conflict_mark, parse_unmerged};
use codemap::git::graph::is_object_id;
use codemap::git::progress::{self, Rebase, StateFiles};
use codemap::git::submodule::{GITMODULES, parse_status, paths_listed, staged_blob};
use codemap::util::is_hidden_or_control;
use libfuzzer_sys::fuzz_target;

const LONGEST_WORDS: usize = 1_000;
const LONGEST_SUBJECT: usize = 120;
const MOST_HEADS: usize = 8;

fn field(parts: &[&str], at: usize) -> Option<String> {
    parts.get(at).map(|part| part.to_string())
}

fn rebase_from(parts: &[&str], first: usize) -> Rebase {
    Rebase {
        head_name: field(parts, first),
        onto: field(parts, first + 1),
        at: field(parts, first + 2),
        of: field(parts, first + 3),
    }
}

fn state_files(flags: u8, parts: &[&str]) -> StateFiles {
    let on = |bit: u8| flags & (1 << bit) != 0;
    StateFiles {
        rebase_merge: on(0).then(|| rebase_from(parts, 0)),
        rebase_apply: on(1).then(|| rebase_from(parts, 4)),
        applying: on(2),
        merge_head: on(3).then(|| field(parts, 8).unwrap_or_default()),
        cherry_pick_head: on(4).then(|| field(parts, 9).unwrap_or_default()),
        revert_head: on(5).then(|| field(parts, 10).unwrap_or_default()),
        bisect_log: on(6),
    }
}

fuzz_target!(|data: &[u8]| {
    let unmerged = parse_unmerged(data);
    for pair in unmerged.windows(2) {
        assert!(pair[0].path < pair[1].path);
    }
    for entry in &unmerged {
        assert!(!entry.path.is_empty() && !entry.path.contains('\0'));
        assert!(!entry.conflict.words().is_empty());
        assert!(!entry.conflict.sides().is_empty());
    }

    let records = data.split(|b| *b == 0).count();
    let submodules = parse_status(data);
    assert!(submodules.len() <= records);
    for entry in &submodules {
        assert!(!entry.path.is_empty() && !entry.path.contains('\0'));
        assert!(entry.inside.words().starts_with("submodule"));
    }
    let paths = paths_listed(data);
    assert!(paths.len() <= records);
    assert!(paths.iter().all(|p| !p.is_empty() && !p.contains('\0')));

    let text = String::from_utf8_lossy(data);
    assert_eq!(has_conflict_marks(&text), text.lines().any(is_conflict_mark));

    if let Some(blob) = staged_blob(data, GITMODULES) {
        assert!(is_object_id(&blob), "{blob:?}");
        assert!(text.contains(&format!(" {blob} 0\t{GITMODULES}")), "{blob:?}");
    }

    let parts: Vec<&str> = text.split('\0').collect();
    let flags = data.first().copied().unwrap_or(0);
    let files = state_files(flags, &parts);
    let doing = progress::parse(&files);
    let anything = files.rebase_merge.is_some()
        || files.rebase_apply.is_some()
        || files.merge_head.is_some()
        || files.cherry_pick_head.is_some()
        || files.revert_head.is_some()
        || files.bisect_log;
    assert_eq!(doing.is_some(), anything);
    let said = progress::under_way_longest_first(doing.as_ref(), unmerged.len());
    assert_eq!(said.is_empty(), doing.is_none() && unmerged.is_empty());
    for pair in said.windows(2) {
        assert_ne!(pair[0], pair[1]);
    }
    for words in &said {
        assert!(!words.chars().any(is_hidden_or_control), "{words:?}");
    }
    if let Some(doing) = doing {
        let words = doing.words();
        assert!(!words.chars().any(is_hidden_or_control), "{words:?}");
        assert!(words.chars().count() < LONGEST_WORDS, "{words:?}");
        assert!(!doing.noun().is_empty());
        if doing.goes_on_in_a_terminal().is_some() {
            assert!(!doing.finished_by_a_commit());
        }
        if let Some(branch) = doing.rebased_branch() {
            assert!(!branch.is_empty() && words.contains(branch));
        }
    }

    if let Some(parents) = progress::merge_parents(&text) {
        assert!(parents.len() <= MOST_HEADS);
        assert!(parents.iter().all(|parent| is_object_id(parent)));
    }

    if let Some(subject) = progress::subject_of(&text) {
        assert!(!subject.is_empty());
        assert!(subject.chars().count() <= LONGEST_SUBJECT);
        assert!(!subject.chars().any(is_hidden_or_control), "{subject:?}");
    }
});

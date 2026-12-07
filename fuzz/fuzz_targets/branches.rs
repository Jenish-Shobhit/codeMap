#![no_main]

use codemap::git::branch::{self, short_name, short_sha, FIELDS_OF_A_BRANCH};
use codemap::worktrees::shown_path;
use libfuzzer_sys::fuzz_target;

fuzz_target!(|data: &[u8]| {
    let out = String::from_utf8_lossy(data);
    let branches = branch::parse_branches(&out);
    assert!(branches.len() <= out.split('\0').count() / FIELDS_OF_A_BRANCH);
    for found in &branches {
        assert!(found.tip.starts_with(short_sha(&found.tip)));
        assert!(!(found.current && found.elsewhere.is_some()));
        if let Some(upstream) = &found.upstream {
            let _ = short_name(&upstream.name);
        }
        if let Some(folder) = &found.elsewhere {
            let shown = shown_path(folder, None);
            assert!(!shown.chars().any(char::is_control), "{shown:?}");
        }
    }

    let (names, refs) = out.split_once('\u{1}').unwrap_or((&out, &out));
    let remotes = branch::parse_remotes(names, refs);
    assert!(remotes.len() <= names.lines().count());
    for remote in &remotes {
        assert!(remote.branches.len() <= refs.lines().count());
        assert!(remote
            .branches
            .iter()
            .all(|name| name != "HEAD" && !name.is_empty()));
    }

    let files = branch::parse_files_differ(&out);
    let raw_entries = out
        .split('\0')
        .filter(|field| field.starts_with(':'))
        .count();
    assert!(files.len() <= raw_entries);
    let sizes: Vec<usize> = files
        .iter()
        .map(|f| f.adds.saturating_add(f.dels))
        .collect();
    assert!(sizes.windows(2).all(|pair| pair[0] >= pair[1]));
    for file in &files {
        assert!(!(file.binary && (file.adds > 0 || file.dels > 0)));
    }
});

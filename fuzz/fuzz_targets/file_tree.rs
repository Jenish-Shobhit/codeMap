#![no_main]

use std::collections::BTreeSet;

use codemap::files::{self, Entry, Leads, Link, Tree};
use codemap::git::{self, Listed};
use libfuzzer_sys::fuzz_target;

fn reorders_or_controls(c: char) -> bool {
    c.is_control()
        || matches!(c, '\u{200e}'..='\u{200f}' | '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}')
}

fn check_shown_name(shown: &str) {
    assert!(
        !shown.chars().any(codemap::util::is_hidden_in_a_name),
        "{shown:?}"
    );
    for part in shown.split('/') {
        assert_eq!(part.trim(), part, "{shown:?}");
    }
}

fn check_rows(tree: &Tree, listed: &[String]) {
    let open: BTreeSet<String> = listed
        .iter()
        .flat_map(|name| files::ancestors(name))
        .map(str::to_string)
        .collect();
    let rows = tree.rows(&open);
    assert!(tree.rows(&BTreeSet::new()).len() <= rows.len());
    let unread = tree.unread_folders_under("");
    assert_eq!(rows.iter().filter(|row| !row.dir).count(), tree.len() + unread);
    for row in &rows {
        let _ = row.kind();
        if row.dir {
            assert!(tree.has_dir(&row.path), "{row:?}");
            assert!(tree.unread_folders_under(&row.path) <= unread);
            let _ = tree.count_under(&row.path);
        } else {
            assert!(tree.has_file(&row.path), "{row:?}");
            assert_eq!(row.entry, tree.entry(&row.path));
            let shown = codemap::ui::parts::shown_name(row.name());
            check_shown_name(&shown);
            let whole = codemap::ui::parts::shown_name(&row.path);
            check_shown_name(&whole);
            assert_eq!(codemap::ui::parts::shown_name(&whole), whole);
            let mark = row.entry.mark().unwrap_or_default();
            for text in [shown, mark] {
                assert!(!text.chars().any(reorders_or_controls), "{text:?}");
            }
        }
    }
}

fn entry_for(listed: Listed, at: usize) -> (String, Entry) {
    let path = match listed {
        Listed::Submodule(path, Some(commit)) => return (path, Entry::Submodule(commit)),
        Listed::Submodule(path, None) => return (path, Entry::Repository),
        Listed::Unreadable(path) => return (path, Entry::Unreadable("no permission".into())),
        Listed::Path(path) => path,
    };
    let link = |leads| {
        Entry::Link(Link {
            target: path.clone(),
            leads,
        })
    };
    let entry = match at % 8 {
        0 => link(Leads::File),
        1 => link(Leads::Folder),
        2 => link(Leads::Nothing),
        3 => link(Leads::Other),
        4 => Entry::Pipe,
        5 => Entry::Socket,
        6 => Entry::Device,
        _ => Entry::File,
    };
    (path, entry)
}

fn check_warnings(data: &[u8]) -> Vec<Listed> {
    let unreadable = git::parse_unreadable(data);
    for listed in &unreadable {
        let path = listed.path();
        assert!(matches!(listed, Listed::Unreadable(_)), "{listed:?}");
        assert!(!path.is_empty() && !path.contains('\n'), "{listed:?}");
        assert!(!path.ends_with('/'), "{listed:?}");
    }
    unreadable
}

fn check_index_output(data: &[u8]) {
    let staged = git::parse_staged(data);
    let untracked = git::parse_untracked(data);
    let unreadable = check_warnings(data);
    for listed in staged.iter().chain(&untracked) {
        assert!(!listed.path().is_empty(), "{listed:?}");
        assert!(!listed.path().contains('\0'), "{listed:?}");
        if let Listed::Submodule(_, Some(commit)) = listed {
            assert!(commit.bytes().all(|b| b.is_ascii_hexdigit()), "{commit:?}");
        }
    }
    let mut entries: Vec<(String, Entry)> = staged
        .into_iter()
        .chain(untracked)
        .enumerate()
        .map(|(at, listed)| entry_for(listed, at))
        .collect();
    let taken: BTreeSet<String> = entries.iter().map(|(path, _)| path.clone()).collect();
    let mut unread: BTreeSet<String> = BTreeSet::new();
    for listed in unreadable {
        let path = listed.path().to_string();
        if !taken.contains(&path) && unread.insert(path) {
            entries.push(entry_for(listed, 0));
        }
    }
    let paths: Vec<String> = entries.iter().map(|(path, _)| path.clone()).collect();
    let unique: BTreeSet<&String> = paths.iter().collect();
    let tree = Tree::of(entries);
    assert_eq!(tree.len() + tree.unread_folders_under(""), unique.len());
    check_rows(&tree, &paths);
}

fuzz_target!(|data: &[u8]| {
    let text = String::from_utf8_lossy(data);
    let mut names = text.split('\0');
    let query = names.next().unwrap_or_default();
    let listed: Vec<String> = names
        .filter(|name| !name.is_empty())
        .map(str::to_string)
        .collect();
    let tree = Tree::new(listed.clone());
    let unique: BTreeSet<&String> = listed.iter().collect();
    assert_eq!(tree.len(), unique.len());
    check_rows(&tree, &listed);
    let found = tree.matches(query);
    assert!(found.len() <= files::MATCH_LIMIT);
    assert!(found.iter().all(|row| tree.has_file(&row.path)));
    check_index_output(data);
});

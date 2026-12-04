#![no_main]

use std::collections::BTreeSet;

use codemap::files::{self, Tree};
use libfuzzer_sys::fuzz_target;

fn check_rows(tree: &Tree, listed: &[String]) {
    let open: BTreeSet<String> = listed
        .iter()
        .flat_map(|name| files::ancestors(name))
        .map(str::to_string)
        .collect();
    let rows = tree.rows(&open);
    assert!(tree.rows(&BTreeSet::new()).len() <= rows.len());
    assert_eq!(rows.iter().filter(|row| !row.dir).count(), tree.len());
    for row in &rows {
        let _ = row.kind();
        if row.dir {
            assert!(tree.has_dir(&row.path), "{row:?}");
            let _ = tree.count_under(&row.path);
        } else {
            assert!(tree.has_file(&row.path), "{row:?}");
        }
    }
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
});

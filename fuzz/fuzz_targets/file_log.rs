#![no_main]

use codemap::git::graph::{self, is_object_id};
use libfuzzer_sys::fuzz_target;

fuzz_target!(|data: &[u8]| {
    let text = String::from_utf8_lossy(data);
    let (path, out) = text.split_once('\n').unwrap_or(("file.rs", &text));
    for found in graph::parse_file_log(out, path) {
        assert!(is_object_id(&found.commit.sha));
        assert!(!found.paths.is_empty());
        let _ = graph::renamed_from(&found.paths);
    }
});

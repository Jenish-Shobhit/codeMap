#![no_main]

use codemap::git::graph::{self, is_object_id};
use libfuzzer_sys::fuzz_target;

const NEWER: &str = "1111111111111111111111111111111111111111";
const OLDER: &str = "2222222222222222222222222222222222222222";

fn record_starts(out: &str) -> usize {
    out.matches("\n\0").count() + usize::from(out.starts_with('\0'))
}

fn record(sha: &str, subject: &str, name_status: &str) -> String {
    let head = [sha, "", "", "Test", "1789000000", subject].join("\0");
    format!("\0{head}\n\n{name_status}\n")
}

fn any_output_is_read_without_panic(text: &str) {
    let (path, out) = text.split_once('\n').unwrap_or(("file.rs", text));
    let found = graph::parse_file_log(out, path);
    assert!(found.len() <= record_starts(out));
    for commit in &found {
        assert!(is_object_id(&commit.commit.sha));
        assert!(!commit.paths.is_empty());
        let _ = graph::renamed_from(&commit.paths);
    }
}

fn a_subject_stays_in_its_own_commit(text: &str) {
    let subject: String = text.chars().filter(|c| !matches!(c, '\0' | '\n')).collect();
    let out = [
        record(NEWER, &subject, "M\ta.rs"),
        record(OLDER, "older", "A\ta.rs"),
    ]
    .concat();
    let found = graph::parse_file_log(&out, "a.rs");
    let read: Vec<(&str, &str)> = found
        .iter()
        .map(|c| (c.commit.sha.as_str(), c.commit.subject.as_str()))
        .collect();
    assert_eq!(read, [(NEWER, subject.trim_end()), (OLDER, "older")]);
    assert!(found.iter().all(|c| c.paths == ["a.rs"]));
}

fn a_quoted_name_stays_in_its_own_commit(text: &str) {
    let name: String = text
        .chars()
        .filter(|c| !matches!(c, '\0' | '\n' | '\t' | '"' | '\\'))
        .collect();
    if name.is_empty() {
        return;
    }
    let quoted = format!("\"{}\\t\\n\\\"\\\\\"", name);
    let wanted = format!("{name}\t\n\"\\");
    let out = [
        record(NEWER, "rename", &format!("R100\t{quoted}\tnew.rs")),
        record(OLDER, "add", &format!("A\t{quoted}")),
    ]
    .concat();
    let found = graph::parse_file_log(&out, "new.rs");
    assert_eq!(found.len(), 2);
    assert_eq!(found[0].paths, [wanted.clone(), "new.rs".to_string()]);
    assert_eq!(found[1].paths, [wanted]);
}

fuzz_target!(|data: &[u8]| {
    let text = String::from_utf8_lossy(data);
    any_output_is_read_without_panic(&text);
    a_subject_stays_in_its_own_commit(&text);
    a_quoted_name_stays_in_its_own_commit(&text);
});

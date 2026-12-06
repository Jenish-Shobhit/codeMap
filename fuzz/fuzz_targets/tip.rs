#![no_main]

use codemap::git::tip::{parse_branch, parse_log};
use libfuzzer_sys::fuzz_target;

fuzz_target!(|data: &[u8]| {
    let text = String::from_utf8_lossy(data);
    let (branch, out) = text.split_once('\n').unwrap_or(("main", &text));
    for tip in [parse_branch(out, branch), parse_log(out)] {
        if let Some(last) = &tip.last {
            assert!(!last.sha.is_empty());
            assert!(last.sha.bytes().all(|b| b.is_ascii_hexdigit()));
            assert!(last.short().len() <= 7);
            assert!(!last.subject.contains('\n') && !last.subject.contains('\r'));
        }
        if let Some(upstream) = &tip.upstream {
            assert!(!upstream.name.is_empty());
            assert!(!upstream.name.contains('\n'));
        }
    }
    assert_eq!(parse_log(out).upstream, None);
});

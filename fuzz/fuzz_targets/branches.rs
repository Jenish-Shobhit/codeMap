#![no_main]

use codemap::git::branch::{self, short_name, short_sha};
use libfuzzer_sys::fuzz_target;

fuzz_target!(|data: &[u8]| {
    let out = String::from_utf8_lossy(data);
    let branches = branch::parse_branches(&out);
    assert!(branches.len() <= out.lines().count());
    for found in &branches {
        assert!(found.tip.starts_with(short_sha(&found.tip)));
        assert!(!(found.current && found.elsewhere.is_some()));
        if let Some(upstream) = &found.upstream {
            let _ = short_name(&upstream.name);
        }
    }
});

#![no_main]

use codemap::custom;
use libfuzzer_sys::fuzz_target;

fuzz_target!(|data: &[u8]| {
    let text = String::from_utf8_lossy(data);
    let (pairs, skip) = custom::frontmatter(&text);
    assert!(skip <= text.lines().count());
    assert!(skip > 0 || pairs.is_empty());
    let _ = custom::is_backup(&text);
});

#![no_main]

use codemap::binary::{describe, kind_of, pixels, UNKNOWN_KIND};
use codemap::own_app::shown_at_once;
use libfuzzer_sys::fuzz_target;

fn name_from(data: &[u8]) -> String {
    let end = data.iter().position(|b| *b == b'\n').unwrap_or(0).min(64);
    String::from_utf8_lossy(&data[..end]).into_owned()
}

fuzz_target!(|data: &[u8]| {
    let found = pixels(data);
    if let Some(size) = found {
        assert!(size.width > 0 && size.height > 0, "{size:?}");
    }
    let name = name_from(data);
    let described = describe(&name, data);
    assert_eq!(described.pixels, found);
    assert_eq!(described.kind, kind_of(&name, data));
    assert!(!described.kind.is_empty());
    assert_eq!(kind_of("", &[]), UNKNOWN_KIND);
    let _ = shown_at_once(&name);
    for end in [0, 1, 8, 16, 24, 30, 64] {
        if let Some(head) = data.get(..end) {
            let _ = pixels(head);
        }
    }
});

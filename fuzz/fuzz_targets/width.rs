#![no_main]

use codemap::util::{pad, truncate, truncate_left, truncate_middle, width};
use libfuzzer_sys::fuzz_target;

fuzz_target!(|data: &[u8]| {
    let Some((&first, rest)) = data.split_first() else {
        return;
    };
    let text = String::from_utf8_lossy(rest);
    let widest = width(&text);
    let asked = usize::from(first);
    for max in [asked, asked % 8, widest, widest.saturating_sub(1)] {
        let cut = truncate(&text, max);
        assert!(width(&cut) <= max, "truncate({text:?}, {max}) = {cut:?}");
        let left = truncate_left(&text, max);
        assert!(
            width(&left) <= max,
            "truncate_left({text:?}, {max}) = {left:?}"
        );
        let middle = truncate_middle(&text, max);
        assert!(
            width(&middle) <= max,
            "truncate_middle({text:?}, {max}) = {middle:?}"
        );
        let padded = pad(&text, max);
        assert_eq!(width(&padded), max, "pad({text:?}, {max}) = {padded:?}");
        if widest <= max {
            assert_eq!(cut, text);
            assert_eq!(left, text);
            assert_eq!(middle, text);
        }
    }
});

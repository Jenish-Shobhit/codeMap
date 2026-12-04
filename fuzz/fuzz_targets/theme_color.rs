#![no_main]

use codemap::theme;
use libfuzzer_sys::fuzz_target;

fn is_hex_triplet(spelled: &str) -> bool {
    spelled.len() == 7
        && spelled.starts_with('#')
        && spelled.bytes().skip(1).all(|b| b.is_ascii_hexdigit())
}

fuzz_target!(|data: &[u8]| {
    let text = String::from_utf8_lossy(data);
    let color = format!("{:?}", theme::parse_color(&text));
    if is_hex_triplet(text.trim()) {
        assert!(color.starts_with("Rgb("), "{text:?} gave {color}");
    }
});

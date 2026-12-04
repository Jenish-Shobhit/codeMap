#![no_main]

use codemap::theme::{self, Theme};
use libfuzzer_sys::fuzz_target;

fuzz_target!(|data: &[u8]| {
    let text = String::from_utf8_lossy(data);
    let config = theme::parse_theme_config(&text);
    let (_, name) = theme::resolve_palette(&config);
    assert!(theme::canonical_theme_name(&name).is_some(), "{name:?}");
    let _ = Theme::from_config_text(&text);
});

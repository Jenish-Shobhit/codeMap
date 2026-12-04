#![no_main]

use codemap::gh::{self, Unavailable};
use codemap::util;
use libfuzzer_sys::fuzz_target;

fuzz_target!(|data: &[u8]| {
    let text = String::from_utf8_lossy(data);
    if let Ok(pulls) = gh::parse(&text) {
        for pull in pulls.values() {
            let checks = pull.checks;
            let _ = checks.passed + checks.failed + checks.running;
        }
    }
    if let Unavailable::Failed(said) = gh::refusal(&text) {
        assert!(util::width(&said) <= 80, "{said:?}");
        assert!(!said.chars().any(char::is_control), "{said:?}");
    }
});

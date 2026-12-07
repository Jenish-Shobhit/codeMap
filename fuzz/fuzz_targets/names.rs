#![no_main]

use codemap::git::names::{another_reads_the_same, may_stand_for_another};
use libfuzzer_sys::fuzz_target;

fn reads_as(name: &[u8]) -> String {
    String::from_utf8_lossy(name).into_owned()
}

fuzz_target!(|listed: &[u8]| {
    let names: Vec<&[u8]> = listed.split(|byte| *byte == 0).collect();
    for name in &names {
        let shown = reads_as(name);
        let is_text = std::str::from_utf8(name).is_ok();
        let another = names
            .iter()
            .any(|other| other != name && reads_as(other) == shown);
        let acted_on = !(may_stand_for_another(&shown) && another_reads_the_same(listed, &shown));
        assert_eq!(acted_on, is_text && !another, "{shown:?} in {listed:?}");
    }
});

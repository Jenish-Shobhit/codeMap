pub const STANDS_FOR_BYTES_THAT_ARE_NOT_TEXT: char = char::REPLACEMENT_CHARACTER;

pub fn may_stand_for_another(shown: &str) -> bool {
    shown.contains(STANDS_FOR_BYTES_THAT_ARE_NOT_TEXT)
}

pub fn another_reads_the_same(listed: &[u8], shown: &str) -> bool {
    listed
        .split(|byte| *byte == 0)
        .any(|name| name != shown.as_bytes() && String::from_utf8_lossy(name) == shown)
}

pub fn not_exact(shown: &str) -> String {
    format!(
        "{} is not the exact name (it holds bytes that are not text) · use git for it",
        crate::util::shown_name(shown)
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    const SHOWN: &str = "n\u{fffd}.txt";

    #[test]
    fn only_a_name_with_the_mark_can_stand_for_another() {
        assert!(may_stand_for_another(SHOWN));
        assert!(!may_stand_for_another("n.txt"));
        assert!(!may_stand_for_another("é ü 文.txt"));
    }

    #[test]
    fn a_name_whose_bytes_are_not_text_reads_the_same_as_the_mark() {
        assert!(another_reads_the_same(b"a.txt\0n\xff.txt\0", SHOWN));
        assert!(another_reads_the_same(
            b"n\xef\xbf\xbd.txt\0n\xff.txt\0",
            SHOWN
        ));
        assert!(another_reads_the_same(b"n\xc3.txt", SHOWN));
    }

    #[test]
    fn the_exact_name_alone_is_no_other_name() {
        assert!(!another_reads_the_same(
            b"a.txt\0n\xef\xbf\xbd.txt\0",
            SHOWN
        ));
        assert!(!another_reads_the_same(b"", SHOWN));
        assert!(!another_reads_the_same(
            b"n\xff\xff.txt\0m\xff.txt\0",
            SHOWN
        ));
    }

    #[test]
    fn a_folder_whose_bytes_are_not_text_is_told_from_one_that_is() {
        let shown = "d\u{fffd}/x.txt";
        assert!(another_reads_the_same(b"d\xfe/x.txt\0", shown));
        assert!(!another_reads_the_same(b"d\xef\xbf\xbd/x.txt\0", shown));
    }
}

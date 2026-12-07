use super::diff::unquote;

const MOST_FILES: usize = 1_000;
const WOULD_BE_OVERWRITTEN: &str = "would be overwritten by";

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Overwritten {
    pub untracked: bool,
    pub files: Vec<String>,
}

fn named_file(line: &str) -> Option<String> {
    let name = line.strip_prefix('\t')?.trim_end_matches('\r');
    let quoted = name.len() >= 2 && name.starts_with('"') && name.ends_with('"');
    let name = match quoted {
        true => unquote(name),
        false => name.to_string(),
    };
    (!name.trim().is_empty()).then_some(name)
}

pub fn would_be_overwritten(said: &str) -> Vec<Overwritten> {
    let mut found: Vec<Overwritten> = Vec::new();
    let mut open = false;
    for line in said.lines() {
        if line.contains(WOULD_BE_OVERWRITTEN) {
            found.push(Overwritten {
                untracked: line.contains("untracked"),
                files: Vec::new(),
            });
            open = true;
            continue;
        }
        let file = named_file(line).filter(|_| open);
        match (file, found.last_mut()) {
            (Some(file), Some(block)) if block.files.len() < MOST_FILES => block.files.push(file),
            (Some(_), _) => {}
            (None, _) => open = false,
        }
    }
    found.retain(|block| !block.files.is_empty());
    found
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_files_a_switch_would_overwrite_are_read_from_what_git_said() {
        let said = "error: Your local changes to the following files would be overwritten by checkout:\n\tf.txt\n\tsrc/g h.rs\nPlease commit your changes or stash them before you switch branches.\nAborting\n";
        assert_eq!(
            would_be_overwritten(said),
            [Overwritten {
                untracked: false,
                files: vec!["f.txt".into(), "src/g h.rs".into()],
            }]
        );
    }

    #[test]
    fn untracked_files_and_local_changes_are_told_apart() {
        let said = "error: Your local changes to the following files would be overwritten by merge:\n\ta.txt\nPlease commit your changes or stash them before you merge.\nerror: The following untracked working tree files would be overwritten by merge:\n\t\"caf\\303\\251.txt\"\n\tnew.txt\nPlease move or remove them before you merge.\nAborting\nMerge with strategy ort failed.\n";
        assert_eq!(
            would_be_overwritten(said),
            [
                Overwritten {
                    untracked: false,
                    files: vec!["a.txt".into()],
                },
                Overwritten {
                    untracked: true,
                    files: vec!["café.txt".into(), "new.txt".into()],
                },
            ]
        );
    }

    #[test]
    fn what_git_said_in_other_words_finds_nothing() {
        for said in [
            "",
            "fatal: invalid reference: nope",
            "error: Ihre lokalen Änderungen würden überschrieben werden:\n\tf.txt\n",
            "\tf.txt\n\tg.txt\n",
            "error: Your local changes would be overwritten by checkout:\nAborting\n",
            "would be overwritten by\n\t\n\t  \n",
        ] {
            assert_eq!(would_be_overwritten(said), [], "{said:?}");
        }
        let after_a_gap = "would be overwritten by checkout:\n\ta\nAborting\n\tb\n";
        assert_eq!(would_be_overwritten(after_a_gap)[0].files, ["a"]);
    }
}

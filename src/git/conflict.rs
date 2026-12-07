use std::collections::BTreeMap;
use std::path::Path;

use super::diff::{self, FileDiff};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Conflict {
    BothChanged,
    BothAdded,
    BothDeleted,
    AddedByUs,
    AddedByThem,
    DeletedByUs,
    DeletedByThem,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
struct Stages {
    base: bool,
    ours: bool,
    theirs: bool,
}

impl Conflict {
    fn of(stages: Stages) -> Option<Conflict> {
        let Stages { base, ours, theirs } = stages;
        Some(match (base, ours, theirs) {
            (true, true, true) => Conflict::BothChanged,
            (false, true, true) => Conflict::BothAdded,
            (true, false, false) => Conflict::BothDeleted,
            (false, true, false) => Conflict::AddedByUs,
            (false, false, true) => Conflict::AddedByThem,
            (true, false, true) => Conflict::DeletedByUs,
            (true, true, false) => Conflict::DeletedByThem,
            (false, false, false) => return None,
        })
    }

    pub fn words(self) -> &'static str {
        match self {
            Conflict::BothChanged => "both changed",
            Conflict::BothAdded => "both added",
            Conflict::BothDeleted => "both deleted",
            Conflict::AddedByUs => "added by us",
            Conflict::AddedByThem => "added by them",
            Conflict::DeletedByUs => "deleted by us",
            Conflict::DeletedByThem => "deleted by them",
        }
    }

    pub fn sides(self) -> &'static str {
        match self {
            Conflict::BothChanged => "both sides changed it",
            Conflict::BothAdded => "both sides added it",
            Conflict::BothDeleted => "both sides deleted it",
            Conflict::AddedByUs => "only our side added it",
            Conflict::AddedByThem => "only their side added it",
            Conflict::DeletedByUs => "our side deleted it and their side changed it",
            Conflict::DeletedByThem => "their side deleted it and our side changed it",
        }
    }

    pub fn is_a_deletion(self) -> bool {
        matches!(
            self,
            Conflict::BothDeleted | Conflict::DeletedByUs | Conflict::DeletedByThem
        )
    }

    pub fn our_side_has_it(self) -> bool {
        matches!(
            self,
            Conflict::BothChanged
                | Conflict::BothAdded
                | Conflict::AddedByUs
                | Conflict::DeletedByThem
        )
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Unmerged {
    pub path: String,
    pub conflict: Conflict,
}

fn stage_of(record: &[u8]) -> Option<(u8, String)> {
    let tab = record.iter().position(|b| *b == b'\t')?;
    let (about, path) = (&record[..tab], &record[tab + 1..]);
    let mut words = about.split(|b| *b == b' ');
    let (mode, object, stage) = (words.next()?, words.next()?, words.next()?);
    let octal = !mode.is_empty() && mode.iter().all(|b| (b'0'..=b'7').contains(b));
    let hex = !object.is_empty() && object.iter().all(u8::is_ascii_hexdigit);
    let stage = match stage {
        b"1" => 1,
        b"2" => 2,
        b"3" => 3,
        _ => return None,
    };
    if !octal || !hex || words.next().is_some() || path.is_empty() {
        return None;
    }
    Some((stage, String::from_utf8_lossy(path).into_owned()))
}

pub fn parse_unmerged(out: &[u8]) -> Vec<Unmerged> {
    let mut stages: BTreeMap<String, Stages> = BTreeMap::new();
    for (stage, path) in out.split(|b| *b == 0).filter_map(stage_of) {
        let seen = stages.entry(path).or_default();
        match stage {
            1 => seen.base = true,
            2 => seen.ours = true,
            _ => seen.theirs = true,
        }
    }
    stages
        .into_iter()
        .filter_map(|(path, seen)| Conflict::of(seen).map(|conflict| Unmerged { path, conflict }))
        .collect()
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InConflict {
    pub file: FileDiff,
    pub conflict: Conflict,
    pub in_folder: bool,
}

impl InConflict {
    pub fn path(&self) -> &str {
        &self.file.path
    }

    pub fn about(&self) -> String {
        let place = match (self.in_folder, self.conflict.our_side_has_it()) {
            (false, _) => "it is not in the working folder",
            (true, true) => "the working folder has our side",
            (true, false) => "the working folder has their side",
        };
        format!("{} · {place}", self.conflict.sides())
    }
}

pub fn in_folder(root: &Path, rel: &str) -> bool {
    std::fs::symlink_metadata(root.join(rel)).is_ok()
}

pub fn take_conflicts(
    root: &Path,
    unmerged: Vec<Unmerged>,
    against_ours: &mut Vec<FileDiff>,
) -> Vec<InConflict> {
    unmerged
        .into_iter()
        .map(|Unmerged { path, conflict }| {
            let shown = against_ours.iter().position(|file| file.path == path);
            let in_folder = in_folder(root, &path);
            let file = match (shown, in_folder, conflict.our_side_has_it()) {
                (Some(at), _, _) => against_ours.remove(at),
                (None, true, false) => diff::added_file(root, &path),
                (None, _, _) => diff::unchanged(&path),
            };
            InConflict {
                file,
                conflict,
                in_folder,
            }
        })
        .collect()
}

const MARK: usize = 7;

pub fn is_conflict_mark(line: &str) -> bool {
    let line = line.strip_suffix('\r').unwrap_or(line);
    let Some(&first) = line.as_bytes().first() else {
        return false;
    };
    if !matches!(first, b'<' | b'|' | b'=' | b'>') {
        return false;
    }
    if line.bytes().take_while(|&b| b == first).count() != MARK {
        return false;
    }
    let rest = &line[MARK..];
    match first {
        b'=' => rest.is_empty(),
        _ => rest.is_empty() || rest.starts_with(' '),
    }
}

pub fn has_conflict_marks(text: &str) -> bool {
    text.lines().any(is_conflict_mark)
}

#[cfg(test)]
mod tests {
    use super::*;

    const SHA: &str = "49c30a32667e70b91b8985f10920783cef88b6d6";

    fn record(stage: u8, path: &str) -> String {
        format!("100644 {SHA} {stage}\t{path}\0")
    }

    #[test]
    fn the_stages_in_the_index_name_each_of_the_seven_kinds_of_conflict() {
        let mut out = String::new();
        for (stages, path) in [
            (&[1, 2, 3][..], "uu.txt"),
            (&[2, 3][..], "aa.txt"),
            (&[1][..], "dd.txt"),
            (&[2][..], "au.txt"),
            (&[3][..], "ua.txt"),
            (&[1, 3][..], "du.txt"),
            (&[1, 2][..], "ud.txt"),
        ] {
            for stage in stages {
                out.push_str(&record(*stage, path));
            }
        }
        let unmerged = parse_unmerged(out.as_bytes());
        let found: Vec<(&str, &str)> = unmerged
            .iter()
            .map(|u| (u.path.as_str(), u.conflict.words()))
            .collect();
        assert_eq!(
            found,
            [
                ("aa.txt", "both added"),
                ("au.txt", "added by us"),
                ("dd.txt", "both deleted"),
                ("du.txt", "deleted by us"),
                ("ua.txt", "added by them"),
                ("ud.txt", "deleted by them"),
                ("uu.txt", "both changed"),
            ]
        );
    }

    #[test]
    fn a_record_that_is_not_an_unmerged_entry_is_left_out() {
        let out = format!(
            "100644 {SHA} 0\tmerged.txt\0100644 {SHA} 4\tfour.txt\0no tab here\0\
             100644 {SHA} 2\t\0100644 nothex 2\tbad.txt\0100648 {SHA} 2\tmode.txt\0\
             100644 {SHA} 2 extra\tmore.txt\0100644 {SHA} 2\tname\twith tab\0\
             100644 {SHA} 2\tcaf\u{e9} \u{1b}[31m.txt\0"
        );
        let found = parse_unmerged(out.as_bytes());
        let paths: Vec<&str> = found.iter().map(|u| u.path.as_str()).collect();
        assert_eq!(paths, ["caf\u{e9} \u{1b}[31m.txt", "name\twith tab"]);
        assert!(found.iter().all(|u| u.conflict == Conflict::AddedByUs));
        assert_eq!(parse_unmerged(b""), []);
        assert_eq!(parse_unmerged(b"\0\0\0"), []);
    }

    #[test]
    fn only_a_line_that_starts_with_a_conflict_mark_counts() {
        for mark in [
            "<<<<<<< HEAD",
            "<<<<<<<",
            "|||||||  base",
            "=======",
            "=======\r",
            ">>>>>>> other",
            ">>>>>>> 1a2b3c4 (feat: x)",
        ] {
            assert!(is_conflict_mark(mark), "{mark:?}");
        }
        for plain in [
            "",
            "<<<<<<",
            " <<<<<<< HEAD",
            "<<<<<<<< HEAD",
            "<<<<<<<HEAD",
            "======= x",
            "========",
            "a <<<<<<< b",
            ">>>>>>",
            "<<<<<<=",
            "ééééééé",
            "=\u{1d}\u{fffd}==",
            "<<é<<<<<",
            "<<<<<<é",
        ] {
            assert!(!is_conflict_mark(plain), "{plain:?}");
        }
        assert!(has_conflict_marks(
            "a\n<<<<<<< HEAD\nb\n=======\nc\n>>>>>>> o\n"
        ));
        assert!(!has_conflict_marks("a\nb\n==========\n"));
    }

    #[test]
    fn a_file_in_conflict_says_which_side_did_what_and_what_the_folder_holds() {
        let entry = |conflict, in_folder| InConflict {
            file: diff::unchanged("f.txt"),
            conflict,
            in_folder,
        };
        assert_eq!(
            entry(Conflict::DeletedByThem, false).about(),
            "their side deleted it and our side changed it · it is not in the working folder"
        );
        assert_eq!(
            entry(Conflict::DeletedByThem, true).about(),
            "their side deleted it and our side changed it · the working folder has our side"
        );
        assert_eq!(
            entry(Conflict::DeletedByUs, true).about(),
            "our side deleted it and their side changed it · the working folder has their side"
        );
        assert!(Conflict::BothDeleted.is_a_deletion() && !Conflict::BothAdded.is_a_deletion());
    }
}

use super::diff::{self, FileDiff, FileStatus, Modes, SUBMODULE};

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Submodule {
    pub new_commits: bool,
    pub changed_files: bool,
    pub untracked_files: bool,
}

impl Submodule {
    pub fn of_a_staged_commit() -> Submodule {
        Submodule {
            new_commits: true,
            ..Submodule::default()
        }
    }

    pub fn changed(self) -> bool {
        self.new_commits || self.changed_files || self.untracked_files
    }

    pub fn words(self) -> String {
        let parts = [
            (self.new_commits, "new commits"),
            (self.changed_files, "changed files"),
            (self.untracked_files, "has files not tracked"),
        ];
        let mut said = vec!["submodule"];
        said.extend(parts.iter().filter(|(on, _)| *on).map(|(_, words)| *words));
        said.join(" · ")
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Entry {
    pub path: String,
    pub staged: bool,
    pub inside: Submodule,
}

pub const GITMODULES: &str = ".gitmodules";

const MERGED: &str = "0";

pub fn staged_blob(listed: &[u8], wanted: &str) -> Option<String> {
    listed.split(|b| *b == 0).find_map(|record| {
        let record = std::str::from_utf8(record).ok()?;
        let (about, path) = record.split_once('\t')?;
        let mut words = about.split(' ');
        let (_mode, object, stage) = (words.next()?, words.next()?, words.next()?);
        let one_entry = words.next().is_none() && path == wanted && stage == MERGED;
        (one_entry && super::graph::is_object_id(object)).then(|| object.to_string())
    })
}

const PATH_KEY_END: &str = ".path";

pub fn paths_listed(out: &[u8]) -> Vec<String> {
    out.split(|b| *b == 0)
        .filter_map(|record| {
            let record = String::from_utf8_lossy(record);
            let (key, path) = record.split_once('\n')?;
            let named = key.starts_with("submodule.") && key.ends_with(PATH_KEY_END);
            (named && !path.is_empty()).then(|| path.to_string())
        })
        .collect()
}

const ORDINARY: &str = "1";
const RENAMED: &str = "2";
const FIELDS_BEFORE_THE_PATH: usize = 8;

fn flag(field: &[u8], at: usize, set: u8) -> bool {
    field.get(at) == Some(&set)
}

fn entry_of(record: &str, fields_before_the_path: usize) -> Option<Entry> {
    let fields: Vec<&str> = record.splitn(fields_before_the_path + 1, ' ').collect();
    let [xy, sub] = [fields.get(1)?, fields.get(2)?].map(|f| f.as_bytes());
    let path = fields.get(fields_before_the_path)?;
    if sub.len() != 4 || sub[0] != b'S' || xy.len() != 2 || path.is_empty() {
        return None;
    }
    Some(Entry {
        path: path.to_string(),
        staged: xy[0] == b'M',
        inside: Submodule {
            new_commits: flag(sub, 1, b'C'),
            changed_files: flag(sub, 2, b'M'),
            untracked_files: flag(sub, 3, b'U'),
        },
    })
}

pub fn parse_status(out: &[u8]) -> Vec<Entry> {
    let mut records = out.split(|b| *b == 0).map(String::from_utf8_lossy);
    let mut entries = Vec::new();
    while let Some(record) = records.next() {
        let kind = record.split(' ').next().unwrap_or_default();
        let entry = match kind {
            ORDINARY => entry_of(&record, FIELDS_BEFORE_THE_PATH),
            RENAMED => {
                records.next();
                entry_of(&record, FIELDS_BEFORE_THE_PATH + 1)
            }
            _ => None,
        };
        entries.extend(entry);
    }
    entries
}

fn without_its_text(file: &mut FileDiff, inside: Submodule) {
    file.hunks.clear();
    file.cut = None;
    file.submodule = Some(inside);
}

pub fn mark(staged: &mut [FileDiff], unstaged: &mut Vec<FileDiff>, entries: &[Entry]) {
    for entry in entries {
        if entry.staged {
            if let Some(file) = staged.iter_mut().find(|f| f.path == entry.path) {
                if file.status != FileStatus::KindChanged {
                    without_its_text(file, Submodule::of_a_staged_commit());
                }
            }
        }
        if !entry.inside.changed() {
            continue;
        }
        match unstaged.iter_mut().find(|f| f.path == entry.path) {
            Some(file) if file.status == FileStatus::KindChanged => {}
            Some(file) => without_its_text(file, entry.inside),
            None => unstaged.push(FileDiff {
                modes: Modes {
                    old: Some(SUBMODULE),
                    new: Some(SUBMODULE),
                },
                submodule: Some(entry.inside),
                ..diff::unchanged(&entry.path)
            }),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SHA: &str = "ba155d2d97a82715c990cbb35a65fbc780286845";

    fn record(xy: &str, sub: &str, path: &str) -> String {
        format!("1 {xy} {sub} 160000 160000 160000 {SHA} {SHA} {path}\0")
    }

    #[test]
    fn the_three_states_git_tells_apart_are_read_from_porcelain_v2() {
        let out = [
            record(".M", "SC..", "new commits"),
            record(".M", "S.M.", "changed"),
            record(".M", "S..U", "untracked"),
            record("M.", "S...", "staged"),
            record(".M", "N...", "a file"),
            format!("2 R. S... 160000 160000 160000 {SHA} {SHA} R100 moved\0before\0"),
            "? loose.txt\0".to_string(),
        ]
        .concat();
        let entries = parse_status(out.as_bytes());
        let said: Vec<(&str, bool, String)> = entries
            .iter()
            .map(|e| (e.path.as_str(), e.staged, e.inside.words()))
            .collect();
        assert_eq!(
            said,
            [
                ("new commits", false, "submodule · new commits".to_string()),
                ("changed", false, "submodule · changed files".to_string()),
                (
                    "untracked",
                    false,
                    "submodule · has files not tracked".to_string()
                ),
                ("staged", true, "submodule".to_string()),
                ("moved", false, "submodule".to_string()),
            ]
        );
    }

    #[test]
    fn the_blob_of_gitmodules_is_its_merged_entry_in_the_index() {
        let other = "0123456789012345678901234567890123456789";
        let listed = format!(
            "100644 {other} 1\t.gitmodules\0100644 {other} 0\tsub/.gitmodules\0\
             100644 {other} 0\t.gitmodules.old\0100644 nothex 0\t.gitmodules\0\
             100644 {other} 0 extra\t.gitmodules\0100644 {SHA} 0\t.gitmodules\0"
        );
        assert_eq!(
            staged_blob(listed.as_bytes(), GITMODULES).as_deref(),
            Some(SHA)
        );
        let conflicted = format!("100644 {SHA} 2\t.gitmodules\0100644 {other} 3\t.gitmodules\0");
        assert_eq!(staged_blob(conflicted.as_bytes(), GITMODULES), None);
        assert_eq!(staged_blob(b"", GITMODULES), None);
        let long = "a".repeat(64);
        let sha256 = format!("100644 {long} 0\t.gitmodules\0");
        assert_eq!(
            staged_blob(sha256.as_bytes(), GITMODULES),
            Some(long.clone())
        );
        let bytes_after = [sha256.as_bytes(), b"\xff\0"].concat();
        assert_eq!(staged_blob(&bytes_after, GITMODULES), Some(long));
    }

    #[test]
    fn paths_come_from_the_path_keys_of_gitmodules() {
        let out = b"submodule.lib.path\nvendor/lib\0submodule.lib.url\n../lib\0submodule.odd.path\nwith space\0submodule.empty.path\n\0";
        assert_eq!(paths_listed(out), ["vendor/lib", "with space"]);
    }

    #[test]
    fn marking_takes_the_text_away_and_adds_a_row_for_a_submodule_with_untracked_files_only() {
        let text = diff::parse(&format!(
            "diff --git a/sub b/sub\nindex {}..{} 160000\n--- a/sub\n+++ b/sub\n@@ -1 +1 @@\n-Subproject commit {SHA}\n+Subproject commit {SHA}-dirty\n",
            &SHA[..7],
            &SHA[..7]
        ));
        let mut staged = Vec::new();
        let mut unstaged = text.clone();
        let entries = parse_status(
            [record(".M", "S.M.", "sub"), record(".M", "S..U", "other")]
                .concat()
                .as_bytes(),
        );
        mark(&mut staged, &mut unstaged, &entries);
        let rows: Vec<(&str, usize, Option<String>)> = unstaged
            .iter()
            .map(|f| {
                (
                    f.path.as_str(),
                    f.hunks.len(),
                    f.submodule.map(Submodule::words),
                )
            })
            .collect();
        assert_eq!(
            rows,
            [
                ("sub", 0, Some("submodule · changed files".to_string())),
                (
                    "other",
                    0,
                    Some("submodule · has files not tracked".to_string())
                ),
            ]
        );
        assert_eq!(unstaged[1].status, diff::FileStatus::Modified);
    }
}

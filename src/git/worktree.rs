use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

use super::branch::{self, short_sha, Upstream};
use super::conflict::{InConflict, Unmerged};
use super::graph::{self, is_object_id, Commit, LOG_FORMAT};
use super::progress::{self, Doing};
use super::{
    discover, status, worktrees, FileDiff, FileStatus, GitError, Looking, RepoInfo, Worktree,
};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Change {
    pub path: String,
    pub status: FileStatus,
    pub adds: usize,
    pub dels: usize,
    pub binary: bool,
}

impl Change {
    fn of(file: &FileDiff) -> Change {
        Change {
            path: file.path.clone(),
            status: file.status,
            adds: file.adds(),
            dels: file.dels(),
            binary: file.binary,
        }
    }
}

fn unmerged(entry: &InConflict) -> Unmerged {
    Unmerged {
        path: entry.path().to_string(),
        conflict: entry.conflict,
    }
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Uncommitted {
    pub conflicts: Vec<Unmerged>,
    pub staged: Vec<Change>,
    pub unstaged: Vec<Change>,
    pub doing: Option<Doing>,
}

impl Uncommitted {
    fn both(&self) -> impl Iterator<Item = &Change> {
        self.staged.iter().chain(&self.unstaged)
    }

    pub fn has_changes(&self) -> bool {
        !self.staged.is_empty() || !self.unstaged.is_empty()
    }

    pub fn is_clean(&self) -> bool {
        self.conflicts.is_empty() && !self.has_changes() && self.doing.is_none()
    }

    pub fn under_way(&self) -> Option<String> {
        progress::under_way(self.doing.as_ref(), self.conflicts.len())
    }

    pub fn files(&self) -> usize {
        let paths: BTreeSet<&str> = self.both().map(|change| change.path.as_str()).collect();
        paths.len()
    }

    pub fn adds(&self) -> usize {
        self.both().map(|change| change.adds).sum()
    }

    pub fn dels(&self) -> usize {
        self.both().map(|change| change.dels).sum()
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Changes {
    Read(Uncommitted),
    Missing,
    Unreadable(String),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Checkout {
    pub path: PathBuf,
    pub head: Option<String>,
    pub branch: Option<String>,
    pub upstream: Option<Upstream>,
    pub locked: Option<String>,
    pub prunable: Option<String>,
    pub changes: Changes,
    pub last: Option<Commit>,
}

impl Checkout {
    pub fn is_missing(&self) -> bool {
        self.changes == Changes::Missing
    }

    pub fn head_label(&self) -> String {
        match (&self.branch, &self.head) {
            (Some(branch), _) => branch.clone(),
            (None, Some(head)) => short_sha(head).to_string(),
            (None, None) => "no commits".into(),
        }
    }
}

pub type Scratch<'a> = &'a dyn Fn(&RepoInfo) -> PathBuf;

fn changes_in(folder: &Path, scratch: Scratch) -> Changes {
    missing_if_gone_meanwhile(changes_read_in(folder, scratch), folder)
}

fn missing_if_gone_meanwhile(read: Changes, folder: &Path) -> Changes {
    match read {
        Changes::Unreadable(_) if !folder.is_dir() => Changes::Missing,
        read => read,
    }
}

fn changes_read_in(folder: &Path, scratch: Scratch) -> Changes {
    if !folder.is_dir() {
        return Changes::Missing;
    }
    let info = match discover(folder) {
        Ok(info) if info.root == folder => info,
        Ok(_) | Err(None) => return Changes::Missing,
        Err(Some(e)) => return Changes::Unreadable(e.0),
    };
    match status(&info, &scratch(&info)) {
        Ok(read) => Changes::Read(Uncommitted {
            conflicts: read.conflicts.iter().map(unmerged).collect(),
            staged: read.staged.iter().map(Change::of).collect(),
            unstaged: read.unstaged.iter().map(Change::of).collect(),
            doing: read.doing,
        }),
        Err(e) => Changes::Unreadable(e.0),
    }
}

fn is_born(sha: &str) -> bool {
    sha.bytes().any(|digit| digit != b'0')
}

fn born(head: Option<String>) -> Option<String> {
    head.filter(|sha| is_born(sha))
}

struct Known {
    upstreams: BTreeMap<String, Option<Upstream>>,
    last: BTreeMap<String, Commit>,
}

fn checkout(listed: Worktree, known: &Known, scratch: Scratch) -> Checkout {
    let path = listed.path.canonicalize().unwrap_or(listed.path);
    let upstream = listed
        .branch
        .as_ref()
        .and_then(|name| known.upstreams.get(name).cloned().flatten());
    let head = born(listed.head);
    Checkout {
        changes: changes_in(&path, scratch),
        path,
        last: head.as_ref().and_then(|sha| known.last.get(sha)).cloned(),
        head,
        branch: listed.branch,
        upstream,
        locked: listed.locked,
        prunable: listed.prunable,
    }
}

pub fn last_commits(looking: &Looking, heads: &[&str]) -> BTreeMap<String, Commit> {
    let shas: BTreeSet<&str> = heads
        .iter()
        .copied()
        .filter(|sha| is_object_id(sha) && is_born(sha))
        .collect();
    if shas.is_empty() {
        return BTreeMap::new();
    }
    let mut args = vec![
        "log",
        "--no-walk=unsorted",
        "--no-show-signature",
        LOG_FORMAT,
        "--end-of-options",
    ];
    args.extend(shas);
    args.push("--");
    looking
        .run(&args)
        .map(|out| graph::parse_log(&out))
        .unwrap_or_default()
        .into_iter()
        .map(|commit| {
            let sha = commit.sha.clone();
            let last = Commit {
                refs: Vec::new(),
                body: String::new(),
                ..commit
            };
            (sha, last)
        })
        .collect()
}

pub fn read(looking: &Looking, scratch: Scratch) -> Result<Vec<Checkout>, GitError> {
    let listed: Vec<Worktree> = worktrees(looking)?
        .into_iter()
        .filter(|worktree| !worktree.bare)
        .collect();
    let heads: Vec<&str> = listed.iter().filter_map(|w| w.head.as_deref()).collect();
    let known = Known {
        upstreams: branch::local(looking)
            .unwrap_or_default()
            .into_iter()
            .map(|branch| (branch.name, branch.upstream))
            .collect(),
        last: last_commits(looking, &heads),
    };
    let checkouts: Vec<Checkout> = listed
        .into_iter()
        .map(|worktree| checkout(worktree, &known, scratch))
        .collect();
    match lost_while_read(looking.root(), &checkouts) {
        Some(lost) => Err(lost),
        None => Ok(checkouts),
    }
}

fn lost_while_read(root: &Path, checkouts: &[Checkout]) -> Option<GitError> {
    if !root.is_dir() {
        return Some(super::the_folder_is_gone(root));
    }
    checkouts
        .iter()
        .any(|own| own.path == root && own.is_missing())
        .then(|| super::not_the_repository_opened(root))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn change(path: &str, adds: usize, dels: usize) -> Change {
        Change {
            path: path.into(),
            status: FileStatus::Modified,
            adds,
            dels,
            binary: false,
        }
    }

    #[test]
    fn a_file_in_both_lists_is_one_file_and_its_lines_add_up() {
        let partly_staged = Uncommitted {
            staged: vec![change("a.py", 1, 2), change("b.py", 3, 0)],
            unstaged: vec![change("a.py", 2, 0), change("c.py", 0, 4)],
            ..Uncommitted::default()
        };
        assert_eq!(
            (
                partly_staged.files(),
                partly_staged.adds(),
                partly_staged.dels()
            ),
            (3, 6, 6)
        );
        assert!(!partly_staged.is_clean());
        let clean = Uncommitted::default();
        assert!(clean.is_clean());
        assert_eq!((clean.files(), clean.adds(), clean.dels()), (0, 0, 0));
    }

    #[test]
    fn a_file_in_conflict_or_a_merge_under_way_is_not_clean() {
        use crate::git::conflict::Conflict;
        let in_conflict = Uncommitted {
            conflicts: vec![Unmerged {
                path: "f.txt".into(),
                conflict: Conflict::BothChanged,
            }],
            doing: Some(Doing::Merging {
                with: vec!["other".into()],
            }),
            ..Uncommitted::default()
        };
        assert!(!in_conflict.is_clean() && !in_conflict.has_changes());
        assert_eq!(
            in_conflict.files(),
            0,
            "files counts what is not in conflict"
        );
        assert_eq!(
            in_conflict.under_way().as_deref(),
            Some("merging other · 1 file in conflict")
        );
        let resolved = Uncommitted {
            conflicts: Vec::new(),
            ..in_conflict.clone()
        };
        assert!(!resolved.is_clean(), "a merge not yet committed");
        assert_eq!(resolved.under_way().as_deref(), Some("merging other"));
        let left_alone = Uncommitted {
            doing: None,
            ..in_conflict
        };
        assert!(!left_alone.is_clean());
        assert_eq!(
            left_alone.under_way().as_deref(),
            Some("1 file in conflict")
        );
        assert_eq!(Uncommitted::default().under_way(), None);
    }

    #[test]
    fn a_checkout_is_named_by_its_branch_or_its_short_hash() {
        let on = |branch: Option<&str>, head: Option<&str>| Checkout {
            path: PathBuf::from("/code/repo"),
            head: born(head.map(str::to_string)),
            branch: branch.map(str::to_string),
            upstream: None,
            locked: None,
            prunable: None,
            changes: Changes::Missing,
            last: None,
        };
        assert_eq!(
            on(Some("feat/x"), Some("a384f27ac8b1")).head_label(),
            "feat/x"
        );
        assert_eq!(on(None, Some("a384f27ac8b1")).head_label(), "a384f27");
        let unborn = on(None, Some("0000000000000000000000000000000000000000"));
        assert_eq!(
            (unborn.head.as_ref(), unborn.head_label().as_str()),
            (None, "no commits")
        );
        assert!(unborn.is_missing());
    }

    #[test]
    fn a_read_whose_own_folder_went_away_or_lost_its_repository_says_so_for_the_whole_page() {
        let at = |path: &Path, changes: Changes| Checkout {
            path: path.to_path_buf(),
            head: None,
            branch: Some("main".into()),
            upstream: None,
            locked: None,
            prunable: None,
            changes,
            last: None,
        };
        let root = std::env::temp_dir().canonicalize().unwrap();
        let elsewhere = root.join("codemap-a-worktree-that-is-not-there");
        let read = Changes::Read(Uncommitted::default());
        let other_missing = [at(&root, read.clone()), at(&elsewhere, Changes::Missing)];
        assert_eq!(lost_while_read(&root, &other_missing), None);
        let own_missing = [at(&root, Changes::Missing), at(&elsewhere, read)];
        assert_eq!(
            lost_while_read(&root, &own_missing),
            Some(crate::git::not_the_repository_opened(&root))
        );
        assert_eq!(
            lost_while_read(&elsewhere, &other_missing),
            Some(crate::git::the_folder_is_gone(&elsewhere))
        );
    }

    #[test]
    fn a_worktree_whose_folder_went_while_it_was_read_is_missing_not_unreadable() {
        let here = std::env::temp_dir();
        let gone = here.join("codemap-a-worktree-folder-that-went-away");
        let said = || Changes::Unreadable("fatal: Unable to read current working directory".into());
        assert_eq!(missing_if_gone_meanwhile(said(), &gone), Changes::Missing);
        assert_eq!(missing_if_gone_meanwhile(said(), &here), said());
        let read = Changes::Read(Uncommitted::default());
        assert_eq!(missing_if_gone_meanwhile(read.clone(), &gone), read);
    }
}

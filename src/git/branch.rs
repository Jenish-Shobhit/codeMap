use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use super::graph::{self, Commit, LOG_FORMAT};
use super::worktree::Change;
use super::write::{as_typed, said};
use super::{names, FileStatus, GitError, Looking};
use crate::util;

const FIELDS: &str = "--format=%(refname)%00%(objectname)%00%(upstream)%00%(upstream:track,nobracket)%00%(HEAD)%00%(worktreepath)%00%(authordate:unix)%00%(authorname)%00";
pub const FIELDS_OF_A_BRANCH: usize = 8;
const REMOTE_FIELDS: &str = "--format=%(refname)%00%(symref)";
const LOCAL: &str = "refs/heads/";
const REMOTE: &str = "refs/remotes/";
const REMOTE_HEAD: &str = "HEAD";

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Upstream {
    pub name: String,
    pub ahead: usize,
    pub behind: usize,
    pub gone: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Branch {
    pub name: String,
    pub tip: String,
    pub current: bool,
    pub elsewhere: Option<PathBuf>,
    pub upstream: Option<Upstream>,
    pub time: i64,
    pub author: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Remote {
    pub name: String,
    pub branches: Vec<String>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Branches {
    pub local: Vec<Branch>,
    pub remotes: Vec<Remote>,
    pub default: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Unique {
    pub total: usize,
    pub behind: usize,
    pub commits: Vec<Commit>,
    pub files: Result<Vec<Change>, String>,
}

impl Default for Unique {
    fn default() -> Self {
        Unique {
            total: 0,
            behind: 0,
            commits: Vec::new(),
            files: Ok(Vec::new()),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Deletion {
    pub branch: String,
    pub tip: String,
    pub only_here: usize,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Merged {
    AlreadyUpToDate,
    FastForward,
    Commit,
    Conflicts(usize),
    Unfinished(String),
}

pub fn short_name(refname: &str) -> &str {
    refname
        .strip_prefix(LOCAL)
        .or_else(|| refname.strip_prefix(REMOTE))
        .unwrap_or(refname)
}

pub fn short_sha(sha: &str) -> &str {
    sha.char_indices()
        .nth(7)
        .map_or(sha, |(end, _)| &sha[..end])
}

fn count_after(track: &str, word: &str) -> usize {
    track
        .split(", ")
        .find_map(|part| part.strip_prefix(word))
        .and_then(|n| n.trim().parse().ok())
        .unwrap_or(0)
}

fn parse_branch(record: &[&str; FIELDS_OF_A_BRANCH]) -> Option<Branch> {
    let [refname, tip, upstream, track, head, worktree, time, author] = record;
    let name = refname
        .trim_start_matches('\n')
        .strip_prefix(LOCAL)?
        .to_string();
    let tip = tip.to_string();
    let current = *head == "*";
    let time = time.trim().parse().ok();
    Some(Branch {
        name,
        tip,
        current,
        elsewhere: (!current && !worktree.is_empty()).then(|| PathBuf::from(worktree)),
        upstream: (!upstream.is_empty()).then(|| Upstream {
            name: short_name(upstream).to_string(),
            ahead: count_after(track, "ahead "),
            behind: count_after(track, "behind "),
            gone: *track == "gone",
        }),
        time: time.unwrap_or(0),
        author: author.to_string(),
    })
}

pub fn parse_branches(out: &str) -> Vec<Branch> {
    let fields: Vec<&str> = out.split('\0').collect();
    let (records, _) = fields.as_chunks::<FIELDS_OF_A_BRANCH>();
    records.iter().filter_map(parse_branch).collect()
}

pub fn parse_remotes(names: &str, refs: &str) -> Vec<Remote> {
    let listed: Vec<(&str, &str)> = refs
        .lines()
        .map(|line| line.split_once('\0').unwrap_or((line, "")))
        .collect();
    names
        .lines()
        .filter(|name| !name.is_empty())
        .map(|name| {
            let prefix = format!("{REMOTE}{name}/");
            let head = listed
                .iter()
                .find(|(refname, _)| refname.strip_prefix(&prefix) == Some(REMOTE_HEAD))
                .and_then(|(_, target)| target.strip_prefix(&prefix));
            let mut branches: Vec<String> = listed
                .iter()
                .filter_map(|(refname, _)| refname.strip_prefix(&prefix))
                .filter(|branch| *branch != REMOTE_HEAD && !branch.is_empty())
                .map(str::to_string)
                .collect();
            branches.sort_by_key(|branch| Some(branch.as_str()) != head);
            Remote {
                name: name.to_string(),
                branches,
            }
        })
        .collect()
}

fn status_of(raw: &str) -> Option<FileStatus> {
    let letter = raw.rsplit(' ').next()?.chars().next()?;
    Some(match letter {
        'A' => FileStatus::Added,
        'D' => FileStatus::Deleted,
        'R' => FileStatus::Renamed,
        'C' => FileStatus::Copied,
        'T' => FileStatus::KindChanged,
        _ => FileStatus::Modified,
    })
}

struct Counted {
    adds: usize,
    dels: usize,
    binary: bool,
}

fn counted(adds: &str, dels: &str) -> Counted {
    Counted {
        adds: adds.parse().unwrap_or(0),
        dels: dels.parse().unwrap_or(0),
        binary: adds == "-" && dels == "-",
    }
}

pub fn parse_files_differ(out: &str) -> Vec<Change> {
    let mut fields = out.split('\0').peekable();
    let mut named: Vec<(FileStatus, String)> = Vec::new();
    while let Some(raw) = fields.next_if(|field| field.starts_with(':')) {
        let Some(status) = status_of(raw) else {
            continue;
        };
        if matches!(status, FileStatus::Renamed | FileStatus::Copied) {
            fields.next();
        }
        let Some(path) = fields.next() else {
            break;
        };
        named.push((status, path.to_string()));
    }
    let mut counts: BTreeMap<String, Counted> = BTreeMap::new();
    while let Some(stat) = fields.next() {
        let mut parts = stat.splitn(3, '\t');
        let (Some(adds), Some(dels), Some(path)) = (parts.next(), parts.next(), parts.next())
        else {
            continue;
        };
        let path = match path {
            "" => {
                fields.next();
                fields.next().unwrap_or_default()
            }
            path => path,
        };
        counts.insert(path.to_string(), counted(adds, dels));
    }
    let mut changes: Vec<Change> = named
        .into_iter()
        .map(|(status, path)| {
            let found = counts.get(&path);
            Change {
                status,
                adds: found.map_or(0, |c| c.adds),
                dels: found.map_or(0, |c| c.dels),
                binary: found.is_some_and(|c| c.binary),
                path,
            }
        })
        .collect();
    changes.sort_by(|a, b| {
        let size = |c: &Change| c.adds.saturating_add(c.dels);
        size(b).cmp(&size(a)).then_with(|| a.path.cmp(&b.path))
    });
    changes
}

fn exists(looking: &Looking, refname: &str) -> bool {
    looking
        .run(&["show-ref", "--verify", "--quiet", refname])
        .is_ok()
}

fn origin_head(looking: &Looking) -> Option<String> {
    let target = looking
        .run(&["symbolic-ref", "-q", "refs/remotes/origin/HEAD"])
        .ok()?;
    let name = target.trim().strip_prefix("refs/remotes/origin/")?;
    Some(name.to_string())
}

pub fn default_branch(looking: &Looking) -> Option<String> {
    let mut names: Vec<String> = origin_head(looking).into_iter().collect();
    names.extend(["main".to_string(), "master".to_string()]);
    names
        .iter()
        .flat_map(|name| [format!("{LOCAL}{name}"), format!("{REMOTE}origin/{name}")])
        .find(|refname| exists(looking, refname))
}

fn remotes(looking: &Looking) -> Result<Vec<Remote>, GitError> {
    let names = looking.run(&["remote"])?;
    let refs = looking.run(&["for-each-ref", REMOTE_FIELDS, "refs/remotes"])?;
    Ok(parse_remotes(&names, &refs))
}

pub fn local(looking: &Looking) -> Result<Vec<Branch>, GitError> {
    let out = looking.run(&["for-each-ref", FIELDS, "refs/heads"])?;
    Ok(parse_branches(&out))
}

pub fn list(looking: &Looking) -> Result<Branches, GitError> {
    Ok(Branches {
        local: local(looking)?,
        remotes: remotes(looking)?,
        default: default_branch(looking),
    })
}

pub fn find(looking: &Looking, name: &str) -> Result<Branch, GitError> {
    let out = looking.run(&["for-each-ref", FIELDS, &format!("{LOCAL}{name}")])?;
    parse_branches(&out)
        .into_iter()
        .find(|branch| branch.name == name)
        .ok_or_else(|| GitError(format!("there is no branch named {name}")))
}

fn count(looking: &Looking, revisions: &[&str]) -> Result<usize, GitError> {
    let args = [&["rev-list", "--count"], revisions, &["--"]].concat();
    looking
        .run(&args)?
        .trim()
        .parse()
        .map_err(|_| GitError("git rev-list printed no count".into()))
}

fn behind_and_ahead(looking: &Looking, both_sides: &str) -> Result<(usize, usize), GitError> {
    let out = looking.run(&[
        "rev-list",
        "--left-right",
        "--count",
        "--end-of-options",
        both_sides,
        "--",
    ])?;
    let mut counts = out.split_whitespace().map(str::parse::<usize>);
    match (counts.next(), counts.next()) {
        (Some(Ok(behind)), Some(Ok(ahead))) => Ok((behind, ahead)),
        _ => Err(GitError("git rev-list printed no count".into())),
    }
}

fn commits_in(looking: &Looking, range: &str, shown: usize) -> Result<Vec<Commit>, GitError> {
    let most = format!("-n{shown}");
    let out = looking.run(&[
        "log",
        &most,
        "--no-show-signature",
        LOG_FORMAT,
        "--end-of-options",
        range,
        "--",
    ])?;
    Ok(graph::parse_log(&out)
        .into_iter()
        .map(|commit| Commit {
            refs: Vec::new(),
            ..commit
        })
        .collect())
}

pub fn files_differ(looking: &Looking, both_sides: &str) -> Result<Vec<Change>, GitError> {
    let out = looking.run(&[
        "diff",
        "--raw",
        "--numstat",
        "-z",
        "-M",
        "--no-color",
        "--no-ext-diff",
        "--no-textconv",
        "--end-of-options",
        both_sides,
        "--",
    ])?;
    Ok(parse_files_differ(&out))
}

pub fn unique_commits(
    looking: &Looking,
    branch: &str,
    base: &str,
    shown: usize,
) -> Result<Unique, GitError> {
    let tip = format!("{LOCAL}{branch}");
    let both_sides = format!("{base}...{tip}");
    let (behind, total) = behind_and_ahead(looking, &both_sides)?;
    let commits = commits_in(looking, &format!("{base}..{tip}"), shown)?;
    let files = match total {
        0 => Ok(Vec::new()),
        _ => files_differ(looking, &both_sides).map_err(|e| e.0),
    };
    Ok(Unique {
        total,
        behind,
        commits,
        files,
    })
}

pub fn only_here(looking: &Looking, branch: &str) -> Result<usize, GitError> {
    count(
        looking,
        &[
            &format!("{LOCAL}{branch}"),
            "--not",
            &format!("--exclude={branch}"),
            "--branches",
            "--remotes",
        ],
    )
}

pub fn on_origin(looking: &Looking, sha: &str) -> Result<bool, GitError> {
    let holding = looking.run(&[
        "for-each-ref",
        "--count=1",
        "--format=%(refname)",
        &format!("--contains={sha}"),
        &format!("{REMOTE}origin/"),
    ])?;
    Ok(!holding.trim().is_empty())
}

fn acted_on(name: &str) -> Result<(), GitError> {
    if name.starts_with('-') {
        return Err(GitError(format!(
            "{} starts with a dash: codeMap does not act on it",
            util::shown_name(name)
        )));
    }
    Ok(())
}

const LOCAL_NAMES: &str = "--format=%(refname:lstrip=2)%00";

fn exact_branch(looking: &Looking, name: &str) -> Result<(), GitError> {
    if !names::may_stand_for_another(name) {
        return Ok(());
    }
    let mut cmd = looking.git()?;
    cmd.args(["for-each-ref", LOCAL_NAMES, LOCAL]);
    let listed: Vec<u8> = looking
        .ran(cmd)?
        .into_iter()
        .filter(|byte| *byte != b'\n')
        .collect();
    match names::another_reads_the_same(&listed, name) {
        true => Err(GitError(names::not_exact(name))),
        false => Ok(()),
    }
}

pub fn exact_name_stops_at(looking: &Looking, name: &str) -> Option<String> {
    exact_branch(looking, name).err().map(|refused| refused.0)
}

fn typed(root: &Path, args: &[&str]) -> Result<(), GitError> {
    let mut cmd = as_typed(root);
    cmd.args(args);
    let output = cmd.output().map_err(|e| super::not_started(&cmd, &e))?;
    said(args[0], &output)
}

pub fn switch(looking: &Looking, name: &str) -> Result<(), GitError> {
    acted_on(name)?;
    exact_branch(looking, name)?;
    typed(looking.root(), &["switch", "--no-guess", "--", name])
}

pub fn create(looking: &Looking, name: &str) -> Result<(), GitError> {
    let valid = match looking.run(&["check-ref-format", "--branch", name]) {
        Ok(normal) => normal.trim_end_matches('\n') == name,
        Err(refused) if super::refused_by_git(&refused.0) => false,
        Err(not_checked) => return Err(not_checked),
    };
    if !valid {
        return Err(GitError(format!(
            "{name:?} is not a valid branch name: nothing created"
        )));
    }
    if exists(looking, &format!("{LOCAL}{name}")) {
        return Err(GitError(format!(
            "a branch named {} already exists: nothing created",
            util::shown_name(name)
        )));
    }
    typed(looking.root(), &["switch", "-c", name])
}

fn head(looking: &Looking) -> Option<String> {
    looking
        .run(&["rev-parse", "-q", "--verify", "HEAD^{commit}"])
        .ok()
        .map(|sha| sha.trim().to_string())
}

fn merging(looking: &Looking) -> bool {
    looking
        .run(&["rev-parse", "-q", "--verify", "MERGE_HEAD"])
        .is_ok()
}

pub fn conflicted(looking: &Looking) -> usize {
    looking
        .output(&["ls-files", "-u", "-z"])
        .map(|out| super::conflict::parse_unmerged(&out).len())
        .unwrap_or(0)
}

fn names_only_the_branch(looking: &Looking, branch: &Branch) -> Result<(), GitError> {
    let spelled = format!("{}^{{commit}}", branch.name);
    let resolved = looking.run(&["rev-parse", "-q", "--verify", &spelled]).ok();
    if resolved.as_deref().map(str::trim) == Some(branch.tip.as_str()) {
        return Ok(());
    }
    Err(GitError(format!(
        "{} also names another ref: codeMap will not guess which one to merge",
        util::shown_name(&branch.name)
    )))
}

pub fn merge(looking: &Looking, name: &str) -> Result<Merged, GitError> {
    acted_on(name)?;
    exact_branch(looking, name)?;
    let branch = find(looking, name)?;
    if branch.current {
        return Err(GitError(format!(
            "{} is the current branch: a branch does not merge into itself",
            util::shown_name(name)
        )));
    }
    names_only_the_branch(looking, &branch)?;
    let before = head(looking);
    let was_merging = merging(looking);
    let mut cmd = as_typed(looking.root());
    cmd.env("GIT_MERGE_AUTOEDIT", "no")
        .args(["merge", "--no-edit", "--", name]);
    let output = cmd.output().map_err(|e| super::not_started(&cmd, &e))?;
    let refused = said("merge", &output);
    if let (Err(why), false, true) = (&refused, was_merging, merging(looking)) {
        return Ok(match conflicted(looking) {
            0 => Merged::Unfinished(why.0.clone()),
            conflicts => Merged::Conflicts(conflicts),
        });
    }
    refused?;
    let after = head(looking);
    Ok(if after == before {
        Merged::AlreadyUpToDate
    } else if after.as_deref() == Some(branch.tip.as_str()) {
        Merged::FastForward
    } else {
        Merged::Commit
    })
}

pub fn deletion(looking: &Looking, name: &str, home: Option<&Path>) -> Result<Deletion, GitError> {
    acted_on(name)?;
    exact_branch(looking, name)?;
    let branch = find(looking, name)?;
    if branch.current {
        return Err(GitError(format!(
            "{} is the current branch: switch to another one before deleting it",
            util::shown_name(name)
        )));
    }
    if let Some(path) = &branch.elsewhere {
        return Err(GitError(format!(
            "{} is checked out in {}: nothing deleted",
            util::shown_name(name),
            util::shown_name(&util::tilde(path, home))
        )));
    }
    Ok(Deletion {
        branch: branch.name,
        tip: branch.tip,
        only_here: only_here(looking, name)?,
    })
}

pub fn delete(looking: &Looking, asked: &Deletion, home: Option<&Path>) -> Result<(), GitError> {
    if deletion(looking, &asked.branch, home)? != *asked {
        return Err(GitError(format!(
            "{} changed since the question was asked: nothing deleted",
            util::shown_name(&asked.branch)
        )));
    }
    typed(looking.root(), &["branch", "-D", "--", &asked.branch])
}

#[cfg(test)]
mod tests {
    use super::*;

    fn line(fields: &[&str]) -> String {
        let mut all = fields.to_vec();
        all.resize(FIELDS_OF_A_BRANCH, "");
        format!("{}\0", all.join("\0"))
    }

    #[test]
    fn a_branch_line_gives_its_name_tip_upstream_and_where_it_is_checked_out() {
        let out = [
            line(&[
                "refs/heads/feat/x",
                "a384f27ac8b1",
                "refs/remotes/origin/feat/x",
                "ahead 2, behind 1",
                " ",
                "",
                "1790027040",
                "Jenish Shobhit",
            ]),
            line(&[
                "refs/heads/main",
                "6c4772177b2b",
                "refs/remotes/origin/main",
                "",
                "*",
                "/code/repo",
            ]),
            line(&["refs/heads/topic", "6c4772177b2b", "", "", " ", "/code/wt"]),
            line(&[
                "refs/heads/old",
                "1111111",
                "refs/remotes/origin/old",
                "gone",
                " ",
                "",
            ]),
            line(&[
                "refs/heads/local",
                "2222222",
                "refs/heads/main",
                "behind 12",
                " ",
                "",
            ]),
            line(&["refs/tags/v1", "abc", "", "", " "]),
            "garbage".to_string(),
        ]
        .join("\n");
        let branches = parse_branches(&out);
        let names: Vec<&str> = branches.iter().map(|b| b.name.as_str()).collect();
        assert_eq!(names, ["feat/x", "main", "topic", "old", "local"]);
        let upstream = |at: usize| branches[at].upstream.clone().unwrap();
        assert_eq!(
            upstream(0),
            Upstream {
                name: "origin/feat/x".into(),
                ahead: 2,
                behind: 1,
                gone: false
            }
        );
        assert_eq!((upstream(1).ahead, upstream(1).behind), (0, 0));
        assert!(branches[1].current && branches[1].elsewhere.is_none());
        assert_eq!(branches[2].upstream, None);
        assert_eq!(branches[2].elsewhere, Some(PathBuf::from("/code/wt")));
        assert!(upstream(3).gone);
        assert_eq!(
            (upstream(4).name.as_str(), upstream(4).behind),
            ("main", 12)
        );
        assert_eq!(
            (branches[0].time, branches[0].author.as_str()),
            (1_790_027_040, "Jenish Shobhit")
        );
        assert_eq!((branches[1].time, branches[1].author.as_str()), (0, ""));
    }

    #[test]
    fn a_worktree_folder_whose_name_holds_a_line_break_keeps_its_branch_whole() {
        let out = [
            line(&[
                "refs/heads/nlb",
                "6c4772177b2b",
                "",
                "",
                " ",
                "/code/wt\nsecond line",
                "1790027040",
                "Test",
            ]),
            line(&[
                "refs/heads/main",
                "6c4772177b2b",
                "",
                "",
                "*",
                "/code/repo",
                "1790027000",
                "Test",
            ]),
        ]
        .join("\n");
        let branches = parse_branches(&format!("{out}\n"));
        let names: Vec<&str> = branches.iter().map(|b| b.name.as_str()).collect();
        assert_eq!(names, ["nlb", "main"]);
        assert_eq!(
            branches[0].elsewhere,
            Some(PathBuf::from("/code/wt\nsecond line"))
        );
        assert_eq!(
            (branches[0].time, branches[0].author.as_str()),
            (1_790_027_040, "Test")
        );
        assert!(branches[1].current);
    }

    #[test]
    fn remote_branches_are_named_with_the_one_origin_head_points_at_first() {
        let refs = [
            "refs/remotes/origin/HEAD\0refs/remotes/origin/main",
            "refs/remotes/origin/chore/release",
            "refs/remotes/origin/docs/keys",
            "refs/remotes/origin/main",
            "refs/remotes/fork/topic",
            "refs/remotes/originals/x",
            "garbage",
        ]
        .join("\n");
        let remotes = parse_remotes("origin\nfork\nempty\n", &refs);
        let named = |at: usize| (remotes[at].name.as_str(), remotes[at].branches.clone());
        assert_eq!(
            named(0),
            (
                "origin",
                vec!["main".into(), "chore/release".into(), "docs/keys".into()]
            )
        );
        assert_eq!(named(1), ("fork", vec!["topic".into()]));
        assert_eq!(named(2), ("empty", Vec::<String>::new()));
        assert!(parse_remotes("", &refs).is_empty());
    }

    fn told(changes: &[Change]) -> Vec<String> {
        changes
            .iter()
            .map(|c| {
                let counts = match c.binary {
                    true => "binary".to_string(),
                    false => format!("+{} -{}", c.adds, c.dels),
                };
                format!("{} {} {counts}", c.status.letter(), c.path)
            })
            .collect()
    }

    #[test]
    fn the_files_that_differ_take_their_letter_from_raw_and_their_counts_from_numstat() {
        let out = [
            ":000000 100644 0000000 bdc955b A",
            "bin.dat",
            ":100644 000000 587be6b 0000000 D",
            "gone.txt",
            ":100644 100644 f9d9a01 007f726 M",
            "keep.txt",
            ":100644 100644 b3c5a95 b3c5a95 R100",
            "old.txt",
            "new.txt",
            ":100644 120000 1111111 2222222 T",
            "tool.sh",
            "-\t-\tbin.dat",
            "0\t1\tgone.txt",
            "2\t1\tkeep.txt",
            "0\t0\t",
            "old.txt",
            "new.txt",
            "0\t0\ttool.sh",
            "",
        ]
        .join("\0");
        assert_eq!(
            told(&parse_files_differ(&out)),
            [
                "M keep.txt +2 -1",
                "D gone.txt +0 -1",
                "A bin.dat binary",
                "R new.txt +0 -0",
                "T tool.sh +0 -0",
            ],
            "the biggest change first"
        );
        assert!(parse_files_differ("").is_empty());
        assert!(parse_files_differ(":garbage").is_empty());
        assert_eq!(
            told(&parse_files_differ(":100644 100644 a b M\0a.py\0")),
            ["M a.py +0 -0"],
            "a file without counts"
        );
    }

    #[test]
    fn short_names_drop_the_ref_namespace() {
        assert_eq!(short_name("refs/heads/feat/x"), "feat/x");
        assert_eq!(short_name("refs/remotes/origin/main"), "origin/main");
        assert_eq!(short_name("main"), "main");
        assert_eq!(short_sha("a384f27ac8b1"), "a384f27");
        assert_eq!(short_sha("a38"), "a38");
    }

    #[test]
    fn a_tip_that_is_not_hex_is_shortened_by_characters() {
        assert_eq!(short_sha("日本語のテキスト"), "日本語のテキス");
        assert_eq!(short_sha("ab日本語のテキスト"), "ab日本語のテ");
        assert_eq!(short_sha("日本"), "日本");
    }

    #[test]
    fn a_name_that_starts_with_a_dash_is_never_passed_to_git() {
        let nowhere = Path::new("/codemap-test/not-a-repository");
        let opened = super::super::RepoInfo {
            root: nowhere.to_path_buf(),
            git_dir: nowhere.join(".git"),
            common_dir: nowhere.join(".git"),
            head: None,
            branch: None,
            bare: false,
        };
        let nowhere = Looking::at(&opened, &nowhere.join("scratch"));
        for refused in [
            switch(&nowhere, "--detach").map(drop),
            merge(&nowhere, "-s").map(drop),
            deletion(&nowhere, "-D", None).map(drop),
        ] {
            assert!(refused.unwrap_err().0.contains("starts with a dash"));
        }
    }
}

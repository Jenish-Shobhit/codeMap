use std::path::Path;

use super::graph::is_object_id;
use super::run;
use crate::contents;
use crate::util;

const STATE_FILE_BYTES: u64 = 8 * 1024;
const MESSAGE_BYTES: u64 = 64 * 1024;
const LONGEST_NAME: usize = 200;
const LONGEST_SUBJECT: usize = 120;
const MOST_HEADS: usize = 8;
const MOST_STEPS: usize = 1_000_000;

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Rebase {
    pub head_name: Option<String>,
    pub onto: Option<String>,
    pub at: Option<String>,
    pub of: Option<String>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct StateFiles {
    pub rebase_merge: Option<Rebase>,
    pub rebase_apply: Option<Rebase>,
    pub applying: bool,
    pub merge_head: Option<String>,
    pub cherry_pick_head: Option<String>,
    pub revert_head: Option<String>,
    pub bisect_log: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Step {
    pub at: usize,
    pub of: usize,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Doing {
    Merging {
        with: Vec<String>,
    },
    Rebasing {
        branch: Option<String>,
        onto: Option<String>,
        step: Option<Step>,
    },
    Applying {
        step: Option<Step>,
    },
    CherryPicking {
        commit: Option<String>,
    },
    Reverting {
        commit: Option<String>,
    },
    Bisecting,
}

fn first_word(text: &str) -> Option<&str> {
    text.split_whitespace().next()
}

fn object_id(text: &Option<String>) -> Option<String> {
    let word = first_word(text.as_deref()?)?;
    is_object_id(word).then(|| word.to_ascii_lowercase())
}

fn object_ids(text: &str) -> Vec<String> {
    text.lines()
        .filter_map(first_word)
        .filter(|word| is_object_id(word))
        .map(str::to_ascii_lowercase)
        .take(MOST_HEADS)
        .collect()
}

fn branch_of(head_name: &Option<String>) -> Option<String> {
    let name = head_name.as_deref()?.trim();
    let branch = name.strip_prefix("refs/heads/")?;
    let clean: String = branch
        .chars()
        .filter(|c| !util::is_hidden_or_control(*c))
        .take(LONGEST_NAME)
        .collect();
    (!clean.is_empty()).then_some(clean)
}

fn count(text: &Option<String>) -> Option<usize> {
    first_word(text.as_deref()?)?.parse().ok()
}

fn step_of(rebase: &Rebase) -> Option<Step> {
    let (at, of) = (count(&rebase.at)?, count(&rebase.of)?);
    (1 <= at && at <= of && of <= MOST_STEPS).then_some(Step { at, of })
}

fn rebasing(rebase: &Rebase) -> Doing {
    Doing::Rebasing {
        branch: branch_of(&rebase.head_name),
        onto: object_id(&rebase.onto),
        step: step_of(rebase),
    }
}

pub fn parse(files: &StateFiles) -> Option<Doing> {
    if let Some(rebase) = &files.rebase_merge {
        return Some(rebasing(rebase));
    }
    if let Some(rebase) = &files.rebase_apply {
        return Some(match files.applying {
            true => Doing::Applying {
                step: step_of(rebase),
            },
            false => rebasing(rebase),
        });
    }
    if let Some(heads) = &files.merge_head {
        return Some(Doing::Merging {
            with: object_ids(heads),
        });
    }
    if files.cherry_pick_head.is_some() {
        return Some(Doing::CherryPicking {
            commit: object_id(&files.cherry_pick_head),
        });
    }
    if files.revert_head.is_some() {
        return Some(Doing::Reverting {
            commit: object_id(&files.revert_head),
        });
    }
    files.bisect_log.then_some(Doing::Bisecting)
}

fn text_of(path: &Path, cap: u64) -> Option<String> {
    let head = contents::head(path, cap).ok()?;
    Some(String::from_utf8_lossy(&head.bytes).into_owned())
}

fn rebase_in(dir: &Path, at: &str, of: &str) -> Option<Rebase> {
    if !dir.is_dir() {
        return None;
    }
    let read = |name: &str| text_of(&dir.join(name), STATE_FILE_BYTES);
    Some(Rebase {
        head_name: read("head-name"),
        onto: read("onto"),
        at: read(at),
        of: read(of),
    })
}

pub fn read(git_dir: &Path) -> StateFiles {
    let read = |name: &str| text_of(&git_dir.join(name), STATE_FILE_BYTES);
    let apply = git_dir.join("rebase-apply");
    StateFiles {
        rebase_merge: rebase_in(&git_dir.join("rebase-merge"), "msgnum", "end"),
        rebase_apply: rebase_in(&apply, "next", "last"),
        applying: apply.join("applying").is_file(),
        merge_head: read("MERGE_HEAD"),
        cherry_pick_head: read("CHERRY_PICK_HEAD"),
        revert_head: read("REVERT_HEAD"),
        bisect_log: git_dir.join("BISECT_LOG").is_file(),
    }
}

pub fn short(sha: &str) -> &str {
    sha.get(..7).unwrap_or(sha)
}

pub fn name_of(root: &Path, sha: &str) -> String {
    let points_at = format!("--points-at={sha}");
    let refs = run(
        root,
        &[
            "for-each-ref",
            "--format=%(refname)",
            &points_at,
            "refs/heads/",
            "refs/remotes/",
        ],
    )
    .unwrap_or_default();
    let names: Vec<&str> = refs.lines().collect();
    let local = names.iter().find_map(|r| r.strip_prefix("refs/heads/"));
    let remote = names
        .iter()
        .filter_map(|r| r.strip_prefix("refs/remotes/"))
        .find(|name| !name.ends_with("/HEAD"));
    match local.or(remote) {
        Some(name) => name.chars().take(LONGEST_NAME).collect(),
        None => short(sha).to_string(),
    }
}

fn named(root: &Path, doing: Doing) -> Doing {
    let name = |sha: String| name_of(root, &sha);
    match doing {
        Doing::Merging { with } => Doing::Merging {
            with: with.into_iter().map(name).collect(),
        },
        Doing::Rebasing { branch, onto, step } => Doing::Rebasing {
            branch,
            onto: onto.map(name),
            step,
        },
        Doing::CherryPicking { commit } => Doing::CherryPicking {
            commit: commit.as_deref().map(|sha| short(sha).to_string()),
        },
        Doing::Reverting { commit } => Doing::Reverting {
            commit: commit.as_deref().map(|sha| short(sha).to_string()),
        },
        other => other,
    }
}

pub fn doing(root: &Path, git_dir: &Path) -> Option<Doing> {
    parse(&read(git_dir)).map(|doing| named(root, doing))
}

pub fn subject_of(message: &str) -> Option<String> {
    let line = message
        .lines()
        .map(str::trim)
        .find(|line| !line.is_empty() && !line.starts_with('#'))?;
    let clean: String = line
        .chars()
        .filter(|c| !util::is_hidden_or_control(*c))
        .take(LONGEST_SUBJECT)
        .collect();
    let clean = clean.trim().to_string();
    (!clean.is_empty()).then_some(clean)
}

pub fn proposed_subject(git_dir: &Path) -> Option<String> {
    subject_of(&text_of(&git_dir.join("MERGE_MSG"), MESSAGE_BYTES)?)
}

pub fn merge_parents(heads: &str) -> Option<Vec<&str>> {
    let lines: Vec<&str> = heads.split_terminator('\n').collect();
    lines
        .iter()
        .all(|line| is_object_id(line))
        .then(|| lines.into_iter().take(MOST_HEADS).collect())
}

pub fn commits_a_merge(root: &Path, git_dir: &Path) -> bool {
    let read = |name: &str| text_of(&git_dir.join(name), STATE_FILE_BYTES);
    let Some(heads) = read("MERGE_HEAD") else {
        return false;
    };
    let Some(parents) = merge_parents(&heads).filter(|parents| !parents.is_empty()) else {
        return false;
    };
    if read("MERGE_MODE").as_deref() == Some("no-ff") {
        return true;
    }
    let mut args = vec!["merge-base", "--independent", "HEAD"];
    args.extend(parents);
    run(root, &args).is_ok_and(|kept| kept.lines().count() > 1)
}

fn joined(names: &[String]) -> String {
    names.join(", ")
}

fn both_or_either(first: Option<String>, second: Option<String>) -> Option<String> {
    match (first, second) {
        (Some(first), Some(second)) => Some(format!("{first} · {second}")),
        (first, second) => first.or(second),
    }
}

pub fn under_way(doing: Option<&Doing>, in_conflict: usize) -> Option<String> {
    let files = (in_conflict > 0)
        .then(|| util::plural(in_conflict, "file in conflict", "files in conflict"));
    both_or_either(doing.map(Doing::words), files)
}

pub fn under_way_longest_first(doing: Option<&Doing>, in_conflict: usize) -> Vec<String> {
    let count = (in_conflict > 0).then(|| format!("{in_conflict} in conflict"));
    let verb = doing.map(|d| d.verb().to_string());
    let brief = both_or_either(verb.clone(), count.clone());
    let mut said: Vec<String> = [under_way(doing, in_conflict), brief, count.or(verb)]
        .into_iter()
        .flatten()
        .collect();
    said.dedup();
    said
}

impl Doing {
    pub fn words(&self) -> String {
        match self {
            Doing::Merging { with } if with.is_empty() => "merging".to_string(),
            Doing::Merging { with } => format!("merging {}", joined(with)),
            Doing::Rebasing { branch, onto, step } => {
                let mut said = "rebasing".to_string();
                if let Some(branch) = branch {
                    said.push_str(&format!(" {branch}"));
                }
                if let Some(onto) = onto {
                    said.push_str(&format!(" onto {onto}"));
                }
                if let Some(step) = step {
                    said.push_str(&format!(" · {} of {}", step.at, step.of));
                }
                said
            }
            Doing::Applying { step: Some(step) } => {
                format!("applying patches · {} of {}", step.at, step.of)
            }
            Doing::Applying { step: None } => "applying patches".to_string(),
            Doing::CherryPicking { commit: Some(c) } => format!("cherry-picking {c}"),
            Doing::CherryPicking { commit: None } => "cherry-picking".to_string(),
            Doing::Reverting { commit: Some(c) } => format!("reverting {c}"),
            Doing::Reverting { commit: None } => "reverting".to_string(),
            Doing::Bisecting => "bisecting".to_string(),
        }
    }

    pub fn verb(&self) -> &'static str {
        match self {
            Doing::Merging { .. } => "merging",
            Doing::Rebasing { .. } => "rebasing",
            Doing::Applying { .. } => "applying patches",
            Doing::CherryPicking { .. } => "cherry-picking",
            Doing::Reverting { .. } => "reverting",
            Doing::Bisecting => "bisecting",
        }
    }

    pub fn noun(&self) -> &'static str {
        match self {
            Doing::Merging { .. } => "merge",
            Doing::Rebasing { .. } => "rebase",
            Doing::Applying { .. } => "patches",
            Doing::CherryPicking { .. } => "cherry-pick",
            Doing::Reverting { .. } => "revert",
            Doing::Bisecting => "bisect",
        }
    }

    pub fn finished_by_a_commit(&self) -> bool {
        matches!(
            self,
            Doing::Merging { .. } | Doing::CherryPicking { .. } | Doing::Reverting { .. }
        )
    }

    pub fn goes_on_in_a_terminal(&self) -> Option<&'static str> {
        match self {
            Doing::Rebasing { .. } => {
                Some("rebasing: go on with git rebase --continue in a terminal")
            }
            Doing::Applying { .. } => {
                Some("applying patches: go on with git am --continue in a terminal")
            }
            _ => None,
        }
    }

    pub fn rebased_branch(&self) -> Option<&str> {
        match self {
            Doing::Rebasing { branch, .. } => branch.as_deref(),
            _ => None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const A: &str = "1a2b3c4d5e6f708192a3b4c5d6e7f80910a1b2c3";
    const B: &str = "ffeeddccbbaa99887766554433221100ffeeddcc";

    fn some(text: &str) -> Option<String> {
        Some(text.to_string())
    }

    fn rebase(head_name: &str, onto: &str, at: &str, of: &str) -> Rebase {
        Rebase {
            head_name: some(head_name),
            onto: some(onto),
            at: some(at),
            of: some(of),
        }
    }

    #[test]
    fn a_rebase_names_the_branch_the_base_and_the_step() {
        let files = StateFiles {
            rebase_merge: Some(rebase(
                "refs/heads/feat/graph\n",
                &format!("{A}\n"),
                "2\n",
                "5\n",
            )),
            merge_head: some(B),
            ..Default::default()
        };
        let doing = parse(&files).unwrap();
        assert_eq!(
            doing,
            Doing::Rebasing {
                branch: some("feat/graph"),
                onto: some(A),
                step: Some(Step { at: 2, of: 5 }),
            },
            "a rebase wins over a merge it stopped in"
        );
        assert_eq!(doing.rebased_branch(), Some("feat/graph"));
        let named = Doing::Rebasing {
            branch: some("feat/graph"),
            onto: some("main"),
            step: Some(Step { at: 2, of: 5 }),
        };
        assert_eq!(named.words(), "rebasing feat/graph onto main · 2 of 5");
        assert_eq!(
            named.goes_on_in_a_terminal(),
            Some("rebasing: go on with git rebase --continue in a terminal")
        );
        assert!(!named.finished_by_a_commit());
    }

    #[test]
    fn a_rebase_with_files_it_cannot_read_says_what_it_can() {
        let detached = StateFiles {
            rebase_apply: Some(rebase("detached HEAD", "not a sha", "7", "3")),
            ..Default::default()
        };
        assert_eq!(
            parse(&detached),
            Some(Doing::Rebasing {
                branch: None,
                onto: None,
                step: None
            })
        );
        assert_eq!(parse(&detached).unwrap().words(), "rebasing");
        let garbled = StateFiles {
            rebase_merge: Some(rebase("refs/heads/\u{1b}[31mx\u{202e}y", "", "0", "x")),
            ..Default::default()
        };
        assert_eq!(
            parse(&garbled).unwrap().rebased_branch(),
            Some("[31mxy"),
            "control and bidi characters are dropped"
        );
        let am = StateFiles {
            rebase_apply: Some(rebase("", "", "2", "4")),
            applying: true,
            ..Default::default()
        };
        assert_eq!(parse(&am).unwrap().words(), "applying patches · 2 of 4");
    }

    #[test]
    fn a_merge_a_cherry_pick_a_revert_and_a_bisect_each_say_what_they_are() {
        let merge = StateFiles {
            merge_head: Some(format!("{A}\n{B}\njunk\n")),
            cherry_pick_head: some(B),
            ..Default::default()
        };
        assert_eq!(
            parse(&merge),
            Some(Doing::Merging {
                with: vec![A.to_string(), B.to_string()]
            })
        );
        let pick = StateFiles {
            cherry_pick_head: Some(format!("{}\n", A.to_uppercase())),
            revert_head: some(B),
            bisect_log: true,
            ..Default::default()
        };
        assert_eq!(parse(&pick), Some(Doing::CherryPicking { commit: some(A) }));
        let revert = StateFiles {
            revert_head: some("short"),
            ..Default::default()
        };
        assert_eq!(parse(&revert), Some(Doing::Reverting { commit: None }));
        let bisect = StateFiles {
            bisect_log: true,
            ..Default::default()
        };
        assert_eq!(parse(&bisect), Some(Doing::Bisecting));
        assert_eq!(parse(&StateFiles::default()), None);
        assert_eq!(
            Doing::Merging {
                with: vec!["other".into()]
            }
            .words(),
            "merging other"
        );
        assert_eq!(
            Doing::CherryPicking {
                commit: some("1a2b3c4")
            }
            .words(),
            "cherry-picking 1a2b3c4"
        );
        assert_eq!(
            Doing::Reverting {
                commit: some("1a2b3c4")
            }
            .words(),
            "reverting 1a2b3c4"
        );
        assert_eq!(Doing::Bisecting.words(), "bisecting");
        assert!(Doing::Merging { with: Vec::new() }.finished_by_a_commit());
    }

    #[test]
    fn what_is_under_way_is_said_in_full_then_shorter_for_a_narrow_row() {
        let merging = Doing::Merging {
            with: vec!["other".into()],
        };
        assert_eq!(
            under_way(Some(&merging), 2).as_deref(),
            Some("merging other · 2 files in conflict")
        );
        assert_eq!(
            under_way_longest_first(Some(&merging), 1),
            [
                "merging other · 1 file in conflict",
                "merging · 1 in conflict",
                "1 in conflict"
            ]
        );
        let rebasing = Doing::Rebasing {
            branch: some("topic"),
            onto: some("main"),
            step: Some(Step { at: 1, of: 2 }),
        };
        assert_eq!(
            under_way_longest_first(Some(&rebasing), 0),
            ["rebasing topic onto main · 1 of 2", "rebasing"]
        );
        assert_eq!(
            under_way_longest_first(Some(&Doing::Bisecting), 0),
            ["bisecting"]
        );
        assert_eq!(
            under_way_longest_first(None, 3),
            ["3 files in conflict", "3 in conflict"]
        );
        assert!(under_way_longest_first(None, 0).is_empty());
        assert_eq!(under_way(None, 0), None);
    }

    #[test]
    fn the_proposed_subject_is_the_first_line_that_is_not_a_comment() {
        assert_eq!(
            subject_of("\n# Conflicts:\n#\tf.txt\n  Merge branch 'other'  \n\nbody\n").as_deref(),
            Some("Merge branch 'other'")
        );
        assert_eq!(
            subject_of("fix: \u{1b}[31mred\u{7}\u{202e}").as_deref(),
            Some("fix: [31mred")
        );
        assert_eq!(subject_of(&"x".repeat(500)).map(|s| s.len()), Some(120));
        assert_eq!(subject_of("# only\n#comments\n\n"), None);
        assert_eq!(subject_of("\u{1b}\u{7}"), None);
    }

    #[test]
    fn the_parents_of_a_merge_are_read_as_git_reads_them() {
        assert_eq!(merge_parents(""), Some(vec![]));
        assert_eq!(merge_parents(&format!("{A}\n")), Some(vec![A]));
        assert_eq!(merge_parents(&format!("{A}\n{B}")), Some(vec![A, B]));
        assert_eq!(merge_parents(&format!("{A} extra\n")), None);
        assert_eq!(merge_parents(&format!("{A}\n\n")), None);
        assert_eq!(merge_parents("\u{ff}not an id\n"), None);
        let many = format!("{A}\n").repeat(20);
        assert_eq!(merge_parents(&many).map(|p| p.len()), Some(MOST_HEADS));
    }
}

use std::path::Path;

use super::graph::is_object_id;
use super::Looking;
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

pub fn name_of(looking: &Looking, sha: &str) -> String {
    let points_at = format!("--points-at={sha}");
    let refs = looking
        .run(&[
            "for-each-ref",
            "--format=%(refname)",
            &points_at,
            "refs/heads/",
            "refs/remotes/",
        ])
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

fn named(looking: &Looking, doing: Doing) -> Doing {
    let name = |sha: String| name_of(looking, &sha);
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

pub fn doing(looking: &Looking, git_dir: &Path) -> Option<Doing> {
    parse(&read(git_dir)).map(|doing| named(looking, doing))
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

pub fn commits_a_merge(looking: &Looking, git_dir: &Path) -> bool {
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
    looking
        .run(&args)
        .is_ok_and(|kept| kept.lines().count() > 1)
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

const FEWEST_NAME_CELLS: usize = 5;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Said {
    InFull,
    WithoutOnto,
    NameCutTo(usize),
    WithoutName,
    StepInShort,
    VerbAlone,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Files {
    InFull,
    InConflict,
    Conflicts,
    Unsaid,
}

fn files_said(in_conflict: usize, files: Files) -> Option<String> {
    match (in_conflict, files) {
        (0, _) | (_, Files::Unsaid) => None,
        (n, Files::InFull) => Some(util::plural(n, "file in conflict", "files in conflict")),
        (n, Files::InConflict) => Some(format!("{n} in conflict")),
        (n, Files::Conflicts) => Some(util::plural(n, "conflict", "conflicts")),
    }
}

pub fn in_conflict_longest_first(in_conflict: usize) -> Vec<String> {
    [Files::InConflict, Files::Conflicts]
        .into_iter()
        .filter_map(|files| files_said(in_conflict, files))
        .collect()
}

fn name_cuts(doing: Option<&Doing>) -> Vec<Said> {
    let widest = doing
        .and_then(Doing::name)
        .map_or(0, |name| util::width(&name));
    (FEWEST_NAME_CELLS..widest)
        .rev()
        .map(Said::NameCutTo)
        .collect()
}

pub fn under_way_longest_first(doing: Option<&Doing>, in_conflict: usize) -> Vec<String> {
    let said = |how: Said, files: Files| {
        both_or_either(doing.map(|d| d.said(how)), files_said(in_conflict, files))
    };
    let named = [Said::InFull, Said::WithoutOnto]
        .into_iter()
        .chain(name_cuts(doing))
        .chain([Said::WithoutName])
        .map(|how| said(how, Files::InFull));
    let shorter = [
        said(Said::WithoutName, Files::InConflict),
        said(Said::StepInShort, Files::InConflict),
        said(Said::StepInShort, Files::Conflicts),
        said(Said::VerbAlone, Files::InConflict),
        said(Said::VerbAlone, Files::Conflicts),
    ];
    let last_to_go = match in_conflict {
        0 => vec![
            said(Said::StepInShort, Files::Unsaid),
            said(Said::VerbAlone, Files::Unsaid),
        ],
        _ => in_conflict_longest_first(in_conflict)
            .into_iter()
            .map(Some)
            .collect(),
    };
    let mut kept: Vec<String> = Vec::new();
    for words in named.chain(shorter).chain(last_to_go).flatten() {
        let narrower = kept
            .last()
            .is_none_or(|before| util::width(&words) < util::width(before));
        if narrower {
            kept.push(words);
        }
    }
    kept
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

    fn name(&self) -> Option<String> {
        match self {
            Doing::Merging { with } if !with.is_empty() => Some(joined(with)),
            Doing::Rebasing { branch, .. } => branch.clone(),
            Doing::CherryPicking { commit } | Doing::Reverting { commit } => commit.clone(),
            _ => None,
        }
    }

    fn step(&self) -> Option<Step> {
        match self {
            Doing::Rebasing { step, .. } | Doing::Applying { step } => *step,
            _ => None,
        }
    }

    fn said(&self, how: Said) -> String {
        let step = match (self.step(), how) {
            (None, _) | (_, Said::VerbAlone) => String::new(),
            (Some(step), Said::StepInShort) => format!(" {}/{}", step.at, step.of),
            (Some(step), _) => format!(" · {} of {}", step.at, step.of),
        };
        let name = match (self.name(), how) {
            (Some(name), Said::WithoutOnto) => format!(" {name}"),
            (Some(name), Said::NameCutTo(cells)) => {
                format!(" {}", util::truncate_middle(&name, cells))
            }
            _ => String::new(),
        };
        match how {
            Said::InFull => self.words(),
            _ => format!("{}{name}{step}", self.verb()),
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
                "merging · 1 file in conflict",
                "merging · 1 in conflict",
                "merging · 1 conflict",
                "1 in conflict",
                "1 conflict",
            ]
        );
        assert_eq!(
            under_way_longest_first(Some(&merging), 0),
            ["merging other", "merging"]
        );
        let rebasing = Doing::Rebasing {
            branch: some("topic"),
            onto: some("main"),
            step: Some(Step { at: 1, of: 2 }),
        };
        assert_eq!(
            under_way_longest_first(Some(&rebasing), 0),
            [
                "rebasing topic onto main · 1 of 2",
                "rebasing topic · 1 of 2",
                "rebasing · 1 of 2",
                "rebasing 1/2",
                "rebasing"
            ]
        );
        assert_eq!(
            under_way_longest_first(Some(&Doing::Bisecting), 0),
            ["bisecting"]
        );
        assert_eq!(
            under_way_longest_first(None, 3),
            ["3 files in conflict", "3 in conflict", "3 conflicts"]
        );
        assert!(under_way_longest_first(None, 0).is_empty());
        assert_eq!(under_way(None, 0), None);
    }

    #[test]
    fn a_rebase_gives_up_its_base_then_the_middle_of_its_branch_and_keeps_the_numbers() {
        let rebasing = Doing::Rebasing {
            branch: some("feature/a-long-branch"),
            onto: some("main"),
            step: Some(Step { at: 25, of: 50 }),
        };
        let said = under_way_longest_first(Some(&rebasing), 1);
        assert_eq!(
            said[..3],
            [
                "rebasing feature/a-long-branch onto main · 25 of 50 · 1 file in conflict",
                "rebasing feature/a-long-branch · 25 of 50 · 1 file in conflict",
                "rebasing feature/a-…ng-branch · 25 of 50 · 1 file in conflict",
            ]
        );
        assert!(said.contains(&"rebasing fe…ch · 25 of 50 · 1 file in conflict".to_string()));
        assert!(!said.iter().any(|words| words.contains("rebasing f…h")));
        assert_eq!(
            said[said.len() - 8..],
            [
                "rebasing · 25 of 50 · 1 file in conflict",
                "rebasing · 25 of 50 · 1 in conflict",
                "rebasing 25/50 · 1 in conflict",
                "rebasing 25/50 · 1 conflict",
                "rebasing · 1 in conflict",
                "rebasing · 1 conflict",
                "1 in conflict",
                "1 conflict",
            ]
        );
        let widths: Vec<usize> = said.iter().map(|words| util::width(words)).collect();
        assert!(widths.windows(2).all(|pair| pair[0] > pair[1]), "{said:#?}");
    }

    fn counts_with_whole_words(words: &str, in_conflict: usize) -> bool {
        let forms = [
            util::plural(in_conflict, "file in conflict", "files in conflict"),
            format!("{in_conflict} in conflict"),
            util::plural(in_conflict, "conflict", "conflicts"),
        ];
        forms
            .iter()
            .any(|form| words == form.as_str() || words.ends_with(&format!(" · {form}")))
    }

    #[test]
    fn the_files_in_conflict_go_last_and_what_is_under_way_just_before_them() {
        let every = [
            Doing::Merging {
                with: vec!["b1".into(), "b2".into(), "b3".into()],
            },
            Doing::Rebasing {
                branch: some("topic"),
                onto: some("main"),
                step: Some(Step { at: 25, of: 50 }),
            },
            Doing::Applying {
                step: Some(Step { at: 1, of: 3 }),
            },
            Doing::CherryPicking {
                commit: some("1a2b3c4"),
            },
            Doing::Reverting {
                commit: some("1a2b3c4"),
            },
            Doing::Bisecting,
        ];
        for doing in &every {
            assert_eq!(
                under_way_longest_first(Some(doing), 0)
                    .last()
                    .map(String::as_str),
                Some(doing.verb())
            );
            for in_conflict in [0, 1, 17] {
                let said = under_way_longest_first(Some(doing), in_conflict);
                let widths: Vec<usize> = said.iter().map(|words| util::width(words)).collect();
                assert!(widths.windows(2).all(|pair| pair[0] > pair[1]), "{said:#?}");
                if in_conflict == 0 {
                    assert!(
                        said.iter().all(|words| words.starts_with(doing.verb())),
                        "{said:#?}"
                    );
                    continue;
                }
                assert!(
                    said.iter()
                        .all(|words| counts_with_whole_words(words, in_conflict)),
                    "the files in conflict are named in every form: {said:#?}"
                );
                let [.., with_the_verb, files_alone, shortest] = said.as_slice() else {
                    panic!("{said:#?}");
                };
                assert!(with_the_verb.starts_with(doing.verb()), "{said:#?}");
                assert_eq!(files_alone, &format!("{in_conflict} in conflict"));
                assert_eq!(
                    shortest,
                    &util::plural(in_conflict, "conflict", "conflicts")
                );
            }
        }
        assert_eq!(
            under_way_longest_first(
                Some(&Doing::Applying {
                    step: Some(Step { at: 1, of: 3 })
                }),
                1
            )[1..],
            [
                "applying patches · 1 of 3 · 1 in conflict",
                "applying patches 1/3 · 1 in conflict",
                "applying patches 1/3 · 1 conflict",
                "applying patches · 1 in conflict",
                "applying patches · 1 conflict",
                "1 in conflict",
                "1 conflict",
            ]
        );
    }

    #[test]
    fn the_shorter_count_of_files_in_conflict_is_tried_before_any_fact_is_given_up() {
        let merging = Doing::Merging {
            with: vec!["other".into()],
        };
        assert_eq!(
            under_way_longest_first(Some(&merging), 17),
            [
                "merging other · 17 files in conflict",
                "merging · 17 files in conflict",
                "merging · 17 in conflict",
                "merging · 17 conflicts",
                "17 in conflict",
                "17 conflicts",
            ]
        );
        let rebasing = Doing::Rebasing {
            branch: None,
            onto: some("main"),
            step: Some(Step { at: 25, of: 50 }),
        };
        assert_eq!(
            under_way_longest_first(Some(&rebasing), 1),
            [
                "rebasing onto main · 25 of 50 · 1 file in conflict",
                "rebasing · 25 of 50 · 1 file in conflict",
                "rebasing · 25 of 50 · 1 in conflict",
                "rebasing 25/50 · 1 in conflict",
                "rebasing 25/50 · 1 conflict",
                "rebasing · 1 in conflict",
                "rebasing · 1 conflict",
                "1 in conflict",
                "1 conflict",
            ]
        );
        assert_eq!(
            in_conflict_longest_first(1),
            ["1 in conflict", "1 conflict"]
        );
        assert_eq!(
            in_conflict_longest_first(17),
            ["17 in conflict", "17 conflicts"]
        );
        assert!(in_conflict_longest_first(0).is_empty());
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

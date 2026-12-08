mod common;

use std::path::Path;

use codemap::app::HISTORY_LIMIT;
use codemap::git::graph::{self, FileCommit};
use codemap::git::{self, branch, FileDiff, FileStatus};
use common::*;

fn history_of(root: &Path, path: &str) -> Vec<FileCommit> {
    graph::file_log(&looking(root), path, HISTORY_LIMIT).unwrap()
}

fn subjects(history: &[FileCommit]) -> Vec<&str> {
    history.iter().map(|c| c.commit.subject.as_str()).collect()
}

fn diff_of(root: &Path, touched: &FileCommit) -> Vec<FileDiff> {
    git::show_commit_paths(&looking(root), &touched.commit.sha, &touched.paths).unwrap()
}

fn shown(diff: &[FileDiff]) -> Vec<String> {
    diff.iter()
        .map(|f| match &f.old_path {
            Some(old) => format!("{} {old} -> {}", f.status.letter(), f.path),
            None => format!(
                "{} {} +{} -{}",
                f.status.letter(),
                f.path,
                f.adds(),
                f.dels()
            ),
        })
        .collect()
}

#[test]
fn a_file_history_follows_a_rename_and_each_diff_holds_only_that_file() {
    let repo = repo_with(&[("a.rs", "one\ntwo\nthree\n"), ("other.rs", "x\n")]);
    let p = repo.path();
    write(p, "a.rs", "one\ntwo\nthree\nfour\n");
    write(p, "other.rs", "y\n");
    git(p, &["commit", "-qam", "feat: count to four"]);
    commit_file(p, "other.rs", "z\n", "chore: only the other file");
    git(p, &["mv", "a.rs", "b.rs"]);
    git(p, &["commit", "-qm", "refactor: rename a.rs to b.rs"]);
    write(p, "b.rs", "one\ntwo\nthree\nfour\nfive\n");
    write(p, "other.rs", "w\n");
    git(p, &["commit", "-qam", "feat: count to five"]);

    let history = history_of(p, "b.rs");
    assert_eq!(
        subjects(&history),
        [
            "feat: count to five",
            "refactor: rename a.rs to b.rs",
            "feat: count to four",
            "initial"
        ]
    );
    let names: Vec<&[String]> = history.iter().map(|c| c.paths.as_slice()).collect();
    assert_eq!(
        names,
        [
            &["b.rs".to_string()][..],
            &["a.rs".to_string(), "b.rs".to_string()][..],
            &["a.rs".to_string()][..],
            &["a.rs".to_string()][..],
        ]
    );
    let diffs: Vec<Vec<String>> = history.iter().map(|c| shown(&diff_of(p, c))).collect();
    assert_eq!(
        diffs,
        [
            vec!["M b.rs +1 -0".to_string()],
            vec!["R a.rs -> b.rs".to_string()],
            vec!["M a.rs +1 -0".to_string()],
            vec!["A a.rs +3 -0".to_string()],
        ],
        "the other file never shows, and the old name is read before the rename"
    );
    let rename = diff_of(p, &history[1]);
    assert_eq!(rename[0].status, FileStatus::Renamed);
}

#[test]
fn awkward_names_are_passed_to_git_literally() {
    let names = [
        "with space.rs",
        "[a]*.rs",
        "ab.rs",
        "-dash.rs",
        "résumé.md",
        "docs/naïve café.txt",
    ];
    let files: Vec<(&str, &str)> = names.iter().map(|n| (*n, "first\n")).collect();
    let repo = repo_with(&files);
    let p = repo.path();
    for name in names {
        commit_file(p, name, "first\nsecond\n", &format!("edit {name}"));
    }
    for name in names {
        let history = history_of(p, name);
        assert_eq!(
            subjects(&history),
            [format!("edit {name}").as_str(), "initial"],
            "{name}"
        );
        assert_eq!(
            shown(&diff_of(p, &history[0])),
            [format!("M {name} +1 -0")],
            "{name}"
        );
        assert_eq!(
            shown(&diff_of(p, &history[1])),
            [format!("A {name} +1 -0")],
            "{name}"
        );
    }
}

#[test]
fn a_new_or_untracked_file_has_no_history_and_no_error() {
    let repo = repo_with(&[("kept.rs", "x\n")]);
    let p = repo.path();
    write(p, "untracked.rs", "y\n");
    write(p, "staged.rs", "z\n");
    git(p, &["add", "staged.rs"]);
    for name in ["untracked.rs", "staged.rs", "never-existed.rs"] {
        assert!(history_of(p, name).is_empty(), "{name}");
    }
}

#[test]
fn the_history_is_capped_like_the_full_one() {
    let repo = repo_with(&[("count.txt", "0\n")]);
    let p = repo.path();
    for n in 1..=4 {
        commit_file(p, "count.txt", &format!("{n}\n"), &format!("count {n}"));
    }
    let newest = graph::file_log(&looking(p), "count.txt", 2).unwrap();
    assert_eq!(subjects(&newest), ["count 4", "count 3"]);
}

#[test]
fn a_commit_is_on_origin_only_when_a_remote_tracking_branch_holds_it() {
    let remoted = repo_with_origin();
    let p = remoted.root.as_path();
    let pushed = git(p, &["rev-parse", "HEAD"]).trim().to_string();
    commit_file(p, "app.py", "x = 2\n", "fix: not pushed yet");
    let local = git(p, &["rev-parse", "HEAD"]).trim().to_string();
    assert_eq!(branch::on_origin(&looking(p), &pushed), Ok(true));
    assert_eq!(branch::on_origin(&looking(p), &local), Ok(false));
    git(p, &["branch", "-q", "only-here"]);
    assert_eq!(
        branch::on_origin(&looking(p), &local),
        Ok(false),
        "a local branch is not origin"
    );
    let lone = repo_with(&[("a.txt", "a\n")]);
    let head = git(lone.path(), &["rev-parse", "HEAD"]).trim().to_string();
    assert_eq!(branch::on_origin(&looking(lone.path()), &head), Ok(false));
}

fn repo_with_option_in_a_subject() -> (common::TempDir, std::path::PathBuf) {
    let repo = repo_with(&[("a.txt", "1\n")]);
    let p = repo.path();
    let target = p.join("written-by-git.txt");
    commit_file(
        p,
        "a.txt",
        "2\n",
        &format!("s\u{1e}--output={}", target.display()),
    );
    commit_file(p, "a.txt", "3\n", "plain");
    (repo, target)
}

#[test]
fn a_record_separator_in_a_subject_never_makes_a_commit_that_git_reads_as_an_option() {
    let (repo, target) = repo_with_option_in_a_subject();
    let p = repo.path();

    let full = graph::log(&looking(p), 100).unwrap();
    let file = history_of(p, "a.txt");
    let listed: Vec<&str> = full.iter().map(|c| c.sha.as_str()).collect();
    assert_eq!(full.len(), 3, "{listed:?}");
    assert_eq!(file.len(), 3);
    for sha in full
        .iter()
        .map(|c| &c.sha)
        .chain(file.iter().map(|c| &c.commit.sha))
    {
        assert!(
            sha.len() == 40 && sha.bytes().all(|b| b.is_ascii_hexdigit()),
            "{sha}"
        );
    }
    let subjects_of_full: Vec<&str> = full.iter().map(|c| c.subject.as_str()).collect();
    let whole = format!("s\u{1e}--output={}", target.display());
    assert_eq!(subjects_of_full, ["plain", whole.as_str(), "initial"]);

    for c in &full {
        git::show_commit(&looking(p), &c.sha).unwrap();
    }
    for c in &file {
        diff_of(p, c);
    }
    assert!(!target.exists(), "git wrote {}", target.display());
}

#[test]
fn a_sha_that_looks_like_an_option_is_a_revision_not_an_option() {
    let repo = repo_with(&[("a.txt", "1\n")]);
    let p = repo.path();
    let target = p.join("written-by-git.txt");
    let option = format!("--output={}", target.display());
    assert!(git::show_commit(&looking(p), &option).is_err());
    assert!(git::show_commit_paths(&looking(p), &option, &["a.txt".to_string()]).is_err());
    assert!(!target.exists());
}

#[test]
fn a_copied_file_is_marked_as_copied() {
    let repo = repo_with(&[("src.rs", "one\ntwo\nthree\n")]);
    let p = repo.path();
    commit_file(p, "copy.rs", "one\ntwo\nthree\n", "feat: copy it");
    let copied = history_of(p, "copy.rs");
    assert_eq!(copied[0].paths, ["src.rs", "copy.rs"]);
    assert!(copied[0].copied);
    assert!(!history_of(p, "src.rs")[0].copied);
}

#[test]
fn the_log_keeps_each_whole_message_and_names_each_ref_by_its_kind() {
    let remoted = repo_with_origin();
    let p = remoted.root.as_path();
    let body =
        "Why it matters, over\nthree lines with a \u{1f} and a \u{1e},\n\nand a second paragraph.";
    write(p, "app.py", "x = 2\n");
    git(p, &["commit", "-q", "-am", "feat: two", "-m", body]);
    git(p, &["tag", "-a", "v1", "-m", "the first release"]);
    git(p, &["tag", "light"]);
    git(p, &["switch", "-q", "-c", "topic"]);
    git(p, &["update-ref", "refs/stash", "HEAD"]);

    let commits = graph::log(&looking(p), 100).unwrap();
    assert_eq!(commits.len(), 2);
    let top = &commits[0];
    assert_eq!(top.subject, "feat: two");
    assert_eq!(top.body, body);
    assert!(top.is_head());
    let chips: Vec<(String, graph::RefKind, bool)> = top
        .chips()
        .into_iter()
        .map(|l| (l.name, l.kind, l.current))
        .collect();
    for wanted in [
        ("topic".to_string(), graph::RefKind::Local, true),
        ("main".to_string(), graph::RefKind::Local, false),
        ("v1".to_string(), graph::RefKind::Tag, false),
        ("light".to_string(), graph::RefKind::Tag, false),
        ("stash".to_string(), graph::RefKind::Other, false),
    ] {
        assert!(chips.contains(&wanted), "{wanted:?} in {chips:?}");
    }
    let first = &commits[1];
    assert_eq!(first.subject, "initial");
    assert_eq!(first.body, "");
    let first_chips: Vec<(String, graph::RefKind)> = first
        .chips()
        .into_iter()
        .map(|l| (l.name, l.kind))
        .collect();
    assert_eq!(
        first_chips,
        [("origin/main".to_string(), graph::RefKind::Remote)],
        "origin/HEAD is not a branch of its own"
    );
}

#[test]
fn only_this_branch_leaves_out_what_other_branches_hold() {
    let repo = repo_with(&[("a.txt", "1\n")]);
    let p = repo.path();
    git(p, &["switch", "-q", "-c", "elsewhere"]);
    commit_file(p, "b.txt", "1\n", "feat: elsewhere");
    git(p, &["switch", "-q", "main"]);
    commit_file(p, "a.txt", "2\n", "fix: here");

    let all = graph::log_reaching(&looking(p), 100, graph::Reach::AllBranches).unwrap();
    let here = graph::log_reaching(&looking(p), 100, graph::Reach::OnlyHead).unwrap();
    let subjects =
        |c: &[graph::Commit]| -> Vec<String> { c.iter().map(|c| c.subject.clone()).collect() };
    assert_eq!(subjects(&all).len(), 3);
    assert_eq!(subjects(&here), ["fix: here", "initial"]);
    assert_eq!(
        graph::count_reaching(&looking(p), graph::Reach::OnlyHead),
        2
    );
    assert_eq!(
        graph::count_reaching(&looking(p), graph::Reach::AllBranches),
        3
    );
    let one = graph::log_reaching(&looking(p), 1, graph::Reach::OnlyHead).unwrap();
    assert_eq!(one.len(), 1);
}

#[test]
fn a_repository_without_commits_counts_none_on_either_reach() {
    let empty = TempDir::new("no-commits");
    git(empty.path(), &["init", "-q"]);
    assert_eq!(
        graph::count_reaching(&looking(empty.path()), graph::Reach::OnlyHead),
        0
    );
    assert_eq!(
        graph::count_reaching(&looking(empty.path()), graph::Reach::AllBranches),
        0
    );
}

fn commits_from_head(root: &Path) -> Vec<String> {
    git(root, &["rev-list", "HEAD"])
        .lines()
        .map(str::to_string)
        .collect()
}

fn read_back(history: &[FileCommit]) -> Vec<(String, String)> {
    history
        .iter()
        .map(|c| (c.commit.sha.clone(), c.commit.subject.clone()))
        .collect()
}

fn paired(shas: &[String], subjects: &[&str]) -> Vec<(String, String)> {
    shas.iter()
        .cloned()
        .zip(subjects.iter().map(|s| s.to_string()))
        .collect()
}

#[test]
fn a_subject_with_separator_characters_stays_one_commit() {
    let repo = repo_with(&[("a.txt", "1\n")]);
    let p = repo.path();
    let first = git(p, &["rev-parse", "HEAD"]).trim().to_string();
    let subject = format!(
        "odd\u{1e}{first}\u{1f}{first}\u{1f}\u{1f}Someone\u{1f}0\u{1f}made up\tM\ta.txt \u{1b}[31mred\u{1b}[0m"
    );
    write(p, "a.txt", "2\n");
    git(
        p,
        &[
            "commit",
            "-qam",
            &subject,
            "--author",
            "Some\u{1f}One\u{1e}Else <some@example.com>",
        ],
    );
    commit_file(p, "a.txt", "3\n", "after");

    let history = history_of(p, "a.txt");
    assert_eq!(
        read_back(&history),
        paired(
            &commits_from_head(p),
            &["after", subject.as_str(), "initial"]
        )
    );
    assert!(history.iter().all(|c| c.paths == ["a.txt"]));
    assert_eq!(history[1].commit.author, "Some\u{1f}One\u{1e}Else");
    assert!(!history[1].copied);

    let drawn = codemap::ui::parts::shown(&history[1].commit.subject);
    assert!(drawn.starts_with("odd·"), "{drawn}");
    assert!(drawn.contains("made up"), "{drawn}");
    assert!(!drawn.chars().any(char::is_control), "{drawn:?}");
}

#[test]
fn a_message_with_a_nul_byte_stays_one_commit() {
    let repo = repo_with(&[("a.txt", "1\n")]);
    let p = repo.path();
    let first = git(p, &["rev-parse", "HEAD"]).trim().to_string();
    commit_file(p, "a.txt", "2\n", "to be rewritten");
    let raw = git(p, &["cat-file", "commit", "HEAD"]);
    let (headers, _) = raw.split_once("\n\n").unwrap();
    let message = format!(
        "cut\0\n\0{first}\0\0\0Someone\0{}\0made up\n\nM\ta.txt\n",
        1_789_000_000
    );
    let scratch = TempDir::new("raw-commit");
    let object = scratch.path().join("commit");
    std::fs::write(&object, format!("{headers}\n\n{message}")).unwrap();
    let rewritten = git(
        p,
        &[
            "hash-object",
            "-t",
            "commit",
            "-w",
            "--literally",
            object.to_str().unwrap(),
        ],
    )
    .trim()
    .to_string();
    git(p, &["update-ref", "HEAD", &rewritten]);
    commit_file(p, "a.txt", "3\n", "after");

    let shas = commits_from_head(p);
    assert_eq!(shas[1], rewritten);
    let wanted = paired(&shas, &["after", "cut", "initial"]);
    assert_eq!(read_back(&history_of(p, "a.txt")), wanted);
    let full: Vec<(String, String)> = graph::log(&looking(p), 100)
        .unwrap()
        .into_iter()
        .map(|c| (c.sha, c.subject))
        .collect();
    assert_eq!(full, wanted);
}

#[test]
fn a_renamed_file_and_a_name_with_odd_characters_read_right() {
    let odd = "tab\there \"quoted\" back\\slash\nline.txt";
    let plain = "plain name.txt";
    let repo = repo_with(&[(odd, "one\ntwo\nthree\n")]);
    let p = repo.path();
    commit_file(p, odd, "one\ntwo\nthree\nfour\n", "edit the odd one");
    git(p, &["mv", odd, plain]);
    git(p, &["commit", "-qm", "rename to a plain name"]);
    commit_file(
        p,
        plain,
        "one\ntwo\nthree\nfour\nfive\n",
        "edit the plain one",
    );

    let history = history_of(p, plain);
    assert_eq!(
        read_back(&history),
        paired(
            &commits_from_head(p),
            &[
                "edit the plain one",
                "rename to a plain name",
                "edit the odd one",
                "initial"
            ]
        )
    );
    let names: Vec<&[String]> = history.iter().map(|c| c.paths.as_slice()).collect();
    assert_eq!(
        names,
        [
            &[plain.to_string()][..],
            &[odd.to_string(), plain.to_string()][..],
            &[odd.to_string()][..],
            &[odd.to_string()][..],
        ]
    );
    assert_eq!(graph::renamed_from(&history[1].paths), Some(odd));
    let diffs: Vec<Vec<String>> = history.iter().map(|c| shown(&diff_of(p, c))).collect();
    assert_eq!(
        diffs,
        [
            vec![format!("M {plain} +1 -0")],
            vec![format!("R {odd} -> {plain}")],
            vec![format!("M {odd} +1 -0")],
            vec![format!("A {odd} +3 -0")],
        ]
    );
    assert_eq!(
        subjects(&history_of(p, odd)).last(),
        Some(&"initial"),
        "the odd name is passed to git as it is"
    );
}

fn stage_blob_named(root: &Path, blob: &str, name: &[u8]) {
    use std::os::unix::ffi::OsStrExt;
    let mut entry = format!("100644,{blob},").into_bytes();
    entry.extend_from_slice(name);
    let status = std::process::Command::new("git")
        .current_dir(root)
        .env_remove("GIT_DIR")
        .env_remove("GIT_INDEX_FILE")
        .args(["update-index", "--add", "--cacheinfo"])
        .arg(std::ffi::OsStr::from_bytes(&entry))
        .status()
        .unwrap();
    assert!(status.success());
}

fn unstage_named(root: &Path, name: &[u8]) {
    use std::os::unix::ffi::OsStrExt;
    let status = std::process::Command::new("git")
        .current_dir(root)
        .env_remove("GIT_DIR")
        .env_remove("GIT_INDEX_FILE")
        .args(["update-index", "--force-remove", "--"])
        .arg(std::ffi::OsStr::from_bytes(name))
        .status()
        .unwrap();
    assert!(status.success());
}

#[test]
fn a_name_that_is_not_utf8_leaves_each_commit_whole() {
    let repo = repo_with(&[("keep.txt", "k\n")]);
    let p = repo.path();
    let scratch = TempDir::new("blob");
    let content = scratch.path().join("content");
    std::fs::write(&content, "not like keep.txt\n").unwrap();
    let blob = git(p, &["hash-object", "-w", content.to_str().unwrap()])
        .trim()
        .to_string();
    let not_utf8 = b"bad\xffname.txt";
    stage_blob_named(p, &blob, not_utf8);
    git(p, &["commit", "-qm", "add a name that is not utf-8"]);
    unstage_named(p, not_utf8);
    stage_blob_named(p, &blob, b"good.txt");
    git(p, &["commit", "-qm", "rename it"]);

    let history = history_of(p, "good.txt");
    let shas = commits_from_head(p);
    assert_eq!(
        read_back(&history),
        paired(&shas[..2], &["rename it", "add a name that is not utf-8"])
    );
    let lossy = String::from_utf8_lossy(not_utf8).into_owned();
    assert_eq!(history[0].paths, [lossy.clone(), "good.txt".to_string()]);
    assert_eq!(history[1].paths, [lossy]);
}

fn subjects_reaching(root: &Path, reach: graph::Reach) -> Vec<String> {
    let commits = graph::log_reaching(&looking(root), 100, reach).unwrap();
    commits.iter().map(|c| c.subject.clone()).collect()
}

fn chip_names(commits: &[graph::Commit]) -> Vec<String> {
    commits
        .iter()
        .flat_map(|c| c.chips())
        .map(|label| label.name)
        .collect()
}

#[test]
fn all_branches_leaves_out_stashes_and_notes_and_keeps_a_detached_head() {
    let repo = repo_with(&[("a.txt", "1\n")]);
    let p = repo.path();
    commit_file(p, "a.txt", "2\n", "feat: second");
    git(p, &["notes", "add", "-m", "a note on second"]);
    write(p, "a.txt", "3\n");
    git(p, &["stash", "push", "-q", "-m", "my stash"]);
    let all = graph::Reach::AllBranches;
    assert_eq!(subjects_reaching(p, all), ["feat: second", "initial"]);
    assert_eq!(graph::count_reaching(&looking(p), all), 2);
    let commits = graph::log_reaching(&looking(p), 100, all).unwrap();
    assert_eq!(
        chip_names(&commits),
        ["main"],
        "no chip for the stash or the notes"
    );

    git(p, &["switch", "-q", "--detach"]);
    commit_file(p, "a.txt", "4\n", "feat: only on a detached head");
    assert_eq!(
        subjects_reaching(p, all),
        ["feat: only on a detached head", "feat: second", "initial"]
    );
    assert_eq!(graph::count_reaching(&looking(p), all), 3);
    let only_head = graph::Reach::OnlyHead;
    assert_eq!(subjects_reaching(p, only_head).len(), 3);
    assert_eq!(graph::count_reaching(&looking(p), only_head), 3);
}

#[test]
fn all_branches_takes_remote_branches_and_tags_and_names_each_branch_once() {
    let remoted = repo_with_origin();
    let p = remoted.root.as_path();
    git(p, &["switch", "-q", "-c", "pushed"]);
    commit_file(p, "pushed.py", "p = 1\n", "feat: only on the remote");
    git(p, &["push", "-q", "-u", "origin", "pushed"]);
    git(p, &["switch", "-q", "main"]);
    git(p, &["branch", "-q", "-D", "pushed"]);
    git(p, &["switch", "-q", "-c", "tagged"]);
    commit_file(p, "tagged.py", "t = 1\n", "feat: only under a tag");
    git(p, &["tag", "v1"]);
    git(p, &["switch", "-q", "main"]);
    git(p, &["branch", "-q", "-D", "tagged"]);

    let mut subjects = subjects_reaching(p, graph::Reach::AllBranches);
    subjects.sort();
    assert_eq!(
        subjects,
        [
            "feat: only on the remote",
            "feat: only under a tag",
            "initial"
        ]
    );
    let commits = graph::log_reaching(&looking(p), 100, graph::Reach::AllBranches).unwrap();
    let first = commits.iter().find(|c| c.subject == "initial").unwrap();
    assert_eq!(
        chip_names(std::slice::from_ref(first)),
        ["main", "origin/main"],
        "origin/HEAD adds no chip"
    );
}

#[test]
fn the_branches_are_counted_from_the_refs() {
    let repo = repo_with(&[("a.txt", "1\n")]);
    let p = repo.path();
    assert_eq!(graph::count_branches(&looking(p)), 1);
    for n in 0..5 {
        git(p, &["branch", &format!("side-{n}")]);
    }
    git(p, &["update-ref", "refs/remotes/origin/main", "HEAD"]);
    git(p, &["tag", "v1"]);
    assert_eq!(graph::count_branches(&looking(p)), 6);
    let none = TempDir::new("no-commits-no-branches");
    git(none.path(), &["init", "-q"]);
    assert_eq!(graph::count_branches(&looking(none.path())), 0);
}

#[test]
fn a_shallow_clone_marks_where_its_history_ends_and_names_no_branch_for_it() {
    let source = repo_with(&[("a.txt", "1\n")]);
    for n in 2..=4 {
        let subject = format!("commit {n}");
        commit_file(source.path(), "a.txt", &format!("{n}\n"), &subject);
    }
    let tmp = TempDir::new("shallow");
    let url = format!("file://{}", source.path().display());
    git(tmp.path(), &["clone", "-q", "--depth", "2", &url, "copy"]);
    let p = tmp.path().join("copy");
    let commits = graph::log(&looking(&p), 100).unwrap();
    let read: Vec<(&str, bool)> = commits
        .iter()
        .map(|c| (c.subject.as_str(), c.history_ends_here()))
        .collect();
    assert_eq!(read, [("commit 4", false), ("commit 3", true)]);
    assert_eq!(
        chip_names(&commits),
        ["main", "origin/main"],
        "grafted is not a branch"
    );
    assert_eq!(graph::count_branches(&looking(&p)), 1);
}

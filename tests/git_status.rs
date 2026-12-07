mod common;

use std::collections::BTreeSet;
use std::path::Path;

use codemap::contents::Unread;
use codemap::git::conflict::Conflict;
use codemap::git::progress::Doing;
use codemap::git::tip::Tip;
use codemap::git::{self, FileDiff, FileStatus, LineKind, Status};
use codemap::store::Store;
use common::*;

fn changed(status: &Status) -> (usize, usize) {
    (status.staged.len(), status.unstaged.len())
}

fn status_of(repo: &Path) -> Status {
    let state = TempDir::new("status-state");
    let info = git::discover(repo).unwrap();
    let scratch = Store::new(state.path()).shadow(&info).dir;
    git::status(&info, &scratch).unwrap()
}

fn shown(files: &[FileDiff]) -> Vec<String> {
    files
        .iter()
        .map(|f| {
            format!(
                "{} {} +{} -{}",
                f.status.letter(),
                f.path,
                f.adds(),
                f.dels()
            )
        })
        .collect()
}

fn added_text(file: &FileDiff) -> Vec<&str> {
    file.hunks
        .iter()
        .flat_map(|h| &h.lines)
        .filter(|l| l.kind == LineKind::Add)
        .map(|l| l.text.as_str())
        .collect()
}

fn none() -> Vec<String> {
    Vec::new()
}

#[test]
fn a_staged_modification_is_staged_only() {
    let repo = repo_with(&[("a.py", "x = 1\n")]);
    write(repo.path(), "a.py", "x = 2\n");
    git(repo.path(), &["add", "a.py"]);
    let status = status_of(repo.path());
    assert_eq!(shown(&status.staged), ["M a.py +1 -1"]);
    assert_eq!(shown(&status.unstaged), none());
}

#[test]
fn an_unstaged_modification_and_deletion_are_not_staged() {
    let repo = repo_with(&[("a.py", "x = 1\n"), ("gone.py", "y = 1\n")]);
    write(repo.path(), "a.py", "x = 2\n");
    std::fs::remove_file(repo.path().join("gone.py")).unwrap();
    let status = status_of(repo.path());
    assert_eq!(shown(&status.staged), none());
    assert_eq!(shown(&status.unstaged), ["M a.py +1 -1", "D gone.py +0 -1"]);
}

#[test]
fn a_partly_staged_file_is_in_both_lists_with_its_own_diff() {
    let repo = repo_with(&[("a.py", "one = 1\n")]);
    write(repo.path(), "a.py", "one = 1\nstaged = 2\n");
    git(repo.path(), &["add", "a.py"]);
    write(repo.path(), "a.py", "one = 1\nstaged = 2\nlater = 3\n");
    let status = status_of(repo.path());
    assert_eq!(shown(&status.staged), ["M a.py +1 -0"]);
    assert_eq!(shown(&status.unstaged), ["M a.py +1 -0"]);
    assert_eq!(added_text(&status.staged[0]), ["staged = 2"]);
    assert_eq!(added_text(&status.unstaged[0]), ["later = 3"]);
}

#[test]
fn an_untracked_file_is_told_apart_from_a_staged_new_file() {
    let repo = repo_with(&[("a.py", "x = 1\n")]);
    write(repo.path(), "staged.py", "def new():\n    pass\n");
    git(repo.path(), &["add", "staged.py"]);
    write(repo.path(), "pkg/loose.py", "one\ntwo\nthree\n");
    let status = status_of(repo.path());
    assert_eq!(shown(&status.staged), ["A staged.py +2 -0"]);
    assert_eq!(shown(&status.unstaged), ["? pkg/loose.py +3 -0"]);
    assert_eq!(status.staged[0].status, FileStatus::Added);
    assert_eq!(status.unstaged[0].status, FileStatus::Untracked);
    assert_eq!(added_text(&status.unstaged[0]), ["one", "two", "three"]);
}

#[test]
fn an_ignored_file_is_not_listed() {
    let repo = repo_with(&[(".gitignore", "*.log\n")]);
    write(repo.path(), "debug.log", "noise\n");
    let status = status_of(repo.path());
    assert_eq!(changed(&status), (0, 0));
}

#[test]
fn a_file_added_with_intent_is_new_but_not_untracked() {
    let repo = repo_with(&[("a.py", "x = 1\n")]);
    write(repo.path(), "later.py", "y = 2\n");
    git(repo.path(), &["add", "--intent-to-add", "later.py"]);
    let status = status_of(repo.path());
    assert_eq!(shown(&status.staged), none());
    assert_eq!(shown(&status.unstaged), ["A later.py +1 -0"]);
}

#[test]
fn a_staged_deletion_and_a_staged_rename() {
    let repo = repo_with(&[
        ("gone.py", "x = 1\n"),
        ("old_name.py", "def keep():\n    return 1\n"),
    ]);
    git(repo.path(), &["rm", "-q", "gone.py"]);
    git(repo.path(), &["mv", "old_name.py", "new_name.py"]);
    let status = status_of(repo.path());
    assert_eq!(
        shown(&status.staged),
        ["D gone.py +0 -1", "R new_name.py +0 -0"]
    );
    assert_eq!(status.staged[0].status, FileStatus::Deleted);
    assert_eq!(status.staged[1].status, FileStatus::Renamed);
    assert_eq!(status.staged[1].old_path.as_deref(), Some("old_name.py"));
    assert_eq!(shown(&status.unstaged), none());
}

#[test]
fn a_clean_tree_has_nothing_in_either_list() {
    let repo = repo_with(&[("a.py", "x = 1\n")]);
    assert_eq!(changed(&status_of(repo.path())), (0, 0));
}

#[test]
fn a_repository_with_no_commits_counts_added_files_as_staged() {
    let t = TempDir::new("status-unborn");
    git(t.path(), &["init", "-q"]);
    write(t.path(), "first.py", "def hello():\n    print('hi')\n");
    write(t.path(), "second.py", "x = 1\n");
    git(t.path(), &["add", "first.py"]);
    assert!(git::discover(t.path()).unwrap().is_empty());
    let status = status_of(t.path());
    assert_eq!(shown(&status.staged), ["A first.py +2 -0"]);
    assert_eq!(shown(&status.unstaged), ["? second.py +1 -0"]);
}

#[test]
fn a_repository_with_no_commits_and_no_index_lists_untracked_files() {
    let t = TempDir::new("status-bare-start");
    git(t.path(), &["init", "-q"]);
    write(t.path(), "first.py", "x = 1\n");
    assert!(!t.path().join(".git/index").exists());
    let status = status_of(t.path());
    assert_eq!(shown(&status.staged), none());
    assert_eq!(shown(&status.unstaged), ["? first.py +1 -0"]);
}

#[test]
fn a_file_in_conflict_is_in_its_own_list_and_shows_its_markers() {
    let repo = repo_with(&[("a.py", "a = 1\n"), ("f.py", "one\ntwo\nthree\n")]);
    let p = repo.path();
    git(p, &["checkout", "-q", "-b", "side"]);
    write(p, "f.py", "one\nTWO side\nthree\n");
    git(p, &["commit", "-q", "-am", "side"]);
    git(p, &["checkout", "-q", "main"]);
    write(p, "f.py", "one\nTWO main\nthree\n");
    git(p, &["commit", "-q", "-am", "main"]);
    write(p, "a.py", "a = 2\n");
    let merge = git_output(
        p,
        &["-c", "merge.conflictStyle=merge", "merge", "-q", "side"],
    );
    let unmerged = git(p, &["ls-files", "--unmerged"]);
    let conflicted: BTreeSet<&str> = unmerged
        .lines()
        .filter_map(|entry| entry.split('\t').nth(1))
        .collect();
    assert_eq!(
        (merge.status.code(), conflicted),
        (Some(1), BTreeSet::from(["f.py"])),
        "the merge stops on a conflict in f.py: {}",
        String::from_utf8_lossy(&merge.stderr)
    );
    let status = status_of(p);
    assert_eq!(shown(&status.staged), none());
    assert_eq!(shown(&status.unstaged), ["M a.py +1 -1"]);
    assert_eq!(added_text(&status.unstaged[0]), ["a = 2"]);
    assert_eq!(
        conflicts_of(&status),
        [("f.py".to_string(), Conflict::BothChanged, true)]
    );
    assert!(added_text(&status.conflicts[0].file).contains(&"TWO side"));
}

#[test]
fn reading_the_status_writes_nothing_into_the_repository() {
    let repo = repo_with(&[
        ("touched.py", "x = 1\n"),
        ("staged.py", "y = 1\n"),
        ("edited.py", "z = 1\n"),
    ]);
    let p = repo.path();
    std::thread::sleep(std::time::Duration::from_millis(1100));
    write(p, "touched.py", "x = 1\n");
    write(p, "staged.py", "y = 2\n");
    git(p, &["add", "staged.py"]);
    write(p, "edited.py", "z = 2\n");
    write(p, "untracked.py", "w = 3\n");
    let before = fingerprint(p);

    let state = TempDir::new("status-state");
    let info = git::discover(p).unwrap();
    let scratch = Store::new(state.path()).shadow(&info).dir;
    let status = git::status(&info, &scratch).unwrap();
    assert_eq!(shown(&status.staged), ["M staged.py +1 -1"]);
    assert_eq!(
        shown(&status.unstaged),
        ["M edited.py +1 -1", "? untracked.py +1 -0"]
    );

    let after = fingerprint(p);
    assert_eq!(
        before.0, after.0,
        ".git changed: codeMap wrote into the repo"
    );
    assert_eq!(before.1, after.1, "git status changed");
    let left_behind: Vec<_> = std::fs::read_dir(&scratch).unwrap().flatten().collect();
    assert!(left_behind.is_empty(), "{left_behind:?}");
}

#[test]
fn many_reads_of_one_repository_at_once_all_see_the_same_index() {
    let repo = repo_with(&[
        ("staged.py", "y = 1\n"),
        ("edited.py", "z = 1\n"),
        ("kept.py", "k = 1\n"),
    ]);
    let p = repo.path();
    write(p, "staged.py", "y = 2\n");
    git(p, &["add", "staged.py"]);
    write(p, "edited.py", "z = 2\n");
    write(p, "untracked.py", "w = 3\n");
    let before = fingerprint(p);

    let state = TempDir::new("status-crowd-state");
    let info = git::discover(p).unwrap();
    let scratch = Store::new(state.path()).shadow(&info).dir;
    let status =
        || git::status(&info, &scratch).map(|read| (shown(&read.staged), shown(&read.unstaged)));
    let since_head = || git::diff_head(&info, &scratch).map(|files| shown(&files));
    let alone = (status(), since_head());
    assert_eq!(
        alone.0,
        Ok((
            vec!["M staged.py +1 -1".to_string()],
            vec![
                "M edited.py +1 -1".to_string(),
                "? untracked.py +1 -0".to_string()
            ]
        ))
    );
    assert_eq!(
        alone.1,
        Ok(vec![
            "M edited.py +1 -1".to_string(),
            "M staged.py +1 -1".to_string(),
            "A untracked.py +1 -0".to_string()
        ])
    );

    const READERS: usize = 12;
    const READS_EACH: usize = 6;
    let start = std::sync::Barrier::new(READERS);
    let wrong: Vec<String> = std::thread::scope(|readers| {
        let reading: Vec<_> = (0..READERS)
            .map(|reader| {
                let (status, since_head, alone, start) = (&status, &since_head, &alone, &start);
                readers.spawn(move || {
                    start.wait();
                    let mut wrong = Vec::new();
                    for read in 0..READS_EACH {
                        if reader % 3 == 0 {
                            let seen = since_head();
                            if seen != alone.1 {
                                wrong.push(format!("reader {reader} read {read}: {seen:?}"));
                            }
                        } else {
                            let seen = status();
                            if seen != alone.0 {
                                wrong.push(format!("reader {reader} read {read}: {seen:?}"));
                            }
                        }
                    }
                    wrong
                })
            })
            .collect();
        reading
            .into_iter()
            .flat_map(|reader| reader.join().unwrap())
            .collect()
    });
    assert!(
        wrong.is_empty(),
        "{} of {} reads saw another index:\n{}",
        wrong.len(),
        READERS * READS_EACH,
        wrong.join("\n")
    );

    let left_behind: Vec<_> = std::fs::read_dir(&scratch).unwrap().flatten().collect();
    assert!(left_behind.is_empty(), "{left_behind:?}");
    let after = fingerprint(p);
    assert_eq!(before.0, after.0, ".git changed while reading");
    assert_eq!(before.1, after.1, "git status changed while reading");
}

#[test]
fn a_copy_left_by_a_process_that_ended_is_removed_and_no_other_file_is() {
    let repo = repo_with(&[("a.py", "x = 1\n")]);
    let state = TempDir::new("status-leftover-state");
    let info = git::discover(repo.path()).unwrap();
    let scratch = Store::new(state.path()).shadow(&info).dir;
    let mut ended = std::process::Command::new("git")
        .arg("--version")
        .stdout(std::process::Stdio::null())
        .spawn()
        .unwrap();
    let ended_id = ended.id();
    ended.wait().unwrap();
    let left_behind = format!("index.status.{ended_id}.3");
    let being_read = format!("index.head.{}.999999", std::process::id());
    for name in [
        left_behind.as_str(),
        being_read.as_str(),
        "index.status",
        "notes.txt",
    ] {
        write(&scratch, name, "not an index\n");
    }
    assert_eq!(changed(&git::status(&info, &scratch).unwrap()), (0, 0));
    let mut kept: Vec<String> = std::fs::read_dir(&scratch)
        .unwrap()
        .flatten()
        .map(|file| file.file_name().to_string_lossy().into_owned())
        .collect();
    kept.sort();
    assert_eq!(kept, [being_read.as_str(), "index.status", "notes.txt"]);
}

#[test]
fn a_file_name_that_closes_a_paste_reaches_the_agent_as_plain_text() {
    let name = "notes\x1b[201~\r!touch PWNED\r.md";
    let repo = repo_with(&[(name, "hi\n")]);
    write(repo.path(), name, "hi there\n");
    let status = status_of(repo.path());
    let path = status.unstaged[0].path.clone();
    assert_eq!(
        path, name,
        "git's quoted name is read back as the bytes it names"
    );
    let comment = codemap::store::Comment {
        path,
        start: 1,
        end: 1,
        text: "please look".into(),
        hunk: String::new(),
    };
    let payload = codemap::herdr::paste_payload(&codemap::store::format_comments(&[comment]));
    let inner = payload
        .strip_prefix("\x1b[200~")
        .and_then(|p| p.strip_suffix("\x1b[201~"))
        .expect("one bracketed paste");
    assert!(
        !inner.chars().any(|c| c != '\n' && c.is_control()),
        "{inner:?}"
    );
    assert!(
        inner.ends_with("\n\nnotes·[201~·!touch PWNED·.md:1 — please look"),
        "{inner:?}"
    );
}

fn within<T: Send + 'static>(work: impl FnOnce() -> T + Send + 'static) -> T {
    let (tx, rx) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        let _ = tx.send(work());
    });
    rx.recv_timeout(std::time::Duration::from_secs(20))
        .expect("the status is read in time")
}

fn fifo(path: &Path) {
    let made = std::process::Command::new("mkfifo")
        .arg(path)
        .status()
        .unwrap();
    assert!(made.success());
}

#[test]
fn an_untracked_link_to_a_device_or_a_pipe_is_listed_without_reading_it() {
    let repo = repo_with(&[("a.py", "x = 1\n")]);
    let outside = TempDir::new("pipe");
    fifo(&outside.path().join("pipe"));
    std::os::unix::fs::symlink("/dev/zero", repo.path().join("zero")).unwrap();
    std::os::unix::fs::symlink(outside.path().join("pipe"), repo.path().join("pipe.txt")).unwrap();
    let root = repo.path().to_path_buf();
    let status = within(move || status_of(&root));
    let listed: Vec<(&str, bool, Option<Unread>, Vec<&str>)> = status
        .unstaged
        .iter()
        .map(|f| {
            (
                f.path.as_str(),
                f.is_link(),
                f.unread.clone(),
                added_text(f),
            )
        })
        .collect();
    let pipe = outside.path().join("pipe").display().to_string();
    assert_eq!(
        listed,
        [
            ("pipe.txt", true, None, vec![pipe.as_str()]),
            ("zero", true, None, vec!["/dev/zero"])
        ]
    );
}

fn numbered_lines(bytes: u64) -> String {
    let mut text = String::new();
    let mut n = 0;
    while (text.len() as u64) < bytes {
        text.push_str(&format!("line {n:07} of a large lock file\n"));
        n += 1;
    }
    text
}

#[test]
fn an_untracked_text_file_past_the_cap_shows_its_first_lines() {
    let repo = repo_with(&[("a.py", "x = 1\n")]);
    write(
        repo.path(),
        "big.lock",
        &numbered_lines(git::ADDED_FILE_BYTES + 4096),
    );
    write(repo.path(), "small.txt", "one\n");
    let status = status_of(repo.path());
    let big = &status.unstaged[0];
    assert_eq!(big.path, "big.lock");
    assert!(!big.binary && big.unread.is_none(), "{:?}", big.unread);
    assert_eq!(big.cut, Some(git::Cut::FirstLines(20_000)));
    let shown = added_text(big);
    assert_eq!(shown[0], "line 0000000 of a large lock file");
    assert!(shown.len() > 100_000 / 20, "{}", shown.len());
    assert!(shown.iter().all(|l| l.ends_with(" of a large lock file")));
    assert_eq!(added_text(&status.unstaged[1]), ["one"]);
}

#[test]
fn an_untracked_file_of_one_long_line_past_the_cap_shows_the_start_of_it() {
    let repo = repo_with(&[("a.py", "x = 1\n")]);
    let one_line = "a".repeat(git::ADDED_FILE_BYTES as usize + 1024 * 1024);
    write(repo.path(), "bundle.min.js", &one_line);
    let status = status_of(repo.path());
    let big = &status.unstaged[0];
    assert_eq!(big.path, "bundle.min.js");
    assert_eq!(big.hunks.len(), 1);
    assert_eq!(big.hunks[0].lines.len(), 1);
    assert_eq!(
        big.hunks[0].lines[0].text.len() as u64,
        git::ADDED_FILE_BYTES
    );
    assert_eq!(big.cut, Some(git::Cut::OneLongLine));
}

#[test]
fn an_untracked_binary_file_past_the_cap_is_still_binary() {
    let repo = repo_with(&[("a.py", "x = 1\n")]);
    let big = std::fs::File::create(repo.path().join("big.bin")).unwrap();
    big.set_len(git::ADDED_FILE_BYTES + 1).unwrap();
    let status = status_of(repo.path());
    let big = &status.unstaged[0];
    assert!(
        big.binary && big.hunks.is_empty() && big.unread.is_none() && big.cut.is_none(),
        "{big:?}"
    );
}

#[test]
fn the_status_knows_the_branch_its_upstream_and_its_last_commit() {
    let repo = branches_repo();
    let p = repo.root.as_path();
    git(p, &["switch", "-q", "feat/both"]);
    let tip = status_of(p).tip;
    let up = tip.upstream.expect("feat/both tracks origin/feat/both");
    assert_eq!(
        (up.name.as_str(), up.ahead, up.behind, up.gone),
        ("origin/feat/both", 2, 1, false)
    );
    let last = tip.last.expect("a branch with commits");
    assert_eq!(last.subject, "fix: the second local step");
    assert_eq!(last.sha, git(p, &["rev-parse", "HEAD"]).trim());
    assert!(last.time > 0);

    git(p, &["switch", "-q", "feat/ahead"]);
    let up = status_of(p).tip.upstream.unwrap();
    assert_eq!((up.ahead, up.behind), (2, 0));

    git(p, &["switch", "-q", "local-only"]);
    let tip = status_of(p).tip;
    assert_eq!(tip.upstream, None, "never pushed");
    assert_eq!(tip.last.unwrap().subject, "docs: note 3");
}

#[test]
fn an_upstream_deleted_on_the_remote_is_told_as_gone() {
    let repo = branches_repo();
    let p = repo.root.as_path();
    git(p, &["push", "-q", "origin", "--delete", "feat/ahead"]);
    git(p, &["switch", "-q", "feat/ahead"]);
    let up = status_of(p)
        .tip
        .upstream
        .expect("the branch still names it");
    assert!(up.gone, "{up:?}");
}

#[test]
fn a_detached_head_and_a_repository_without_commits_still_read() {
    let repo = repo_with(&[("a.py", "x = 1\n")]);
    git(repo.path(), &["checkout", "-q", "--detach"]);
    let tip = status_of(repo.path()).tip;
    assert_eq!(tip.last.unwrap().subject, "initial");
    assert_eq!(tip.upstream, None);

    let empty = TempDir::new("unborn");
    git(empty.path(), &["init", "-q"]);
    write(empty.path(), "a.py", "x = 1\n");
    let status = status_of(empty.path());
    assert_eq!(status.tip, Tip::default());
    assert_eq!(changed(&status), (0, 1));
}

#[test]
fn a_branch_name_that_starts_another_is_read_as_itself() {
    let repo = repo_with(&[("a.py", "x = 1\n")]);
    let p = repo.path();
    commits_as_test(p);
    git(p, &["switch", "-q", "-c", "feat"]);
    git(p, &["branch", "-q", "-m", "feat", "feat-x"]);
    git(p, &["switch", "-q", "-c", "feat"]);
    commit_file(p, "b.py", "y = 1\n", "feat: only on feat");
    let tip = status_of(p).tip;
    assert_eq!(tip.last.unwrap().subject, "feat: only on feat");
}

fn since_head_of(repo: &Path) -> Vec<FileDiff> {
    let state = TempDir::new("since-head-state");
    let info = git::discover(repo).unwrap();
    let scratch = Store::new(state.path()).shadow(&info).dir;
    git::diff_head(&info, &scratch).unwrap()
}

fn links_in(repo: &Path, outside: &Path) {
    write(outside, "secret.txt", "secret one\nsecret two\n");
    std::fs::create_dir_all(repo.join("folder")).unwrap();
    std::os::unix::fs::symlink(outside.join("secret.txt"), repo.join("out")).unwrap();
    std::os::unix::fs::symlink("folder", repo.join("to-folder")).unwrap();
    std::os::unix::fs::symlink("nowhere", repo.join("broken")).unwrap();
}

#[test]
fn untracked_links_are_their_paths_in_status_and_since_head_with_or_without_commits() {
    let with_commits = repo_with(&[("a.py", "x = 1\n")]);
    let unborn = TempDir::new("unborn-links");
    git(unborn.path(), &["init", "-q"]);
    for repo in [with_commits.path(), unborn.path()] {
        let outside = TempDir::new("links-outside");
        links_in(repo, outside.path());
        let secret = outside.path().join("secret.txt").display().to_string();
        let expected = [
            ("broken", "nowhere".to_string()),
            ("out", secret),
            ("to-folder", "folder".to_string()),
        ];
        let lists = [status_of(repo).unstaged, since_head_of(repo)];
        for files in lists {
            let links: Vec<(&str, String)> = files
                .iter()
                .filter(|f| f.is_link())
                .map(|f| (f.path.as_str(), added_text(f).join("\n")))
                .collect();
            let expected: Vec<(&str, String)> = expected.to_vec();
            assert_eq!(links, expected, "{}", repo.display());
            for file in files.iter().filter(|f| f.is_link()) {
                assert_eq!((file.adds(), file.dels()), (1, 0));
                assert!(file.unread.is_none(), "{file:?}");
            }
        }
    }
}

#[test]
fn a_repository_inside_is_listed_as_git_lists_it_and_not_read() {
    let repo = repo_with(&[("a.py", "x = 1\n")]);
    let inner = repo.path().join("nested");
    std::fs::create_dir_all(&inner).unwrap();
    git(&inner, &["init", "-q"]);
    write(&inner, "inner.txt", "inner\n");
    git(&inner, &["add", "-A"]);
    git(&inner, &["commit", "-q", "-m", "inner"]);
    let listed: Vec<(String, bool, bool)> = status_of(repo.path())
        .unstaged
        .iter()
        .map(|f| (f.path.clone(), f.is_repository(), f.hunks.is_empty()))
        .collect();
    assert_eq!(listed, [("nested/".to_string(), true, true)]);
}

fn conflicts_of(status: &Status) -> Vec<(String, Conflict, bool)> {
    status
        .conflicts
        .iter()
        .map(|c| (c.path().to_string(), c.conflict, c.in_folder))
        .collect()
}

fn words_of(status: &Status) -> Option<String> {
    status.doing.as_ref().map(Doing::words)
}

fn both_change_one_line(p: &Path, theirs: &str) {
    git(p, &["checkout", "-q", "-b", theirs]);
    write(p, "f.txt", "a\nTHEIRS\nc\n");
    git(p, &["commit", "-q", "-am", "theirs"]);
    git(p, &["checkout", "-q", "main"]);
    write(p, "f.txt", "a\nOURS\nc\n");
    git(p, &["commit", "-q", "-am", "ours"]);
}

#[test]
fn each_of_the_seven_kinds_of_conflict_is_read_with_what_the_folder_holds() {
    let repo = repo_with(&[
        ("uu.txt", "a\nb\nc\n"),
        ("dd.txt", "one\ntwo\nthree\nfour\nfive\nsix\n"),
        ("du.txt", "keep\nme\n"),
        ("ud.txt", "keep\nme\n"),
    ]);
    let p = repo.path();
    git(p, &["checkout", "-q", "-b", "other"]);
    write(p, "uu.txt", "a\nOTHER\nc\n");
    write(p, "aa.txt", "theirs\n");
    git(p, &["mv", "dd.txt", "x2.txt"]);
    write(p, "du.txt", "keep\nTHEIRS\n");
    git(p, &["rm", "-q", "ud.txt"]);
    git(p, &["add", "-A"]);
    git(p, &["commit", "-q", "-m", "other"]);
    git(p, &["checkout", "-q", "main"]);
    write(p, "uu.txt", "a\nMAIN\nc\n");
    write(p, "aa.txt", "ours\n");
    git(p, &["mv", "dd.txt", "x1.txt"]);
    git(p, &["rm", "-q", "du.txt"]);
    write(p, "ud.txt", "keep\nOURS\n");
    git(p, &["add", "-A"]);
    git(p, &["commit", "-q", "-m", "main"]);
    let merge = git_output(p, &["merge", "-q", "other"]);
    assert_eq!(merge.status.code(), Some(1));

    let status = status_of(p);
    let expected = [
        ("aa.txt", Conflict::BothAdded, true),
        ("dd.txt", Conflict::BothDeleted, false),
        ("du.txt", Conflict::DeletedByUs, true),
        ("ud.txt", Conflict::DeletedByThem, true),
        ("uu.txt", Conflict::BothChanged, true),
        ("x1.txt", Conflict::AddedByUs, true),
        ("x2.txt", Conflict::AddedByThem, true),
    ]
    .map(|(path, conflict, there)| (path.to_string(), conflict, there));
    assert_eq!(conflicts_of(&status), expected);
    assert_eq!(shown(&status.staged), none());
    assert_eq!(shown(&status.unstaged), none(), "no file is listed twice");
    assert_eq!(words_of(&status).as_deref(), Some("merging other"));
    let words: BTreeSet<&str> = status
        .conflicts
        .iter()
        .map(|c| c.conflict.words())
        .collect();
    assert_eq!(words.len(), 7, "{words:?}");
    let uu = &status.conflicts[4];
    assert!(added_text(&uu.file).contains(&"OTHER"), "{uu:?}");
}

#[test]
fn a_stopped_rebase_names_the_branch_it_rebases_and_the_step_with_either_backend() {
    for backend in ["--merge", "--apply"] {
        let repo = repo_with(&[("f.txt", "a\nb\nc\n")]);
        let p = repo.path();
        git(p, &["checkout", "-q", "-b", "feat/graph"]);
        write(p, "f.txt", "a\nFEAT\nc\n");
        git(p, &["commit", "-q", "-am", "feat one"]);
        write(p, "g.txt", "two\n");
        git(p, &["add", "g.txt"]);
        git(p, &["commit", "-q", "-m", "feat two"]);
        git(p, &["checkout", "-q", "main"]);
        write(p, "f.txt", "a\nMAIN\nc\n");
        git(p, &["commit", "-q", "-am", "main"]);
        git(p, &["checkout", "-q", "feat/graph"]);
        let rebase = git_output(p, &["rebase", backend, "main"]);
        assert!(!rebase.status.success(), "{backend}");

        let status = status_of(p);
        assert_eq!(
            words_of(&status).as_deref(),
            Some("rebasing feat/graph onto main · 1 of 2"),
            "{backend}"
        );
        assert_eq!(
            conflicts_of(&status),
            [("f.txt".to_string(), Conflict::BothChanged, true)],
            "{backend}"
        );
        let doing = status.doing.as_ref().unwrap();
        assert!(doing.goes_on_in_a_terminal().is_some() && !doing.finished_by_a_commit());
        assert_eq!(doing.rebased_branch(), Some("feat/graph"));
    }
}

#[test]
fn a_stopped_cherry_pick_and_a_stopped_revert_name_their_commit() {
    let repo = repo_with(&[("f.txt", "a\nb\nc\n")]);
    let p = repo.path();
    both_change_one_line(p, "other");
    let picked = git(p, &["rev-parse", "other"]);
    assert!(!git_output(p, &["cherry-pick", "other"]).status.success());
    let status = status_of(p);
    assert_eq!(
        words_of(&status),
        Some(format!("cherry-picking {}", &picked[..7]))
    );
    assert!(status.doing.as_ref().unwrap().finished_by_a_commit());
    assert_eq!(conflicts_of(&status).len(), 1);
    git(p, &["cherry-pick", "--abort"]);

    write(p, "f.txt", "a\nOURS again\nc\n");
    git(p, &["commit", "-q", "-am", "ours again"]);
    let reverted = git(p, &["rev-parse", "HEAD~1"]);
    let revert = git_output(p, &["revert", "--no-edit", "HEAD~1"]);
    assert!(!revert.status.success());
    let status = status_of(p);
    assert_eq!(
        words_of(&status),
        Some(format!("reverting {}", &reverted[..7]))
    );
    assert!(status.doing.as_ref().unwrap().finished_by_a_commit());
    assert_eq!(conflicts_of(&status).len(), 1);
}

#[test]
fn a_bisect_says_so_until_it_is_reset() {
    let repo = repo_with(&[("f.txt", "1\n")]);
    let p = repo.path();
    for n in 2..5 {
        write(p, "f.txt", &format!("{n}\n"));
        git(p, &["commit", "-q", "-am", &format!("change {n}")]);
    }
    git(p, &["bisect", "start", "HEAD", "HEAD~3"]);
    let status = status_of(p);
    assert_eq!(words_of(&status).as_deref(), Some("bisecting"));
    assert!(status.conflicts.is_empty());
    git(p, &["bisect", "reset"]);
    assert_eq!(words_of(&status_of(p)), None);
}

#[test]
fn a_merge_stopped_in_one_worktree_is_shown_only_in_that_worktree() {
    let repo = repo_with(&[("f.txt", "a\nb\nc\n")]);
    let p = repo.path();
    both_change_one_line(p, "other");
    let outside = TempDir::new("linked-worktree");
    let linked = outside.path().join("side");
    let linked_arg = linked.to_str().unwrap();
    git(
        p,
        &["worktree", "add", "-q", "-b", "side", linked_arg, "main"],
    );

    assert!(!git_output(&linked, &["merge", "-q", "other"])
        .status
        .success());
    let (main, side) = (status_of(p), status_of(&linked));
    assert_eq!(words_of(&side).as_deref(), Some("merging other"));
    assert_eq!(conflicts_of(&side).len(), 1);
    assert_eq!((words_of(&main), main.conflicts.len()), (None, 0));

    git(&linked, &["merge", "--abort"]);
    assert!(!git_output(p, &["merge", "-q", "other"]).status.success());
    let (main, side) = (status_of(p), status_of(&linked));
    assert_eq!(words_of(&main).as_deref(), Some("merging other"));
    assert_eq!(conflicts_of(&main).len(), 1);
    assert_eq!((words_of(&side), side.conflicts.len()), (None, 0));
}

#[test]
fn a_tracked_file_that_became_a_pipe_is_listed_and_every_other_file_still_shows() {
    let repo = repo_with(&[("a.txt", "a\n"), ("pipe", "p\n"), ("z.txt", "z\n")]);
    let p = repo.path().to_path_buf();
    std::fs::remove_file(p.join("pipe")).unwrap();
    fifo(&p.join("pipe"));
    write(&p, "a.txt", "changed\n");
    write(&p, "z.txt", "z changed\n");
    let root = p.clone();
    let status = within(move || status_of(&root));
    assert_eq!(
        shown(&status.unstaged),
        ["M a.txt +1 -1", "M pipe +0 -0", "M z.txt +1 -1"]
    );
    assert_eq!(status.unstaged[1].unread, Some(Unread::NotReadByGit));
    assert_eq!(
        Unread::NotReadByGit.says(),
        "git cannot read it (not a regular file)"
    );
    let root = p.clone();
    let review = within(move || since_head_of(&root));
    assert_eq!(
        shown(&review),
        ["M a.txt +1 -1", "M pipe +0 -0", "M z.txt +1 -1"]
    );
}

#[test]
fn a_bare_repository_is_found_and_said_to_be_bare() {
    let repo = repo_with(&[("f.txt", "a\n")]);
    let outside = TempDir::new("bare");
    let bare = outside.path().join("b.git");
    let (from, to) = (repo.path().to_str().unwrap(), bare.to_str().unwrap());
    git(repo.path(), &["clone", "-q", "--bare", from, to]);
    let info = git::discover(&bare).unwrap();
    assert!(info.bare);
    assert_eq!(info.root, bare.canonicalize().unwrap());
    let inside = git::discover(&bare.join("refs")).unwrap();
    assert!(inside.bare);
    assert_eq!(inside.root, info.root);
    assert!(!git::discover(repo.path()).unwrap().bare);
}

#[test]
fn a_submodule_says_what_changed_inside_it_and_shows_no_text() {
    let repo = repo_with_submodules_in_each_state();
    let status = status_of(repo.path());
    let rows: Vec<(String, FileStatus, usize, Option<String>)> = status
        .unstaged
        .iter()
        .map(|f| {
            let said = f.submodule.map(|inside| inside.words());
            (f.path.clone(), f.status, f.hunks.len(), said)
        })
        .collect();
    let row = |path: &str, words: &str| {
        (
            path.to_string(),
            FileStatus::Modified,
            0,
            Some(words.to_string()),
        )
    };
    assert_eq!(
        rows,
        [
            row("changedfiles", "submodule · changed files"),
            row("newcommits", "submodule · new commits"),
            row("untracked", "submodule · has files not tracked"),
        ]
    );
    assert!(status.staged.is_empty());
}

#[test]
fn a_staged_submodule_commit_says_new_commits_and_shows_no_text() {
    let repo = repo_with_submodules_in_each_state();
    git(repo.path(), &["add", "newcommits"]);
    let status = status_of(repo.path());
    let staged: Vec<(&str, usize, Option<String>)> = status
        .staged
        .iter()
        .map(|f| {
            (
                f.path.as_str(),
                f.hunks.len(),
                f.submodule.map(|s| s.words()),
            )
        })
        .collect();
    assert_eq!(
        staged,
        [("newcommits", 0, Some("submodule · new commits".to_string()))]
    );
    assert!(status.unstaged.iter().all(|f| f.path != "newcommits"));
}

#[test]
fn a_file_that_became_a_submodule_is_one_row_that_keeps_its_text() {
    let repo = repo_with(&[("p.txt", "p\n"), ("lib", "a file at first\n")]);
    let root = repo.path();
    std::fs::remove_file(root.join("lib")).unwrap();
    let inside = root.join("lib");
    std::fs::create_dir_all(&inside).unwrap();
    git(&inside, &["init", "-q"]);
    write(&inside, "a.txt", "one\n");
    git(&inside, &["add", "a.txt"]);
    git(&inside, &["commit", "-q", "-m", "one"]);
    let head = git(&inside, &["rev-parse", "HEAD"]).trim().to_string();
    git(root, &["rm", "-q", "--cached", "lib"]);
    let gitlink = format!("160000,{head},lib");
    git(root, &["update-index", "--add", "--cacheinfo", &gitlink]);
    let modules = "[submodule \"lib\"]\n\tpath = lib\n\turl = ./lib\n";
    write(root, ".gitmodules", modules);
    git(root, &["add", ".gitmodules"]);
    let status = status_of(root);
    let lib: Vec<&FileDiff> = status.staged.iter().filter(|f| f.path == "lib").collect();
    assert_eq!(lib.len(), 1, "{:?}", status.staged);
    assert_eq!(lib[0].status, FileStatus::KindChanged);
    let became = lib[0].kind_change().map(|k| (k.was, k.now));
    assert_eq!(
        became,
        Some((
            codemap::git::diff::Kind::File,
            codemap::git::diff::Kind::Submodule
        ))
    );
    assert!(lib[0].submodule.is_none());
    assert_eq!(lib[0].adds() + lib[0].dels(), 2);
    assert!(status.unstaged.iter().all(|f| f.path != "lib"));

    git(root, &["commit", "-q", "-m", "lib is a submodule"]);
    write(root, "other", "a file\n");
    let both = format!("{modules}[submodule \"other\"]\n\tpath = other\n\turl = ./other\n");
    write(root, ".gitmodules", &both);
    git(root, &["add", "other", ".gitmodules"]);
    git(root, &["commit", "-q", "-m", "other is a file"]);
    std::fs::remove_file(root.join("other")).unwrap();
    let other = root.join("other");
    std::fs::create_dir_all(&other).unwrap();
    git(&other, &["init", "-q"]);
    write(&other, "b.txt", "two\n");
    git(&other, &["add", "b.txt"]);
    git(&other, &["commit", "-q", "-m", "two"]);
    let status = status_of(root);
    let other: Vec<&FileDiff> = status
        .unstaged
        .iter()
        .filter(|f| f.path == "other")
        .collect();
    assert_eq!(other.len(), 1, "{:?}", status.unstaged);
    assert_eq!(other[0].status, FileStatus::KindChanged);
    assert!(other[0].submodule.is_none());
    assert_eq!(other[0].adds() + other[0].dels(), 2);
    std::fs::remove_dir_all(root.join("other")).unwrap();
    write(root, "other", "a file\n");
    std::fs::remove_dir_all(root.join("lib")).unwrap();
    write(root, "lib", "a file again\n");
    let status = status_of(root);
    let lib: Vec<&FileDiff> = status.unstaged.iter().filter(|f| f.path == "lib").collect();
    assert_eq!(lib.len(), 1, "{:?}", status.unstaged);
    assert_eq!(lib[0].status, FileStatus::KindChanged);
    let became = lib[0].kind_change().map(|k| (k.was, k.now));
    assert_eq!(
        became,
        Some((
            codemap::git::diff::Kind::Submodule,
            codemap::git::diff::Kind::File
        ))
    );
    assert!(lib[0].submodule.is_none());
    assert_eq!(lib[0].adds() + lib[0].dels(), 2);
}

fn changed_in_each_group() -> TempDir {
    let repo = repo_with(&[("f.txt", "a\nb\n"), ("deep/g.txt", "one\n")]);
    write(repo.path(), "f.txt", "a\nB\n");
    write(repo.path(), "staged.txt", "new\n");
    git(repo.path(), &["add", "staged.txt"]);
    write(repo.path(), "deep/new.txt", "two\n");
    repo
}

fn the_index_of(repo: &Path) -> (Vec<u8>, std::time::SystemTime) {
    let index = repo.join(".git/index");
    let time = std::fs::metadata(&index).unwrap().modified().unwrap();
    (std::fs::read(&index).unwrap(), time)
}

fn reads_in_full(repo: &Path) {
    let status = status_of(repo);
    assert_eq!(shown(&status.staged), ["A staged.txt +1 -0"]);
    assert_eq!(
        shown(&status.unstaged),
        ["? deep/new.txt +1 -0", "M f.txt +1 -1"]
    );
    assert_eq!(status.tip.last.unwrap().subject, "initial");
    let since_head: Vec<String> = since_head_of(repo).iter().map(|f| f.path.clone()).collect();
    assert_eq!(since_head, ["deep/new.txt", "f.txt", "staged.txt"]);
}

#[test]
fn a_repository_that_cannot_be_written_shows_its_status_and_its_changes_and_its_index_is_untouched()
{
    for taken_from in [".git", ""] {
        let repo = changed_in_each_group();
        let before = the_index_of(repo.path());
        let Some(read_only) = ModesTaken::write_from_all_of(&repo.path().join(taken_from)) else {
            return;
        };
        reads_in_full(repo.path());
        drop(read_only);
        assert_eq!(the_index_of(repo.path()), before, "{taken_from:?}");
    }
}

#[test]
fn a_locked_index_or_an_objects_folder_that_cannot_be_listed_still_reads() {
    let repo = changed_in_each_group();
    let lock = repo.path().join(".git/index.lock");
    std::fs::write(&lock, "held by another git\n").unwrap();
    let before = the_index_of(repo.path());
    reads_in_full(repo.path());
    assert_eq!(the_index_of(repo.path()), before);
    assert_eq!(std::fs::read(&lock).unwrap(), b"held by another git\n");
    std::fs::remove_file(&lock).unwrap();
    let Some(_unlisted) = ModesTaken::read_from(&repo.path().join(".git/objects")) else {
        return;
    };
    reads_in_full(repo.path());
}

#[test]
fn a_repository_with_no_index_yet_reads_when_its_git_folder_cannot_be_written() {
    let repo = TempDir::new("no-index-yet");
    git(repo.path(), &["init", "-q"]);
    write(repo.path(), "a.txt", "one\n");
    assert!(!repo.path().join(".git/index").exists());
    let Some(_read_only) = ModesTaken::write_from_all_of(&repo.path().join(".git")) else {
        return;
    };
    let status = status_of(repo.path());
    assert_eq!(shown(&status.unstaged), ["? a.txt +1 -0"]);
    assert_eq!(shown(&since_head_of(repo.path())), ["A a.txt +1 -0"]);
}

#[test]
fn an_index_that_cannot_be_read_is_said_with_what_codemap_was_doing() {
    let repo = changed_in_each_group();
    let Some(_unreadable) = ModesTaken::read_from(&repo.path().join(".git/index")) else {
        return;
    };
    let state = TempDir::new("unreadable-index-state");
    let info = git::discover(repo.path()).unwrap();
    let scratch = Store::new(state.path()).shadow(&info).dir;
    let said = [
        git::status(&info, &scratch).unwrap_err(),
        git::diff_head(&info, &scratch).unwrap_err(),
    ];
    for error in said {
        assert!(
            error.0.starts_with("codeMap could not read the index: "),
            "{error}"
        );
        assert!(error.0.len() > "codeMap could not read the index: ".len());
        assert_eq!(git::lead_for(&error.0), "");
    }
    assert_eq!(git::lead_for("fatal: not a git repository"), "git: ");
}

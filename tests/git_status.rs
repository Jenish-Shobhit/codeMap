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
    for _ in 0..2 {
        let status = git::status(&info, &scratch).unwrap();
        assert_eq!(shown(&status.staged), ["M staged.py +1 -1"]);
        assert_eq!(
            shown(&status.unstaged),
            ["M edited.py +1 -1", "? untracked.py +1 -0"]
        );
        assert_eq!(git::diff_head(&info, &scratch).unwrap().len(), 3);
        only_this_process_keeps_a_copy(&scratch);
    }

    let after = fingerprint(p);
    assert_eq!(
        before.0, after.0,
        ".git changed: codeMap wrote into the repo"
    );
    assert_eq!(before.1, after.1, "git status changed");
}

fn only_this_process_keeps_a_copy(scratch: &Path) {
    use std::os::unix::fs::PermissionsExt;
    let names = |folder: &Path| -> Vec<String> {
        let mut names: Vec<String> = std::fs::read_dir(folder)
            .unwrap()
            .flatten()
            .map(|entry| entry.file_name().to_string_lossy().into_owned())
            .collect();
        names.sort();
        names
    };
    assert_eq!(names(scratch), ["index-copies"]);
    let folder = scratch.join("index-copies");
    let mode = std::fs::symlink_metadata(&folder)
        .unwrap()
        .permissions()
        .mode();
    assert_eq!(mode & 0o777, 0o700, "only you can open the folder");
    let ours = std::process::id();
    let kept = names(&folder);
    assert_eq!(kept.len(), 3, "{kept:?}");
    let serial = kept[0].rsplit('.').next().unwrap();
    assert_eq!(
        kept,
        [
            format!("index.kept.{ours}.{serial}"),
            format!("index.source.{ours}.{serial}"),
            format!("objects.{ours}")
        ]
    );
    let objects = std::fs::symlink_metadata(folder.join(format!("objects.{ours}"))).unwrap();
    assert!(objects.is_dir());
    assert_eq!(
        objects.permissions().mode() & 0o777,
        0o700,
        "only you can open the folder of objects a read writes"
    );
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

    only_this_process_keeps_a_copy(&scratch);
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
    let kept_by_it = format!("index.kept.{ended_id}.4");
    let its_source = format!("index.source.{ended_id}.4");
    let its_lock = format!("index.kept.{ended_id}.4.lock");
    let being_read = format!("index.head.{}.999999", std::process::id());
    let copies = scratch.join("index-copies");
    let its_objects = copies.join(format!("objects.{ended_id}"));
    write(&its_objects, "ab/cdef", "an object it wrote\n");
    for folder in [&scratch, &copies] {
        for name in [
            left_behind.as_str(),
            kept_by_it.as_str(),
            its_source.as_str(),
            its_lock.as_str(),
            being_read.as_str(),
            "index.status",
            "notes.txt",
        ] {
            write(folder, name, "not an index\n");
        }
    }
    assert_eq!(changed(&git::status(&info, &scratch).unwrap()), (0, 0));
    let names = |folder: &Path| -> Vec<String> {
        let mut names: Vec<String> = std::fs::read_dir(folder)
            .unwrap()
            .flatten()
            .map(|file| file.file_name().to_string_lossy().into_owned())
            .filter(|name| !name.starts_with(&format!("index.kept.{}.", std::process::id())))
            .filter(|name| !name.starts_with(&format!("index.source.{}.", std::process::id())))
            .filter(|name| *name != format!("objects.{}", std::process::id()))
            .collect();
        names.sort();
        names
    };
    assert!(!its_objects.exists(), "{}", its_objects.display());
    assert_eq!(
        names(&scratch),
        [
            "index-copies",
            being_read.as_str(),
            "index.status",
            "notes.txt"
        ]
    );
    assert_eq!(
        names(&copies),
        [being_read.as_str(), "index.status", "notes.txt"]
    );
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

fn plain_records(repo: &Path) -> Vec<(String, Vec<String>)> {
    let said = git_command(
        repo,
        &["status", "--porcelain=v2", "-z", "--untracked-files=all"],
    )
    .env("GIT_OPTIONAL_LOCKS", "0")
    .output()
    .unwrap();
    assert!(
        said.status.success(),
        "{}",
        String::from_utf8_lossy(&said.stderr)
    );
    let text = String::from_utf8_lossy(&said.stdout).into_owned();
    let mut records = text.split('\0').filter(|record| !record.is_empty());
    let mut found = Vec::new();
    while let Some(record) = records.next() {
        let (kind, rest) = record.split_once(' ').unwrap();
        let fields: Vec<String> = match kind {
            "1" => rest.splitn(8, ' ').map(str::to_string).collect(),
            "2" => rest.splitn(9, ' ').map(str::to_string).collect(),
            "u" => rest.splitn(10, ' ').map(str::to_string).collect(),
            _ => vec![rest.to_string()],
        };
        if kind == "2" {
            records.next();
        }
        found.push((kind.to_string(), fields));
    }
    found
}

fn plain_status(repo: &Path) -> Vec<String> {
    let mut lines = Vec::new();
    for (kind, fields) in plain_records(repo) {
        let path = fields.last().unwrap();
        match kind.as_str() {
            "1" | "2" => {
                let xy: Vec<char> = fields[0].chars().collect();
                if xy[0] != '.' {
                    lines.push(format!("staged {} {path}", xy[0]));
                }
                if xy[1] != '.' {
                    lines.push(format!("unstaged {} {path}", xy[1]));
                }
            }
            "u" => lines.push(format!("conflict {path}")),
            "?" => lines.push(format!("untracked {path}")),
            _ => {}
        }
    }
    lines.sort();
    lines
}

fn plain_since_head(repo: &Path) -> Vec<String> {
    let mut paths: Vec<String> = plain_records(repo)
        .into_iter()
        .filter(|(kind, _)| ["1", "2", "?"].contains(&kind.as_str()))
        .map(|(_, fields)| fields.last().unwrap().clone())
        .collect();
    paths.sort();
    paths.dedup();
    paths
}

fn status_lines(status: &Status) -> Vec<String> {
    let mut lines: Vec<String> = status
        .staged
        .iter()
        .map(|f| format!("staged {} {}", f.status.letter(), f.path))
        .collect();
    lines.extend(status.unstaged.iter().map(|f| match f.status {
        FileStatus::Untracked => format!("untracked {}", f.path),
        other => format!("unstaged {} {}", other.letter(), f.path),
    }));
    lines.extend(
        status
            .conflicts
            .iter()
            .map(|c| format!("conflict {}", c.path())),
    );
    lines.sort();
    lines
}

struct Reader {
    info: git::RepoInfo,
    scratch: std::path::PathBuf,
    _state: TempDir,
}

impl Reader {
    fn of(repo: &Path) -> Reader {
        let state = TempDir::new("kept-copy-state");
        let info = git::discover(repo).unwrap();
        let scratch = Store::new(state.path()).shadow(&info).dir;
        Reader {
            info,
            scratch,
            _state: state,
        }
    }

    fn status(&self) -> Status {
        git::status(&self.info, &self.scratch).unwrap()
    }

    fn reads_as_git_does(&self) -> Status {
        let status = self.status();
        let root = &self.info.root;
        assert_eq!(
            status_lines(&status),
            plain_status(root),
            "{}",
            root.display()
        );
        let mut since_head: Vec<String> = git::diff_head(&self.info, &self.scratch)
            .unwrap()
            .into_iter()
            .map(|f| f.path)
            .collect();
        since_head.dedup();
        assert_eq!(since_head, plain_since_head(root), "{}", root.display());
        status
    }

    fn copies(&self) -> Vec<(String, u64, u64, i64, i64)> {
        files_under(&self.scratch)
    }

    fn kept_copies(&self) -> Vec<String> {
        self.copies()
            .into_iter()
            .map(|(rel, ..)| rel)
            .filter(|rel| rel.contains("index.kept."))
            .collect()
    }
}

fn files_under(folder: &Path) -> Vec<(String, u64, u64, i64, i64)> {
    use std::os::unix::fs::MetadataExt;
    let mut found = Vec::new();
    let mut folders = vec![folder.to_path_buf()];
    while let Some(here) = folders.pop() {
        let Ok(entries) = std::fs::read_dir(&here) else {
            continue;
        };
        for entry in entries.flatten() {
            let about = std::fs::symlink_metadata(entry.path()).unwrap();
            if about.is_dir() {
                folders.push(entry.path());
                continue;
            }
            let rel = entry
                .path()
                .strip_prefix(folder)
                .unwrap()
                .display()
                .to_string();
            found.push((
                rel,
                about.ino(),
                about.size(),
                about.mtime(),
                about.mtime_nsec(),
            ));
        }
    }
    found.sort();
    found
}

fn long_ago() -> std::time::SystemTime {
    std::time::UNIX_EPOCH + std::time::Duration::from_secs(1_700_000_000)
}

fn set_time(path: &Path, time: std::time::SystemTime) {
    std::fs::File::options()
        .write(true)
        .open(path)
        .unwrap()
        .set_modified(time)
        .unwrap();
}

fn rewritten_as_a_copy_does(repo: &Path, rels: &[&str], content: Option<&str>) {
    for rel in rels {
        let path = repo.join(rel);
        let bytes = match content {
            Some(text) => text.as_bytes().to_vec(),
            None => std::fs::read(&path).unwrap(),
        };
        let fresh = path.with_extension("rewritten");
        std::fs::write(&fresh, bytes).unwrap();
        set_time(&fresh, long_ago());
        std::fs::rename(&fresh, &path).unwrap();
    }
}

fn index_times_out_of_date(repo: &Path) {
    let tracked = git(repo, &["ls-files", "-z"]);
    let rels: Vec<&str> = tracked
        .split('\0')
        .filter(|rel| !rel.is_empty() && repo.join(rel).is_file())
        .collect();
    rewritten_as_a_copy_does(repo, &rels, None);
}

fn copied_with_one_change() -> TempDir {
    let repo = repo_with(&[
        ("a.txt", "a\n"),
        ("b.txt", "b\n"),
        ("c.txt", "c\n"),
        ("deep/d.txt", "d\n"),
    ]);
    index_times_out_of_date(repo.path());
    write(repo.path(), "c.txt", "c changed\n");
    write(repo.path(), "new.txt", "new\n");
    repo
}

#[test]
fn a_second_read_of_an_unchanged_repository_uses_the_copy_git_refreshed_and_leaves_it_as_it_was() {
    let repo = copied_with_one_change();
    let p = repo.path();
    let reader = Reader::of(p);
    let first = reader.reads_as_git_does();
    assert_eq!(
        status_lines(&first),
        ["unstaged M c.txt", "untracked new.txt"]
    );
    let kept = reader.copies();
    let index = std::fs::read(p.join(".git/index")).unwrap();
    let refreshed: Vec<&String> = kept
        .iter()
        .map(|(rel, ..)| rel)
        .filter(|rel| std::fs::read(reader.scratch.join(rel)).unwrap() != index)
        .collect();
    assert_eq!(
        refreshed.len(),
        1,
        "git wrote the times it read into the one copy kept: {kept:?}"
    );
    for _ in 0..3 {
        reader.reads_as_git_does();
        assert_eq!(
            reader.copies(),
            kept,
            "the copy is neither made again nor written again by git"
        );
    }
}

#[test]
fn each_write_key_makes_the_kept_copy_again_and_the_status_is_what_git_says() {
    let repo = copied_with_one_change();
    let p = repo.path();
    commits_as_test(p);
    let reader = Reader::of(p);
    let row = |status: &Status, path: &str| -> FileDiff {
        status
            .staged
            .iter()
            .chain(&status.unstaged)
            .find(|f| f.path == path)
            .cloned()
            .unwrap()
    };
    let before = reader.reads_as_git_does();
    git::write::stage_file(&looking(p), &row(&before, "c.txt")).unwrap();
    let staged = reader.reads_as_git_does();
    assert!(status_lines(&staged).contains(&"staged M c.txt".to_string()));
    git::write::unstage_file(&looking(p), &row(&staged, "c.txt")).unwrap();
    let unstaged = reader.reads_as_git_does();
    assert!(status_lines(&unstaged).contains(&"unstaged M c.txt".to_string()));
    git::write::discard_file(&looking(p), &row(&unstaged, "c.txt")).unwrap();
    let discarded = reader.reads_as_git_does();
    assert_eq!(status_lines(&discarded), ["untracked new.txt"]);
    git::write::stage_file(&looking(p), &row(&discarded, "new.txt")).unwrap();
    assert_eq!(
        status_lines(&reader.reads_as_git_does()),
        ["staged A new.txt"]
    );
    git::write::commit(&looking(p), "add new", "").unwrap();
    assert!(status_lines(&reader.reads_as_git_does()).is_empty());
    git(p, &["switch", "-q", "-c", "side", "HEAD~1"]);
    assert!(status_lines(&reader.reads_as_git_does()).is_empty());
    assert!(!p.join("new.txt").exists());
    git(p, &["switch", "-q", "main"]);
    write(p, "a.txt", "a changed\n");
    assert_eq!(
        status_lines(&reader.reads_as_git_does()),
        ["unstaged M a.txt"]
    );
    assert_eq!(reader.kept_copies().len(), 1, "{:?}", reader.copies());
}

#[test]
fn an_index_rewritten_with_its_size_and_its_time_kept_is_read_again() {
    let repo = repo_with(&[("f.txt", "zero\n"), ("g.txt", "g\n")]);
    let p = repo.path();
    write(p, "f.txt", "one!\n");
    git(p, &["add", "f.txt"]);
    let reader = Reader::of(p);
    let first = reader.reads_as_git_does();
    assert_eq!(added_text(&first.staged[0]), ["one!"]);
    let index = p.join(".git/index");
    let about = std::fs::metadata(&index).unwrap();
    write(p, "f.txt", "two!\n");
    git(p, &["add", "f.txt"]);
    set_time(&index, about.modified().unwrap());
    let now = std::fs::metadata(&index).unwrap();
    assert_eq!(
        (now.len(), now.modified().unwrap()),
        (about.len(), about.modified().unwrap())
    );
    let second = reader.reads_as_git_does();
    assert_eq!(added_text(&second.staged[0]), ["two!"]);
}

#[test]
fn a_copy_kept_by_another_popup_is_neither_read_nor_removed() {
    let repo = copied_with_one_change();
    let reader = Reader::of(repo.path());
    reader.reads_as_git_does();
    let folder = reader.scratch.join("index-copies");
    let other = std::os::unix::process::parent_id();
    let theirs = [
        format!("index.kept.{other}.0"),
        format!("index.source.{other}.0"),
    ];
    for name in &theirs {
        write(&folder, name, "not an index\n");
    }
    reader.reads_as_git_does();
    for name in &theirs {
        assert_eq!(
            std::fs::read_to_string(folder.join(name)).unwrap(),
            "not an index\n"
        );
    }
}

#[test]
fn reads_racing_a_write_never_show_an_index_older_than_the_last_write_before_them() {
    let repo = repo_with(&[("f.txt", "gen 00\n"), ("g.txt", "g\n")]);
    let p = repo.path();
    index_times_out_of_date(p);
    let reader = Reader::of(p);
    reader.reads_as_git_does();
    const WRITES: usize = 10;
    let next = TempDir::new("written-whole-then-moved-in");
    let written = std::sync::atomic::AtomicUsize::new(0);
    let staged_generation = |status: &Status| -> usize {
        status
            .staged
            .iter()
            .find(|f| f.path == "f.txt")
            .map(|f| added_text(f)[0].trim_start_matches("gen ").parse().unwrap())
            .unwrap_or(0)
    };
    let stale: Vec<String> = std::thread::scope(|scope| {
        let readers: Vec<_> = (0..4)
            .map(|_| {
                let (reader, written) = (&reader, &written);
                scope.spawn(move || {
                    let mut stale = Vec::new();
                    while written.load(std::sync::atomic::Ordering::SeqCst) < WRITES {
                        let before = written.load(std::sync::atomic::Ordering::SeqCst);
                        let seen = staged_generation(&reader.status());
                        if seen < before {
                            stale.push(format!("saw {seen} after {before} was written"));
                        }
                    }
                    stale
                })
            })
            .collect();
        for generation in 1..=WRITES {
            let whole = next.path().join("f.txt");
            std::fs::write(&whole, format!("gen {generation:02}\n")).unwrap();
            std::fs::rename(&whole, p.join("f.txt")).unwrap();
            git(p, &["add", "f.txt"]);
            written.store(generation, std::sync::atomic::Ordering::SeqCst);
        }
        readers
            .into_iter()
            .flat_map(|reader| reader.join().unwrap())
            .collect()
    });
    assert!(stale.is_empty(), "{stale:?}");
    assert_eq!(staged_generation(&reader.reads_as_git_does()), WRITES);
}

#[test]
fn a_worktree_keeps_its_own_copy_of_its_own_index() {
    let repo = repo_with(&[("a.txt", "a\n"), ("b.txt", "b\n"), ("c.txt", "c\n")]);
    let main = repo.path();
    let linked_parent = TempDir::new("kept-linked");
    let linked = linked_parent.path().join("wt");
    let linked_s = linked.display().to_string();
    git(main, &["worktree", "add", "-q", "-b", "side", &linked_s]);
    index_times_out_of_date(main);
    index_times_out_of_date(&linked);
    let in_main = Reader::of(main);
    let in_linked = Reader::of(&linked);
    assert_ne!(in_main.scratch, in_linked.scratch);
    assert_eq!(status_lines(&in_main.reads_as_git_does()), none());
    assert_eq!(status_lines(&in_linked.reads_as_git_does()), none());
    write(&linked, "a.txt", "a in the worktree\n");
    git(&linked, &["add", "a.txt"]);
    assert_eq!(
        status_lines(&in_linked.reads_as_git_does()),
        ["staged M a.txt"]
    );
    assert_eq!(status_lines(&in_main.reads_as_git_does()), none());
    write(main, "b.txt", "b in main\n");
    git(main, &["add", "b.txt"]);
    assert_eq!(
        status_lines(&in_main.reads_as_git_does()),
        ["staged M b.txt"]
    );
    assert_eq!(
        status_lines(&in_linked.reads_as_git_does()),
        ["staged M a.txt"]
    );
    assert_eq!(in_main.kept_copies().len(), 1);
    assert_eq!(in_linked.kept_copies().len(), 1);
}

#[test]
fn a_repository_with_no_index_yet_and_one_whose_index_is_deleted_read_as_git_does() {
    let unborn = TempDir::new("kept-no-index");
    let p = unborn.path();
    git(p, &["init", "-q"]);
    write(p, "a.txt", "a\n");
    let reader = Reader::of(p);
    assert_eq!(
        status_lines(&reader.reads_as_git_does()),
        ["untracked a.txt"]
    );
    assert!(reader.kept_copies().is_empty(), "{:?}", reader.copies());
    git(p, &["add", "a.txt"]);
    assert_eq!(
        status_lines(&reader.reads_as_git_does()),
        ["staged A a.txt"]
    );
    std::fs::remove_file(p.join(".git/index")).unwrap();
    assert_eq!(
        status_lines(&reader.reads_as_git_does()),
        ["untracked a.txt"]
    );
    assert!(reader.kept_copies().is_empty(), "{:?}", reader.copies());

    let repo = copied_with_one_change();
    let reader = Reader::of(repo.path());
    reader.reads_as_git_does();
    std::fs::remove_file(repo.path().join(".git/index")).unwrap();
    let without = reader.reads_as_git_does();
    assert!(
        status_lines(&without).contains(&"staged D a.txt".to_string()),
        "{without:?}"
    );
}

#[test]
fn an_index_that_cannot_be_read_is_said_even_with_a_copy_kept_from_before() {
    let repo = changed_in_each_group();
    let reader = Reader::of(repo.path());
    reader.reads_as_git_does();
    let Some(unreadable) = ModesTaken::read_from(&repo.path().join(".git/index")) else {
        return;
    };
    let said = [
        git::status(&reader.info, &reader.scratch).unwrap_err(),
        git::diff_head(&reader.info, &reader.scratch).unwrap_err(),
    ];
    for error in said {
        assert!(
            error.0.starts_with("codeMap could not read the index: "),
            "{error}"
        );
    }
    drop(unreadable);
    reader.reads_as_git_does();
}

fn names_and_bytes(folder: &Path) -> Vec<(String, u64)> {
    files_under(folder)
        .into_iter()
        .map(|(rel, ..)| {
            let bytes = std::fs::read(folder.join(&rel)).unwrap_or_default();
            (rel, codemap::util::fnv64(&bytes))
        })
        .collect()
}

#[test]
fn a_split_index_is_copied_again_for_every_read_and_reads_as_git_does() {
    let repo = repo_with(&[("a.txt", "a\n"), ("b.txt", "b\n"), ("c.txt", "c\n")]);
    let p = repo.path();
    git(p, &["update-index", "--split-index"]);
    index_times_out_of_date(p);
    write(p, "c.txt", "c changed\n");
    let git_folder = names_and_bytes(&p.join(".git"));
    let reader = Reader::of(p);
    for _ in 0..2 {
        assert_eq!(
            status_lines(&reader.reads_as_git_does()),
            ["unstaged M c.txt"]
        );
        assert!(reader.copies().is_empty(), "{:?}", reader.copies());
    }
    assert_eq!(names_and_bytes(&p.join(".git")), git_folder);
}

#[test]
fn with_split_index_turned_on_reading_adds_no_file_to_the_git_folder() {
    let repo = copied_with_one_change();
    let p = repo.path();
    git(p, &["config", "core.splitIndex", "true"]);
    let git_folder = names_and_bytes(&p.join(".git"));
    let reader = Reader::of(p);
    for _ in 0..2 {
        assert_eq!(
            status_lines(&reader.reads_as_git_does()),
            ["unstaged M c.txt", "untracked new.txt"]
        );
    }
    assert_eq!(names_and_bytes(&p.join(".git")), git_folder);
}

#[test]
fn a_sparse_index_reads_as_git_does_before_and_after_the_cone_changes() {
    let repo = repo_with(&[
        ("in/a.txt", "a\n"),
        ("in/b.txt", "b\n"),
        ("out/c.txt", "c\n"),
        ("top.txt", "t\n"),
    ]);
    let p = repo.path();
    commits_as_test(p);
    git(p, &["config", "index.sparse", "true"]);
    git(p, &["sparse-checkout", "init", "--cone"]);
    git(p, &["sparse-checkout", "set", "in"]);
    assert!(!p.join("out/c.txt").exists());
    index_times_out_of_date(p);
    let reader = Reader::of(p);
    assert_eq!(status_lines(&reader.reads_as_git_does()), none());
    write(p, "in/a.txt", "a changed\n");
    assert_eq!(
        status_lines(&reader.reads_as_git_does()),
        ["unstaged M in/a.txt"]
    );
    git(p, &["add", "in/a.txt"]);
    assert_eq!(
        status_lines(&reader.reads_as_git_does()),
        ["staged M in/a.txt"]
    );
    git(p, &["commit", "-q", "-m", "a changed"]);
    git(p, &["sparse-checkout", "set", "out"]);
    assert!(p.join("out/c.txt").exists() && !p.join("in/a.txt").exists());
    assert_eq!(status_lines(&reader.reads_as_git_does()), none());
    write(p, "out/c.txt", "c changed\n");
    assert_eq!(
        status_lines(&reader.reads_as_git_does()),
        ["unstaged M out/c.txt"]
    );
    git(p, &["sparse-checkout", "disable"]);
    assert_eq!(
        status_lines(&reader.reads_as_git_does()),
        ["unstaged M out/c.txt"]
    );
}

#[test]
fn an_edit_that_keeps_the_size_and_the_time_is_seen_whatever_the_stat_settings() {
    let repo = repo_with(&[("a.txt", "one\n"), ("b.txt", "two\n"), ("c.txt", "six\n")]);
    let p = repo.path();
    for (key, value) in [
        ("core.trustctime", "false"),
        ("core.checkStat", "minimal"),
        ("core.ignoreStat", "true"),
    ] {
        git(p, &["config", key, value]);
    }
    index_times_out_of_date(p);
    let reader = Reader::of(p);
    assert_eq!(status_lines(&reader.reads_as_git_does()), none());
    assert_eq!(reader.kept_copies().len(), 1, "{:?}", reader.copies());
    rewritten_as_a_copy_does(p, &["a.txt"], Some("ONE\n"));
    assert_eq!(
        status_lines(&reader.reads_as_git_does()),
        ["unstaged M a.txt"]
    );
}

fn as_it_stands(folder: &Path) -> Vec<String> {
    use std::os::unix::fs::MetadataExt;
    let mut found = Vec::new();
    let mut folders = vec![folder.to_path_buf()];
    while let Some(here) = folders.pop() {
        for entry in std::fs::read_dir(&here).unwrap().flatten() {
            let about = std::fs::symlink_metadata(entry.path()).unwrap();
            let rel = entry
                .path()
                .strip_prefix(folder)
                .unwrap()
                .display()
                .to_string();
            let time = format!("{}.{:09}", about.mtime(), about.mtime_nsec());
            match about.is_dir() {
                true => {
                    folders.push(entry.path());
                    found.push(format!("{rel}/ {time}"));
                }
                false => found.push(format!("{rel} {} {time}", about.size())),
            }
        }
    }
    found.sort();
    found
}

const SHARED_INDEX: &str = "sharedindex.";

fn without_the_time_git_gives_a_shared_index(listing: Vec<String>) -> Vec<String> {
    listing
        .into_iter()
        .map(|entry| match entry.starts_with(SHARED_INDEX) {
            true => entry.rsplit_once(' ').unwrap().0.to_string(),
            false => entry,
        })
        .collect()
}

impl Reader {
    fn every_read_through_a_copy(&self, blamed: &str) {
        self.status();
        git::diff_head(&self.info, &self.scratch).unwrap();
        let blame = git::blame::blame(&self.info, &self.scratch, blamed, None).unwrap();
        assert!(
            matches!(blame, git::blame::BlameRead::Lines(_)),
            "{blamed}: {blame:?}"
        );
        let store = Store::new(self._state.path());
        let checkouts = git::worktree::read(&self.looking(), &|info| store.shadow(info).dir);
        assert!(!checkouts.unwrap().is_empty());
    }

    fn looking(&self) -> git::Looking {
        git::Looking::at(&self.info, &self.scratch)
    }

    fn objects_kept_aside(&self) -> Vec<String> {
        let folder = self
            .scratch
            .join("index-copies")
            .join(format!("objects.{}", std::process::id()));
        files_under(&folder)
            .into_iter()
            .map(|(rel, ..)| rel)
            .collect()
    }
}

fn reads_keep_the_git_folder_as_it_was(repo: &Path, blamed: &str) -> Reader {
    let git_folder = repo.join(".git");
    let before = without_the_time_git_gives_a_shared_index(as_it_stands(&git_folder));
    let reader = Reader::of(repo);
    for _ in 0..2 {
        reader.every_read_through_a_copy(blamed);
        let after = without_the_time_git_gives_a_shared_index(as_it_stands(&git_folder));
        let gone: Vec<&String> = before.iter().filter(|e| !after.contains(e)).collect();
        let new: Vec<&String> = after.iter().filter(|e| !before.contains(e)).collect();
        assert!(
            gone.is_empty() && new.is_empty(),
            "the reads changed the git folder\nbefore: {gone:#?}\nafter: {new:#?}"
        );
    }
    reader
}

fn with_a_sparse_index(repo: &Path, cone: &str) -> bool {
    commits_as_test(repo);
    let made = git_output(
        repo,
        &["sparse-checkout", "init", "--cone", "--sparse-index"],
    );
    if !made.status.success() {
        eprintln!(
            "skipped: this git cannot make a sparse index: {}",
            String::from_utf8_lossy(&made.stderr).trim()
        );
        return false;
    }
    git(repo, &["sparse-checkout", "set", cone]);
    let listed = git_output(repo, &["ls-files", "--sparse"]);
    let sparse = String::from_utf8_lossy(&listed.stdout)
        .lines()
        .any(|path| path.ends_with('/'));
    if !sparse {
        eprintln!("skipped: this git did not make the index sparse");
    }
    sparse
}

fn a_tree_to_make_sparse() -> TempDir {
    let repo = repo_with(&[
        ("in/a.txt", "line one\nline two\n"),
        ("in/deeper/b.txt", "b\n"),
        ("out/c.txt", "c\n"),
        ("out/deeper/d.txt", "d\n"),
        ("top.txt", "t\n"),
    ]);
    write(repo.path(), "in/a.txt", "line one\nline two\nline three\n");
    git(repo.path(), &["commit", "-q", "-am", "second"]);
    repo
}

#[test]
fn reads_through_a_copy_keep_an_ordinary_git_folder_as_it_was() {
    let repo = copied_with_one_change();
    let p = repo.path();
    write(p, "a.txt", "a staged\n");
    git(p, &["add", "a.txt"]);
    index_times_out_of_date(p);
    let reader = reads_keep_the_git_folder_as_it_was(p, "b.txt");
    assert_eq!(
        status_lines(&reader.reads_as_git_does()),
        ["staged M a.txt", "unstaged M c.txt", "untracked new.txt"]
    );
    assert_eq!(reader.objects_kept_aside(), none());
}

#[test]
fn reads_through_a_copy_keep_the_git_folder_of_a_split_index_as_it_was() {
    let repo = copied_with_one_change();
    let p = repo.path();
    git(p, &["update-index", "--split-index"]);
    write(p, "a.txt", "a staged\n");
    git(p, &["add", "a.txt"]);
    index_times_out_of_date(p);
    let reader = reads_keep_the_git_folder_as_it_was(p, "b.txt");
    assert_eq!(
        status_lines(&reader.reads_as_git_does()),
        ["staged M a.txt", "unstaged M c.txt", "untracked new.txt"]
    );
    assert_eq!(reader.kept_copies(), none());
}

#[test]
fn reads_through_a_copy_keep_the_git_folder_of_a_sparse_index_as_it_was() {
    let repo = a_tree_to_make_sparse();
    let p = repo.path();
    if !with_a_sparse_index(p, "in") {
        return;
    }
    index_times_out_of_date(p);
    let reader = reads_keep_the_git_folder_as_it_was(p, "in/a.txt");
    assert_eq!(status_lines(&reader.reads_as_git_does()), none());
    assert_eq!(reader.kept_copies().len(), 1, "{:?}", reader.copies());

    write(p, "in/a.txt", "line one\nline two\nline three\nline four\n");
    git(p, &["add", "in/a.txt"]);
    write(p, "in/deeper/b.txt", "b changed\n");
    write(p, "in/new.txt", "new\n");
    index_times_out_of_date(p);
    let reader = reads_keep_the_git_folder_as_it_was(p, "in/a.txt");
    assert_eq!(
        status_lines(&reader.reads_as_git_does()),
        [
            "staged M in/a.txt",
            "unstaged M in/deeper/b.txt",
            "untracked in/new.txt"
        ]
    );
    assert_eq!(reader.kept_copies().len(), 1, "{:?}", reader.copies());
}

#[test]
fn reads_through_a_copy_keep_the_git_folder_as_it_was_with_a_change_staged_outside_the_cone() {
    let repo = a_tree_to_make_sparse();
    let p = repo.path();
    if !with_a_sparse_index(p, "in") {
        return;
    }
    let blob = git_command(p, &["hash-object", "-w", "--stdin"])
        .stdin(std::process::Stdio::piped())
        .stdout(std::process::Stdio::piped())
        .spawn()
        .and_then(|mut hashing| {
            use std::io::Write;
            hashing
                .stdin
                .take()
                .unwrap()
                .write_all(b"d staged outside the cone\n")?;
            hashing.wait_with_output()
        })
        .unwrap();
    let blob = String::from_utf8_lossy(&blob.stdout).trim().to_string();
    let staged = format!("100644,{blob},out/deeper/d.txt");
    git(p, &["update-index", "--cacheinfo", &staged]);
    git(p, &["update-index", "--skip-worktree", "out/deeper/d.txt"]);
    index_times_out_of_date(p);
    let reader = reads_keep_the_git_folder_as_it_was(p, "in/a.txt");
    assert_eq!(
        status_lines(&reader.reads_as_git_does()),
        ["staged M out/deeper/d.txt"]
    );
}

#[test]
fn a_file_present_outside_the_cone_adds_nothing_to_the_git_folder_and_reads_as_git_does() {
    let repo = a_tree_to_make_sparse();
    let p = repo.path();
    if !with_a_sparse_index(p, "in") {
        return;
    }
    write(p, "in/a.txt", "line one\nline two\nline three\nline four\n");
    git(p, &["add", "in/a.txt"]);
    write(p, "out/deeper/d.txt", "d present outside the cone\n");
    index_times_out_of_date(p);
    let git_folder = names_and_bytes(&p.join(".git"));
    let reader = Reader::of(p);
    for _ in 0..2 {
        reader.every_read_through_a_copy("in/a.txt");
        assert_eq!(names_and_bytes(&p.join(".git")), git_folder);
    }
    assert_eq!(
        status_lines(&reader.reads_as_git_does()),
        ["staged M in/a.txt", "unstaged M out/deeper/d.txt"]
    );
}

#[test]
fn an_index_no_longer_split_keeps_its_copy_beside_a_shared_index_left_behind() {
    let repo = copied_with_one_change();
    let p = repo.path();
    git(p, &["update-index", "--split-index"]);
    git(p, &["update-index", "--no-split-index"]);
    let left_behind = std::fs::read_dir(p.join(".git"))
        .unwrap()
        .flatten()
        .any(|entry| {
            entry
                .file_name()
                .to_string_lossy()
                .starts_with(SHARED_INDEX)
        });
    if !left_behind {
        write(
            p,
            &format!(".git/{SHARED_INDEX}{}", "0".repeat(40)),
            "left\n",
        );
    }
    index_times_out_of_date(p);
    let git_folder = names_and_bytes(&p.join(".git"));
    let reader = Reader::of(p);
    let mut kept = Vec::new();
    for _ in 0..3 {
        assert_eq!(
            status_lines(&reader.reads_as_git_does()),
            ["unstaged M c.txt", "untracked new.txt"]
        );
        kept.push(reader.kept_copies());
    }
    assert_eq!(kept[0].len(), 1, "{:?}", reader.copies());
    assert!(kept.iter().all(|copies| *copies == kept[0]), "{kept:?}");
    assert_eq!(names_and_bytes(&p.join(".git")), git_folder);
}

#[test]
fn a_clone_that_borrows_objects_and_a_shallow_clone_read_as_git_does() {
    let source = repo_with(&[("a.txt", "a\n"), ("b.txt", "b\n")]);
    commit_file(source.path(), "a.txt", "a twice\n", "second");
    let parent = TempDir::new("borrowing");
    let borrowing = parent.path().join("borrowing");
    let shallow = parent.path().join("shallow");
    let from = source.path().display().to_string();
    let url = format!("file://{from}");
    git(
        parent.path(),
        &[
            "clone",
            "-q",
            "--shared",
            &from,
            &borrowing.display().to_string(),
        ],
    );
    git(
        parent.path(),
        &[
            "clone",
            "-q",
            "--depth",
            "1",
            &url,
            &shallow.display().to_string(),
        ],
    );
    assert!(borrowing.join(".git/objects/info/alternates").is_file());
    assert!(shallow.join(".git/shallow").is_file());
    for clone in [&borrowing, &shallow] {
        write(clone, "a.txt", "a changed\n");
        write(clone, "b.txt", "b staged\n");
        git(clone, &["add", "b.txt"]);
        index_times_out_of_date(clone);
        let reader = reads_keep_the_git_folder_as_it_was(clone, "a.txt");
        assert_eq!(
            status_lines(&reader.reads_as_git_does()),
            ["staged M b.txt", "unstaged M a.txt"],
            "{}",
            clone.display()
        );
    }
}

#[test]
fn a_repository_whose_path_holds_a_colon_reads_as_git_does() {
    let holder = TempDir::new("colon");
    let p = holder.path().join("one:two");
    std::fs::create_dir_all(&p).unwrap();
    git(&p, &["init", "-q"]);
    for (rel, text) in [("a.txt", "a\n"), ("b.txt", "b\n"), (".gitmodules", "")] {
        write(&p, rel, text);
    }
    git(&p, &["add", "-A"]);
    git(&p, &["commit", "-q", "-m", "initial"]);
    write(&p, "a.txt", "a changed\n");
    git(&p, &["add", "a.txt"]);
    write(&p, "b.txt", "b changed\n");
    index_times_out_of_date(&p);
    let reader = reads_keep_the_git_folder_as_it_was(&p, "b.txt");
    assert_eq!(
        status_lines(&reader.reads_as_git_does()),
        ["staged M a.txt", "unstaged M b.txt"]
    );
}

#[test]
fn a_name_with_spaces_at_its_ends_is_renamed_only_when_git_says_so() {
    use std::os::unix::fs::PermissionsExt;
    let changed = [
        "end ",
        " start",
        "x b/y",
        "x b/y ",
        "tab\there ",
        "q\"uote ",
    ];
    let mut files: Vec<(&str, &str)> = changed.iter().map(|name| (*name, "a\n")).collect();
    files.extend([("mode ", "m\n"), ("old ", "one\ntwo\nthree\nfour\n")]);
    let repo = repo_with(&files);
    let p = repo.path();
    for name in changed {
        write(p, name, "a\nb\n");
    }
    let mode = p.join("mode ");
    std::fs::set_permissions(&mode, std::fs::Permissions::from_mode(0o755)).unwrap();
    git(p, &["mv", "old ", "new "]);
    let status = status_of(p);
    let named = |f: &FileDiff| (f.path.clone(), f.status.letter(), f.old_path.clone());
    let mut unstaged: Vec<(String, char, Option<String>)> =
        status.unstaged.iter().map(named).collect();
    unstaged.sort();
    let mut expected: Vec<(String, char, Option<String>)> = changed
        .iter()
        .chain(&["mode "])
        .map(|name| (name.to_string(), FileStatus::Modified.letter(), None))
        .collect();
    expected.sort();
    assert_eq!(unstaged, expected);
    let mode_change = status.unstaged.iter().find(|f| f.path == "mode ").unwrap();
    assert_eq!(mode_change.mode_change(), Some((0o100644, 0o100755)));
    let staged: Vec<(String, char, Option<String>)> = status.staged.iter().map(named).collect();
    assert_eq!(
        staged,
        [(
            "new ".to_string(),
            FileStatus::Renamed.letter(),
            Some("old ".to_string())
        )]
    );
}

fn paths_of(mut listed: Vec<git::Listed>) -> Vec<String> {
    listed.sort_by(|a, b| a.path().cmp(b.path()));
    listed.dedup_by(|a, b| a.path() == b.path());
    listed.iter().map(|one| one.path().to_string()).collect()
}

fn listed_by_plain_git(repo: &Path) -> Vec<String> {
    let staged = git_output(repo, &["ls-files", "-z", "--stage", "--cached", "--sparse"]);
    let untracked = git_output(repo, &["ls-files", "-z", "--others", "--exclude-standard"]);
    let mut listed = git::parse_staged(&staged.stdout);
    listed.extend(git::parse_untracked(&untracked.stdout));
    paths_of(listed)
}

#[test]
fn listing_the_files_beside_a_file_present_outside_the_cone_adds_nothing_to_the_git_folder() {
    let repo = a_tree_to_make_sparse();
    let p = repo.path();
    if !with_a_sparse_index(p, "in") {
        return;
    }
    write(p, "in/a.txt", "line one\nline two\nline three\nline four\n");
    git(p, &["add", "in/a.txt"]);
    write(p, "out/deeper/d.txt", "d present outside the cone\n");
    write(p, "in/new.txt", "new\n");
    let git_folder = names_and_bytes(&p.join(".git"));
    let reader = Reader::of(p);
    let mut listings = Vec::new();
    for _ in 0..2 {
        listings.push(paths_of(git::list_files(&reader.looking()).unwrap()));
        assert_eq!(names_and_bytes(&p.join(".git")), git_folder);
    }
    assert!(listings
        .iter()
        .all(|listed| *listed == listed_by_plain_git(p)));
    assert!(listings[0].contains(&"in/new.txt".to_string()));
}

fn hooks_that_leave_a_mark(repo: &Path, mark: &Path) {
    commits_as_test(repo);
    for name in [
        "post-index-change",
        "reference-transaction",
        "post-checkout",
        "post-commit",
        "pre-auto-gc",
    ] {
        let script = format!("#!/bin/sh\necho {name} >> '{}'\n", mark.display());
        hook(repo, name, &script);
    }
}

impl Reader {
    fn every_read_of_the_files_and_the_history(&self) {
        let looking = self.looking();
        let listed = paths_of(git::list_files(&looking).unwrap());
        assert!(!listed.is_empty());
        git::ignored(&looking, &listed).unwrap();
        let commits = git::graph::log(&looking, 100).unwrap();
        git::show_commit(&looking, &commits[0].sha).unwrap();
        git::graph::file_log(&looking, "a.txt", 100).unwrap();
        git::branch::list(&looking).unwrap();
        git::worktrees(&looking).unwrap();
    }
}

#[test]
fn no_read_runs_a_hook_of_the_repository_and_each_reads_as_git_does() {
    let repo = copied_with_one_change();
    let p = repo.path();
    let marks = TempDir::new("hook-marks");
    let mark = marks.path().join("ran");
    write(p, "a.txt", "a staged\n");
    git(p, &["add", "a.txt"]);
    index_times_out_of_date(p);
    hooks_that_leave_a_mark(p, &mark);
    let reader = Reader::of(p);
    for _ in 0..2 {
        reader.every_read_through_a_copy("b.txt");
        reader.every_read_of_the_files_and_the_history();
        assert_eq!(std::fs::read_to_string(&mark).ok(), None);
    }
    assert_eq!(
        status_lines(&reader.reads_as_git_does()),
        ["staged M a.txt", "unstaged M c.txt", "untracked new.txt"]
    );
    assert_eq!(std::fs::read_to_string(&mark).ok(), None);
    git(p, &["status", "--porcelain"]);
    let ran = std::fs::read_to_string(&mark).unwrap_or_default();
    assert!(ran.contains("post-index-change"), "{ran:?}");
}

#[test]
fn no_read_runs_a_hook_set_in_config() {
    let repo = copied_with_one_change();
    let p = repo.path();
    let marks = TempDir::new("config-hook-marks");
    let mark = marks.path().join("ran");
    let leaves_a_mark = format!("echo ran >> '{}'", mark.display());
    index_times_out_of_date(p);
    for event in ["post-index-change", "reference-transaction"] {
        let named = format!("hook.marks-{event}");
        git(p, &["config", &format!("{named}.event"), event]);
        git(p, &["config", &format!("{named}.command"), &leaves_a_mark]);
    }
    let reader = Reader::of(p);
    for _ in 0..2 {
        reader.every_read_through_a_copy("b.txt");
        reader.every_read_of_the_files_and_the_history();
        assert_eq!(std::fs::read_to_string(&mark).ok(), None);
    }
    git(p, &["status", "--porcelain"]);
    let git_ran_it = std::fs::read_to_string(&mark).is_ok();
    if git_version() < (2, 55) {
        eprintln!("this git is older than 2.55 and runs no hook set in config");
        return;
    }
    assert!(git_ran_it, "plain git status runs the hook set in config");
}

fn git_version() -> (u32, u32) {
    let said = git(Path::new("/"), &["--version"]);
    let mut numbers = said
        .split_whitespace()
        .nth(2)
        .unwrap_or_default()
        .split('.')
        .map(|part| part.parse::<u32>().unwrap_or(0));
    (numbers.next().unwrap_or(0), numbers.next().unwrap_or(0))
}

struct Partial {
    _source: TempDir,
    parent: TempDir,
    clone: std::path::PathBuf,
}

impl Partial {
    fn contacted(&self) -> Option<String> {
        std::fs::read_to_string(self.parent.path().join("contacted")).ok()
    }
}

fn a_partial_clone_of_four_commits() -> Partial {
    let source = repo_with(&[("a.txt", "one\n")]);
    for (text, subject) in [
        ("one\ntwo\n", "two"),
        ("one\ntwo\nthree\n", "three"),
        ("one\ntwo\nthree\nfour\n", "four"),
    ] {
        commit_file(source.path(), "a.txt", text, subject);
    }
    git(source.path(), &["config", "uploadpack.allowFilter", "true"]);
    let parent = TempDir::new("partial");
    let clone = parent.path().join("clone");
    let url = format!("file://{}", source.path().display());
    let into = clone.display().to_string();
    git(
        parent.path(),
        &["clone", "-q", "--filter=blob:none", &url, &into],
    );
    let stand_in = parent.path().join("upload-pack");
    let contacted = parent.path().join("contacted");
    let script = format!(
        "#!/bin/sh\necho \"$@\" >> '{}'\nexec git upload-pack \"$@\"\n",
        contacted.display()
    );
    executable(&stand_in, &script);
    let uploads = stand_in.display().to_string();
    git(&clone, &["config", "remote.origin.uploadpack", &uploads]);
    Partial {
        _source: source,
        parent,
        clone,
    }
}

#[test]
fn a_partial_clone_is_read_without_fetching_and_says_what_it_could_not_read() {
    if git_version() < (2, 44) {
        eprintln!("skipped: a git before 2.44 fetches what a partial clone left on its remote");
        return;
    }
    let partial = a_partial_clone_of_four_commits();
    let clone = &partial.clone;
    assert!(clone.join(".git/objects/pack").is_dir());
    write(clone, "a.txt", "one\ntwo\nthree\nfour\nfive\n");
    let packs = names_and_bytes(&clone.join(".git/objects/pack"));
    let reader = Reader::of(clone);
    let looking = reader.looking();
    let first = git(clone, &["rev-list", "--max-parents=0", "HEAD"]);
    let first = first.trim();
    for _ in 0..2 {
        let status = reader.status();
        assert_eq!(status_lines(&status), ["unstaged M a.txt"]);
        let said = git::show_commit(&looking, first).unwrap_err();
        assert_eq!(said.0.lines().next(), Some(git::NOT_FETCHED), "{said}");
        let paths = ["a.txt".to_string()];
        let said = git::show_commit_paths(&looking, first, &paths).unwrap_err();
        assert_eq!(said.0.lines().next(), Some(git::NOT_FETCHED), "{said}");
        let blamed = git::blame::blame(&reader.info, &reader.scratch, "a.txt", None);
        let said = blamed.unwrap_err();
        assert_eq!(said.0.lines().next(), Some(git::NOT_FETCHED), "{said}");
        let log = git::graph::file_log(&looking, "a.txt", 100).unwrap();
        assert_eq!(log.len(), 4);
        assert_eq!(partial.contacted(), None);
        assert_eq!(names_and_bytes(&clone.join(".git/objects/pack")), packs);
    }
    assert_eq!(
        status_lines(&reader.reads_as_git_does()),
        ["unstaged M a.txt"]
    );
}

mod common;

use std::path::Path;

use codemap::git::write::{self, takes_hunks};
use codemap::git::{self, FileDiff, FileStatus, Status};
use codemap::store::Store;
use common::*;

fn status_of(repo: &Path) -> Status {
    let state = TempDir::new("write-state");
    let info = git::discover(repo).unwrap();
    let scratch = Store::new(state.path()).shadow(&info).dir;
    git::status(&info, &scratch).unwrap()
}

fn named<'a>(files: &'a [FileDiff], path: &str) -> &'a FileDiff {
    files
        .iter()
        .find(|f| f.path == path)
        .unwrap_or_else(|| panic!("{path} is not in {:?}", shown(files)))
}

fn staged(repo: &Path, path: &str) -> FileDiff {
    named(&status_of(repo).staged, path).clone()
}

fn unstaged(repo: &Path, path: &str) -> FileDiff {
    named(&status_of(repo).unstaged, path).clone()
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

fn none() -> Vec<String> {
    Vec::new()
}

fn porcelain(repo: &Path) -> Vec<String> {
    fingerprint(repo).1.lines().map(str::to_string).collect()
}

fn in_index(repo: &Path, path: &str) -> Vec<u8> {
    let out = git_output(repo, &["cat-file", "blob", &format!(":{path}")]);
    assert!(out.status.success(), "{path} is not in the index");
    out.stdout
}

fn on_disk(repo: &Path, path: &str) -> Vec<u8> {
    std::fs::read(repo.join(path)).unwrap()
}

fn text(bytes: Vec<u8>) -> String {
    String::from_utf8(bytes).unwrap()
}

fn numbered(count: usize) -> Vec<String> {
    (1..=count).map(|n| format!("line {n}")).collect()
}

fn joined(lines: &[String]) -> String {
    lines.iter().map(|l| format!("{l}\n")).collect()
}

fn with_changed(lines: &[String], changed: &[usize]) -> String {
    let mut lines = lines.to_vec();
    for n in changed {
        lines[n - 1] = format!("line {n} changed");
    }
    joined(&lines)
}

fn three_hunks() -> (TempDir, Vec<String>) {
    let lines = numbered(30);
    let repo = repo_with(&[("f.txt", &joined(&lines))]);
    write(repo.path(), "f.txt", &with_changed(&lines, &[1, 15, 30]));
    (repo, lines)
}

fn stanzas(changed: Option<usize>) -> String {
    (1..=5)
        .map(|n| {
            let three = if changed == Some(n) { "THREE" } else { "three" };
            format!("begin\n  one\n  two\n  {three}\n  four\n  five\n  six\nend\n")
        })
        .collect()
}

const EIGHT_NEW: &str = "n1\nn2\nn3\nn4\nn5\nn6\nn7\nn8\n";

#[test]
fn staging_a_file_takes_a_modification_a_new_file_and_a_deletion() {
    let repo = repo_with(&[("a.py", "x = 1\n"), ("gone.py", "y = 1\n")]);
    let p = repo.path();
    write(p, "a.py", "x = 2\n");
    write(p, "pkg/new.py", "z = 3\n");
    std::fs::remove_file(p.join("gone.py")).unwrap();
    for path in ["a.py", "gone.py", "pkg/new.py"] {
        write::stage_file(&looking(p), &unstaged(p, path)).unwrap();
    }
    assert_eq!(porcelain(p), ["M  a.py", "D  gone.py", "A  pkg/new.py"]);
    assert_eq!(text(on_disk(p, "a.py")), "x = 2\n", "the file is untouched");
}

#[test]
fn staging_one_file_leaves_the_others_alone() {
    let repo = repo_with(&[("a.py", "x = 1\n"), ("b.py", "y = 1\n")]);
    let p = repo.path();
    write(p, "a.py", "x = 2\n");
    write(p, "b.py", "y = 2\n");
    write(p, "c.py", "z = 2\n");
    write::stage_file(&looking(p), &unstaged(p, "b.py")).unwrap();
    assert_eq!(porcelain(p), [" M a.py", "M  b.py", "?? c.py"]);
}

#[test]
fn a_name_that_reads_as_a_pattern_is_taken_as_that_one_file() {
    let repo = repo_with(&[("a[1].txt", "one\n"), ("a1.txt", "one\n")]);
    let p = repo.path();
    write(p, "a[1].txt", "two\n");
    write(p, "a1.txt", "two\n");
    write::stage_file(&looking(p), &unstaged(p, "a[1].txt")).unwrap();
    assert_eq!(porcelain(p), [" M a1.txt", "M  a[1].txt"]);
    write::unstage_file(&looking(p), &staged(p, "a[1].txt")).unwrap();
    assert_eq!(porcelain(p), [" M a1.txt", " M a[1].txt"]);
    write::discard_file(&looking(p), &unstaged(p, "a[1].txt")).unwrap();
    assert_eq!(porcelain(p), [" M a1.txt"]);
    assert_eq!(text(on_disk(p, "a1.txt")), "two\n");
}

#[test]
fn staging_a_file_that_is_gone_from_git_and_disk_is_an_error() {
    let repo = repo_with(&[("a.py", "x = 1\n")]);
    let p = repo.path();
    write(p, "loose.py", "y = 1\n");
    let loose = unstaged(p, "loose.py");
    std::fs::remove_file(p.join("loose.py")).unwrap();
    let before = fingerprint(p);
    let err = write::stage_file(&looking(p), &loose).unwrap_err();
    assert!(err.0.contains("loose.py"), "{err}");
    assert_eq!(before, fingerprint(p));
}

#[test]
fn unstaging_a_file_puts_the_index_back_to_head() {
    let repo = repo_with(&[
        ("a.py", "x = 1\n"),
        ("gone.py", "y = 1\n"),
        ("old_name.py", "def keep():\n    return 1\n"),
    ]);
    let p = repo.path();
    write(p, "a.py", "x = 2\n");
    write(p, "new.py", "z = 3\n");
    git(p, &["add", "a.py", "new.py"]);
    git(p, &["rm", "-q", "gone.py"]);
    git(p, &["mv", "old_name.py", "new_name.py"]);
    assert_eq!(
        porcelain(p),
        [
            "M  a.py",
            "D  gone.py",
            "A  new.py",
            "R  old_name.py -> new_name.py"
        ]
    );
    write::unstage_file(&looking(p), &staged(p, "a.py")).unwrap();
    assert_eq!(text(on_disk(p, "a.py")), "x = 2\n", "the edit is kept");
    write::unstage_file(&looking(p), &staged(p, "new.py")).unwrap();
    write::unstage_file(&looking(p), &staged(p, "gone.py")).unwrap();
    let renamed = staged(p, "new_name.py");
    assert_eq!(renamed.status, FileStatus::Renamed);
    write::unstage_file(&looking(p), &renamed).unwrap();
    assert_eq!(
        porcelain(p),
        [
            " M a.py",
            " D gone.py",
            " D old_name.py",
            "?? new.py",
            "?? new_name.py"
        ]
    );
    assert_eq!(shown(&status_of(p).staged), none());
}

#[test]
fn unstaging_before_the_first_commit_takes_the_file_out_of_the_index() {
    let t = TempDir::new("write-unborn");
    let p = t.path();
    git(p, &["init", "-q"]);
    write(p, "first.py", "x = 1\n");
    write(p, "second.py", "y = 1\n");
    git(p, &["add", "-A"]);
    write::unstage_file(&looking(p), &staged(p, "first.py")).unwrap();
    assert_eq!(porcelain(p), ["A  second.py", "?? first.py"]);
    assert_eq!(text(on_disk(p, "first.py")), "x = 1\n");
}

#[test]
fn unstaging_before_the_first_commit_keeps_content_that_is_nowhere_else() {
    let t = TempDir::new("write-unborn-edited");
    let p = t.path();
    git(p, &["init", "-q"]);
    write(p, "first.py", "x = 1\n");
    git(p, &["add", "-A"]);
    write(p, "first.py", "x = 2\n");
    let err = write::unstage_file(&looking(p), &staged(p, "first.py")).unwrap_err();
    assert!(err.0.contains("staged content different"), "{err}");
    assert_eq!(porcelain(p), ["AM first.py"]);
    assert_eq!(text(in_index(p, "first.py")), "x = 1\n");
}

#[test]
fn staging_the_middle_hunk_stages_exactly_that_hunk() {
    let (repo, lines) = three_hunks();
    let p = repo.path();
    let file = unstaged(p, "f.txt");
    assert_eq!(file.hunks.len(), 3);
    write::stage_hunk(&looking(p), &file, 1).unwrap();
    assert_eq!(text(in_index(p, "f.txt")), with_changed(&lines, &[15]));
    assert_eq!(
        text(on_disk(p, "f.txt")),
        with_changed(&lines, &[1, 15, 30])
    );
    let status = status_of(p);
    let (staged, left) = (
        named(&status.staged, "f.txt"),
        named(&status.unstaged, "f.txt"),
    );
    assert_eq!(staged.hunks, [file.hunks[1].clone()]);
    assert_eq!(left.hunks, [file.hunks[0].clone(), file.hunks[2].clone()]);
}

#[test]
fn the_hunks_at_the_start_and_the_end_of_a_file_stage_on_their_own() {
    let (repo, lines) = three_hunks();
    let p = repo.path();
    write::stage_hunk(&looking(p), &unstaged(p, "f.txt"), 0).unwrap();
    assert_eq!(text(in_index(p, "f.txt")), with_changed(&lines, &[1]));
    let left = unstaged(p, "f.txt");
    assert_eq!(left.hunks.len(), 2);
    write::stage_hunk(&looking(p), &left, 1).unwrap();
    assert_eq!(text(in_index(p, "f.txt")), with_changed(&lines, &[1, 30]));
    write::stage_hunk(&looking(p), &unstaged(p, "f.txt"), 0).unwrap();
    assert_eq!(in_index(p, "f.txt"), on_disk(p, "f.txt"));
    assert_eq!(porcelain(p), ["M  f.txt"]);
}

#[test]
fn neighbouring_hunks_stage_one_at_a_time() {
    let lines = numbered(20);
    let repo = repo_with(&[("f.txt", &joined(&lines))]);
    let p = repo.path();
    write(p, "f.txt", &with_changed(&lines, &[5, 13]));
    let file = unstaged(p, "f.txt");
    assert_eq!(
        (
            file.hunks.len(),
            file.hunks[0].new_end(),
            file.hunks[1].new_start
        ),
        (2, 8, 10),
        "one unchanged line keeps the two hunks apart"
    );
    write::stage_hunk(&looking(p), &file, 1).unwrap();
    assert_eq!(text(in_index(p, "f.txt")), with_changed(&lines, &[13]));
    write::stage_hunk(&looking(p), &unstaged(p, "f.txt"), 0).unwrap();
    assert_eq!(text(in_index(p, "f.txt")), with_changed(&lines, &[5, 13]));
}

#[test]
fn a_hunk_that_grows_the_file_shifts_the_ones_below_it() {
    let lines = numbered(30);
    let repo = repo_with(&[("f.txt", &joined(&lines))]);
    let p = repo.path();
    let mut grown = lines.clone();
    grown[29] = "line 30 changed".into();
    grown.splice(2..2, ["new a".to_string(), "new b".into(), "new c".into()]);
    grown.remove(17);
    write(p, "f.txt", &joined(&grown));
    let file = unstaged(p, "f.txt");
    assert_eq!(file.hunks.len(), 3);
    write::stage_hunk(&looking(p), &file, 2).unwrap();
    assert_eq!(text(in_index(p, "f.txt")), with_changed(&lines, &[30]));
    write::stage_hunk(&looking(p), &unstaged(p, "f.txt"), 1).unwrap();
    let mut expected = lines.clone();
    expected[29] = "line 30 changed".into();
    expected.remove(14);
    assert_eq!(text(in_index(p, "f.txt")), joined(&expected));
    write::stage_hunk(&looking(p), &unstaged(p, "f.txt"), 0).unwrap();
    assert_eq!(in_index(p, "f.txt"), on_disk(p, "f.txt"));
}

#[test]
fn a_hunk_lands_on_its_own_lines_when_the_same_lines_repeat() {
    let repo = repo_with(&[("f.txt", &stanzas(None))]);
    let p = repo.path();
    let edited = format!("{EIGHT_NEW}{}", stanzas(Some(3)));
    write(p, "f.txt", &edited);
    let file = unstaged(p, "f.txt");
    assert_eq!(file.hunks.len(), 2);
    assert_eq!((file.hunks[1].old_start, file.hunks[1].new_start), (17, 25));

    write::stage_hunk(&looking(p), &file, 1).unwrap();
    assert_eq!(text(in_index(p, "f.txt")), stanzas(Some(3)));

    git(p, &["add", "f.txt"]);
    write::unstage_hunk(&looking(p), &staged(p, "f.txt"), 1).unwrap();
    assert_eq!(
        text(in_index(p, "f.txt")),
        format!("{EIGHT_NEW}{}", stanzas(None))
    );
    assert_eq!(
        text(on_disk(p, "f.txt")),
        edited,
        "unstaging keeps the file"
    );

    git(p, &["reset", "-q"]);
    write::discard_hunk(&looking(p), &unstaged(p, "f.txt"), 1).unwrap();
    assert_eq!(
        text(on_disk(p, "f.txt")),
        format!("{EIGHT_NEW}{}", stanzas(None))
    );
    assert_eq!(text(in_index(p, "f.txt")), stanzas(None));
}

#[test]
fn a_file_without_a_final_newline_stages_byte_for_byte() {
    for (before, after) in [
        ("one\ntwo\nlast", "one\ntwo\nlast changed"),
        ("one\ntwo\nlast\n", "one\ntwo\nlast"),
        ("one\ntwo\nlast", "one\ntwo\nlast\n"),
        ("one\ntwo\nlast", "one\nTWO\nlast"),
        ("one\ntwo\nlast", "one\ntwo\nlast\nmore"),
    ] {
        let repo = repo_with(&[("f.txt", before)]);
        let p = repo.path();
        write(p, "f.txt", after);
        write::stage_hunk(&looking(p), &unstaged(p, "f.txt"), 0).unwrap();
        assert_eq!(text(in_index(p, "f.txt")), after, "{before:?} to {after:?}");
        write::unstage_hunk(&looking(p), &staged(p, "f.txt"), 0).unwrap();
        assert_eq!(
            text(in_index(p, "f.txt")),
            before,
            "{after:?} to {before:?}"
        );
        write::discard_hunk(&looking(p), &unstaged(p, "f.txt"), 0).unwrap();
        assert_eq!(text(on_disk(p, "f.txt")), before, "{after:?} discarded");
    }
}

#[test]
fn a_file_that_was_empty_or_becomes_empty_stages_as_a_hunk() {
    for (before, after) in [("", "one\ntwo\n"), ("one\ntwo\n", ""), ("", "no newline")] {
        let repo = repo_with(&[("f.txt", before)]);
        let p = repo.path();
        write(p, "f.txt", after);
        let file = unstaged(p, "f.txt");
        assert_eq!((file.status, file.hunks.len()), (FileStatus::Modified, 1));
        write::stage_hunk(&looking(p), &file, 0).unwrap();
        assert_eq!(text(in_index(p, "f.txt")), after, "{before:?} to {after:?}");
        write::unstage_hunk(&looking(p), &staged(p, "f.txt"), 0).unwrap();
        assert_eq!(
            text(in_index(p, "f.txt")),
            before,
            "{after:?} to {before:?}"
        );
        write::discard_hunk(&looking(p), &unstaged(p, "f.txt"), 0).unwrap();
        assert_eq!(text(on_disk(p, "f.txt")), before, "{after:?} discarded");
    }
}

#[test]
fn a_hunk_stages_without_the_change_to_the_files_mode() {
    use std::os::unix::fs::PermissionsExt;
    let repo = repo_with(&[("run.sh", "echo one\n")]);
    let p = repo.path();
    write(p, "run.sh", "echo two\n");
    std::fs::set_permissions(p.join("run.sh"), std::fs::Permissions::from_mode(0o755)).unwrap();
    write::stage_hunk(&looking(p), &unstaged(p, "run.sh"), 0).unwrap();
    assert_eq!(text(in_index(p, "run.sh")), "echo two\n");
    let entry = git(p, &["ls-files", "--stage", "run.sh"]);
    assert!(
        entry.starts_with("100644 "),
        "the mode is not staged: {entry}"
    );
    let left = unstaged(p, "run.sh");
    assert!(left.hunks.is_empty() && !takes_hunks(&left));
    write::stage_file(&looking(p), &left).unwrap();
    let entry = git(p, &["ls-files", "--stage", "run.sh"]);
    assert!(entry.starts_with("100755 "), "{entry}");
}

#[test]
fn one_hunk_of_a_file_without_a_final_newline_leaves_the_end_alone() {
    let mut lines = numbered(20);
    let repo = repo_with(&[("f.txt", joined(&lines).trim_end())]);
    let p = repo.path();
    lines[1] = "line 2 changed".into();
    let first_only = joined(&lines);
    lines[19] = "line 20 changed".into();
    write(p, "f.txt", joined(&lines).trim_end());
    let file = unstaged(p, "f.txt");
    assert_eq!(file.hunks.len(), 2);
    write::stage_hunk(&looking(p), &file, 0).unwrap();
    assert_eq!(text(in_index(p, "f.txt")), first_only.trim_end());
    write::stage_hunk(&looking(p), &unstaged(p, "f.txt"), 0).unwrap();
    assert_eq!(in_index(p, "f.txt"), on_disk(p, "f.txt"));
}

#[test]
fn bytes_that_are_not_utf8_and_carriage_returns_stage_as_they_are() {
    let latin = b"caf\xe9 one\r\nplain two\r\nthree\r\n".to_vec();
    let edited = b"caf\xe9 one\r\nna\xefve two\r\nthree\r\n".to_vec();
    let repo = repo_with(&[("a.py", "x = 1\n")]);
    let p = repo.path();
    std::fs::write(p.join("latin.txt"), &latin).unwrap();
    git(p, &["add", "latin.txt"]);
    git(p, &["commit", "-q", "-m", "latin"]);
    std::fs::write(p.join("latin.txt"), &edited).unwrap();
    write::stage_hunk(&looking(p), &unstaged(p, "latin.txt"), 0).unwrap();
    assert_eq!(in_index(p, "latin.txt"), edited);
    write::unstage_hunk(&looking(p), &staged(p, "latin.txt"), 0).unwrap();
    assert_eq!(in_index(p, "latin.txt"), latin);
    write::discard_hunk(&looking(p), &unstaged(p, "latin.txt"), 0).unwrap();
    assert_eq!(on_disk(p, "latin.txt"), latin);
}

#[test]
fn a_hunk_of_a_file_with_an_awkward_name_stages() {
    let name = "my docs/na\u{ef}ve \"draft\".txt";
    let repo = repo_with(&[(name, "one\ntwo\n")]);
    let p = repo.path();
    write(p, name, "one\nTWO\n");
    let file = unstaged(p, name);
    write::stage_hunk(&looking(p), &file, 0).unwrap();
    assert_eq!(text(in_index(p, name)), "one\nTWO\n");
    write::unstage_file(&looking(p), &staged(p, name)).unwrap();
    write::discard_hunk(&looking(p), &unstaged(p, name), 0).unwrap();
    assert_eq!(text(on_disk(p, name)), "one\ntwo\n");
}

#[test]
fn unstaging_one_hunk_keeps_the_other_staged_and_the_file_as_it_is() {
    let (repo, lines) = three_hunks();
    let p = repo.path();
    git(p, &["add", "f.txt"]);
    let all = with_changed(&lines, &[1, 15, 30]);
    write::unstage_hunk(&looking(p), &staged(p, "f.txt"), 0).unwrap();
    assert_eq!(text(in_index(p, "f.txt")), with_changed(&lines, &[15, 30]));
    write::unstage_hunk(&looking(p), &staged(p, "f.txt"), 1).unwrap();
    assert_eq!(text(in_index(p, "f.txt")), with_changed(&lines, &[15]));
    assert_eq!(text(on_disk(p, "f.txt")), all);
    assert_eq!(porcelain(p), ["MM f.txt"]);
}

#[test]
fn a_hunk_stages_on_top_of_what_is_already_staged() {
    let lines = numbered(30);
    let repo = repo_with(&[("f.txt", &joined(&lines))]);
    let p = repo.path();
    write(p, "f.txt", &with_changed(&lines, &[15]));
    git(p, &["add", "f.txt"]);
    write(p, "f.txt", &with_changed(&lines, &[1, 15, 30]));
    let file = unstaged(p, "f.txt");
    assert_eq!(file.hunks.len(), 2);
    write::stage_hunk(&looking(p), &file, 1).unwrap();
    assert_eq!(text(in_index(p, "f.txt")), with_changed(&lines, &[15, 30]));
}

#[test]
fn a_hunk_that_changed_since_it_was_read_is_refused() {
    let (repo, lines) = three_hunks();
    let p = repo.path();
    let read = unstaged(p, "f.txt");
    let mut later = lines.clone();
    later[0] = "line 1 changed".into();
    later[14] = "line 15 changed again".into();
    later[29] = "line 30 changed".into();
    write(p, "f.txt", &joined(&later));
    let before = fingerprint(p);
    for hunk in [
        write::stage_hunk(&looking(p), &read, 1),
        write::discard_hunk(&looking(p), &read, 1),
    ] {
        let err = hunk.unwrap_err();
        assert_eq!(err.0, "f.txt changed since this diff was read");
    }
    assert_eq!(before, fingerprint(p));
    assert_eq!(text(on_disk(p, "f.txt")), joined(&later));
    write::stage_hunk(&looking(p), &read, 0).unwrap();
    assert_eq!(text(in_index(p, "f.txt")), with_changed(&lines, &[1]));
}

#[test]
fn a_hunk_whose_final_newline_went_missing_since_it_was_read_is_refused() {
    let repo = repo_with(&[("f.txt", "one\ntwo\nlast\n")]);
    let p = repo.path();
    write(p, "f.txt", "one\ntwo\nlast changed\n");
    let read = unstaged(p, "f.txt");
    write(p, "f.txt", "one\ntwo\nlast changed");
    let err = write::stage_hunk(&looking(p), &read, 0).unwrap_err();
    assert_eq!(err.0, "f.txt changed since this diff was read");
    assert_eq!(text(in_index(p, "f.txt")), "one\ntwo\nlast\n");
    write::stage_hunk(&looking(p), &unstaged(p, "f.txt"), 0).unwrap();
    assert_eq!(text(in_index(p, "f.txt")), "one\ntwo\nlast changed");
}

#[test]
fn a_hunk_is_refused_where_only_the_whole_file_makes_sense() {
    let repo = repo_with(&[
        ("gone.py", "y = 1\n"),
        ("logo.bin", "\u{0}\u{1}one"),
        ("old_name.py", "def keep():\n    return 1\n"),
    ]);
    let p = repo.path();
    write(p, "loose.py", "z = 1\n");
    write(p, "logo.bin", "\u{0}\u{1}two");
    write(p, "new.py", "n = 1\n");
    git(p, &["add", "new.py"]);
    git(p, &["mv", "old_name.py", "new_name.py"]);
    std::fs::remove_file(p.join("gone.py")).unwrap();
    let status = status_of(p);
    let before = (fingerprint(p), tree_bytes(p));
    for file in status.unstaged.iter().chain(&status.staged) {
        assert!(!takes_hunks(file), "{}", file.path);
        for refused in [
            write::stage_hunk(&looking(p), file, 0),
            write::unstage_hunk(&looking(p), file, 0),
            write::discard_hunk(&looking(p), file, 0),
        ] {
            let err = refused.unwrap_err();
            assert!(err.0.contains("no hunk to take on its own"), "{err}");
        }
    }
    assert_eq!(status.unstaged.len() + status.staged.len(), 5);
    assert_eq!(before, (fingerprint(p), tree_bytes(p)));
}

#[test]
fn a_hunk_number_past_the_end_is_refused() {
    let (repo, _) = three_hunks();
    let p = repo.path();
    let before = fingerprint(p);
    assert!(write::stage_hunk(&looking(p), &unstaged(p, "f.txt"), 3).is_err());
    assert_eq!(before, fingerprint(p));
}

#[test]
fn a_hunk_of_a_conflicted_file_is_refused_by_git() {
    let repo = repo_with(&[("f.py", "one\ntwo\nthree\n")]);
    let p = repo.path();
    git(p, &["checkout", "-q", "-b", "side"]);
    write(p, "f.py", "one\nTWO side\nthree\n");
    git(p, &["commit", "-q", "-am", "side"]);
    git(p, &["checkout", "-q", "main"]);
    write(p, "f.py", "one\nTWO main\nthree\n");
    git(p, &["commit", "-q", "-am", "main"]);
    let merge = git_output(p, &["merge", "-q", "side"]);
    assert_eq!(merge.status.code(), Some(1));
    let status = status_of(p);
    assert!(status.unstaged.is_empty(), "{:?}", shown(&status.unstaged));
    let conflicted = named(&[status.conflicts[0].file.clone()], "f.py").clone();
    let marked = on_disk(p, "f.py");
    let err = write::stage_hunk(&looking(p), &conflicted, 0).unwrap_err();
    assert!(err.0.contains("f.py"), "{err}");
    let err = write::discard_file(&looking(p), &conflicted).unwrap_err();
    assert!(err.0.contains("unmerged"), "{err}");
    assert_eq!(on_disk(p, "f.py"), marked);
    assert_eq!(porcelain(p), ["UU f.py"]);
    write::stage_file(&looking(p), &conflicted).unwrap();
    assert_eq!(porcelain(p), ["M  f.py"]);
}

#[test]
fn discarding_a_file_restores_it_from_the_index() {
    let repo = repo_with(&[("a.py", "one = 1\n"), ("gone.py", "y = 1\n")]);
    let p = repo.path();
    write(p, "a.py", "one = 1\nstaged = 2\n");
    git(p, &["add", "a.py"]);
    write(p, "a.py", "one = 1\nstaged = 2\nlater = 3\n");
    std::fs::remove_file(p.join("gone.py")).unwrap();
    write::discard_file(&looking(p), &unstaged(p, "a.py")).unwrap();
    assert_eq!(text(on_disk(p, "a.py")), "one = 1\nstaged = 2\n");
    assert_eq!(text(in_index(p, "a.py")), "one = 1\nstaged = 2\n");
    write::discard_file(&looking(p), &unstaged(p, "gone.py")).unwrap();
    assert_eq!(text(on_disk(p, "gone.py")), "y = 1\n");
    assert_eq!(porcelain(p), ["M  a.py"]);
}

#[test]
fn discarding_an_untracked_file_deletes_that_file_only() {
    let repo = repo_with(&[("a.py", "x = 1\n")]);
    let p = repo.path();
    write(p, "a.py", "x = 2\n");
    write(p, "notes/one.md", "one\n");
    write(p, "notes/two.md", "two\n");
    let before = fingerprint(p).0;
    write::discard_file(&looking(p), &unstaged(p, "notes/one.md")).unwrap();
    assert_eq!(porcelain(p), [" M a.py", "?? notes/two.md"]);
    assert!(!p.join("notes/one.md").exists());
    assert_eq!(text(on_disk(p, "a.py")), "x = 2\n");
    assert_eq!(
        before,
        fingerprint(p).0,
        "deleting a file leaves .git alone"
    );
}

#[test]
fn a_file_that_became_tracked_is_not_deleted() {
    let repo = repo_with(&[("a.py", "x = 1\n")]);
    let p = repo.path();
    write(p, "notes.md", "one\n");
    let seen = unstaged(p, "notes.md");
    assert_eq!(seen.status, FileStatus::Untracked);
    git(p, &["add", "notes.md"]);
    let err = write::discard_file(&looking(p), &seen).unwrap_err();
    assert_eq!(err.0, "notes.md is tracked now · nothing deleted");
    assert_eq!(text(on_disk(p, "notes.md")), "one\n");
}

#[test]
fn a_folder_or_a_path_outside_the_repository_is_never_deleted() {
    let outer = TempDir::new("write-outer");
    let p = outer.path().join("repo");
    std::fs::create_dir_all(&p).unwrap();
    git(&p, &["init", "-q"]);
    write(outer.path(), "outside.md", "keep\n");
    write(&p, "nested/inner.md", "keep\n");
    let inner_repo = p.join("nested");
    git(&inner_repo, &["init", "-q"]);
    git(&inner_repo, &["add", "-A"]);
    git(&inner_repo, &["commit", "-q", "-m", "inner"]);
    let nested = unstaged(&p, "nested/");
    assert_eq!(nested.status, FileStatus::Untracked);
    let err = write::discard_file(&looking(&p), &nested).unwrap_err();
    assert!(err.0.contains("is a folder"), "{err}");
    let outside = outer.path().join("outside.md");
    for path in [
        "../outside.md",
        outside.to_str().unwrap(),
        "",
        "nested/../../outside.md",
    ] {
        let err = write::delete_untracked(&looking(&p), path).unwrap_err();
        assert!(err.0.contains("is not a file in this repository"), "{err}");
    }
    assert!(write::delete_untracked(&looking(&p), "missing.md").is_err());
    assert_eq!(text(on_disk(outer.path(), "outside.md")), "keep\n");
    assert_eq!(text(on_disk(&p, "nested/inner.md")), "keep\n");
}

#[test]
fn a_file_added_with_intent_is_not_emptied_by_a_discard() {
    let repo = repo_with(&[("a.py", "x = 1\n")]);
    let p = repo.path();
    write(p, "later.py", "y = 2\n");
    git(p, &["add", "--intent-to-add", "later.py"]);
    let later = unstaged(p, "later.py");
    assert_eq!(later.status, FileStatus::Added);
    let err = write::discard_file(&looking(p), &later).unwrap_err();
    assert!(err.0.contains("nothing to restore it from"), "{err}");
    assert_eq!(text(on_disk(p, "later.py")), "y = 2\n");
}

#[test]
fn discarding_one_hunk_leaves_the_other_hunks_and_the_index() {
    let (repo, lines) = three_hunks();
    let p = repo.path();
    let before = fingerprint(p).0;
    write::discard_hunk(&looking(p), &unstaged(p, "f.txt"), 1).unwrap();
    assert_eq!(text(on_disk(p, "f.txt")), with_changed(&lines, &[1, 30]));
    assert_eq!(
        before,
        fingerprint(p).0,
        "a discarded hunk leaves .git alone"
    );
    write::discard_hunk(&looking(p), &unstaged(p, "f.txt"), 1).unwrap();
    assert_eq!(text(on_disk(p, "f.txt")), with_changed(&lines, &[1]));
    write::discard_hunk(&looking(p), &unstaged(p, "f.txt"), 0).unwrap();
    assert_eq!(text(on_disk(p, "f.txt")), joined(&lines));
    assert_eq!(porcelain(p), none());
}

#[test]
fn discarding_a_hunk_keeps_what_is_staged() {
    let lines = numbered(30);
    let repo = repo_with(&[("f.txt", &joined(&lines))]);
    let p = repo.path();
    write(p, "f.txt", &with_changed(&lines, &[15]));
    git(p, &["add", "f.txt"]);
    write(p, "f.txt", &with_changed(&lines, &[1, 15, 30]));
    write::discard_hunk(&looking(p), &unstaged(p, "f.txt"), 0).unwrap();
    assert_eq!(text(on_disk(p, "f.txt")), with_changed(&lines, &[15, 30]));
    assert_eq!(text(in_index(p, "f.txt")), with_changed(&lines, &[15]));
}

#[test]
fn a_commit_takes_the_subject_and_the_body() {
    let repo = repo_with(&[("a.py", "x = 1\n")]);
    let p = repo.path();
    commits_as_test(p);
    write(p, "a.py", "x = 2\n");
    write(p, "b.py", "y = 2\n");
    git(p, &["add", "a.py"]);
    let short = write::commit(&looking(p), "fix: count from two", "").unwrap();
    assert_eq!(short, git(p, &["rev-parse", "--short", "HEAD"]).trim());
    assert_eq!(
        git(p, &["log", "-1", "--format=%an <%ae>%n%B"]),
        "Test <test@example.com>\nfix: count from two\n\n"
    );
    assert_eq!(porcelain(p), ["?? b.py"], "only what was staged");

    git(p, &["add", "b.py"]);
    write::commit(
        &looking(p),
        "feat: add b",
        "It holds y.\n\nSecond paragraph.\n\n",
    )
    .unwrap();
    assert_eq!(
        git(p, &["log", "-1", "--format=%B"]),
        "feat: add b\n\nIt holds y.\n\nSecond paragraph.\n\n"
    );
    assert_eq!(git(p, &["rev-list", "--count", "HEAD"]).trim(), "3");
}

#[test]
fn the_first_commit_of_a_repository() {
    let t = TempDir::new("write-first-commit");
    let p = t.path();
    git(p, &["init", "-q"]);
    commits_as_test(p);
    write(p, "first.py", "x = 1\n");
    git(p, &["add", "first.py"]);
    let short = write::commit(&looking(p), "-m is a fine subject", "").unwrap();
    assert_eq!(
        git(p, &["log", "--format=%h %s"]).trim(),
        format!("{short} -m is a fine subject")
    );
}

#[test]
fn a_commit_the_hook_rejects_changes_nothing_and_says_why() {
    let repo = repo_with(&[("a.py", "x = 1\n")]);
    let p = repo.path();
    commits_as_test(p);
    hook(
        p,
        "pre-commit",
        "#!/bin/sh\necho 'lint: a.py is not formatted' >&2\nexit 1\n",
    );
    write(p, "a.py", "x = 2\n");
    git(p, &["add", "a.py"]);
    let head = git(p, &["rev-parse", "HEAD"]);
    let err = write::commit(&looking(p), "fix: count from two", "").unwrap_err();
    assert_eq!(err.0, "lint: a.py is not formatted");
    assert_eq!(git(p, &["rev-parse", "HEAD"]), head);
    assert_eq!(porcelain(p), ["M  a.py"]);
}

#[test]
fn a_commit_without_an_author_fails_with_gits_words() {
    let repo = repo_with(&[("a.py", "x = 1\n")]);
    let p = repo.path();
    commits_as_test(p);
    git(p, &["config", "user.name", ""]);
    git(p, &["config", "user.useConfigOnly", "true"]);
    write(p, "a.py", "x = 2\n");
    git(p, &["add", "a.py"]);
    let head = git(p, &["rev-parse", "HEAD"]);
    let err = write::commit(&looking(p), "fix: count from two", "").unwrap_err();
    assert!(!err.0.trim().is_empty(), "git says why in its own words");
    assert_eq!(git(p, &["rev-parse", "HEAD"]), head);
    assert_eq!(porcelain(p), ["M  a.py"]);
}

#[test]
fn a_commit_with_nothing_staged_fails_with_gits_words() {
    let repo = repo_with(&[("a.py", "x = 1\n")]);
    let p = repo.path();
    commits_as_test(p);
    write(p, "a.py", "x = 2\n");
    let err = write::commit(&looking(p), "fix: nothing", "").unwrap_err();
    assert!(
        err.0.contains("a.py"),
        "git lists what is not staged: {err}"
    );
    assert_eq!(git(p, &["rev-list", "--count", "HEAD"]).trim(), "1");
}

fn ls_stage(repo: &Path, path: &str) -> String {
    git(repo, &["ls-files", "--stage", "--", path])
}

#[test]
fn staging_unstaging_and_discarding_an_untracked_link_act_on_the_link_and_never_on_its_target() {
    let repo = repo_with(&[("a.py", "x = 1\n")]);
    let p = repo.path();
    let outside = TempDir::new("write-link-target");
    write(outside.path(), "secret.txt", "secret\n");
    write(outside.path(), "folder/inside.txt", "inside\n");
    let secret = outside.path().join("secret.txt");
    let folder = outside.path().join("folder");
    std::os::unix::fs::symlink(&secret, p.join("out")).unwrap();
    std::os::unix::fs::symlink(&folder, p.join("out-folder")).unwrap();
    let untouched = |why: &str| {
        assert_eq!(text(std::fs::read(&secret).unwrap()), "secret\n", "{why}");
        assert_eq!(
            text(std::fs::read(folder.join("inside.txt")).unwrap()),
            "inside\n",
            "{why}"
        );
        assert!(
            std::fs::symlink_metadata(&secret).unwrap().is_file(),
            "{why}"
        );
    };
    let link = unstaged(p, "out");
    assert_eq!(
        (link.status, link.is_link(), link.adds()),
        (FileStatus::Untracked, true, 1)
    );
    write::stage_file(&looking(p), &link).unwrap();
    assert!(
        ls_stage(p, "out").starts_with("120000 "),
        "{}",
        ls_stage(p, "out")
    );
    assert_eq!(text(in_index(p, "out")), secret.display().to_string());
    let staged = staged(p, "out");
    assert_eq!((staged.status, staged.is_link()), (FileStatus::Added, true));
    assert_eq!(
        staged.link_target(),
        Some(secret.display().to_string()),
        "staged, git shows the link as codeMap showed it"
    );
    untouched("after staging");
    write::unstage_file(&looking(p), &staged).unwrap();
    assert_eq!(ls_stage(p, "out"), "");
    untouched("after unstaging");
    for name in ["out", "out-folder"] {
        write::discard_file(&looking(p), &unstaged(p, name)).unwrap();
        assert!(std::fs::symlink_metadata(p.join(name)).is_err(), "{name}");
    }
    untouched("after discarding");
    assert_eq!(porcelain(p), none());
}

fn link(repo: &Path, name: &str, target: &str) {
    let _ = std::fs::remove_file(repo.join(name));
    std::os::unix::fs::symlink(target, repo.join(name)).unwrap();
}

struct Kinds {
    repo: TempDir,
    outside: TempDir,
}

impl Kinds {
    fn target(&self) -> String {
        self.outside.path().join("target.txt").display().to_string()
    }

    fn target_is_untouched(&self) {
        let target = self.outside.path().join("target.txt");
        assert!(std::fs::symlink_metadata(&target).unwrap().is_file());
        assert_eq!(text(std::fs::read(&target).unwrap()), "the target\n");
    }
}

fn kinds_changed() -> Kinds {
    let outside = TempDir::new("write-kind-target");
    write(outside.path(), "target.txt", "the target\n");
    let repo = repo_with(&[("f2l.txt", "plain file\n")]);
    let kinds = Kinds { repo, outside };
    let p = kinds.repo.path();
    link(p, "l2f", &kinds.target());
    git(p, &["add", "l2f"]);
    git(p, &["commit", "-q", "-m", "a link"]);
    link(p, "f2l.txt", &kinds.target());
    std::fs::remove_file(p.join("l2f")).unwrap();
    write(p, "l2f", "now a file\n");
    kinds
}

#[test]
fn a_change_of_kind_is_one_path_that_stages_and_unstages_whole() {
    let kinds = kinds_changed();
    let p = kinds.repo.path();
    assert_eq!(porcelain(p), [" T f2l.txt", " T l2f"]);
    assert_eq!(
        shown(&status_of(p).unstaged),
        ["T f2l.txt +1 -1", "T l2f +1 -1"]
    );
    for name in ["f2l.txt", "l2f"] {
        let file = unstaged(p, name);
        assert!(!takes_hunks(&file), "{name}");
        let before = (fingerprint(p), tree_bytes(p));
        for refused in [
            write::stage_hunk(&looking(p), &file, 0),
            write::discard_hunk(&looking(p), &file, 1),
        ] {
            assert!(refused.is_err(), "{name}");
        }
        assert_eq!(before, (fingerprint(p), tree_bytes(p)), "{name}");
        write::stage_file(&looking(p), &file).unwrap();
    }
    assert_eq!(porcelain(p), ["T  f2l.txt", "T  l2f"]);
    assert!(ls_stage(p, "f2l.txt").starts_with("120000 "));
    assert!(ls_stage(p, "l2f").starts_with("100644 "));
    assert_eq!(text(in_index(p, "f2l.txt")), kinds.target());
    assert_eq!(text(in_index(p, "l2f")), "now a file\n");
    assert_eq!(
        shown(&status_of(p).staged),
        ["T f2l.txt +1 -1", "T l2f +1 -1"]
    );
    for name in ["f2l.txt", "l2f"] {
        let file = staged(p, name);
        assert!(
            write::unstage_hunk(&looking(p), &file, 0).is_err(),
            "{name}"
        );
        write::unstage_file(&looking(p), &file).unwrap();
    }
    assert_eq!(porcelain(p), [" T f2l.txt", " T l2f"]);
    kinds.target_is_untouched();
}

#[test]
fn discarding_a_change_of_kind_puts_back_what_the_index_holds() {
    let kinds = kinds_changed();
    let p = kinds.repo.path();
    let l2f = unstaged(p, "l2f");
    assert!(write::restore_stops_at(&looking(p), &l2f).is_none());
    write::discard_file(&looking(p), &l2f).unwrap();
    assert!(std::fs::symlink_metadata(p.join("l2f"))
        .unwrap()
        .file_type()
        .is_symlink());
    assert_eq!(
        std::fs::read_link(p.join("l2f"))
            .unwrap()
            .display()
            .to_string(),
        kinds.target()
    );
    write::discard_file(&looking(p), &unstaged(p, "f2l.txt")).unwrap();
    assert!(std::fs::symlink_metadata(p.join("f2l.txt"))
        .unwrap()
        .is_file());
    assert_eq!(text(on_disk(p, "f2l.txt")), "plain file\n");
    assert_eq!(porcelain(p), none());
    kinds.target_is_untouched();
}

#[test]
fn discard_reads_what_the_folder_holds_now() {
    let repo = repo_with(&[
        ("became-a-folder", "one\n"),
        ("became-a-repository", "two\n"),
        ("under/a-link.txt", "three\n"),
        ("under-a-file/x.txt", "four\n"),
    ]);
    let p = repo.path();
    let outside = TempDir::new("write-kind-outside");
    write(outside.path(), "a-link.txt", "outside\n");
    std::fs::remove_file(p.join("became-a-folder")).unwrap();
    write(p, "became-a-folder/kept.txt", "kept\n");
    let inner = p.join("became-a-repository");
    std::fs::remove_file(&inner).unwrap();
    write(&inner, "inner.txt", "inner\n");
    git(&inner, &["init", "-q"]);
    git(&inner, &["add", "-A"]);
    git(&inner, &["commit", "-q", "-m", "inner"]);
    std::fs::remove_dir_all(p.join("under")).unwrap();
    std::os::unix::fs::symlink(outside.path(), p.join("under")).unwrap();
    std::fs::remove_dir_all(p.join("under-a-file")).unwrap();
    write(p, "under-a-file", "an untracked file\n");
    let status = status_of(p);
    let before = (fingerprint(p).0, tree_bytes(p));
    let told: Vec<(String, String)> = status
        .unstaged
        .iter()
        .filter(|f| write::restores_from_index(f))
        .map(|f| {
            let why = write::discard_file(&looking(p), f).unwrap_err().0;
            assert_eq!(write::restore_stops_at(&looking(p), f), Some(why.clone()));
            (format!("{} {}", f.status.letter(), f.path), why)
        })
        .collect();
    let folder = "is a folder now · codeMap will not delete a folder";
    let replace = "now · codeMap will not replace it";
    assert_eq!(
        told,
        [
            (
                "D became-a-folder".to_string(),
                format!("became-a-folder {folder}")
            ),
            (
                "T became-a-repository".into(),
                format!("became-a-repository {folder}")
            ),
            (
                "D under-a-file/x.txt".into(),
                format!("under-a-file is a file {replace}")
            ),
            (
                "D under/a-link.txt".into(),
                format!("under is a link {replace}")
            ),
        ]
    );
    assert_eq!(before, (fingerprint(p).0, tree_bytes(p)));
    assert_eq!(text(on_disk(p, "became-a-folder/kept.txt")), "kept\n");
    assert_eq!(text(on_disk(&inner, "inner.txt")), "inner\n");
    assert_eq!(text(on_disk(outside.path(), "a-link.txt")), "outside\n");
}

fn whole_status(repo: &Path) -> Vec<String> {
    let out = git_command(
        repo,
        &["status", "--porcelain", "-z", "--untracked-files=all"],
    )
    .env("GIT_OPTIONAL_LOCKS", "0")
    .output()
    .unwrap();
    assert!(out.status.success());
    out.stdout
        .split(|b| *b == 0)
        .filter(|entry| !entry.is_empty())
        .map(|entry| String::from_utf8_lossy(entry).into_owned())
        .collect()
}

fn swap_for_a_link(repo: &Path, folder: &str, to: &Path) {
    std::fs::remove_dir_all(repo.join(folder)).unwrap();
    std::os::unix::fs::symlink(to, repo.join(folder)).unwrap();
}

const THROUGH_D: &str = "d is a link now · codeMap will not delete through it";

#[test]
fn deleting_an_untracked_file_never_follows_a_link_above_it() {
    let repo = repo_with(&[("a.txt", "a\n")]);
    let p = repo.path();
    write(p, "d/x.txt", "junk\n");
    let outside = TempDir::new("write-beside");
    write(outside.path(), "x.txt", "precious\n");
    write(outside.path(), "other.txt", "keep\n");
    let row = unstaged(p, "d/x.txt");
    assert_eq!(write::delete_stops_at(&looking(p), "d/x.txt"), None);
    swap_for_a_link(p, "d", outside.path());
    let before = (whole_status(p), tree_bytes(outside.path()));
    assert_eq!(
        write::discard_file(&looking(p), &row).unwrap_err().0,
        THROUGH_D
    );
    assert_eq!(
        write::delete_stops_at(&looking(p), "d/x.txt").as_deref(),
        Some(THROUGH_D)
    );
    assert_eq!(before, (whole_status(p), tree_bytes(outside.path())));
    assert_eq!(text(on_disk(outside.path(), "x.txt")), "precious\n");
}

#[test]
fn deleting_an_untracked_file_leaves_every_tracked_file_alone() {
    let repo = repo_with(&[("kept/x.txt", "tracked\n")]);
    let p = repo.path();
    write(p, "d/x.txt", "junk\n");
    let row = unstaged(p, "d/x.txt");
    swap_for_a_link(p, "d", Path::new("kept"));
    let before = (whole_status(p), tree_bytes(p));
    assert_eq!(
        write::discard_file(&looking(p), &row).unwrap_err().0,
        THROUGH_D
    );
    assert_eq!(before, (whole_status(p), tree_bytes(p)));
    assert_eq!(text(on_disk(p, "kept/x.txt")), "tracked\n");
}

#[test]
fn deleting_an_untracked_file_says_plainly_what_stands_in_its_way() {
    let repo = repo_with(&[("a.txt", "a\n")]);
    let p = repo.path();
    let names = [
        "file/x.txt",
        "gone/x.txt",
        "folder.txt",
        "missing.txt",
        "deep/er/x.txt",
    ];
    for name in names {
        write(p, name, "junk\n");
    }
    let rows: Vec<FileDiff> = names.iter().map(|name| unstaged(p, name)).collect();
    std::fs::remove_dir_all(p.join("file")).unwrap();
    write(p, "file", "a file now\n");
    std::fs::remove_dir_all(p.join("gone")).unwrap();
    std::fs::remove_file(p.join("folder.txt")).unwrap();
    write(p, "folder.txt/in.txt", "in\n");
    std::fs::remove_file(p.join("missing.txt")).unwrap();
    swap_for_a_link(p, "deep/er", Path::new(".."));
    let before = (whole_status(p), tree_bytes(p));
    let told: Vec<String> = rows
        .iter()
        .map(|row| {
            let why = write::discard_file(&looking(p), row).unwrap_err().0;
            assert_eq!(
                write::delete_stops_at(&looking(p), &row.path),
                Some(why.clone())
            );
            why
        })
        .collect();
    assert_eq!(
        told,
        [
            "file is a file now · codeMap will not delete through it",
            "gone/x.txt is no longer there",
            "folder.txt is a folder now · codeMap will not delete a folder",
            "missing.txt is no longer there",
            "deep/er is a link now · codeMap will not delete through it",
        ]
    );
    assert_eq!(before, (whole_status(p), tree_bytes(p)));
}

#[test]
fn an_untracked_path_is_tracked_only_when_git_holds_that_very_path() {
    let outside = TempDir::new("write-where-a-folder-was");
    write(outside.path(), "d/f", "outside\n");
    for link in [true, false] {
        let repo = repo_with(&[("d/f", "tracked d/f\n")]);
        let p = repo.path();
        std::fs::remove_dir_all(p.join("d")).unwrap();
        match link {
            true => std::os::unix::fs::symlink(outside.path().join("d"), p.join("d")).unwrap(),
            false => write(p, "d", "a file\n"),
        }
        assert_eq!(whole_status(p), [" D d/f", "?? d"]);
        let row = unstaged(p, "d");
        assert_eq!(
            write::delete_stops_at(&looking(p), "d"),
            None,
            "link {link}"
        );
        write::discard_file(&looking(p), &row).unwrap();
        assert_eq!(whole_status(p), [" D d/f"], "link {link}");
        assert!(std::fs::symlink_metadata(p.join("d")).is_err());
    }
    assert_eq!(text(on_disk(outside.path(), "d/f")), "outside\n");
}

fn tracked_f_and_d() -> TempDir {
    repo_with(&[
        ("a.txt", "a\n"),
        ("d/f", "tracked d/f\n"),
        ("f", "tracked f\n"),
    ])
}

fn f_becomes_a_folder(repo: &Path) {
    std::fs::remove_file(repo.join("f")).unwrap();
    write(repo, "f/one", "1\n");
    write(repo, "f/two", "2\n");
}

#[test]
fn staging_a_deletion_where_a_folder_now_stands_stages_that_deletion_only() {
    let repo = tracked_f_and_d();
    let p = repo.path();
    f_becomes_a_folder(p);
    assert_eq!(whole_status(p), [" D f", "?? f/one", "?? f/two"]);
    write::stage_file(&looking(p), &unstaged(p, "f")).unwrap();
    assert_eq!(whole_status(p), ["D  f", "?? f/one", "?? f/two"]);
    assert_eq!(text(on_disk(p, "f/one")), "1\n");
}

#[test]
fn unstaging_a_deletion_never_takes_the_files_of_a_folder_along() {
    let repo = tracked_f_and_d();
    let p = repo.path();
    f_becomes_a_folder(p);
    git(p, &["add", "-A"]);
    assert_eq!(whole_status(p), ["D  f", "A  f/one", "A  f/two"]);
    let before = (whole_status(p), fingerprint(p).0);
    let err = write::unstage_file(&looking(p), &staged(p, "f")).unwrap_err();
    assert_eq!(
        err.0,
        "f is a folder in the index · unstage the files in it first"
    );
    assert_eq!(before, (whole_status(p), fingerprint(p).0));
    write::unstage_file(&looking(p), &staged(p, "f/one")).unwrap();
    assert_eq!(whole_status(p), ["D  f", "A  f/two", "?? f/one"]);
    write::unstage_file(&looking(p), &staged(p, "f/two")).unwrap();
    write::unstage_file(&looking(p), &staged(p, "f")).unwrap();
    assert_eq!(whole_status(p), [" D f", "?? f/one", "?? f/two"]);
}

#[test]
fn a_change_whose_path_became_a_folder_is_not_staged() {
    let repo = tracked_f_and_d();
    let p = repo.path();
    write(p, "f", "tracked f\nmore\n");
    let row = unstaged(p, "f");
    assert_eq!(row.status, FileStatus::Modified);
    f_becomes_a_folder(p);
    let before = (whole_status(p), fingerprint(p).0);
    assert_eq!(
        write::stage_file(&looking(p), &row).unwrap_err().0,
        "f is a folder now · codeMap will not stage a folder"
    );
    assert_eq!(before, (whole_status(p), fingerprint(p).0));
}

#[test]
fn a_new_file_is_staged_only_when_no_entry_of_the_index_stands_in_its_way() {
    let repo = tracked_f_and_d();
    let p = repo.path();
    f_becomes_a_folder(p);
    std::fs::remove_dir_all(p.join("d")).unwrap();
    write(p, "d", "a file now\n");
    let status = [" D d/f", " D f", "?? d", "?? f/one", "?? f/two"];
    assert_eq!(whole_status(p), status);
    let before = fingerprint(p).0;
    for (path, why) in [
        ("f/one", "f is a file in the index · stage f first"),
        (
            "d",
            "d is a folder in the index · stage the files in it first",
        ),
    ] {
        assert_eq!(
            write::stage_file(&looking(p), &unstaged(p, path))
                .unwrap_err()
                .0,
            why
        );
    }
    assert_eq!(before, fingerprint(p).0);
    assert_eq!(whole_status(p), status);
    write::stage_file(&looking(p), &unstaged(p, "d/f")).unwrap();
    write::stage_file(&looking(p), &unstaged(p, "d")).unwrap();
    assert_eq!(
        whole_status(p),
        ["A  d", "D  d/f", " D f", "?? f/one", "?? f/two"]
    );
}

#[test]
fn staging_writes_only_entries_inside_the_repository() {
    let repo = tracked_f_and_d();
    let p = repo.path();
    let outside = TempDir::new("write-stage-beside");
    write(outside.path(), "d/f", "outside\n");
    swap_for_a_link(p, "d", &outside.path().join("d"));
    assert_eq!(whole_status(p), [" D d/f", "?? d"]);
    let before = (
        whole_status(p),
        fingerprint(p).0,
        tree_bytes(outside.path()),
    );
    let err = write::stage_file(&looking(p), &unstaged(p, "d/f")).unwrap_err();
    assert!(!err.0.trim().is_empty(), "git says why in its own words");
    assert_eq!(
        write::stage_file(&looking(p), &unstaged(p, "d"))
            .unwrap_err()
            .0,
        "d is a folder in the index · stage the files in it first"
    );
    assert_eq!(
        before,
        (
            whole_status(p),
            fingerprint(p).0,
            tree_bytes(outside.path())
        )
    );
}

#[test]
fn unstaging_one_entry_where_the_last_commit_had_a_folder_leaves_the_other_entries() {
    let repo = tracked_f_and_d();
    let p = repo.path();
    std::fs::remove_dir_all(p.join("d")).unwrap();
    write(p, "d", "a file now\n");
    git(p, &["add", "-A"]);
    assert_eq!(whole_status(p), ["A  d", "D  d/f"]);
    let before = (whole_status(p), fingerprint(p).0);
    assert_eq!(
        write::unstage_file(&looking(p), &staged(p, "d/f"))
            .unwrap_err()
            .0,
        "d is a file in the index · unstage d first"
    );
    assert_eq!(before, (whole_status(p), fingerprint(p).0));
    write::unstage_file(&looking(p), &staged(p, "d")).unwrap();
    assert_eq!(whole_status(p), ["D  d/f", "?? d"]);
    write::unstage_file(&looking(p), &staged(p, "d/f")).unwrap();
    assert_eq!(whole_status(p), [" D d/f", "?? d"]);
}

#[test]
fn a_file_in_conflict_that_became_a_folder_is_not_marked_resolved() {
    let repo = repo_with(&[("f.py", "one\ntwo\nthree\n")]);
    let p = repo.path();
    git(p, &["checkout", "-q", "-b", "side"]);
    write(p, "f.py", "one\nTWO side\nthree\n");
    git(p, &["commit", "-q", "-am", "side"]);
    git(p, &["checkout", "-q", "main"]);
    write(p, "f.py", "one\nTWO main\nthree\n");
    git(p, &["commit", "-q", "-am", "main"]);
    assert_eq!(
        git_output(p, &["merge", "-q", "side"]).status.code(),
        Some(1)
    );
    std::fs::remove_file(p.join("f.py")).unwrap();
    write(p, "f.py/in", "in\n");
    write(p, "f.py/in2", "in2\n");
    let conflicted = status_of(p).conflicts[0].file.clone();
    let before = (whole_status(p), fingerprint(p).0);
    let why = "f.py is a folder now · codeMap will not mark a folder as resolved";
    assert_eq!(
        write::resolve_stops_at(&looking(p), &conflicted).as_deref(),
        Some(why)
    );
    assert_eq!(
        write::resolve_file(&looking(p), &conflicted).unwrap_err().0,
        why
    );
    assert_eq!(before, (whole_status(p), fingerprint(p).0));
}

#[test]
fn a_nested_repository_stages_as_one_entry_and_never_as_the_files_in_it() {
    let repo = repo_with(&[("a.txt", "a\n")]);
    let p = repo.path();
    let inner = p.join("nested");
    write(&inner, "n.txt", "n\n");
    git(&inner, &["init", "-q"]);
    let row = unstaged(p, "nested/");
    std::fs::remove_dir_all(inner.join(".git")).unwrap();
    let before = (fingerprint(p).0, tree_bytes(p));
    assert_eq!(
        write::stage_file(&looking(p), &row).unwrap_err().0,
        "nested/ is no longer a repository of its own · codeMap will not stage a folder"
    );
    assert_eq!(before, (fingerprint(p).0, tree_bytes(p)));
    git(&inner, &["init", "-q"]);
    git(&inner, &["add", "-A"]);
    git(&inner, &["commit", "-q", "-m", "inner"]);
    write::stage_file(&looking(p), &unstaged(p, "nested/")).unwrap();
    assert_eq!(whole_status(p), ["A  nested"]);
}

#[test]
fn a_hunk_is_discarded_only_from_the_file_its_diff_names() {
    let lines = numbered(20);
    let repo = repo_with(&[("d/f", &joined(&lines))]);
    let p = repo.path();
    let changed = with_changed(&lines, &[2, 18]);
    write(p, "d/f", &changed);
    let row = unstaged(p, "d/f");
    assert_eq!(row.hunks.len(), 2);
    let outside = TempDir::new("write-hunk-beside");
    write(outside.path(), "d/f", &changed);
    swap_for_a_link(p, "d", &outside.path().join("d"));
    let before = (
        whole_status(p),
        fingerprint(p).0,
        tree_bytes(outside.path()),
    );
    for hunk in 0..2 {
        assert!(
            write::discard_hunk(&looking(p), &row, hunk).is_err(),
            "hunk {hunk}"
        );
    }
    assert_eq!(
        before,
        (
            whole_status(p),
            fingerprint(p).0,
            tree_bytes(outside.path())
        )
    );
}

fn the_disk_takes_two_cases_for_one_name() -> bool {
    let probe = TempDir::new("write-case-probe");
    write(probe.path(), "A", "");
    probe.path().join("a").exists()
}

fn object_of(repo: &Path, text: &str) -> String {
    let scratch = TempDir::new("write-object");
    write(scratch.path(), "blob", text);
    let from = scratch.path().join("blob").display().to_string();
    git(repo, &["hash-object", "-w", "--", &from])
        .trim()
        .to_string()
}

fn two_index_names(repo: &Path, upper: &str, lower: &str) {
    for (text, name) in [(upper, "README"), (lower, "readme")] {
        let entry = format!("100644,{},{name}", object_of(repo, text));
        git(repo, &["update-index", "--add", "--cacheinfo", &entry]);
    }
    git(repo, &["commit", "-q", "-m", "two names"]);
}

fn two_names_for_one_file() -> TempDir {
    let repo = repo_with(&[("a.txt", "a\n")]);
    let p = repo.path();
    two_index_names(p, "upper line\n", "lower line\n");
    write(p, "README", "upper line\nMY UNCOMMITTED WORK\n");
    if !the_disk_takes_two_cases_for_one_name() {
        std::fs::hard_link(p.join("README"), p.join("readme")).unwrap();
    }
    repo
}

#[test]
fn two_index_names_for_one_file_on_the_disk_are_neither_discarded_nor_staged() {
    let repo = two_names_for_one_file();
    let p = repo.path();
    assert_eq!(whole_status(p), [" M README", " M readme"]);
    let before = (whole_status(p), fingerprint(p).0, tree_bytes(p));
    for (name, other) in [("README", "readme"), ("readme", "README")] {
        let row = unstaged(p, name);
        let pair = format!("{name} and {other} are one file on this disk");
        let discarding = format!("{pair} · discarding one would overwrite the other");
        let staging = format!("{pair} · staging one would stage the other's text");
        assert_eq!(
            write::restore_stops_at(&looking(p), &row),
            Some(discarding.clone())
        );
        assert_eq!(
            write::discard_file(&looking(p), &row).unwrap_err().0,
            discarding
        );
        assert_eq!(
            write::discard_hunk_stops_at(&looking(p), &row),
            Some(discarding.clone())
        );
        assert_eq!(
            write::discard_hunk(&looking(p), &row, 0).unwrap_err().0,
            discarding
        );
        assert_eq!(
            write::stage_stops_at(&looking(p), &row),
            Some(staging.clone())
        );
        assert_eq!(write::stage_file(&looking(p), &row).unwrap_err().0, staging);
        assert_eq!(
            write::stage_hunk(&looking(p), &row, 0).unwrap_err().0,
            staging
        );
    }
    assert_eq!(before, (whole_status(p), fingerprint(p).0, tree_bytes(p)));
    assert_eq!(
        text(on_disk(p, "README")),
        "upper line\nMY UNCOMMITTED WORK\n"
    );
    let staged_text = format!("100644,{},README", object_of(p, "staged\n"));
    git(p, &["update-index", "--cacheinfo", &staged_text]);
    assert_eq!(whole_status(p), ["MM README", " M readme"]);
    write::unstage_file(&looking(p), &staged(p, "README")).unwrap();
    assert_eq!(whole_status(p), [" M README", " M readme"]);
}

#[test]
fn an_untracked_name_the_disk_takes_for_a_tracked_file_is_neither_deleted_nor_staged() {
    if !the_disk_takes_two_cases_for_one_name() {
        return;
    }
    let repo = repo_with(&[("README", "tracked\n")]);
    let p = repo.path();
    git(p, &["config", "core.ignorecase", "false"]);
    std::fs::rename(p.join("README"), p.join("renamed")).unwrap();
    std::fs::rename(p.join("renamed"), p.join("readme")).unwrap();
    write(p, "readme", "tracked\nWORK\n");
    let row = unstaged(p, "readme");
    assert_eq!(row.status, FileStatus::Untracked);
    let before = (whole_status(p), fingerprint(p).0, tree_bytes(p));
    let pair = "readme and README are one file on this disk";
    let deleting = format!("{pair} · deleting one would delete the other");
    assert_eq!(
        write::delete_stops_at(&looking(p), "readme"),
        Some(deleting.clone())
    );
    assert_eq!(
        write::discard_file(&looking(p), &row).unwrap_err().0,
        deleting
    );
    assert_eq!(
        write::stage_file(&looking(p), &row).unwrap_err().0,
        format!("{pair} · staging one would stage the other's text")
    );
    assert_eq!(before, (whole_status(p), fingerprint(p).0, tree_bytes(p)));
}

#[test]
fn a_commit_a_hook_refuses_without_a_word_comes_back_with_no_words_of_codemaps_own() {
    let repo = repo_with(&[("a.py", "x = 1\n")]);
    let p = repo.path();
    commits_as_test(p);
    for silent_hook in ["pre-commit", "commit-msg"] {
        hook(p, silent_hook, "#!/bin/sh\nexit 1\n");
        write(p, "a.py", "x = 2\n");
        git(p, &["add", "a.py"]);
        let head = git(p, &["rev-parse", "HEAD"]);
        let err = write::commit(&looking(p), "fix: count from two", "").unwrap_err();
        assert_eq!(err.0, "", "{silent_hook}");
        assert_eq!(git(p, &["rev-parse", "HEAD"]), head);
        assert_eq!(porcelain(p), ["M  a.py"]);
        std::fs::remove_file(p.join(".git/hooks").join(silent_hook)).unwrap();
    }
}

const READS_THE_SAME: &str = "n\u{fffd}.txt";

fn everything_git_sees(repo: &Path) -> Vec<u8> {
    git_output(
        repo,
        &["status", "--porcelain", "-z", "--untracked-files=all"],
    )
    .stdout
}

fn two_names_that_read_the_same() -> TempDir {
    use std::os::unix::ffi::OsStrExt;
    let repo = repo_with(&[("a.txt", "a\n"), (READS_THE_SAME, "original\n")]);
    let blob = git(repo.path(), &["hash-object", "-w", "--", "a.txt"]);
    let entry = [b"100644,".as_slice(), blob.trim().as_bytes(), b",n\xff.txt"].concat();
    let added = git_command(repo.path(), &["update-index", "--add", "--cacheinfo"])
        .arg(std::ffi::OsStr::from_bytes(&entry))
        .output()
        .unwrap();
    assert!(added.status.success(), "{added:?}");
    git(
        repo.path(),
        &["commit", "-q", "-m", "a name that is not text"],
    );
    write(repo.path(), READS_THE_SAME, "my edits\n");
    repo
}

fn refused_for_its_name(done: Result<(), git::GitError>, what: &str) {
    let why = done.expect_err(what).0;
    assert!(why.contains("is not the exact name"), "{what}: {why}");
    assert!(why.contains("use git for it"), "{what}: {why}");
}

#[test]
fn no_write_acts_on_a_row_whose_name_reads_the_same_as_another() {
    let repo = two_names_that_read_the_same();
    let root = repo.path();
    let before = everything_git_sees(root);
    let rows = status_of(root).unstaged;
    let same: Vec<&FileDiff> = rows.iter().filter(|f| f.path == READS_THE_SAME).collect();
    assert_eq!(same.len(), 2, "{:?}", shown(&rows));
    for row in same {
        let what = format!("{} {}", row.status.letter(), row.path);
        assert!(
            write::restore_stops_at(&looking(root), row).is_some(),
            "{what}"
        );
        assert!(
            write::stage_stops_at(&looking(root), row).is_some(),
            "{what}"
        );
        refused_for_its_name(write::discard_file(&looking(root), row), &what);
        refused_for_its_name(write::stage_file(&looking(root), row), &what);
        refused_for_its_name(write::resolve_file(&looking(root), row), &what);
        if takes_hunks(row) {
            refused_for_its_name(write::stage_hunk(&looking(root), row, 0), &what);
            refused_for_its_name(write::discard_hunk(&looking(root), row, 0), &what);
        }
    }
    assert_eq!(text(on_disk(root, READS_THE_SAME)), "my edits\n");
    assert_eq!(everything_git_sees(root), before);
}

#[test]
fn no_unstaging_acts_on_a_row_whose_name_reads_the_same_as_another() {
    let repo = two_names_that_read_the_same();
    let root = repo.path();
    git(root, &["add", "-A"]);
    let before = everything_git_sees(root);
    let rows = status_of(root).staged;
    let same: Vec<&FileDiff> = rows.iter().filter(|f| f.path == READS_THE_SAME).collect();
    assert_eq!(same.len(), 2, "{:?}", shown(&rows));
    for row in same {
        let what = format!("{} {}", row.status.letter(), row.path);
        assert!(
            write::unstage_stops_at(&looking(root), row).is_some(),
            "{what}"
        );
        refused_for_its_name(write::unstage_file(&looking(root), row), &what);
        if takes_hunks(row) {
            refused_for_its_name(write::unstage_hunk(&looking(root), row, 0), &what);
        }
    }
    assert_eq!(everything_git_sees(root), before);
}

#[test]
fn a_name_that_holds_the_mark_itself_is_acted_on_as_any_other() {
    let repo = repo_with(&[("a.txt", "a\n"), (READS_THE_SAME, "original\n")]);
    let root = repo.path();
    write(root, READS_THE_SAME, "my edits\n");
    let row = unstaged(root, READS_THE_SAME);
    write::stage_file(&looking(root), &row).unwrap();
    assert_eq!(text(in_index(root, READS_THE_SAME)), "my edits\n");
    write::unstage_file(&looking(root), &staged(root, READS_THE_SAME)).unwrap();
    write::discard_file(&looking(root), &unstaged(root, READS_THE_SAME)).unwrap();
    assert_eq!(text(on_disk(root, READS_THE_SAME)), "original\n");
    write(root, "u\u{fffd}.txt", "new\n");
    write::delete_untracked(&looking(root), "u\u{fffd}.txt").unwrap();
    assert!(!root.join("u\u{fffd}.txt").exists());
}

#[test]
fn an_untracked_file_whose_name_is_not_text_is_not_deleted_for_another() {
    use std::os::unix::ffi::OsStrExt;
    let repo = repo_with(&[("a.txt", "a\n")]);
    let root = repo.path();
    let not_text = root.join(std::ffi::OsStr::from_bytes(b"u\xff.txt"));
    if std::fs::write(&not_text, "not text\n").is_err() {
        return;
    }
    write(root, "u\u{fffd}.txt", "reads the same\n");
    let before = everything_git_sees(root);
    let why = write::delete_untracked(&looking(root), "u\u{fffd}.txt")
        .unwrap_err()
        .0;
    assert!(why.contains("is not the exact name"), "{why}");
    assert!(write::delete_stops_at(&looking(root), "u\u{fffd}.txt").is_some());
    assert!(not_text.exists() && root.join("u\u{fffd}.txt").exists());
    assert_eq!(everything_git_sees(root), before);
}

#[test]
fn a_commit_message_reaches_git_whole_however_long_and_however_it_is_spelled() {
    let repo = repo_with(&[("a.py", "x = 1\n")]);
    let p = repo.path();
    commits_as_test(p);
    write(p, "a.py", "x = 2\n");
    git(p, &["add", "a.py"]);
    let line = "e\u{301}te\u{301} 日本語 and a line long enough to add up\n";
    let body = line.repeat(200_000 / line.len() + 1);
    assert!(
        body.len() > 128 * 1024,
        "longer than Linux lets one argument be"
    );
    write::commit(&looking(p), "docs: a long message", &body).unwrap();
    let commit = git(p, &["cat-file", "commit", "HEAD"]);
    let (_, message) = commit.split_once("\n\n").expect("a message");
    assert_eq!(
        message,
        format!("docs: a long message\n\n{}\n", body.trim_end()),
        "every byte, the combining accents as typed"
    );
}

#[test]
fn git_run_in_a_folder_whose_own_repository_is_gone_never_reaches_the_one_around_it() {
    let nested = a_repository_inside_another();
    let (outer, inner) = (nested.outer.path(), nested.inner.as_path());
    commits_as_test(outer);
    let opened = git::discover(inner).unwrap();
    assert_eq!(git::discover(&inner.join("pkg")).unwrap().root, inner);
    let m = unstaged(inner, "m.txt");
    std::fs::remove_dir_all(inner.join(".git")).unwrap();
    write(outer, "outer.txt", "outer changed\n");
    git(outer, &["add", "outer.txt"]);
    let head = git(outer, &["rev-parse", "HEAD"]);

    let found = git::discover(inner).unwrap();
    assert_eq!(found.root, outer);
    assert!(!found.is_the_repository(&opened));
    let scratch = TempDir::new("as-opened");
    let as_opened = git::Looking::at(&opened, scratch.path());
    assert!(as_opened.run(&["status", "--porcelain"]).is_err());
    assert!(write::stage_file(&as_opened, &m).is_err());
    assert!(write::commit(&as_opened, "typed in the popup", "").is_err());
    assert!(git::branch::create(&as_opened, "feat").is_err());
    assert!(write::delete_untracked(&as_opened, "u.txt").is_err());
    assert_eq!(git(outer, &["rev-parse", "HEAD"]), head);
    assert_eq!(
        git(outer, &["diff", "--cached", "--name-only"]),
        "outer.txt\n"
    );
    assert_eq!(
        git(outer, &["branch", "--format=%(refname:short)"]),
        "main\n"
    );
    nested.every_file_of_the_inner_repository_is_there();

    let said = git::not_the_repository_opened(inner).0;
    assert_eq!(git::lead_for(&said), "");
    let folder = codemap::util::shown_name(&inner.to_string_lossy());
    assert_eq!(
        said,
        format!(
            "codeMap could not run git: the folder is no longer the repository that was opened · {folder}"
        )
    );
}

#[test]
fn a_repository_stays_the_one_opened_through_a_switch_an_amend_a_rebase_and_git_init_again() {
    let repo = repo_with(&[("a.txt", "a\n")]);
    let root = repo.path();
    commits_as_test(root);
    let opened = git::discover(root).unwrap();
    let still_the_one = || git::discover(root).unwrap().is_the_repository(&opened);

    git(root, &["checkout", "-q", "-b", "side"]);
    assert!(still_the_one(), "a switch");
    commit_file(root, "b.txt", "b\n", "on side");
    git(root, &["commit", "-q", "--amend", "-m", "amended"]);
    assert!(still_the_one(), "an amend");
    git(root, &["rebase", "-q", "--force-rebase", "main"]);
    assert!(still_the_one(), "a rebase");
    git(root, &["init", "-q"]);
    assert!(still_the_one(), "git init again");
    std::fs::rename(root.join(".git"), root.join("git-for-a-moment")).unwrap();
    std::fs::rename(root.join("git-for-a-moment"), root.join(".git")).unwrap();
    assert!(still_the_one(), ".git gone for a moment");

    let place = TempDir::new("checkouts-of-the-same");
    let linked = place.path().join("linked");
    let linked_s = linked.display().to_string();
    git(root, &["worktree", "add", "-q", "-b", "linked", &linked_s]);
    let checkout = git::discover(&linked).unwrap();
    assert!(!checkout.is_the_repository(&opened), "another checkout");
    assert!(checkout.is_the_repository(&checkout));
}

#[test]
fn a_linked_worktree_whose_git_file_names_another_repository_is_not_the_one_opened() {
    let mine = repo_with(&[("a.txt", "a\n")]);
    let theirs = repo_with(&[("b.txt", "b\n")]);
    let place = TempDir::new("repointed-worktree");
    let (here, there) = (place.path().join("here"), place.path().join("there"));
    for (repo, folder) in [(&mine, &here), (&theirs, &there)] {
        let folder_s = folder.display().to_string();
        git(repo.path(), &["worktree", "add", "-q", &folder_s]);
    }
    let opened = git::discover(&here).unwrap();
    let pointer = std::fs::read_to_string(there.join(".git")).unwrap();
    std::fs::write(here.join(".git"), pointer).unwrap();
    let found = git::discover(&here).unwrap();
    assert_eq!(found.root, opened.root, "the same folder");
    assert!(!found.is_the_repository(&opened));
}

#[test]
fn a_name_with_spaces_under_a_folder_named_like_a_file_is_staged_and_unstaged_alone() {
    let names = ["x", "x b/y ", "end "];
    let files: Vec<(&str, &str)> = names.iter().map(|name| (*name, "one\n")).collect();
    let repo = repo_with(&files);
    let p = repo.path();
    for name in names {
        write(p, name, "two\n");
    }
    let staged_now = |p: &Path| -> Vec<String> {
        status_of(p)
            .staged
            .iter()
            .map(|file| file.path.clone())
            .collect()
    };
    for name in ["x b/y ", "end "] {
        write::stage_file(&looking(p), &unstaged(p, name)).unwrap();
        assert_eq!(staged_now(p), [name], "staging {name:?}");
        write::unstage_file(&looking(p), &staged(p, name)).unwrap();
        assert_eq!(staged_now(p), none(), "unstaging {name:?}");
    }
    assert_eq!(text(in_index(p, "x")), "one\n");
    assert_eq!(text(on_disk(p, "x")), "two\n");
}

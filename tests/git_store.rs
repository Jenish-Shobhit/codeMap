mod common;

use codemap::git::{self, FileStatus};
use codemap::store::{PaneState, Store, Turn};
use common::*;

fn store_in(t: &TempDir) -> Store {
    Store::new(t.path().join("state"))
}

#[test]
fn discover_reports_root_head_and_branch() {
    let repo = repo_with(&[("src/app.py", "def main():\n    return 1\n")]);
    let info = git::discover(&repo.path().join("src")).unwrap();
    assert_eq!(info.root, repo.path());
    assert!(info.head.is_some());
    assert_eq!(info.branch.as_deref(), Some("main"));
    assert!(!info.is_empty());
    let files = git::list_files(&looking(repo.path())).unwrap();
    assert_eq!(files, vec![git::Listed::Path("src/app.py".into())]);
}

#[test]
fn not_a_repo_is_reported_as_none() {
    let t = TempDir::new("plain");
    write(t.path(), "a.py", "x = 1\n");
    match git::discover(t.path()) {
        Err(None) => {}
        other => panic!("expected not-a-repo, got {other:?}"),
    }
    assert_eq!(git::walk_files(t.path(), 100), vec!["a.py"]);
}

#[test]
fn a_walk_outside_git_follows_no_link_and_stops_at_its_depth() {
    let t = TempDir::new("plain-walk");
    write(t.path(), "a.py", "x = 1\n");
    write(t.path(), &format!("{}deep.py", "d/".repeat(40)), "y = 1\n");
    std::os::unix::fs::symlink(".", t.path().join("loop")).unwrap();
    std::os::unix::fs::symlink(".", t.path().join("again")).unwrap();
    assert_eq!(
        git::walk_files(t.path(), 100),
        vec!["a.py", "again", "loop"]
    );
}

#[test]
fn turn_diff_shows_only_the_turn() {
    let repo = repo_with(&[
        ("app.py", "def main():\n    return 1\n"),
        ("util.py", "def helper():\n    pass\n"),
    ]);
    let state = TempDir::new("state");
    let store = store_in(&state);
    write(repo.path(), "util.py", "def helper():\n    return 2\n");
    let info = git::discover(repo.path()).unwrap();
    let shadow = store.shadow(&info);

    let start = shadow.snapshot("turn 1 start").unwrap();
    write(
        repo.path(),
        "app.py",
        "def main():\n    return run()\n\ndef run():\n    return 1\n",
    );
    write(repo.path(), "pkg/new.py", "def added():\n    pass\n");
    let end = shadow.snapshot("turn 1 end").unwrap();

    let turn = shadow.diff(&start.commit, &end.commit).unwrap();
    let paths: Vec<&str> = turn.iter().map(|f| f.path.as_str()).collect();
    assert_eq!(
        paths,
        vec!["app.py", "pkg/new.py"],
        "util.py was the user's edit"
    );
    assert_eq!(turn[1].status, FileStatus::Added);
    assert_eq!(turn[0].mark_for_range(2, 4), Some('A'));
    assert_eq!(turn[0].mark_for_range(1, 5), Some('M'));

    let head = info.head.clone().unwrap();
    let since_head = shadow.diff(&head, &end.tree).unwrap();
    let paths: Vec<&str> = since_head.iter().map(|f| f.path.as_str()).collect();
    assert_eq!(paths, vec!["app.py", "pkg/new.py", "util.py"]);

    shadow
        .update_ref("refs/codemap/p1/1-start", &start.commit)
        .unwrap();
    assert!(shadow
        .refs()
        .contains(&"refs/codemap/p1/1-start".to_string()));
    let user_refs = common::git(repo.path(), &["for-each-ref", "--format=%(refname)"]);
    assert!(!user_refs.contains("codemap"));
}

#[test]
fn shadow_store_writes_nothing_into_the_repo() {
    let repo = repo_with(&[("a.py", "x = 1\n"), ("b/c.py", "def f():\n    pass\n")]);
    write(repo.path(), "a.py", "x = 2\n");
    write(repo.path(), "untracked.py", "y = 3\n");
    std::thread::sleep(std::time::Duration::from_millis(1100));
    let before = fingerprint(repo.path());

    let state = TempDir::new("state");
    let store = store_in(&state);
    let info = git::discover(repo.path()).unwrap();
    let shadow = store.shadow(&info);
    let a = shadow.snapshot("start").unwrap();
    write(repo.path(), "b/c.py", "def f():\n    return 1\n");
    let b = shadow.snapshot("end").unwrap();
    shadow
        .update_ref("refs/codemap/x/1-end", &b.commit)
        .unwrap();
    let _ = shadow.diff(&a.commit, &b.commit).unwrap();
    let _ = shadow.diff(info.head.as_deref().unwrap(), &b.tree).unwrap();
    let head_diff = git::diff_head(&info, &shadow.dir).unwrap();
    let paths: Vec<&str> = head_diff.iter().map(|f| f.path.as_str()).collect();
    assert_eq!(paths, vec!["a.py", "b/c.py", "untracked.py"]);
    assert_eq!(head_diff[2].status, FileStatus::Added);
    let _ = git::list_files(&looking(repo.path())).unwrap();
    let _ = git::graph::log(&looking(repo.path()), 100).unwrap();
    let _ = git::worktrees(&looking(repo.path())).unwrap();
    let _ = git::discover(repo.path()).unwrap();

    write(repo.path(), "b/c.py", "def f():\n    pass\n");
    let after = fingerprint(repo.path());
    assert_eq!(
        before.0, after.0,
        ".git changed: codeMap wrote into the repo"
    );
    assert_eq!(before.1, after.1, "git status changed");
    assert!(shadow.git_dir.join("index").is_file());
    assert!(!shadow.git_dir.join("objects/info/alternates").exists());
    let objects = std::fs::read_dir(shadow.git_dir.join("objects"))
        .unwrap()
        .count();
    assert!(objects > 2, "the shadow holds its own objects");
}

fn set_mtime(path: &std::path::Path, t: std::time::SystemTime) {
    std::fs::OpenOptions::new()
        .write(true)
        .open(path)
        .unwrap()
        .set_modified(t)
        .unwrap();
}

#[test]
fn since_head_sees_same_size_edits_from_the_second_the_index_was_written() {
    let repo = repo_with(&[("a.py", "x = 1\n"), ("b.py", "y = 1\n")]);
    let p = repo.path();
    git(p, &["config", "core.checkStat", "minimal"]);
    git(p, &["config", "core.trustctime", "false"]);
    let t = std::time::UNIX_EPOCH + std::time::Duration::from_secs(1_790_000_000);
    set_mtime(&p.join("a.py"), t);
    git(p, &["update-index", "--refresh"]);
    write(p, "a.py", "x = 2\n");
    set_mtime(&p.join("a.py"), t);
    set_mtime(&p.join(".git/index"), t);

    let state = TempDir::new("racy-state");
    let store = store_in(&state);
    let info = git::discover(p).unwrap();
    let diff = git::diff_head(&info, &store.shadow(&info).dir).unwrap();
    let paths: Vec<&str> = diff.iter().map(|f| f.path.as_str()).collect();
    assert_eq!(paths, vec!["a.py"]);
    assert_eq!(diff[0].status, FileStatus::Modified);
    assert_eq!(git(p, &["diff", "--name-only", "HEAD"]).trim(), "a.py");
}

#[test]
fn empty_repo_snapshots_against_the_empty_tree() {
    let t = TempDir::new("empty");
    common::git(t.path(), &["init", "-q"]);
    write(t.path(), "first.py", "def hello():\n    print('hi')\n");
    let info = git::discover(t.path()).unwrap();
    assert!(info.is_empty());
    let state = TempDir::new("state");
    let store = store_in(&state);
    let shadow = store.shadow(&info);
    let now = shadow.snapshot("now").unwrap();
    let empty = shadow.empty_tree().unwrap();
    let diff = shadow.diff(&empty, &now.tree).unwrap();
    assert_eq!(diff.len(), 1);
    assert_eq!(diff[0].status, FileStatus::Added);
    assert_eq!(
        git::graph::log(&looking(t.path()), 10)
            .unwrap_or_default()
            .len(),
        0
    );
}

#[test]
fn graph_of_branches_and_merge() {
    let repo = repo_with(&[("a.txt", "1\n")]);
    let p = repo.path();
    common::git(p, &["checkout", "-q", "-b", "feature"]);
    write(p, "b.txt", "2\n");
    common::git(p, &["add", "-A"]);
    common::git(p, &["commit", "-q", "-m", "feature work"]);
    common::git(p, &["checkout", "-q", "main"]);
    write(p, "c.txt", "3\n");
    common::git(p, &["add", "-A"]);
    common::git(p, &["commit", "-q", "-m", "main work"]);
    common::git(
        p,
        &["merge", "-q", "--no-ff", "feature", "-m", "merge feature"],
    );
    common::git(p, &["tag", "v0.1.0"]);

    let commits = git::graph::log(&looking(p), 100).unwrap();
    assert_eq!(commits.len(), 4);
    assert!(commits[0].is_head());
    assert!(commits[0].labels().iter().any(|l| l == "main"));
    assert!(commits[0].labels().iter().any(|l| l == "tag: v0.1.0"));
    assert_eq!(commits[0].parents.len(), 2);
    let rows = git::graph::layout(&commits);
    let text: Vec<String> = rows.iter().map(|r| r.text()).collect();
    assert_eq!(text.len(), 4, "one row per commit");
    assert_eq!(text[0], "●──╮");
    assert_eq!(text[3], "●──╯");
    assert!(
        git::graph::check::problems(&commits, &rows).is_empty(),
        "{text:?}"
    );

    let merge_files = git::show_commit(&looking(p), &commits[0].sha).unwrap();
    assert_eq!(merge_files.len(), 1);
    assert_eq!(merge_files[0].path, "b.txt");
}

#[test]
fn worktrees_are_listed() {
    let repo = repo_with(&[("a.txt", "1\n")]);
    let wt = TempDir::new("wt");
    let wt_path = wt.path().join("feature-wt");
    common::git(
        repo.path(),
        &[
            "worktree",
            "add",
            "-q",
            "-b",
            "agent-branch",
            wt_path.to_str().unwrap(),
        ],
    );
    let list = git::worktrees(&looking(repo.path())).unwrap();
    assert_eq!(list.len(), 2);
    assert_eq!(list[1].branch.as_deref(), Some("agent-branch"));
    let info = git::discover(&wt_path).unwrap();
    assert_eq!(info.root, wt_path.canonicalize().unwrap());
    assert_eq!(info.common_dir, repo.path().join(".git"));
    let before = fingerprint(repo.path());
    let state = TempDir::new("state");
    let shadow = store_in(&state).shadow(&info);
    write(&wt_path, "agent.py", "x = 1\n");
    let snap = shadow.snapshot("wt").unwrap();
    assert!(!snap.tree.is_empty());
    std::fs::remove_file(wt_path.join("agent.py")).unwrap();
    let after = fingerprint(repo.path());
    assert_eq!(before.0, after.0);
}

#[test]
fn pane_state_round_trips() {
    let state = TempDir::new("state");
    let store = store_in(&state);
    let key = PaneState::key_for(Some("term_1"), "w1:p1", Some("claude"));
    let mut pane = store.load_pane(&key);
    assert!(pane.turns.is_empty());
    pane.pane_id = "w1:p1".into();
    pane.terminal_id = Some("term_1".into());
    pane.updated = 5;
    pane.turns.push(Turn {
        n: 1,
        repo_root: "/r".into(),
        open: true,
        ..Default::default()
    });
    store.save_pane(&pane).unwrap();
    let loaded = store.load_pane(&key);
    assert_eq!(loaded, pane);
    assert_eq!(store.panes_for_repo(std::path::Path::new("/r")).len(), 1);
    assert!(store
        .panes_for_repo(std::path::Path::new("/other"))
        .is_empty());
}

#[test]
fn a_snapshot_does_not_wait_on_an_exclude_file_that_is_a_pipe() {
    let repo = repo_with(&[("app.py", "x = 1\n")]);
    let exclude = repo.path().join(".git/info/exclude");
    let _ = std::fs::remove_file(&exclude);
    std::fs::create_dir_all(exclude.parent().unwrap()).unwrap();
    let made = std::process::Command::new("mkfifo")
        .arg(&exclude)
        .status()
        .unwrap();
    assert!(made.success());
    let state = TempDir::new("state");
    let root = repo.path().to_path_buf();
    let base = state.path().to_path_buf();
    let (tx, rx) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        let info = git::discover(&root).unwrap();
        let shadow = Store::new(&base).shadow(&info);
        let _ = tx.send(shadow.snapshot("turn 1 start").map(|_| ()));
    });
    let done = rx
        .recv_timeout(std::time::Duration::from_secs(20))
        .expect("the snapshot is taken in time");
    assert!(done.is_ok(), "{done:?}");
}

fn socket_at(path: &std::path::Path) -> std::os::unix::net::UnixListener {
    let short = std::env::temp_dir().join(format!("cm{}.s", std::process::id()));
    let _ = std::fs::remove_file(&short);
    let listener = std::os::unix::net::UnixListener::bind(&short).unwrap();
    std::fs::rename(&short, path).unwrap();
    listener
}

fn described(entry: &codemap::files::Entry, head: &str) -> String {
    use codemap::files::Entry;
    match entry {
        Entry::File => "file".to_string(),
        Entry::Link(link) => format!("link {} {:?}", link.target, link.leads),
        Entry::Submodule(at) if at == head => "submodule at HEAD".to_string(),
        Entry::Submodule(at) => format!("submodule {at}"),
        Entry::Repository => "a repository of its own".to_string(),
        Entry::Unreadable(why) => format!("cannot be read ({why})"),
        Entry::Pipe => "pipe".to_string(),
        Entry::Socket => "socket".to_string(),
        Entry::Device => "device".to_string(),
    }
}

#[test]
fn the_listing_marks_every_kind_of_entry_without_following_links() {
    let outside = TempDir::new("outside");
    write(outside.path(), "secret.txt", "secret\n");
    let secret = outside.path().join("secret.txt");
    let repo = repo_with(&[
        ("a.txt", "a\n"),
        ("linkdir/inner.txt", "inner\n"),
        ("deleted.txt", "soon gone\n"),
        ("became-a-folder", "a file at first\n"),
        (".gitignore", "*.ignored\n"),
    ]);
    let root = repo.path();
    for (name, target) in [
        ("to-file", "a.txt"),
        ("to-folder", "linkdir"),
        ("to-nothing", "nowhere"),
        ("to-outside", secret.to_str().unwrap()),
        ("to-itself", "."),
    ] {
        std::os::unix::fs::symlink(target, root.join(name)).unwrap();
    }
    for pipe in [
        "fifo",
        "linkdir/fifo",
        "quiet.ignored",
        ":(literal)odd.ignored",
    ] {
        let made = std::process::Command::new("mkfifo")
            .arg(root.join(pipe))
            .status()
            .unwrap();
        assert!(made.success());
    }
    let _listening = socket_at(&root.join("sock"));
    std::fs::remove_file(root.join("deleted.txt")).unwrap();
    std::fs::remove_file(root.join("became-a-folder")).unwrap();
    write(root, "became-a-folder/inside.txt", "inside\n");
    let head = git(root, &["rev-parse", "HEAD"]).trim().to_string();
    let gitlink = format!("160000,{head},vendor/lib");
    git(root, &["update-index", "--add", "--cacheinfo", &gitlink]);
    std::fs::create_dir_all(root.join("vendor/lib")).unwrap();
    write(root, "nested/README", "nested\n");
    git(&root.join("nested"), &["init", "-q"]);
    let base = root.to_path_buf();
    let (tx, rx) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        let _ = tx.send(codemap::files::listing(&base, Some(&looking(&base))));
    });
    let mut listed = rx
        .recv_timeout(std::time::Duration::from_secs(20))
        .expect("the listing opens no pipe");
    listed.sort_by(|a, b| a.0.cmp(&b.0));
    let shown: Vec<(&str, String)> = listed
        .iter()
        .map(|(path, entry)| (path.as_str(), described(entry, &head)))
        .collect();
    let to_outside = format!("link {} File", secret.display());
    assert_eq!(
        shown,
        [
            (".gitignore", "file".to_string()),
            ("a.txt", "file".to_string()),
            ("became-a-folder/inside.txt", "file".to_string()),
            ("fifo", "pipe".to_string()),
            ("linkdir/fifo", "pipe".to_string()),
            ("linkdir/inner.txt", "file".to_string()),
            ("nested", "a repository of its own".to_string()),
            ("sock", "socket".to_string()),
            ("to-file", "link a.txt File".to_string()),
            ("to-folder", "link linkdir Folder".to_string()),
            ("to-itself", "link . Folder".to_string()),
            ("to-nothing", "link nowhere Nothing".to_string()),
            ("to-outside", to_outside),
            ("vendor/lib", "submodule at HEAD".to_string()),
        ]
    );
}

fn listed_with_words(root: &std::path::Path, tracked: bool) -> Vec<(String, String)> {
    let looked = tracked.then(|| looking(root));
    let mut listed = codemap::files::listing(root, looked.as_deref());
    listed.sort_by(|a, b| a.0.cmp(&b.0));
    listed
        .into_iter()
        .map(|(path, entry)| (path, described(&entry, "")))
        .collect()
}

fn plain(path: &str) -> (String, String) {
    (path.to_string(), "file".to_string())
}

fn not_read(path: &str) -> (String, String) {
    (
        path.to_string(),
        "cannot be read (no permission)".to_string(),
    )
}

#[test]
fn a_folder_that_cannot_be_read_is_listed_and_counted_as_no_files() {
    let repo = repo_with(&[
        ("a.txt", "a\n"),
        ("tracked/in.txt", "in\n"),
        (".gitignore", "ignored-locked/\n"),
    ]);
    let root = repo.path();
    for file in [
        "locked/hidden.txt",
        "deep/er/locked/hidden.txt",
        "ignored-locked/hidden.txt",
        "open/b.txt",
    ] {
        write(root, file, "x\n");
    }
    let mut guards = Vec::new();
    for folder in ["locked", "deep/er/locked", "ignored-locked", "tracked"] {
        match NoPermission::on(&root.join(folder)) {
            Some(guard) => guards.push(guard),
            None => return,
        }
    }
    let listed = listed_with_words(root, true);
    assert_eq!(
        listed,
        [
            plain(".gitignore"),
            plain("a.txt"),
            not_read("deep/er/locked"),
            not_read("locked"),
            plain("open/b.txt"),
            plain("tracked/in.txt"),
        ]
    );
    let tree = codemap::files::Tree::of(codemap::files::listing(root, Some(&looking(root))));
    assert_eq!(tree.len(), 4);
    assert_eq!(tree.count_under("deep"), 0);
    assert_eq!(tree.unread_folders_under("deep"), 1);
    assert_eq!(tree.count_under(""), 4);
    assert!(tree
        .matches("locked")
        .iter()
        .any(|row| row.path == "locked"));
    let refused = codemap::files::refusal(&root.join("locked"), "edit");
    assert_eq!(
        refused.as_deref(),
        Some("locked cannot be read (no permission) · nothing to edit")
    );
    drop(guards);
}

#[test]
fn a_plain_folder_lists_a_folder_it_cannot_read_beside_the_rest() {
    let t = TempDir::new("plain-unread");
    for file in ["a.txt", "locked/hidden.txt", "open/b.txt"] {
        write(t.path(), file, "x\n");
    }
    let Some(guard) = NoPermission::on(&t.path().join("locked")) else {
        return;
    };
    assert_eq!(
        listed_with_words(t.path(), false),
        [plain("a.txt"), not_read("locked"), plain("open/b.txt")]
    );
    assert_eq!(git::walk_files(t.path(), 100), ["a.txt", "open/b.txt"]);
    drop(guard);
}

#[test]
fn a_repository_inside_that_is_not_tracked_reads_apart_from_a_submodule() {
    let repo = repo_with(&[("a.txt", "a\n")]);
    let root = repo.path();
    let head = git(root, &["rev-parse", "HEAD"]).trim().to_string();
    write(root, "nested/n.txt", "n\n");
    git(&root.join("nested"), &["init", "-q"]);
    let gitlink = format!("160000,{head},vendor/lib");
    git(root, &["update-index", "--add", "--cacheinfo", &gitlink]);
    std::fs::create_dir_all(root.join("vendor/lib")).unwrap();
    write(root, "plain/p.txt", "p\n");
    let mut listed = codemap::files::listing(root, Some(&looking(root)));
    listed.sort_by(|a, b| a.0.cmp(&b.0));
    let shown: Vec<(&str, String)> = listed
        .iter()
        .map(|(path, entry)| (path.as_str(), described(entry, &head)))
        .collect();
    assert_eq!(
        shown,
        [
            ("a.txt", "file".to_string()),
            ("nested", "a repository of its own".to_string()),
            ("plain/p.txt", "file".to_string()),
            ("vendor/lib", "submodule at HEAD".to_string()),
        ]
    );
}

fn names_under(folder: &std::path::Path) -> Vec<String> {
    let mut names: Vec<String> = std::fs::read_dir(folder)
        .map(|entries| {
            entries
                .flatten()
                .map(|entry| entry.file_name().to_string_lossy().into_owned())
                .collect()
        })
        .unwrap_or_default();
    names.sort();
    names
}

#[test]
fn the_index_copies_a_popup_kept_are_removed_when_it_ends_and_a_read_after_makes_them_again() {
    let repo = repo_with(&[("a.py", "x = 1\n"), ("b.py", "y = 1\n")]);
    write(repo.path(), "a.py", "x = 2\n");
    let state = TempDir::new("forget-state");
    let store = store_in(&state);
    let info = git::discover(repo.path()).unwrap();
    let scratch = store.shadow(&info).dir;
    let copies = scratch.join("index-copies");
    let read = || {
        let status = git::status(&info, &scratch).unwrap();
        let paths: Vec<String> = status.unstaged.iter().map(|f| f.path.clone()).collect();
        assert_eq!(paths, ["a.py"]);
    };
    read();
    let ours = std::process::id();
    let made = names_under(&copies);
    let serial = made[0].rsplit('.').next().unwrap();
    assert_eq!(
        made,
        [
            format!("index.kept.{ours}.{serial}"),
            format!("index.source.{ours}.{serial}"),
            format!("objects.{ours}")
        ]
    );
    git::remove_this_popups_index_copies_under(state.path());
    assert!(
        names_under(&copies).is_empty(),
        "{:?}",
        names_under(&copies)
    );
    read();
    assert_eq!(names_under(&copies).len(), 3, "{:?}", names_under(&copies));
}

#[test]
fn a_turn_and_the_files_read_the_objects_of_a_repository_whose_path_holds_a_colon() {
    let holder = TempDir::new("colon-store");
    let root = holder.path().join("one:two");
    std::fs::create_dir_all(&root).unwrap();
    git(&root, &["init", "-q"]);
    write(&root, "a.py", "x = 1\n");
    write(&root, "b.py", "y = 1\n");
    git(&root, &["add", "-A"]);
    git(&root, &["commit", "-q", "-m", "initial"]);
    let state = TempDir::new("colon-store-state");
    let store = store_in(&state);
    let info = git::discover(&root).unwrap();
    let shadow = store.shadow(&info);
    let start = shadow.snapshot("start").unwrap();
    write(&root, "a.py", "x = 2\n");
    write(&root, "c.py", "z = 1\n");
    let end = shadow.snapshot("end").unwrap();
    let head = info.head.clone().unwrap();
    for (from, to, changed) in [
        (head.as_str(), end.tree.as_str(), vec!["a.py", "c.py"]),
        (start.tree.as_str(), end.tree.as_str(), vec!["a.py", "c.py"]),
        (head.as_str(), start.tree.as_str(), vec![]),
    ] {
        let diff = shadow.diff(from, to).unwrap();
        let paths: Vec<&str> = diff.iter().map(|file| file.path.as_str()).collect();
        assert_eq!(paths, changed, "{from} to {to}");
    }
    assert_eq!(shadow.read_file(&head, "a.py").as_deref(), Some("x = 1\n"));
    let listed = listed_with_words(&root, true);
    let names: Vec<&str> = listed.iter().map(|(name, _)| name.as_str()).collect();
    assert_eq!(names, ["a.py", "b.py", "c.py"]);
    let looking = store.looking(&info);
    let commits = git::graph::log(&looking, 10).unwrap();
    assert_eq!(commits.len(), 1);
    assert_eq!(commits[0].sha, head);
}

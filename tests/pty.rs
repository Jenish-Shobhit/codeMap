mod common;

use std::time::Duration;

use codemap::app::{App, View};
use codemap::keys;
use codemap::open::Browser;
use codemap::settings::{self, Platform, Settings};
use common::keys_box::{
    every_listed_key_does_something, held_with_alt_or_ctrl, keys_size, named, rows_of, screen_of,
    with_keys_size, Pressed, Step,
};
use common::pty::*;
use common::*;
use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};

fn press(p: &mut Pty, key: &[u8], expect: &str) {
    let from = p.len();
    p.send(key);
    assert!(
        p.wait_for(expect, from, NEVER).is_some(),
        "after {:?} expected {expect:?}; screen:\n{}",
        String::from_utf8_lossy(key),
        p.screen()
    );
}

fn wait_for_all(p: &Pty, needles: &[&str]) -> String {
    let deadline = std::time::Instant::now() + NEVER;
    loop {
        let screen = p.screen();
        let missing: Vec<&&str> = needles.iter().filter(|n| !screen.contains(**n)).collect();
        if missing.is_empty() {
            return screen;
        }
        assert!(
            std::time::Instant::now() < deadline,
            "missing {missing:?}\n{screen}"
        );
        std::thread::sleep(Duration::from_millis(3));
    }
}

fn press_until_gone(p: &mut Pty, key: &[u8], gone: &str) {
    p.send(key);
    let deadline = std::time::Instant::now() + NEVER;
    while p.screen().contains(gone) {
        assert!(
            std::time::Instant::now() < deadline,
            "after {:?} {gone:?} is still shown; screen:\n{}",
            String::from_utf8_lossy(key),
            p.screen()
        );
        std::thread::sleep(Duration::from_millis(3));
    }
}

#[test]
fn keys_first_paint_and_escape() {
    let pm = panemorph_repo();
    let trace = pm.state.path().join("trace.txt");
    let cfg = pm.state.path().join("herdr-config.toml");
    std::fs::write(&cfg, "[theme]\nname = \"dracula\"\n").unwrap();
    let state = pm.state.path().display().to_string();
    let trace_s = trace.display().to_string();
    let cfg_s = cfg.display().to_string();
    let root = pm.root.display().to_string();
    let mut p = spawn(
        &[&root],
        &[
            ("CODEMAP_STATE_DIR", &state),
            ("CODEMAP_TRACE_FILE", &trace_s),
            ("HERDR_CONFIG_PATH", &cfg_s),
        ],
        160,
        50,
    );
    let painted = p.wait_for("history", 0, NEVER).expect("first paint");
    p.wait_for("since HEAD", 0, NEVER).expect("changes content");
    press(&mut p, b"}", "open_selector.py");
    press(&mut p, b" ", "✓ reviewed");
    press(&mut p, b"3", "history · 4 commits · all branches");
    press(&mut p, b"1", "not staged · 3");
    press(&mut p, b"2", "since HEAD");
    press(&mut p, b"?", "type the comments into the agent's prompt");
    p.send(b"\x1b");
    std::thread::sleep(Duration::from_millis(150));
    assert!(
        p.child.try_wait().unwrap().is_none(),
        "Esc on help must not quit"
    );
    p.send(b"\x1b");
    let status = p.wait_exit(NEVER).expect("Esc closes the popup");
    assert!(status.success());
    assert!(
        p.wait_for_written("\x1b[?1049l", NEVER),
        "left the alternate screen"
    );
    assert!(p.wait_for_written("\x1b[?25h", NEVER), "cursor shown again");

    let first_byte = p
        .first_byte
        .lock()
        .unwrap()
        .unwrap()
        .duration_since(p.started);
    let trace = std::fs::read_to_string(&trace).unwrap_or_default();
    let first_paint_ms: f64 = trace
        .split("first paint ")
        .nth(1)
        .and_then(|s| s.split(' ').next())
        .and_then(|s| s.parse().ok())
        .expect("trace records first paint");
    println!(
        "pty: first byte {:.1} ms, tabs visible {:.1} ms, in-process first paint {:.1} ms ({})",
        first_byte.as_secs_f64() * 1000.0,
        painted.as_secs_f64() * 1000.0,
        first_paint_ms,
        trace.trim()
    );
    assert!(first_paint_ms < 150.0, "first paint {first_paint_ms} ms");
    assert!(
        painted < Duration::from_millis(1500),
        "frame visible after {painted:?}"
    );
}

#[test]
fn history_opens_a_commit_steps_into_its_diff_and_finds_a_commit() {
    let pm = panemorph_repo();
    let state = pm.state.path().display().to_string();
    let root = pm.root.display().to_string();
    let mut p = spawn(
        &[&root, "--view", "history"],
        &[("CODEMAP_STATE_DIR", &state)],
        150,
        44,
    );
    p.wait_for("history · 4 commits · all branches", 0, NEVER)
        .expect("the history");
    wait_for_all(&p, &["◉──╮", "│  ●", "●──╯", " v0.1.0 ", "1 file"]);
    press(&mut p, b"jj", "4 files");
    press_until_gone(&mut p, b"\r", "history · 4 commits");
    wait_for_all(
        &p,
        &[" ab0eaac   v0.1.0", "panemorph/actions/__init__.py   +2"],
    );
    press(&mut p, b"j", "panemorph/actions/extract.py   +27");
    press(&mut p, b"j", "panemorph/actions/open_selector.py   +64");
    p.send(b"\t");
    press_until_gone(&mut p, b"j", "@@ lines 1–64");
    press(&mut p, b"\x7f", "history · 4 commits · all branches");
    press(&mut p, b"/", "pick");
    press(&mut p, b"describe", "matches · 1");
    press(&mut p, b"\r", "history · 4 commits · all branches");
    wait_for_all(&p, &["2144159 · Test · "]);
    assert!(
        p.text().contains("\x1b[?2004h"),
        "history asks the terminal to mark pasted text"
    );
    press(&mut p, b"/", "pick");
    press(&mut p, b"\x1b[200~pane\nworkflows\x1b[201~", "matches · 1");
    press(&mut p, b"\r", "history · 4 commits · all branches");
    wait_for_all(&p, &["ab0eaac · Test · "]);
    p.send(b"q");
    assert!(p.wait_exit(NEVER).expect("q quits").success());
}

#[test]
fn files_popup_finds_a_file_and_previews_it() {
    let pm = panemorph_repo();
    let state = pm.state.path().display().to_string();
    let root = pm.root.display().to_string();
    let mut p = spawn(
        &[&root, "--view", "files"],
        &[("CODEMAP_STATE_DIR", &state)],
        150,
        44,
    );
    p.wait_for("files · 11", 0, NEVER).expect("the tree");
    press(&mut p, b"/", "pick");
    press(&mut p, b"topology", "matches");
    press(&mut p, b"\r", "files · 11");
    press(&mut p, b"h", "10 files");
    p.send(b"q");
    assert!(p.wait_exit(NEVER).expect("q quits").success());
}

#[test]
fn status_tab_shows_what_is_staged_and_what_is_not() {
    let repo = repo_with(&[
        ("app.py", "def main():\n    return 1\n"),
        ("util.py", "def helper():\n    pass\n"),
        ("docs/guide.md", "# Guide\n"),
    ]);
    let root = repo.path();
    write(root, "app.py", "def main():\n    return 2\n");
    write(root, "docs/guide.md", "# Guide\n\nRun it.\n");
    git(root, &["add", "app.py", "docs/guide.md"]);
    write(root, "util.py", "def helper():\n    return 3\n");
    let before = (fingerprint(root), tree_bytes(root));
    let state = TempDir::new("pty-status-state");
    let state_s = state.path().display().to_string();
    let root_s = root.display().to_string();
    let mut p = spawn(
        &[&root_s, "--view", "status"],
        &[("CODEMAP_STATE_DIR", &state_s)],
        120,
        30,
    );
    p.wait_for("not staged · 1", 0, NEVER)
        .expect("the not staged group");
    let screen = p.screen();
    for needle in [
        " status   review   history ",
        " staged · 2",
        "M app.py",
        "M guide.md",
        "M util.py",
        "app.py   +1 −1    staged",
    ] {
        assert!(screen.contains(needle), "missing {needle:?}\n{screen}");
    }
    press(&mut p, b"G", "util.py   +1 −1    not staged");
    press(&mut p, b"\t", "hunk 1 of 1");
    press(&mut p, b"]", "hunk 1 of 1");
    press(
        &mut p,
        b"x",
        "discard 2 changed lines in util.py (hunk 1 of 1)?",
    );
    press(&mut p, b"\r", "nothing discarded");
    press(&mut p, b"c", "commit to main");
    press(&mut p, b"not yet", "subject  not yet");
    press_until_gone(&mut p, b"\x1b", "subject  not yet");
    assert!(
        p.screen().contains("hunk 1 of 1"),
        "still in the diff\n{}",
        p.screen()
    );
    p.send(b"\x1b");
    std::thread::sleep(Duration::from_millis(150));
    assert!(
        p.child.try_wait().unwrap().is_none(),
        "Esc in the diff goes back to the list"
    );
    press(&mut p, b"2", "since HEAD");
    p.send(b"q");
    assert!(p.wait_exit(NEVER).expect("q quits").success());
    let after = (fingerprint(root), tree_bytes(root));
    assert_eq!(
        before.0 .0, after.0 .0,
        ".git changed while the popup was open"
    );
    assert_eq!(before.0 .1, after.0 .1, "git status changed");
    assert_eq!(before.1, after.1, "the working tree changed");
}

#[test]
fn status_tab_stages_a_file_and_commits_it() {
    let repo = repo_with(&[
        ("app.py", "def main():\n    return 1\n"),
        ("util.py", "def helper():\n    pass\n"),
    ]);
    let root = repo.path();
    commits_as_test(root);
    write(root, "app.py", "def main():\n    return 2\n");
    write(root, "util.py", "def helper():\n    return 3\n");
    let state = TempDir::new("pty-commit-state");
    let state_s = state.path().display().to_string();
    let root_s = root.display().to_string();
    let mut p = spawn(
        &[&root_s, "--view", "status"],
        &[("CODEMAP_STATE_DIR", &state_s)],
        120,
        30,
    );
    p.wait_for("not staged · 2", 0, NEVER)
        .expect("the not staged group");
    assert!(p.screen().contains("app.py   +1 −1    not staged"));
    assert!(
        p.text().contains("\x1b[?2004h"),
        "the status tab asks the terminal to mark pasted text"
    );
    press(&mut p, b" ", "staged app.py");
    assert!(p.screen().contains(" staged · 1"), "{}", p.screen());
    assert_eq!(
        git(root, &["status", "--porcelain=v1"]),
        "M  app.py\n M util.py\n"
    );

    p.send(b"\x1b[200~xy\x1b[201~");
    press(&mut p, b"?", "stage or unstage the file");
    press_until_gone(&mut p, b"\x1b", "stage or unstage the file");
    assert_eq!(
        std::fs::read_to_string(root.join("util.py")).unwrap(),
        "def helper():\n    return 3\n",
        "a pasted x and y discard nothing"
    );

    press(&mut p, b"c", "1 file staged");
    assert!(p.screen().contains("commit to main"), "{}", p.screen());
    press(&mut p, b"fix: return two", "subject  fix: return two");
    press(&mut p, b"\r", "committed ");
    let screen = p.screen();
    assert!(!screen.contains("commit to main"), "{screen}");
    assert!(screen.contains(" staged · 0"), "{screen}");
    assert!(screen.contains(" not staged · 1"), "{screen}");
    assert_eq!(
        git(root, &["log", "--format=%an <%ae> %s"]),
        "Test <test@example.com> fix: return two\nTest <test@example.com> initial\n"
    );
    assert_eq!(
        git(root, &["show", "--format=", "--name-only", "HEAD"]),
        "app.py\n"
    );
    assert_eq!(git(root, &["status", "--porcelain=v1"]), " M util.py\n");
    let short = git(root, &["rev-parse", "--short", "HEAD"]);
    assert!(
        screen.contains(&format!("committed {} fix: return two", short.trim())),
        "{screen}"
    );
    press(&mut p, b"3", "fix: return two");
    p.send(b"q");
    assert!(p.wait_exit(NEVER).expect("q quits").success());
    assert!(
        p.wait_for_written("\x1b[?2004l", NEVER),
        "paste marking is off again"
    );
}

#[test]
fn branches_tab_creates_a_branch_switches_back_and_deletes_it() {
    let remoted = repo_with_origin();
    let root = remoted.root.as_path();
    let state = TempDir::new("pty-branches-state");
    let bin = TempDir::new("pty-branches-gh");
    let gh = gh_printing(bin.path(), "[]");
    let state_s = state.path().display().to_string();
    let root_s = root.display().to_string();
    let gh_s = gh.program.display().to_string();
    let branches = || git(root, &["branch", "--format=%(refname:short)"]);
    let current = || git(root, &["branch", "--show-current"]);
    let mut p = spawn(
        &[&root_s, "--view", "branches"],
        &[("CODEMAP_STATE_DIR", &state_s), ("CODEMAP_GH", &gh_s)],
        120,
        30,
    );
    p.wait_for("pull request  none", 0, NEVER)
        .expect("the branches and what the fake gh printed");
    let screen = p.screen();
    for needle in [
        " status   review   history   branches ",
        " local · 1",
        " ● main",
        " origin · 1 branch",
        "main   current branch",
        "upstream      origin/main · in step",
    ] {
        assert!(screen.contains(needle), "missing {needle:?}\n{screen}");
    }
    assert!(
        p.text().contains("\x1b[?2004h"),
        "the branches tab asks the terminal to mark pasted text"
    );

    press(&mut p, b"n", "new branch from main ›");
    press(&mut p, b"feat/typed", "› feat/typed");
    assert_eq!(branches(), "main\n", "typing creates nothing");
    press(
        &mut p,
        b"\r",
        "created feat/typed from main and switched to it",
    );
    assert_eq!(branches(), "feat/typed\nmain\n");
    assert_eq!(current(), "feat/typed\n");
    let screen = p.screen();
    assert!(screen.contains(" local · 2"), "{screen}");
    assert!(screen.contains(" ● feat/typed"), "{screen}");

    press(&mut p, b"j", "upstream      origin/main · in step");
    press(&mut p, b"\r", "switched to main");
    assert_eq!(current(), "main\n");

    press(&mut p, b"k", "upstream      none");
    press(&mut p, b"D", "delete the branch feat/typed?");
    press(&mut p, b"\x1b[200~y\x1b[201~", "nothing deleted");
    assert_eq!(
        branches(),
        "feat/typed\nmain\n",
        "a pasted y deletes nothing"
    );
    press(&mut p, b"D", "delete the branch feat/typed?");
    press(&mut p, b"\r", "nothing deleted");
    press(&mut p, b"D", "y deletes");
    press(&mut p, b"y", "deleted feat/typed");
    assert_eq!(branches(), "main\n");
    assert_eq!(current(), "main\n");
    let screen = p.screen();
    assert!(screen.contains(" local · 1"), "{screen}");
    assert!(!screen.contains("delete the branch"), "{screen}");

    press(&mut p, b"1", "nothing to commit, working tree clean");
    p.send(b"q");
    assert!(p.wait_exit(NEVER).expect("q quits").success());
    assert!(
        p.wait_for_written("\x1b[?2004l", NEVER),
        "paste marking is off again"
    );
    assert_eq!(
        git(&remoted.origin, &["branch", "--format=%(refname:short)"]),
        "main\n",
        "the remote was never written to"
    );
}

fn marked_worktree(screen: &str) -> String {
    let marked: Vec<&str> = screen
        .lines()
        .filter_map(|line| line.strip_prefix(" ● "))
        .filter_map(|line| line.split_whitespace().next())
        .collect();
    assert_eq!(marked.len(), 1, "one worktree is marked\n{screen}");
    marked[0].rsplit('/').next().unwrap().to_string()
}

#[test]
fn worktrees_tab_jumps_to_another_worktree_and_shows_its_status() {
    let repo = worktrees_repo();
    let before = untouched(&repo);
    let state = TempDir::new("pty-worktrees-state");
    let state_s = state.path().display().to_string();
    let root_s = repo.main.display().to_string();
    let mut p = spawn(
        &[&root_s, "--view", "worktrees"],
        &[("CODEMAP_STATE_DIR", &state_s)],
        140,
        30,
    );
    let screen = wait_for_all(
        &p,
        &[
            " status   review   history   branches   worktrees ",
            " worktrees · 4",
            "      main   2 files +5 −2",
            "      docs   2 files +4",
            "      gone   folder missing",
            "every tab shows this worktree",
            "? notes.md                  +3",
        ],
    );
    assert_eq!(marked_worktree(&screen), "work");
    assert!(
        p.text().contains("\x1b[?2004h"),
        "every tab asks the terminal to mark pasted text, so a paste is never read as keys"
    );

    press(&mut p, b"j", "enter shows this worktree in every tab");
    assert!(p.screen().contains("A examples/first.md         +2"));
    press(&mut p, b"\r", "every tab now shows ");
    p.wait_for("every tab shows this worktree", 0, NEVER)
        .expect("the list again, marked on the other worktree");
    let screen = p.screen();
    assert!(screen.contains("branch        docs"), "{screen}");
    assert_eq!(marked_worktree(&screen), "docs");

    press(&mut p, b"1", "examples/first.md   +2    staged");
    let screen = wait_for_all(
        &p,
        &[
            " staged · 1",
            "A first.md",
            " not staged · 1",
            "M guide.md",
            "examples/first.md   +2    staged",
        ],
    );
    assert!(
        !screen.contains("notes.md") && !screen.contains("app.py"),
        "the files of the worktree it came from\n{screen}"
    );

    press(&mut p, b"5", "worktrees · 4");
    press(&mut p, b"\r", "already showing ");
    press(&mut p, b"g", "enter shows this worktree in every tab");
    press(&mut p, b"\r", "every tab now shows ");
    p.wait_for("every tab shows this worktree", 0, NEVER)
        .expect("back on the first worktree");
    assert_eq!(marked_worktree(&p.screen()), "work");
    press(&mut p, b"1", "app.py   +1 −1    staged");
    let screen = wait_for_all(&p, &["app.py   +1 −1    staged", "? notes.md"]);
    assert!(!screen.contains("guide.md"), "{screen}");
    p.send(b"q");
    assert!(p.wait_exit(NEVER).expect("q quits").success());
    assert_eq!(
        before,
        untouched(&repo),
        "a worktree changed while the popup was open"
    );
}

#[test]
fn q_quits_and_ctrl_c_quits() {
    let t = TempDir::new("pty-small");
    write(t.path(), "a.py", "def f():\n    return 1\n");
    let root = t.path().display().to_string();
    let state = t.path().join(".st").display().to_string();
    let mut p = spawn(&[&root], &[("CODEMAP_STATE_DIR", &state)], 100, 30);
    p.wait_for("not a git repository", 0, NEVER)
        .expect("a plain folder");
    p.send(b"q");
    assert!(p.wait_exit(NEVER).expect("q quits").success());

    let mut p = spawn(&[&root], &[("CODEMAP_STATE_DIR", &state)], 100, 30);
    p.wait_for("not a git repository", 0, NEVER)
        .expect("a plain folder");
    p.send(b"\x03");
    assert!(p.wait_exit(NEVER).is_some(), "ctrl-c quits");
}

#[test]
#[ignore]
fn smoke_own_repo() {
    let state = TempDir::new("smoke-state");
    let state_s = state.path().display().to_string();
    let root = env!("CARGO_MANIFEST_DIR");
    let trace = state.path().join("trace.txt");
    let trace_s = trace.display().to_string();
    let mut p = spawn(
        &[root],
        &[
            ("CODEMAP_STATE_DIR", &state_s),
            ("CODEMAP_TRACE_FILE", &trace_s),
        ],
        180,
        52,
    );
    p.wait_for("history", 0, NEVER).expect("paint");
    std::thread::sleep(Duration::from_millis(1500));
    println!("{}\n", p.screen());
    for (k, name) in [(b"1", "status"), (b"3", "history"), (b"2", "review")] {
        p.send(k);
        std::thread::sleep(Duration::from_millis(700));
        println!("===== {name}\n{}\n", p.screen());
    }
    p.send(b"\x1b");
    p.wait_exit(NEVER);
    println!("{}", std::fs::read_to_string(&trace).unwrap_or_default());
}

fn bytes_of_named_key(key: &str) -> Vec<u8> {
    match key {
        "<esc>" => b"\x1b".to_vec(),
        "<enter>" => b"\r".to_vec(),
        "<tab>" => b"\t".to_vec(),
        "<bs>" => b"\x7f".to_vec(),
        "<space>" => b" ".to_vec(),
        "<up>" => b"\x1b[A".to_vec(),
        "<down>" => b"\x1b[B".to_vec(),
        "<right>" => b"\x1b[C".to_vec(),
        "<left>" => b"\x1b[D".to_vec(),
        "<home>" => b"\x1b[H".to_vec(),
        "<end>" => b"\x1b[F".to_vec(),
        "<pgup>" => b"\x1b[5~".to_vec(),
        "<pgdn>" => b"\x1b[6~".to_vec(),
        "<bar>" => b"|".to_vec(),
        typed => match typed
            .strip_prefix("<C-")
            .and_then(|rest| rest.strip_suffix('>'))
            .and_then(|letter| letter.bytes().next())
        {
            Some(letter) => vec![letter & 0x1f],
            None => typed.as_bytes().to_vec(),
        },
    }
}

const DRIVE_PREFIX: &str = "DRIVE_ENV_";

fn programs_that_do_nothing(dir: &std::path::Path) -> std::path::PathBuf {
    for name in ["nothing", "code", "open", "xdg-open"] {
        executable(&dir.join(name), "#!/bin/sh\nexit 0\n");
    }
    dir.join("nothing")
}

fn drive_environment(stubs: &std::path::Path) -> Vec<(String, String)> {
    let nothing = programs_that_do_nothing(stubs).display().to_string();
    let path_with_stubs = format!(
        "{}:{}",
        stubs.display(),
        std::env::var("PATH").unwrap_or_default()
    );
    let mut chosen: Vec<(String, String)> = std::env::vars()
        .filter_map(|(name, value)| Some((name.strip_prefix(DRIVE_PREFIX)?.to_string(), value)))
        .collect();
    for (name, value) in [
        ("EDITOR", nothing.clone()),
        (codemap::open::OPENER_ENV, nothing.clone()),
        (codemap::open::BROWSER_ENV, nothing),
        ("PATH", path_with_stubs),
    ] {
        if !chosen.iter().any(|(set, _)| set == name) {
            chosen.push((name.to_string(), value));
        }
    }
    chosen
}

fn drive_setting(name: &str) -> Option<String> {
    std::env::var(name).ok()
}

fn how_it_ended(ended: Option<std::process::ExitStatus>) -> String {
    match ended {
        Some(status) if status.success() => "clean (exit 0)".to_string(),
        Some(status) => format!("error ({status})"),
        None => "error (still running after ctrl c, killed)".to_string(),
    }
}

#[test]
#[ignore]
fn drive() {
    let args = drive_setting("DRIVE_ARGS").unwrap_or_default();
    let keys = drive_setting("DRIVE_KEYS").unwrap_or_default();
    let size = drive_setting("DRIVE_SIZE").unwrap_or_else(|| "164x34".into());
    let quiet = drive_setting("DRIVE_QUIET").is_some();
    let pause = drive_setting("DRIVE_PAUSE")
        .and_then(|ms| ms.parse().ok())
        .unwrap_or(450);
    let (cols, rows) = size
        .split_once('x')
        .and_then(|(cols, rows)| Some((cols.parse().ok()?, rows.parse().ok()?)))
        .expect("DRIVE_SIZE is columns x rows, as in 164x34");
    let state = TempDir::new("drive-state");
    let stubs = TempDir::new("drive-stubs");
    let mut environment = vec![(
        "CODEMAP_STATE_DIR".to_string(),
        state.path().display().to_string(),
    )];
    environment.extend(drive_environment(stubs.path()));
    let environment: Vec<(&str, &str)> = environment
        .iter()
        .map(|(name, value)| (name.as_str(), value.as_str()))
        .collect();
    let args: Vec<&str> = args.split_whitespace().collect();
    let mut p = spawn(&args, &environment, cols, rows);
    still_for(&p, pause, NEVER);
    println!("===== start\n{}\n", p.screen());
    let steps: Vec<&str> = keys.split('|').filter(|key| !key.is_empty()).collect();
    for (at, key) in steps.iter().enumerate() {
        if *key == "<show>" {
            println!("===== shown at step {at}\n{}\n", p.screen());
            continue;
        }
        if p.child.try_wait().ok().flatten().is_some() {
            println!(
                "===== the popup was gone before step {at} ({key})\n{}\n",
                p.screen()
            );
            break;
        }
        p.send(&bytes_of_named_key(key));
        still_for(&p, pause, NEVER);
        if !quiet || at + 1 == steps.len() {
            println!("===== after {key}\n{}\n", p.screen());
        }
    }
    if p.child.try_wait().ok().flatten().is_none() {
        p.send(b"\x03");
    }
    let ended = p.wait_exit(NEVER);
    println!("===== ended: {}", how_it_ended(ended));
    if drive_setting("DRIVE_LAST").is_some() {
        println!("===== last screen\n{}\n", p.screen());
    }
}

fn recording_opener(dir: &std::path::Path) -> (std::path::PathBuf, std::path::PathBuf) {
    use std::os::unix::fs::PermissionsExt;
    let record = dir.join("opened.txt");
    let opener = dir.join("opener");
    std::fs::write(
        &opener,
        format!(
            "#!/bin/sh\nprintf '%s\\n' \"$@\" >> '{}'\n",
            record.display()
        ),
    )
    .unwrap();
    std::fs::set_permissions(&opener, std::fs::Permissions::from_mode(0o755)).unwrap();
    (opener, record)
}

#[test]
fn files_preview_scrolls_sideways_wraps_and_asks_before_it_opens_a_script() {
    let long = format!("fn main() {{ let words = \"{}\"; }}\n", "far ".repeat(60));
    let repo = repo_with(&[
        ("install.sh", "#!/bin/sh\necho hi from the script\n"),
        ("notes.txt", "plain words\n"),
        ("src/main.rs", &long),
    ]);
    let state = TempDir::new("pty-files-state");
    let bin = TempDir::new("pty-files-opener");
    let (opener, record) = recording_opener(bin.path());
    let state_s = state.path().display().to_string();
    let opener_s = opener.display().to_string();
    let root_s = repo.path().display().to_string();
    let mut p = spawn(
        &[&root_s, "--view", "files"],
        &[
            ("CODEMAP_STATE_DIR", &state_s),
            (codemap::open::OPENER_ENV, &opener_s),
        ],
        120,
        30,
    );
    wait_for_all(&p, &[" files · 3", "▸ src/", "install.sh", "notes.txt"]);
    press(&mut p, b"l", "▾ src/");
    press(&mut p, b"j", "src/main.rs");
    p.send(b"l");
    std::thread::sleep(Duration::from_millis(100));
    press(&mut p, b"l", "columns 17–");
    press_until_gone(&mut p, b"h", "columns 17–");
    press(
        &mut p,
        b"w",
        "wrapping long lines in code and configuration",
    );
    assert!(p.screen().contains("wrapped"), "{}", p.screen());
    press(
        &mut p,
        b"w",
        "not wrapping long lines in code and configuration",
    );
    p.send(b"h");
    std::thread::sleep(Duration::from_millis(100));
    press(&mut p, b"j", "echo hi from the script");

    press(&mut p, b"o", "open install.sh in its own application?");
    assert!(p
        .screen()
        .contains("the system may run this file instead of showing it"));
    press(&mut p, b"n", "nothing opened");
    press(&mut p, b"o", "y opens");
    press(&mut p, b"\x1b[200~y\x1b[201~", "nothing opened");
    assert!(
        !record.exists(),
        "a script opens only after a typed y; nothing ran"
    );

    press(&mut p, b"j", "plain words");
    press(&mut p, b"o", "opened notes.txt");
    let opened = std::fs::read_to_string(&record).unwrap_or_default();
    assert_eq!(
        opened,
        format!("{}\n", repo.path().join("notes.txt").display()),
        "a plain text file opens at once, by its full path as one argument"
    );
    p.send(b"q");
    assert!(p.wait_exit(NEVER).expect("q quits").success());
}

#[test]
fn customisations_popup_reads_a_file_scrolls_it_and_finds_an_entry() {
    let mut lines: Vec<String> = vec!["# demo".into(), String::new(), "First rule.".into()];
    lines.extend((4..=60).map(|n| format!("line {n}")));
    lines.push(format!("wide{}", " word".repeat(60)));
    let claude = lines.join("\n");
    let repo = repo_with(&[
        ("CLAUDE.md", &claude),
        (
            ".claude/agents/planner.md",
            "---\nname: planner\ndescription: Plans the work.\n---\n\nPlan first.\n",
        ),
    ]);
    let home = TempDir::new("pty-custom-home");
    let state = TempDir::new("pty-custom-state");
    let home_s = home.path().display().to_string();
    let config_s = home.path().join(".config").display().to_string();
    let state_s = state.path().display().to_string();
    let root_s = repo.path().display().to_string();
    let mut p = spawn(
        &[&root_s, "--view", "customisations"],
        &[
            ("CODEMAP_STATE_DIR", &state_s),
            ("HOME", &home_s),
            ("XDG_CONFIG_HOME", &config_s),
        ],
        120,
        30,
    );
    wait_for_all(
        &p,
        &["Instructions", "CLAUDE.md", "planner", "   3  First rule."],
    );
    press(&mut p, b"\t", "lines 1–");
    press(&mut p, b"j", "lines 2–");
    press(&mut p, b"k", "lines 1–");
    press(&mut p, b"G", "–61 of 61");
    press(&mut p, b"g", "lines 1–");
    press(&mut p, b"w", "not wrapping long lines");
    press(&mut p, b"G", "–61 of 61");
    press(&mut p, b"l", "columns 17–");
    press(&mut p, b"$", "–304 · lines ");
    press_until_gone(&mut p, b"0", "columns");
    press(&mut p, b"l", "columns 17–");
    press_until_gone(&mut p, b"h", "columns");
    press_until_gone(&mut p, b"h", "–61 of 61");
    press(&mut p, b"\t", "–61 of 61");
    press_until_gone(&mut p, b"\x1b", "–61 of 61");
    press(&mut p, b"\t", "–61 of 61");
    press_until_gone(&mut p, b"\x7f", "–61 of 61");
    press(&mut p, b"/", "pick");
    press(&mut p, b"plan", "   6  Plan first.");
    press_until_gone(&mut p, b"\r", "pick");
    wait_for_all(&p, &["   6  Plan first."]);
    press(&mut p, b"/", "pick");
    press(&mut p, b"\x1b[200~CLAUDE\x1b[201~", "   3  First rule.");
    press_until_gone(&mut p, b"\x1b", "pick");
    press(&mut p, b"/", "pick");
    press(&mut p, b"zzz", "no entry matches");
    press_until_gone(&mut p, b"\x1b", "no entry matches");
    wait_for_all(&p, &["   6  Plan first."]);
    p.send(b"q");
    assert!(p.wait_exit(NEVER).expect("q quits").success());
}

#[test]
fn a_diff_in_the_status_tab_scrolls_sideways_and_wraps() {
    let words = |n: usize| format!("fn main() {{ let words = \"{}\"; }}\n", "far ".repeat(n));
    let repo = repo_with(&[("src/main.rs", &words(40))]);
    let root = repo.path();
    write(root, "src/main.rs", &words(41));
    let before = (fingerprint(root), tree_bytes(root));
    let state = TempDir::new("pty-sideways-state");
    let state_s = state.path().display().to_string();
    let root_s = root.display().to_string();
    let mut p = spawn(
        &[&root_s, "--view", "status"],
        &[("CODEMAP_STATE_DIR", &state_s)],
        100,
        30,
    );
    wait_for_all(&p, &["not staged · 1", "hunk 1 of 1"]);
    p.send(b"l");
    std::thread::sleep(Duration::from_millis(100));
    press(&mut p, b"l", "columns 17–");
    press(&mut p, b"$", "columns ");
    press_until_gone(&mut p, b"0", "columns ");
    press(&mut p, b"w", "wrapping long lines in diffs");
    assert!(
        p.screen().contains("wrapped · hunk 1 of 1"),
        "{}",
        p.screen()
    );
    press(&mut p, b"w", "not wrapping long lines in diffs");
    p.send(b"h");
    std::thread::sleep(Duration::from_millis(100));
    press(&mut p, b"?", "long lines");
    press_until_gone(&mut p, b"\x1b", "long lines");
    p.send(b"q");
    assert!(p.wait_exit(NEVER).expect("q quits").success());
    assert_eq!(
        (fingerprint(root), tree_bytes(root)),
        before,
        "scrolling a diff changes nothing"
    );
}

const THE_EDITOR_DREW: &str = "the editor drew this";
const CURSOR_POSITION_REQUEST: &str = "\x1b[6n";

fn recording_editor(dir: &std::path::Path) -> (String, std::path::PathBuf) {
    let record = dir.join("edited.txt");
    let editor = dir.join("editor");
    executable(
        &editor,
        &format!(
            "#!/bin/sh\nprintf '%s\\n' \"$@\" >> '{}'\nprintf '\\033[H\\033[2J{THE_EDITOR_DREW}\\n'\n",
            record.display()
        ),
    );
    (editor.display().to_string(), record)
}

fn edit_and_come_back(p: &mut Pty, key: &[u8], page: &str) {
    let from = p.len();
    p.send(key);
    let deadline = std::time::Instant::now() + NEVER;
    loop {
        let the_editor_ran = p.text_since(from).contains(THE_EDITOR_DREW);
        let screen_since_then = p.screen();
        let back = the_editor_ran
            && !screen_since_then.contains(THE_EDITOR_DREW)
            && screen_since_then.contains(page);
        if back {
            break;
        }
        assert!(
            std::time::Instant::now() < deadline,
            "after {:?} the popup did not come back whole from the editor; screen:\n{screen_since_then}",
            String::from_utf8_lossy(key)
        );
        std::thread::sleep(Duration::from_millis(3));
    }
    assert!(
        p.child.try_wait().unwrap().is_none(),
        "the popup is still open after the editor"
    );
}

fn quits_cleanly_without_asking_where_the_cursor_is(mut p: Pty) {
    p.send(b"q");
    let status = p.wait_exit(NEVER).expect("q quits");
    assert_eq!(status.code(), Some(0), "{}", p.screen());
    assert!(
        !p.text().contains(CURSOR_POSITION_REQUEST),
        "codeMap asked the terminal where the cursor is"
    );
}

#[test]
fn enter_in_files_runs_the_editor_and_the_popup_comes_back() {
    let repo = repo_with(&[("a.txt", "one\ntwo\n"), ("b.txt", "beta words\n")]);
    write(repo.path(), "a.txt", "one\ntwo\nthree\n");
    let state = TempDir::new("pty-edit-files-state");
    let bin = TempDir::new("pty-edit-files-editor");
    let (editor, record) = recording_editor(bin.path());
    let state_s = state.path().display().to_string();
    let root_s = repo.path().display().to_string();
    let mut p = spawn(
        &[&root_s, "--view", "files"],
        &[("CODEMAP_STATE_DIR", &state_s), ("EDITOR", &editor)],
        100,
        30,
    );
    wait_for_all(&p, &[" files · 2", "a.txt", "b.txt", "3 + three"]);
    edit_and_come_back(&mut p, b"\r", "3 + three");
    assert_eq!(
        std::fs::read_to_string(&record).unwrap(),
        format!("+3\n{}\n", repo.path().join("a.txt").display()),
        "the editor gets the line the turn added and the full path"
    );
    press(&mut p, b"j", "beta words");
    quits_cleanly_without_asking_where_the_cursor_is(p);
}

#[test]
fn e_in_status_runs_the_editor_at_the_change_and_the_popup_comes_back() {
    let repo = repo_with(&[
        ("app.py", "def main():\n    return 1\n"),
        ("util.py", "def helper():\n    pass\n"),
    ]);
    let root = repo.path();
    write(root, "app.py", "def main():\n    return 2\n");
    write(root, "util.py", "def helper():\n    return 3\n");
    let state = TempDir::new("pty-edit-status-state");
    let bin = TempDir::new("pty-edit-status-editor");
    let (editor, record) = recording_editor(bin.path());
    let state_s = state.path().display().to_string();
    let root_s = root.display().to_string();
    let mut p = spawn(
        &[&root_s, "--view", "status"],
        &[("CODEMAP_STATE_DIR", &state_s), ("EDITOR", &editor)],
        120,
        30,
    );
    wait_for_all(&p, &["not staged · 2", "app.py   +1 −1    not staged"]);
    edit_and_come_back(&mut p, b"e", "app.py   +1 −1    not staged");
    assert_eq!(
        std::fs::read_to_string(&record).unwrap(),
        format!("+2\n{}\n", root.join("app.py").display())
    );
    press(&mut p, b"j", "util.py   +1 −1    not staged");
    quits_cleanly_without_asking_where_the_cursor_is(p);
}

#[test]
fn enter_in_customisations_runs_the_editor_at_the_line_read_and_the_popup_comes_back() {
    let mut lines: Vec<String> = vec!["# demo".into(), String::new(), "First rule.".into()];
    lines.extend((4..=60).map(|n| format!("line {n}")));
    let repo = repo_with(&[("CLAUDE.md", &lines.join("\n"))]);
    let home = TempDir::new("pty-edit-custom-home");
    let state = TempDir::new("pty-edit-custom-state");
    let bin = TempDir::new("pty-edit-custom-editor");
    let (editor, record) = recording_editor(bin.path());
    let home_s = home.path().display().to_string();
    let config_s = home.path().join(".config").display().to_string();
    let state_s = state.path().display().to_string();
    let root_s = repo.path().display().to_string();
    let mut p = spawn(
        &[&root_s, "--view", "customisations"],
        &[
            ("CODEMAP_STATE_DIR", &state_s),
            ("HOME", &home_s),
            ("XDG_CONFIG_HOME", &config_s),
            ("EDITOR", &editor),
        ],
        120,
        30,
    );
    wait_for_all(&p, &["Instructions", "CLAUDE.md", "   3  First rule."]);
    press(&mut p, b"\t", "lines 1–");
    press(&mut p, b"j", "lines 2–");
    edit_and_come_back(&mut p, b"\r", "lines 2–");
    assert_eq!(
        std::fs::read_to_string(&record).unwrap(),
        format!("+2\n{}\n", repo.path().join("CLAUDE.md").display())
    );
    press(&mut p, b"j", "lines 3–");
    quits_cleanly_without_asking_where_the_cursor_is(p);
}

#[test]
fn an_editor_that_cannot_start_is_named_on_the_message_line() {
    let repo = repo_with(&[("a.txt", "alpha words\n"), ("b.txt", "beta words\n")]);
    let state = TempDir::new("pty-edit-missing-state");
    let state_s = state.path().display().to_string();
    let root_s = repo.path().display().to_string();
    let mut p = spawn(
        &[&root_s, "--view", "files"],
        &[("CODEMAP_STATE_DIR", &state_s)],
        120,
        30,
    );
    wait_for_all(&p, &[" files · 2", "alpha words"]);
    press(
        &mut p,
        b"\r",
        &format!("could not start the editor {NO_EDITOR}"),
    );
    assert!(
        p.child.try_wait().unwrap().is_none(),
        "the popup is still open"
    );
    press(&mut p, b"j", "beta words");
    assert!(
        !p.screen().contains("could not start the editor"),
        "the next key clears the message\n{}",
        p.screen()
    );
    quits_cleanly_without_asking_where_the_cursor_is(p);
}

const BACK_ON_ITS_OWN_SCREEN: &str = "\x1b[?1049h";

#[test]
fn ctrl_c_typed_while_the_editor_runs_reaches_the_editor_and_not_the_popup() {
    let repo = repo_with(&[("a.txt", "alpha words\n"), ("b.txt", "beta words\n")]);
    let state = TempDir::new("pty-edit-interrupt-state");
    let bin = TempDir::new("pty-edit-interrupt-editor");
    let editor = bin.path().join("editor");
    let finished = bin.path().join("finished");
    executable(
        &editor,
        &format!(
            "#!/bin/sh\ntrap '' INT QUIT\nkill -INT 0\nkill -QUIT 0\nsleep 0.2\n: > '{}'\nexit 0\n",
            finished.display()
        ),
    );
    let state_s = state.path().display().to_string();
    let editor_s = editor.display().to_string();
    let root_s = repo.path().display().to_string();
    let mut p = spawn(
        &[&root_s, "--view", "files"],
        &[("CODEMAP_STATE_DIR", &state_s), ("EDITOR", &editor_s)],
        100,
        30,
    );
    wait_for_all(&p, &[" files · 2", "alpha words"]);
    let before_the_editor = p.len();
    p.send(b"\r");
    let deadline = std::time::Instant::now() + NEVER;
    while !finished.exists() {
        assert!(
            std::time::Instant::now() < deadline,
            "the editor never finished"
        );
        std::thread::sleep(Duration::from_millis(5));
    }
    while !p
        .text_since(before_the_editor)
        .contains(BACK_ON_ITS_OWN_SCREEN)
    {
        assert!(
            std::time::Instant::now() < deadline,
            "the popup never came back: {:?}",
            p.text_since(before_the_editor)
        );
        std::thread::sleep(Duration::from_millis(5));
    }
    press(&mut p, b"j", "beta words");
    assert!(
        p.child.try_wait().unwrap().is_none(),
        "the popup outlived the signals the terminal sent its editor"
    );
    let pid = p.child.id() as libc::pid_t;
    assert_eq!(unsafe { libc::kill(pid, libc::SIGINT) }, 0);
    let ended = p
        .wait_exit(NEVER)
        .expect("once the editor is gone, an interrupt ends the popup again");
    assert!(!ended.success(), "{ended:?}");
}

#[test]
fn ctrl_c_typed_while_the_editor_runs_still_interrupts_the_editor() {
    let repo = repo_with(&[("a.txt", "alpha words\n")]);
    let state = TempDir::new("pty-edit-heard-state");
    let bin = TempDir::new("pty-edit-heard-editor");
    let editor = bin.path().join("editor");
    let survived = bin.path().join("survived");
    executable(
        &editor,
        &format!(
            "#!/bin/sh\nkill -INT 0\nsleep 0.2\n: > '{}'\nexit 0\n",
            survived.display()
        ),
    );
    let state_s = state.path().display().to_string();
    let editor_s = editor.display().to_string();
    let root_s = repo.path().display().to_string();
    let mut p = spawn(
        &[&root_s, "--view", "files"],
        &[("CODEMAP_STATE_DIR", &state_s), ("EDITOR", &editor_s)],
        100,
        30,
    );
    wait_for_all(&p, &[" files · 1", "alpha words"]);
    press(&mut p, b"\r", " the editor /");
    assert!(!survived.exists(), "the editor did not hear the interrupt");
    assert!(
        p.child.try_wait().unwrap().is_none(),
        "the popup outlived the interrupt its editor heard"
    );
}

#[test]
fn blame_scrolls_sideways_wraps_and_marks_the_line_in_its_commit() {
    let words = |word: &str| format!("fn main() {{ let words = \"{}\"; }}\n", word.repeat(60));
    let repo = repo_with(&[("main.rs", &format!("{}{}", words("far "), words("near ")))]);
    let root = repo.path();
    write(
        root,
        "main.rs",
        &format!("{}{}", words("far "), words("close ")),
    );
    git(
        root,
        &["commit", "-qam", "feat: bring the second line close"],
    );
    let before = (fingerprint(root), tree_bytes(root));
    let state = TempDir::new("pty-blame-state");
    let state_s = state.path().display().to_string();
    let root_s = root.display().to_string();
    let mut p = spawn(
        &[&root_s, "--view", "files"],
        &[("CODEMAP_STATE_DIR", &state_s)],
        120,
        30,
    );
    wait_for_all(&p, &[" files", "main.rs"]);
    press(&mut p, b"A", "blame main.rs · 2 lines");
    press(&mut p, b"j", "feat: bring the second line close");
    press(&mut p, b"l", "columns 17–");
    press(&mut p, b"$", "close \"; }");
    press_until_gone(&mut p, b"0", "columns ");
    press(&mut p, b"w", "wrapping long lines in blame");
    assert!(p.screen().contains("wrapped"), "{}", p.screen());
    press(&mut p, b"w", "not wrapping long lines in blame");
    press(&mut p, b"\r", "main.rs in that commit");
    press(&mut p, b"G", "main.rs in that commit");
    press(&mut p, b"g", "main.rs in that commit");
    press(&mut p, b"?", "in the commit of a line");
    press_until_gone(&mut p, b"\x1b", "in the commit of a line");
    press(&mut p, b"\x1b[C", "columns 17–");
    press_until_gone(&mut p, b"\x1b[D", "columns 17–");
    assert!(p.screen().contains("in that commit"), "{}", p.screen());
    press_until_gone(&mut p, b"\x1b[D", "in that commit");
    assert!(p.screen().contains("2 ›"), "{}", p.screen());
    press(&mut p, b"?", "scroll sideways");
    press_until_gone(&mut p, b"\x1b", "scroll sideways");
    p.send(b"q");
    assert!(p.wait_exit(NEVER).expect("q quits").success());
    assert_eq!(
        (fingerprint(root), tree_bytes(root)),
        before,
        "reading a blame changes nothing"
    );
}

fn review_on(root: &std::path::Path, state: &TempDir, cols: u16, rows: u16) -> Pty {
    let state_s = state.path().display().to_string();
    let root_s = root.display().to_string();
    spawn(
        &[&root_s, "--view", "review"],
        &[("CODEMAP_STATE_DIR", &state_s)],
        cols,
        rows,
    )
}

fn quits_with_q(mut p: Pty) {
    p.send(b"q");
    assert!(p
        .wait_exit(Duration::from_secs(5))
        .expect("q quits")
        .success());
}

#[test]
fn review_opens_on_the_first_file_of_its_list_and_its_keys_move_down_the_list() {
    let repo = repo_with(&[("top.txt", "top\n"), ("a/b/c/deep.txt", "deep\n")]);
    let root = repo.path();
    write(root, "a/b/c/deep.txt", "deep\ndeep line two\n");
    write(root, "top.txt", "top\ntop line two\n");
    let state = TempDir::new("pty-review-order-state");
    let mut p = review_on(root, &state, 120, 12);
    wait_for_all(&p, &["since HEAD", "top line two"]);
    press(&mut p, b"}", "deep line two");
    press(&mut p, b"{", "top line two");
    p.send(b"\t");
    press(&mut p, b"j", "deep line two");
    press(&mut p, b"k", "top line two");
    quits_with_q(p);
}

#[test]
fn review_s_file_list_follows_the_selected_file_past_the_bottom_of_the_popup() {
    let repo = repo_with(&[("README.md", "readme\n")]);
    let root = repo.path();
    let names = (0..20)
        .map(|i| format!("f{i:02}.txt"))
        .chain((0..10).map(|i| format!("src/g{i:02}.txt")))
        .chain((0..4).map(|i| format!("src/ui/h{i}.txt")));
    for name in names {
        write(root, &name, &format!("the text of {name}\n"));
    }
    let state = TempDir::new("pty-review-many-state");
    let mut p = review_on(root, &state, 164, 16);
    wait_for_all(&p, &["since HEAD · 34 files", "A f00.txt", "↓ more"]);
    for _ in 0..19 {
        p.send(b"}");
    }
    press(&mut p, b"}", "the text of src/g00.txt");
    let screen = wait_for_all(&p, &["A g00.txt", "src/", "↑ more", "↓ more"]);
    assert!(!screen.contains("A f00.txt"), "{screen}");
    p.send(b"\t");
    for _ in 0..13 {
        p.send(b"j");
    }
    press(&mut p, b"j", "the text of src/ui/h3.txt");
    let screen = wait_for_all(&p, &["A h3.txt", "src/", "↑ more"]);
    assert!(!screen.contains("↓ more"), "{screen}");
    quits_with_q(p);
}

#[test]
fn a_narrow_review_writes_the_file_names_in_full() {
    let repo = repo_with(&[("keep.txt", "keep\n"), ("multi.txt", "one\ntwo\n")]);
    let root = repo.path();
    write(root, "keep.txt", "keep\nkeep more\n");
    write(root, "multi.txt", "one\nTWO\n");
    write(root, "new.txt", "untracked\n");
    write(root, "src/components/navigation_bar.tsx", "nav\n");
    write(root, "src/components/user_profile_card.tsx", "card\n");
    let state = TempDir::new("pty-review-narrow-state");
    let p = review_on(root, &state, 70, 12);
    wait_for_all(
        &p,
        &[
            "M keep.txt",
            "M multi.txt",
            "A new.txt",
            "src/components/",
            "A navigation_bar.tsx",
            "A user_profile_card.tsx",
        ],
    );
    quits_with_q(p);
}

fn find_in_files(p: &mut Pty, name: &str, shown: &str) {
    press(p, b"/", "/ ");
    p.send(name.as_bytes());
    press(p, b"\r", shown);
}

#[test]
fn files_lists_links_pipes_and_submodules_and_the_keys_say_why_they_do_nothing() {
    let outside = TempDir::new("pty-kinds-outside");
    write(outside.path(), "secret.txt", "not for the preview\n");
    let repo = repo_with(&[("a.txt", "alpha words\n"), ("linkdir/inner.txt", "in\n")]);
    let root = repo.path();
    let secret = outside.path().join("secret.txt");
    for (name, target) in [
        ("to-file", "a.txt"),
        ("to-folder", "linkdir"),
        ("to-nothing", "nowhere"),
        ("to-outside", secret.to_str().unwrap()),
    ] {
        std::os::unix::fs::symlink(target, root.join(name)).unwrap();
    }
    let made = std::process::Command::new("mkfifo")
        .arg(root.join("fifo"))
        .status()
        .unwrap();
    assert!(made.success());
    let head = git(root, &["rev-parse", "HEAD"]).trim().to_string();
    let gitlink = format!("160000,{head},vendor/lib");
    git(root, &["update-index", "--add", "--cacheinfo", &gitlink]);
    std::fs::create_dir_all(root.join("vendor/lib")).unwrap();
    let state = TempDir::new("pty-kinds-state");
    let bin = TempDir::new("pty-kinds-bin");
    let (opener, opened) = recording_opener(bin.path());
    let (editor, edited) = recording_editor(bin.path());
    let state_s = state.path().display().to_string();
    let opener_s = opener.display().to_string();
    let root_s = root.display().to_string();
    let mut p = spawn(
        &[&root_s, "--view", "files"],
        &[
            ("CODEMAP_STATE_DIR", &state_s),
            (codemap::open::OPENER_ENV, &opener_s),
            ("CODEMAP_BROWSER", "/nonexistent/browser"),
            ("EDITOR", &editor),
        ],
        120,
        30,
    );
    wait_for_all(
        &p,
        &[
            " files · 8",
            "fifo pipe",
            "to-file → a.txt",
            "to-folder → linkdir",
            "to-nothing → nothing",
            "lib submodule",
        ],
    );

    find_in_files(&mut p, "fifo", "a pipe · nothing to show");
    press(&mut p, b"o", "fifo is a pipe · nothing to open");
    press(&mut p, b"e", "fifo is a pipe · nothing to edit");
    press(&mut p, b"b", "fifo is a pipe · nothing to open");
    press(&mut p, b"\r", "fifo is a pipe · nothing to edit");

    find_in_files(
        &mut p,
        "to-nothing",
        "this link points at nothing · nowhere",
    );
    press(&mut p, b"o", "to-nothing points at nothing");

    find_in_files(&mut p, "to-outside", "link to a file outside this folder");
    assert!(
        !p.screen().contains("not for the preview"),
        "{}",
        p.screen()
    );

    find_in_files(&mut p, "lib", &format!("submodule · at {}", &head[..7]));

    find_in_files(&mut p, "to-file", "alpha words");
    edit_and_come_back(&mut p, b"e", "alpha words");
    assert_eq!(
        std::fs::read_to_string(&edited).unwrap(),
        format!("{}\n", root.join("to-file").display()),
        "the editor gets the link by its own path, and no line of a new link's diff"
    );
    assert!(!opened.exists(), "nothing was opened");
    quits_with_q(p);
}

#[test]
fn review_s_file_list_follows_every_moving_key_to_the_selected_file() {
    let repo = repo_with(&[("README.md", "readme\n")]);
    let root = repo.path();
    let names = (0..20)
        .map(|i| format!("f{i:02}.txt"))
        .chain((0..10).map(|i| format!("src/g{i:02}.txt")))
        .chain((0..4).map(|i| format!("src/ui/h{i}.txt")));
    for name in names {
        write(root, &name, &format!("the text of {name}\n"));
    }
    let state = TempDir::new("pty-review-moving-state");
    let mut p = review_on(root, &state, 164, 16);
    wait_for_all(&p, &["since HEAD · 34 files", "A f00.txt", "↓ more"]);
    p.send(b"\t");
    let top = ["A f00.txt", "↓ more"];
    for (key, shown, listed) in [
        (
            &b"G"[..],
            "the text of src/ui/h3.txt",
            &["A h3.txt", "↑ more"][..],
        ),
        (b"g", "the text of f00.txt", &top),
        (
            b"\x1b[6~",
            "the text of src/ui/h0.txt",
            &["A h0.txt", "↑ more"],
        ),
        (b"\x1b[5~", "the text of f00.txt", &top),
        (
            b"\x1b[F",
            "the text of src/ui/h3.txt",
            &["A h3.txt", "↑ more"],
        ),
        (b"\x1b[H", "the text of f00.txt", &top),
        (b"\x04", "the text of f15.txt", &["A f15.txt"]),
        (b"\x15", "the text of f00.txt", &top),
    ] {
        press(&mut p, key, shown);
        wait_for_all(&p, listed);
    }
    quits_with_q(p);
}

struct KeysWorld {
    root: std::path::PathBuf,
    state: std::path::PathBuf,
    home: std::path::PathBuf,
    config: std::path::PathBuf,
    stubs: std::path::PathBuf,
    log: std::path::PathBuf,
    written: Vec<std::path::PathBuf>,
    names_a_browser: bool,
    _kept: Vec<TempDir>,
    _repo: Option<KeysRepo>,
}

const RECORDS_AND_READS_STDIN: [&str; 3] = ["pbcopy", "wl-copy", "xclip"];
const RECORDS: [&str; 6] = ["editor", "opener", "browser", "code", "open", "xdg-open"];
const SLOW_GIT_ENV: &str = "CODEMAP_TEST_SLOW_GIT_MS";

fn the_real_git() -> std::path::PathBuf {
    let path = std::env::var_os("PATH").unwrap_or_default();
    std::env::split_paths(&path)
        .map(|dir| dir.join("git"))
        .find(|git| git.is_file())
        .expect("git is on PATH")
}

fn git_made_slow(stubs: &std::path::Path) {
    let Some(ms) = std::env::var(SLOW_GIT_ENV)
        .ok()
        .and_then(|ms| ms.parse::<u64>().ok())
    else {
        return;
    };
    let script = format!(
        "#!/bin/sh\nsleep {}.{:03}\nexec '{}' \"$@\"\n",
        ms / 1000,
        ms % 1000,
        the_real_git().display()
    );
    executable(&stubs.join("git"), &script);
}

fn recording_programs(stubs: &std::path::Path, log: &std::path::Path) {
    git_made_slow(stubs);
    let log = log.display();
    for name in RECORDS {
        let script = format!("#!/bin/sh\necho \"{name} $*\" >> '{log}'\nexit 0\n");
        executable(&stubs.join(name), &script);
    }
    for name in RECORDS_AND_READS_STDIN {
        let script = format!("#!/bin/sh\necho \"{name} $*\" >> '{log}'\ncat > /dev/null\n");
        executable(&stubs.join(name), &script);
    }
}

fn keys_world() -> KeysWorld {
    let repo = keys_repo();
    let home = TempDir::new("keys-home");
    let stubs = TempDir::new("keys-stubs");
    let log = stubs.path().join("ran.txt");
    recording_programs(stubs.path(), &log);
    KeysWorld {
        root: repo.root.clone(),
        state: repo.state.path().to_path_buf(),
        home: home.path().to_path_buf(),
        config: home.path().join(".config"),
        stubs: stubs.path().to_path_buf(),
        log,
        written: vec![
            repo.tmp.path().to_path_buf(),
            repo.state.path().to_path_buf(),
            home.path().to_path_buf(),
        ],
        names_a_browser: true,
        _kept: vec![home, stubs],
        _repo: Some(repo),
    }
}

fn custom_keys_world() -> KeysWorld {
    let (tmp, roots) = keys_custom_roots();
    let state = TempDir::new("custom-keys-state");
    let stubs = TempDir::new("custom-keys-stubs");
    let log = stubs.path().join("ran.txt");
    recording_programs(stubs.path(), &log);
    KeysWorld {
        root: roots.repo.clone(),
        state: state.path().to_path_buf(),
        home: roots.home.clone(),
        config: roots.config.clone(),
        stubs: stubs.path().to_path_buf(),
        log,
        written: vec![tmp.path().to_path_buf(), state.path().to_path_buf()],
        names_a_browser: true,
        _kept: vec![tmp, state, stubs],
        _repo: None,
    }
}

fn copy_tree(from: &std::path::Path, to: &std::path::Path) {
    for entry in std::fs::read_dir(from).unwrap() {
        let entry = entry.unwrap();
        let (source, target) = (entry.path(), to.join(entry.file_name()));
        let kind = entry.file_type().unwrap();
        if kind.is_symlink() {
            std::os::unix::fs::symlink(std::fs::read_link(&source).unwrap(), &target).unwrap();
        } else if kind.is_dir() {
            std::fs::create_dir(&target).unwrap();
            copy_tree(&source, &target);
        } else {
            std::fs::copy(&source, &target).unwrap();
        }
    }
}

fn emptied(dir: &std::path::Path) {
    for entry in std::fs::read_dir(dir).unwrap() {
        let entry = entry.unwrap();
        match entry.file_type().unwrap().is_dir() {
            true => std::fs::remove_dir_all(entry.path()).unwrap(),
            false => std::fs::remove_file(entry.path()).unwrap(),
        }
    }
}

struct AsItWas(Vec<(std::path::PathBuf, TempDir)>);

impl KeysWorld {
    fn as_it_is(&self) -> AsItWas {
        let copies = self.written.iter().map(|dir| {
            let copy = TempDir::new("keys-as-it-was");
            copy_tree(dir, copy.path());
            (dir.clone(), copy)
        });
        AsItWas(copies.collect())
    }

    fn put_back(&self, as_it_was: AsItWas) {
        for (dir, copy) in as_it_was.0 {
            emptied(&dir);
            for entry in std::fs::read_dir(copy.path()).unwrap() {
                let entry = entry.unwrap();
                std::fs::rename(entry.path(), dir.join(entry.file_name())).unwrap();
            }
        }
    }

    fn app(&self, view: View) -> App {
        let variables = self.variables();
        let variables: Vec<(&str, &str)> =
            variables.iter().map(|(k, v)| (*k, v.as_str())).collect();
        let var = as_the_popup_reads_it(&variables);
        let options = settings::options(Some(self.root.clone()), view, &var);
        let mut app = App::with_settings(options, Settings::read(Platform::this_one(), &var));
        codemap::util::freeze_time(the_clock());
        app.load_blocking();
        app
    }

    fn variables(&self) -> Vec<(&'static str, String)> {
        let path = format!(
            "{}:{}",
            self.stubs.display(),
            std::env::var("PATH").unwrap_or_default()
        );
        let shown = |p: &std::path::Path| p.display().to_string();
        let browser = match self.names_a_browser {
            true => shown(&self.stubs.join("browser")),
            false => String::new(),
        };
        vec![
            ("CODEMAP_STATE_DIR", shown(&self.state)),
            ("HOME", shown(&self.home)),
            ("XDG_CONFIG_HOME", shown(&self.config)),
            ("TZ", "UTC".to_string()),
            ("EDITOR", shown(&self.stubs.join("editor"))),
            (codemap::open::OPENER_ENV, shown(&self.stubs.join("opener"))),
            (codemap::open::BROWSER_ENV, browser.clone()),
            ("BROWSER", browser),
            ("PATH", path),
        ]
    }

    fn ran(&self) -> usize {
        std::fs::read_to_string(&self.log)
            .map(|ran| ran.lines().count())
            .unwrap_or(0)
    }

    fn popup(&self, view: View) -> Pty {
        let variables = self.variables();
        let envs: Vec<(&str, &str)> = variables.iter().map(|(k, v)| (*k, v.as_str())).collect();
        let root = self.root.display().to_string();
        let args = [root.as_str(), "--view", view.name()];
        let (w, h) = keys_size();
        spawn(&args, &envs, w, h)
    }
}

struct Opening {
    first: String,
    route: Vec<(KeyEvent, String)>,
}

struct Reach<'a> {
    app: &'a mut App,
    route: Vec<(KeyEvent, String)>,
}

impl Reach<'_> {
    fn press(&mut self, key: KeyEvent) {
        let action = keys::handle(self.app, key);
        assert!(
            matches!(action, keys::Action::None | keys::Action::Redraw),
            "the route key {:?} asked for {action:?}",
            named(&[key])
        );
        let shown = screen_of(self.app);
        self.route.push((key, shown));
    }

    fn code(&mut self, code: KeyCode) {
        self.press(KeyEvent::new(code, KeyModifiers::NONE));
    }

    fn typed(&mut self, text: &str) {
        for c in text.chars() {
            let named = codemap::ui::help::named_key(&c.to_string());
            self.press(named.unwrap_or(KeyEvent::new(KeyCode::Char(c), KeyModifiers::NONE)));
        }
    }
}

type Route = fn(&mut Reach);

fn nowhere(_: &mut Reach) {}

fn to_the_long_source_in_files(r: &mut Reach) {
    r.typed("/long.rs");
    r.code(KeyCode::Enter);
}

fn to_the_long_source_in_status(r: &mut Reach) {
    let staged = &r.app.status.staged;
    let at = match staged.iter().position(|f| f.path == LONG_SOURCE) {
        Some(at) => at,
        None => {
            let unstaged = &r.app.status.unstaged;
            let at = unstaged.iter().position(|f| f.path == LONG_SOURCE);
            staged.len() + at.expect("the long source is listed")
        }
    };
    r.typed("g");
    for _ in 0..at {
        r.typed("j");
    }
}

fn to_a_comment_in_review(r: &mut Reach) {
    if r.app.drafts.is_empty() {
        r.typed("jc");
        r.typed("check this line");
        r.code(KeyCode::Enter);
    }
    let rows = r.app.change_rows(r.app.changes.file);
    let comment = rows
        .iter()
        .position(|row| matches!(row, codemap::app::CRow::Comment(_)))
        .expect("a comment row");
    let from = r.app.changes.row;
    for _ in from..comment {
        r.typed("j");
    }
}

fn to_the_second_commit(r: &mut Reach) {
    let commits = &r.app.history.commits;
    let at = commits.iter().position(|c| c.subject == SECOND_COMMIT);
    let at = at.expect("the second commit is listed");
    r.typed("g");
    for _ in 0..at {
        r.typed("j");
    }
    r.code(KeyCode::Enter);
}

fn still_for(p: &Pty, for_ms: u64, at_most: Duration) {
    let deadline = std::time::Instant::now() + at_most;
    let mut seen = p.len();
    let mut still_since = std::time::Instant::now();
    while std::time::Instant::now() < deadline {
        std::thread::sleep(Duration::from_millis(5));
        let now = p.len();
        if now != seen {
            seen = now;
            still_since = std::time::Instant::now();
        } else if seen > 0 && still_since.elapsed() >= Duration::from_millis(for_ms) {
            return;
        }
    }
}

fn drew_since(p: &Pty, from: usize) -> bool {
    let fresh = p.text_since(from);
    !fresh
        .replace("\x1b[?25l", "")
        .replace("\x1b[?25h", "")
        .is_empty()
}

const ESC_THAT_CANNOT_RUN_INTO_THE_NEXT_KEY: &[u8] = b"\x1b[27u";

fn key_bytes(key: KeyEvent) -> Vec<u8> {
    let held = key.modifiers.contains(KeyModifiers::CONTROL);
    let named: &[u8] = match key.code {
        KeyCode::Char(c) if held => return vec![(c as u8) & 0x1f],
        KeyCode::Char(c) => return c.to_string().into_bytes(),
        KeyCode::Enter => b"\r",
        KeyCode::Esc => ESC_THAT_CANNOT_RUN_INTO_THE_NEXT_KEY,
        KeyCode::Tab => b"\t",
        KeyCode::BackTab => b"\x1b[Z",
        KeyCode::Backspace => b"\x7f",
        KeyCode::Up => b"\x1b[A",
        KeyCode::Down => b"\x1b[B",
        KeyCode::Right => b"\x1b[C",
        KeyCode::Left => b"\x1b[D",
        KeyCode::Home => b"\x1b[H",
        KeyCode::End => b"\x1b[F",
        KeyCode::PageUp => b"\x1b[5~",
        KeyCode::PageDown => b"\x1b[6~",
        KeyCode::F(12) => b"\x1b[24~",
        other => panic!("no bytes for {other:?}"),
    };
    named.to_vec()
}

const NEVER: Duration = Duration::from_secs(60);
const LOOK_AGAIN: Duration = Duration::from_millis(2);
const LEFT_ITS_OWN_SCREEN: &str = "\x1b[?1049l";
const UNLISTED_EVERYWHERE: KeyEvent = KeyEvent::new(KeyCode::F(12), KeyModifiers::NONE);

fn first_difference(expected: &str, shown: &str) -> Option<String> {
    let (expected_rows, shown_rows): (Vec<&str>, Vec<&str>) =
        (expected.lines().collect(), shown.lines().collect());
    let rows = expected_rows.len().max(shown_rows.len());
    let differs = |&row: &usize| expected_rows.get(row) != shown_rows.get(row);
    let row = (0..rows).find(differs)?;
    Some(format!(
        "row {row} differs\n  expected: {:?}\n  shown:    {:?}",
        expected_rows.get(row).copied().unwrap_or(""),
        shown_rows.get(row).copied().unwrap_or("")
    ))
}

struct Popup<'a> {
    name: &'a str,
    pty: Pty,
    world: &'a KeysWorld,
    watch: Watch,
}

impl<'a> Popup<'a> {
    fn open(name: &'a str, world: &'a KeysWorld, view: View, opening: &Opening) -> Self {
        let mut popup = Popup {
            name,
            pty: world.popup(view),
            world,
            watch: Watch::new(keys_size().0, keys_size().1),
        };
        popup.comes_to(&opening.first, "its first screen");
        let mut shown = &opening.first;
        for (key, expected) in &opening.route {
            popup.pty.send(&key_bytes(*key));
            if expected != shown {
                let what = format!("the screen after the route key {:?}", named(&[*key]));
                popup.comes_to(expected, &what);
            }
            shown = expected;
        }
        popup
    }

    fn screen(&mut self) -> String {
        rows_of(&self.watch.text(&self.pty))
    }

    fn ended(&mut self) -> bool {
        self.pty.child.try_wait().ok().flatten().is_some()
    }

    fn comes_to(&mut self, expected: &str, what: &str) {
        let deadline = std::time::Instant::now() + NEVER;
        loop {
            let shown = self.screen();
            let Some(difference) = first_difference(expected, &shown) else {
                return;
            };
            let ended = self.ended();
            if ended || std::time::Instant::now() > deadline {
                let how = match ended {
                    true => "closed".to_string(),
                    false => format!("did not show it within {} s", NEVER.as_secs()),
                };
                panic!(
                    "{}: expected {what}; the real popup {how}\n{difference}\nexpected:\n{expected}\nshown:\n{shown}",
                    self.name
                );
            }
            std::thread::sleep(LOOK_AGAIN);
        }
    }

    fn until(&mut self, what: &str, done: impl Fn(&mut Self) -> bool) {
        let deadline = std::time::Instant::now() + NEVER;
        while !done(self) {
            if std::time::Instant::now() > deadline {
                let shown = self.screen();
                panic!(
                    "{}: {what} did not happen within {} s; screen:\n{shown}",
                    self.name,
                    NEVER.as_secs()
                );
            }
            std::thread::sleep(LOOK_AGAIN);
        }
    }

    fn answers(&mut self, pressed: &Pressed) {
        let key = named(&[pressed.key]);
        self.comes_to(
            &pressed.before,
            &format!("the screen {key:?} is pressed on"),
        );
        let from = self.pty.len();
        let ran = self.world.ran();
        self.pty.send(&key_bytes(pressed.key));
        let after = format!("the screen after {key:?}");
        if pressed.closes {
            self.until(&format!("the popup closing on {key:?}"), |p| p.ended());
            return;
        }
        if pressed.lends_the_terminal {
            self.until(
                &format!("the editor {key:?} starts, and the popup back"),
                |p| {
                    let fresh = p.pty.text_since(from);
                    let left = fresh.find(LEFT_ITS_OWN_SCREEN);
                    let back = fresh.rfind(BACK_ON_ITS_OWN_SCREEN);
                    p.world.ran() > ran && left.is_some() && back > left
                },
            );
        } else if pressed.named_action {
            self.until(&format!("what {key:?} asks for"), |p| {
                p.ended() || p.world.ran() > ran || drew_since(&p.pty, from)
            });
        } else if pressed.after != pressed.before {
            self.comes_to(&pressed.after, &after);
        } else if pressed.acted {
            self.until(&format!("a new frame after {key:?}"), |p| {
                drew_since(&p.pty, from)
            });
        }
        if pressed.leaves_a_message && !pressed.asks {
            self.pty.send(&key_bytes(UNLISTED_EVERYWHERE));
        }
    }
}

fn every_listed_key_works_in_the_real_popup(
    name: &str,
    view: View,
    route: Route,
    world: fn() -> KeysWorld,
) {
    the_clock_set_to_the_real_time();
    let world = world();
    let as_it_was = world.as_it_is();
    let openings = std::cell::RefCell::new(Vec::new());
    let open = || {
        let mut app = world.app(view);
        let first = screen_of(&mut app);
        let mut reach = Reach {
            app: &mut app,
            route: Vec::new(),
        };
        route(&mut reach);
        let route = reach.route;
        openings.borrow_mut().push(Opening { first, route });
        app
    };
    let steps = every_listed_key_does_something(name, &open);
    world.put_back(as_it_was);
    let mut openings = openings.into_inner().into_iter();
    let mut popup: Option<Popup> = None;
    let mut acted = 0;
    for step in &steps {
        match step {
            Step::Opened => {
                drop(popup.take());
                let opening = openings.next().expect("an opening for every Opened step");
                popup = Some(Popup::open(name, &world, view, &opening));
            }
            Step::Pressed(pressed) => {
                let shown = popup.as_mut().expect("the popup is open");
                shown.answers(pressed);
                acted += usize::from(pressed.acted);
            }
        }
    }
    assert!(acted > 0, "{name}: no key was pressed");
}

fn into_the_preview(r: &mut Reach) {
    to_the_long_source_in_files(r);
    r.code(KeyCode::Tab);
}

fn blame_in_files(r: &mut Reach) {
    to_the_long_source_in_files(r);
    r.typed("A");
}

fn history_in_files(r: &mut Reach) {
    to_the_long_source_in_files(r);
    r.typed("L");
}

fn tab(r: &mut Reach) {
    r.code(KeyCode::Tab);
}

fn blame_here(r: &mut Reach) {
    r.typed("A");
}

fn history_here(r: &mut Reach) {
    r.typed("L");
}

fn into_the_status_diff(r: &mut Reach) {
    to_the_long_source_in_status(r);
    r.typed("l");
}

fn into_a_commit_diff(r: &mut Reach) {
    to_the_second_commit(r);
    r.code(KeyCode::Tab);
}

fn history_from_status(r: &mut Reach) {
    to_the_long_source_in_status(r);
    r.typed("L");
}

fn into_a_diff_of_the_history(r: &mut Reach) {
    history_from_status(r);
    r.code(KeyCode::Enter);
}

fn blame_from_status(r: &mut Reach) {
    to_the_long_source_in_status(r);
    r.typed("A");
}

fn into_the_commit_of_a_line(r: &mut Reach) {
    blame_from_status(r);
    r.typed("g");
    r.code(KeyCode::Enter);
}

#[test]
fn the_real_files_tree_answers_every_key_its_box_lists() {
    every_listed_key_works_in_the_real_popup("files, the tree", View::Files, nowhere, keys_world);
}

#[test]
fn the_real_files_preview_answers_every_key_its_box_lists() {
    let name = "files, the preview";
    every_listed_key_works_in_the_real_popup(name, View::Files, into_the_preview, keys_world);
}

fn keys_world_naming_no_browser() -> KeysWorld {
    KeysWorld {
        names_a_browser: false,
        ..keys_world()
    }
}

#[test]
fn the_real_files_preview_answers_every_key_its_box_lists_with_no_browser_named() {
    let name = "files, the preview, no browser named";
    let world = keys_world_naming_no_browser;
    every_listed_key_works_in_the_real_popup(name, View::Files, into_the_preview, world);
}

#[test]
fn b_with_no_browser_named_asks_away_from_a_mac_then_hands_the_file_to_the_opener() {
    let name = "b with no browser named";
    let world = keys_world_naming_no_browser();
    let mut app = world.app(View::Files);
    let first = screen_of(&mut app);
    let mut reach = Reach {
        app: &mut app,
        route: Vec::new(),
    };
    to_the_long_source_in_files(&mut reach);
    let opening = Opening {
        first,
        route: reach.route,
    };
    let mut popup = Popup::open(name, &world, View::Files, &opening);
    let long = world.root.join(LONG_SOURCE).display().to_string();
    popup.pty.send(b"b");
    let ran = match &app.settings.browser {
        Browser::System => {
            popup.until("the question of b", |p| {
                p.screen().contains("open long.rs in its own application?")
            });
            assert_eq!(world.ran(), 0, "nothing runs before the answer");
            popup.pty.send(b"y");
            format!("opener {long}\n")
        }
        Browser::Apps(apps) => {
            assert_eq!(apps, &["Google Chrome", "Safari"]);
            format!("open -a Google Chrome {long}\n")
        }
        Browser::Program(program) => panic!("no browser is named, yet {program} was read"),
    };
    popup.until("the opener to run", |p| p.world.ran() > 0);
    assert_eq!(std::fs::read_to_string(&world.log).unwrap(), ran);
}

#[test]
fn a_real_blame_in_files_answers_every_key_its_box_lists() {
    every_listed_key_works_in_the_real_popup(
        "files, blame",
        View::Files,
        blame_in_files,
        keys_world,
    );
}

#[test]
fn a_real_history_in_files_answers_every_key_its_box_lists() {
    let name = "files, history of a file";
    every_listed_key_works_in_the_real_popup(name, View::Files, history_in_files, keys_world);
}

#[test]
fn the_real_customisations_list_answers_every_key_its_box_lists() {
    let name = "customisations, the list";
    every_listed_key_works_in_the_real_popup(name, View::Custom, nowhere, custom_keys_world);
}

#[test]
fn a_real_customisation_read_answers_every_key_its_box_lists() {
    every_listed_key_works_in_the_real_popup(
        "customisations, a file",
        View::Custom,
        tab,
        custom_keys_world,
    );
}

#[test]
fn a_real_blame_in_customisations_answers_every_key_its_box_lists() {
    let name = "customisations, blame";
    every_listed_key_works_in_the_real_popup(name, View::Custom, blame_here, custom_keys_world);
}

#[test]
fn a_real_history_in_customisations_answers_every_key_its_box_lists() {
    let name = "customisations, history of a file";
    every_listed_key_works_in_the_real_popup(name, View::Custom, history_here, custom_keys_world);
}

#[test]
fn the_real_status_list_answers_every_key_its_box_lists() {
    every_listed_key_works_in_the_real_popup("status, the list", View::Status, nowhere, keys_world);
}

#[test]
fn the_real_status_diff_answers_every_key_its_box_lists() {
    let name = "status, the diff";
    every_listed_key_works_in_the_real_popup(name, View::Status, into_the_status_diff, keys_world);
}

#[test]
fn the_real_review_diff_answers_every_key_its_box_lists() {
    let name = "review, the diff";
    every_listed_key_works_in_the_real_popup(
        name,
        View::Changes,
        to_a_comment_in_review,
        keys_world,
    );
}

#[test]
fn the_real_review_file_list_answers_every_key_its_box_lists() {
    every_listed_key_works_in_the_real_popup(
        "review, the file list",
        View::Changes,
        tab,
        keys_world,
    );
}

#[test]
fn the_real_history_answers_every_key_its_box_lists() {
    every_listed_key_works_in_the_real_popup("history", View::History, nowhere, keys_world);
}

#[test]
fn the_files_of_a_real_commit_answer_every_key_their_box_lists() {
    let name = "a commit, its files";
    every_listed_key_works_in_the_real_popup(name, View::History, to_the_second_commit, keys_world);
}

#[test]
fn the_diff_of_a_real_commit_answers_every_key_its_box_lists() {
    let name = "a commit, a diff";
    every_listed_key_works_in_the_real_popup(name, View::History, into_a_commit_diff, keys_world);
}

#[test]
fn the_real_history_of_a_file_answers_every_key_its_box_lists() {
    let name = "history of a file";
    every_listed_key_works_in_the_real_popup(name, View::Status, history_from_status, keys_world);
}

#[test]
fn a_diff_in_the_real_history_of_a_file_answers_every_key_its_box_lists() {
    let name = "history of a file, a diff";
    let route = into_a_diff_of_the_history;
    every_listed_key_works_in_the_real_popup(name, View::Status, route, keys_world);
}

#[test]
fn a_real_blame_answers_every_key_its_box_lists() {
    every_listed_key_works_in_the_real_popup("blame", View::Status, blame_from_status, keys_world);
}

#[test]
fn the_real_commit_of_a_blamed_line_answers_every_key_its_box_lists() {
    let name = "blame, the commit of a line";
    let route = into_the_commit_of_a_line;
    every_listed_key_works_in_the_real_popup(name, View::Status, route, keys_world);
}

#[test]
fn the_real_branches_tab_answers_every_key_its_box_lists() {
    every_listed_key_works_in_the_real_popup("branches", View::Branches, nowhere, keys_world);
}

#[test]
fn the_real_worktrees_tab_answers_every_key_its_box_lists() {
    every_listed_key_works_in_the_real_popup("worktrees", View::Worktrees, nowhere, keys_world);
}

#[test]
fn status_shows_a_mode_line_endings_and_a_link_as_they_changed_and_writes_only_the_link() {
    use std::os::unix::fs::PermissionsExt;
    let outside = TempDir::new("pty-link-outside");
    write(outside.path(), "secret.txt", "secret one\nsecret two\n");
    let secret = outside.path().join("secret.txt");
    let repo = repo_with(&[
        ("crlf.txt", "unchanged\nsecond\n"),
        ("run.sh", "echo run\n"),
    ]);
    let root = repo.path();
    git(root, &["config", "core.autocrlf", "false"]);
    git(root, &["config", "core.fileMode", "true"]);
    write(root, "crlf.txt", "unchanged\r\nsecond\r\n");
    let runnable = std::fs::Permissions::from_mode(0o755);
    std::fs::set_permissions(root.join("run.sh"), runnable).unwrap();
    std::os::unix::fs::symlink(&secret, root.join("out")).unwrap();
    let untouched = |why: &str| {
        let read = std::fs::read_to_string(&secret).unwrap();
        assert_eq!(read, "secret one\nsecret two\n", "{why}");
    };
    let state = TempDir::new("pty-kinds-of-change-state");
    let stubs = TempDir::new("pty-kinds-of-change-stubs");
    git_made_slow(stubs.path());
    let path = format!(
        "{}:{}",
        stubs.path().display(),
        std::env::var("PATH").unwrap_or_default()
    );
    let state_s = state.path().display().to_string();
    let root_s = root.display().to_string();
    let mut p = spawn(
        &[&root_s, "--view", "status"],
        &[("CODEMAP_STATE_DIR", &state_s), ("PATH", &path)],
        120,
        30,
    );
    wait_for_all(
        &p,
        &[
            "not staged · 3",
            "crlf.txt   +2 −2   line endings changed · LF → CRLF",
            "+ unchanged␍",
            "? out",
        ],
    );
    press(&mut p, b"j", "out   +1   link → ");
    assert!(!p.screen().contains("secret one"), "{}", p.screen());
    press(&mut p, b" ", "staged out");
    let staged = git(root, &["ls-files", "--stage", "--", "out"]);
    assert!(staged.starts_with("120000 "), "{staged}");
    untouched("after staging");
    press(&mut p, b"g", "out   +1   link → ");
    press(&mut p, b" ", "unstaged out");
    assert_eq!(git(root, &["ls-files", "--", "out"]), "");
    untouched("after unstaging");
    press(&mut p, b"x", "delete the untracked link out?");
    press(&mut p, b"y", "deleted out");
    assert!(std::fs::symlink_metadata(root.join("out")).is_err());
    untouched("after discarding");
    press(&mut p, b"g", "crlf.txt   +2 −2");
    press(
        &mut p,
        b"j",
        "run.sh   now runs as a program (100644 → 100755)",
    );
    let screen = p.screen();
    assert!(!screen.contains("no text changes"), "{screen}");
    quits_with_q(p);
}

struct SlowGit {
    _stubs: TempDir,
    path: String,
}

fn slow_git(name: &str) -> SlowGit {
    let stubs = TempDir::new(name);
    git_made_slow(stubs.path());
    let path = format!(
        "{}:{}",
        stubs.path().display(),
        std::env::var("PATH").unwrap_or_default()
    );
    SlowGit {
        _stubs: stubs,
        path,
    }
}

struct KeptForThePopup {
    _state: TempDir,
    _slow: SlowGit,
}

fn history_popup(root: &std::path::Path, cols: u16, rows: u16) -> (Pty, KeptForThePopup) {
    let state = TempDir::new("pty-history-state");
    let slow = slow_git("pty-history-stubs");
    let state_s = state.path().display().to_string();
    let root_s = root.display().to_string();
    let p = spawn(
        &[&root_s, "--view", "history"],
        &[("CODEMAP_STATE_DIR", &state_s), ("PATH", &slow.path)],
        cols,
        rows,
    );
    let kept = KeptForThePopup {
        _state: state,
        _slow: slow,
    };
    (p, kept)
}

#[test]
fn the_real_history_walks_only_the_branches_and_ends_a_shallow_clone_quietly() {
    let tmp = TempDir::new("pty-shallow");
    let source = tmp.path().join("source");
    std::fs::create_dir_all(&source).unwrap();
    git(&source, &["init", "-q"]);
    for n in 1..=4 {
        commit_file(&source, "a.txt", &format!("{n}\n"), &format!("commit {n}"));
    }
    let url = format!("file://{}", source.display());
    git(tmp.path(), &["clone", "-q", "--depth", "2", &url, "copy"]);
    let copy = tmp.path().join("copy");
    git(&copy, &["notes", "add", "-m", "a note"]);
    write(&copy, "a.txt", "stashed\n");
    git(&copy, &["stash", "push", "-q", "-m", "my stash"]);
    let (mut p, _state) = history_popup(&copy, 120, 16);
    let screen = wait_for_all(
        &p,
        &[
            "history · 2 commits · all branches",
            "2 commits · 1 branch · 1 worktree · HEAD main",
            "commit 4  main   origin/main",
            "commit 3  shallow · history ends here",
        ],
    );
    for left_out in ["grafted", "my stash", "Notes added", "index on main"] {
        assert!(!screen.contains(left_out), "{left_out}\n{screen}");
    }
    press_until_gone(&mut p, b"G\r", "history · 2 commits");
    let opened = wait_for_all(&p, &["commit 3", "shallow · history ends here"]);
    assert!(!opened.contains("grafted"), "{opened}");
    quits_with_q(p);
}

#[test]
fn the_real_diff_of_a_commit_stops_when_its_last_line_reaches_the_bottom() {
    let repo = repo_with(&[("short.txt", "one\n")]);
    let long: String = (1..=60).map(|n| format!("line {n:02}\n")).collect();
    commit_file(repo.path(), "long.txt", &long, "feat: a long file");
    let (mut p, _state) = history_popup(repo.path(), 100, 20);
    p.wait_for("history · 2 commits", 0, NEVER)
        .expect("the history");
    press_until_gone(&mut p, b"\r", "history · 2 commits");
    wait_for_all(&p, &["long.txt   +60", "@@ lines 1–60"]);
    p.send(b"\t");
    press_until_gone(&mut p, b"G", "@@ lines 1–60");
    let screen = wait_for_all(&p, &["60 + line 60"]);
    let rows: Vec<&str> = screen.lines().collect();
    let last = rows.iter().rposition(|r| r.contains("line 60")).unwrap();
    assert!(rows[last - 1].contains("line 59"), "{screen}");
    press_until_gone(&mut p, b"k", "line 60");
    let up = p.screen();
    let rows: Vec<&str> = up.lines().collect();
    assert!(
        rows[last].contains("line 59"),
        "line 60 was on the last row of the pane\n{up}"
    );
    quits_with_q(p);
}

#[test]
fn the_real_commit_page_reads_a_long_message_to_its_end() {
    let repo = repo_with(&[("a.txt", "1\n")]);
    write(repo.path(), "a.txt", "2\n");
    let body: String = (1..=300)
        .map(|n| format!("reason {n:03}: why it changed\n"))
        .collect();
    git(
        repo.path(),
        &["commit", "-qam", "feat: a long story", "-m", &body],
    );
    let (mut p, _state) = history_popup(repo.path(), 100, 20);
    p.wait_for("history · 2 commits", 0, NEVER)
        .expect("the history");
    press_until_gone(&mut p, b"\r", "history · 2 commits");
    wait_for_all(&p, &["message · 302 lines", "lines more", "a.txt   +1 −1"]);
    press_until_gone(&mut p, b"k", "a.txt   +1 −1");
    wait_for_all(&p, &["reason 001: why it changed"]);
    p.send(b"\t");
    press(&mut p, b"G", "reason 300: why it changed");
    press(&mut p, b"e", "no file is selected");
    press_until_gone(&mut p, b"g", "reason 300");
    wait_for_all(&p, &["reason 001: why it changed"]);
    quits_with_q(p);
}

fn to_the_message_of_the_second_commit(r: &mut Reach) {
    to_the_second_commit(r);
    r.typed("k");
}

#[test]
fn the_message_row_of_a_real_commit_answers_every_key_its_box_lists() {
    let name = "a commit, its message";
    let route = to_the_message_of_the_second_commit;
    every_listed_key_works_in_the_real_popup(name, View::History, route, keys_world);
}

#[test]
fn a_stopped_merge_is_resolved_in_the_status_tab_and_committed_with_both_parents() {
    let repo = repo_with(&[("f.txt", "a\nb\nc\n")]);
    let root = repo.path();
    commits_as_test(root);
    git(root, &["checkout", "-q", "-b", "other"]);
    write(root, "f.txt", "a\nOTHER\nc\n");
    git(root, &["commit", "-q", "-am", "other"]);
    git(root, &["checkout", "-q", "main"]);
    write(root, "f.txt", "a\nMAIN\nc\n");
    git(root, &["commit", "-q", "-am", "main"]);
    let merge = git_output(root, &["merge", "-q", "other"]);
    assert_eq!(merge.status.code(), Some(1));
    let state = TempDir::new("pty-merge-state");
    let stubs = TempDir::new("pty-merge-stubs");
    git_made_slow(stubs.path());
    let path = format!(
        "{}:{}",
        stubs.path().display(),
        std::env::var("PATH").unwrap_or_default()
    );
    let state_s = state.path().display().to_string();
    let root_s = root.display().to_string();
    let mut p = spawn(
        &[&root_s, "--view", "status"],
        &[("CODEMAP_STATE_DIR", &state_s), ("PATH", &path)],
        120,
        30,
    );
    wait_for_all(
        &p,
        &[
            "merging other · 1 file in conflict",
            "in conflict · 1",
            "U f.txt",
            "<<<<<<< HEAD",
        ],
    );
    press(&mut p, b"c", "1 file is still in conflict: f.txt");
    assert!(!p.screen().contains("commit the merge"), "{}", p.screen());

    write(root, "f.txt", "a\nMAIN and OTHER\nc\n");
    press(&mut p, b" ", "f.txt marked as resolved");
    wait_for_all(&p, &["merging other", " staged · 1"]);
    press(&mut p, b"c", "commit the merge to main");
    wait_for_all(&p, &["subject  Merge branch 'other'"]);
    press(&mut p, b"\r", "committed ");
    let parents = git(root, &["rev-list", "--parents", "-n", "1", "HEAD"]);
    assert_eq!(parents.split_whitespace().count(), 3, "{parents}");
    assert_eq!(git(root, &["status", "--porcelain=v1"]), "");
    assert!(!p.screen().contains("merging"), "{}", p.screen());
    quits_with_q(p);
}

#[test]
fn a_narrow_review_opens_on_its_file_list_and_tab_esc_move_between_the_panes() {
    let repo = repo_with(&[("a.txt", "one\n"), ("b.txt", "two\n")]);
    write(repo.path(), "a.txt", "one\nmore\n");
    write(repo.path(), "b.txt", "two\nmore\n");
    let state = TempDir::new("pty-narrow-state");
    let state_s = state.path().display().to_string();
    let root_s = repo.path().display().to_string();
    let mut p = spawn(
        &[&root_s, "--view", "review"],
        &[("CODEMAP_STATE_DIR", &state_s)],
        60,
        16,
    );
    wait_for_all(&p, &["reviewed 0 of 2 hunks", "M a.txt", "M b.txt"]);
    assert!(!p.screen().contains("@@ lines"), "{}", p.screen());
    press_until_gone(&mut p, b"\r", "M b.txt");
    wait_for_all(&p, &["a.txt   +1", "@@ lines 1–2"]);
    press_until_gone(&mut p, b"\x1b", "@@ lines");
    wait_for_all(&p, &["M a.txt", "M b.txt"]);
    press_until_gone(&mut p, b"\t", "M b.txt");
    wait_for_all(&p, &["@@ lines 1–2"]);
    press_until_gone(&mut p, b"\t", "@@ lines");
    wait_for_all(&p, &["M a.txt", "M b.txt"]);
    quits_with_q(p);
}

#[test]
fn the_test_screen_joins_a_mark_or_a_joiner_to_its_cell_and_keeps_a_wide_character_whole() {
    let family = "👨\u{200d}👩\u{200d}👧";
    let marked = "e\u{301}\u{301}\u{301}";
    let after_the_family = 1 + codemap::util::width(family);
    let mut screen = Screen::new(10, 5);
    screen.feed(format!("café-{marked}|\r\n").as_bytes());
    screen.feed(format!("a{family}b\r\n").as_bytes());
    screen.feed("\x1b[3;10H日\x1b[3;1Hxy".as_bytes());
    screen.feed("\x1b[4;9H日".as_bytes());
    screen.feed("\x1b[5;1H日本\x1b[5;2Ha".as_bytes());
    screen.feed("\x1b[1;7HX".as_bytes());
    screen.feed(format!("\x1b[2;{}HB", after_the_family + 1).as_bytes());
    let text = screen.text();
    let rows: Vec<&str> = text.lines().collect();
    assert_eq!(
        rows,
        [
            format!("café-{marked}X").as_str(),
            format!("a{family}B").as_str(),
            "xy",
            "        日",
            " a本",
        ]
    );
}

#[test]
fn a_link_that_became_a_file_is_one_row_and_x_then_y_brings_the_link_back() {
    let repo = repo_with(&[("target.txt", "the target\n"), ("keep.txt", "k\n")]);
    let root = repo.path();
    commits_as_test(root);
    std::os::unix::fs::symlink("target.txt", root.join("l2f")).unwrap();
    git(root, &["add", "l2f"]);
    git(root, &["commit", "-q", "-m", "a link"]);
    std::fs::remove_file(root.join("l2f")).unwrap();
    write(root, "l2f", "now a file\n");
    let state = TempDir::new("pty-kind-state");
    let state_s = state.path().display().to_string();
    let root_s = root.display().to_string();
    let mut p = spawn(
        &[&root_s, "--view", "status"],
        &[("CODEMAP_STATE_DIR", &state_s)],
        120,
        24,
    );
    let screen = wait_for_all(&p, &["0 staged · 1 not staged", " T l2f", "now a file"]);
    assert!(
        !screen.contains(" D l2f") && !screen.contains(" A l2f"),
        "{screen}"
    );
    press(&mut p, b"x", "Discard it and bring the link back?");
    press(&mut p, b"y", "l2f is a link again");
    assert_eq!(
        std::fs::read_link(root.join("l2f")).unwrap(),
        std::path::Path::new("target.txt")
    );
    assert_eq!(
        std::fs::read_to_string(root.join("target.txt")).unwrap(),
        "the target\n"
    );
    assert_eq!(git(root, &["status", "--porcelain=v1"]), "");
    quits_with_q(p);
}

#[test]
fn files_lists_a_folder_it_cannot_read_and_every_key_says_so() {
    let repo = repo_with(&[("a.txt", "alpha words\n")]);
    let root = repo.path();
    write(root, "locked/hidden.txt", "hidden\n");
    write(root, "zz.txt", "after the locked folder\n");
    let Some(guard) = NoPermission::on(&root.join("locked")) else {
        return;
    };
    let state = TempDir::new("pty-unread-state");
    let bin = TempDir::new("pty-unread-bin");
    let (opener, opened) = recording_opener(bin.path());
    let (editor, edited) = recording_editor(bin.path());
    let state_s = state.path().display().to_string();
    let opener_s = opener.display().to_string();
    let root_s = root.display().to_string();
    let mut p = spawn(
        &[&root_s, "--view", "files"],
        &[
            ("CODEMAP_STATE_DIR", &state_s),
            (codemap::open::OPENER_ENV, &opener_s),
            ("CODEMAP_BROWSER", "/nonexistent/browser"),
            ("EDITOR", &editor),
        ],
        160,
        20,
    );
    wait_for_all(
        &p,
        &[
            " files · 2",
            "locked cannot be read (no permission)",
            "zz.txt",
        ],
    );
    find_in_files(&mut p, "locked", "folder · cannot be read (no permission)");
    let refused = "locked cannot be read (no permission) · nothing to";
    press(&mut p, b"\r", &format!("{refused} edit"));
    press(&mut p, b"l", &format!("{refused} open"));
    press(&mut p, b"o", &format!("{refused} open"));
    press(&mut p, b"e", &format!("{refused} edit"));
    assert!(!edited.exists() && !opened.exists());
    quits_with_q(p);
    drop(guard);
}

#[test]
fn the_real_worktrees_tab_says_a_linked_worktree_is_in_the_middle_of_a_merge() {
    let repo = a_merge_stopped_in_a_linked_worktree();
    let state = TempDir::new("pty-worktrees-merge-state");
    let state_s = state.path().display().to_string();
    let root_s = repo.main.display().to_string();
    let mut p = spawn(
        &[&root_s, "--view", "worktrees"],
        &[("CODEMAP_STATE_DIR", &state_s)],
        140,
        30,
    );
    wait_for_all(
        &p,
        &[
            " worktrees · 2",
            "      main   clean",
            "      linkedb   merging other · 1 file in conflict",
        ],
    );
    press(&mut p, b"j", "in conflict · 1");
    let screen = wait_for_all(&p, &["U f.txt", "both changed"]);
    assert!(!screen.contains("nothing to commit"), "{screen}");
    press(&mut p, b"\r", "every tab now shows ");
    press(&mut p, b"1", "merging other · 1 file in conflict");
    quits_with_q(p);
}

#[test]
fn the_real_branches_tab_says_a_merge_is_under_way_and_refuses_a_switch_in_plain_words() {
    let repo = a_merge_stopped_in_a_linked_worktree();
    let state = TempDir::new("pty-branches-merge-state");
    let state_s = state.path().display().to_string();
    let root_s = repo.linked.display().to_string();
    let mut p = spawn(
        &[&root_s, "--view", "branches"],
        &[("CODEMAP_STATE_DIR", &state_s)],
        140,
        30,
    );
    let screen = wait_for_all(
        &p,
        &[
            " local · 3",
            "linkedb   current branch",
            "● linkedb    merging other · 1 file in conflict",
        ],
    );
    let said = screen.matches("merging other · 1 file in conflict").count();
    assert_eq!(
        said, 2,
        "in the row and on a row of its own in the details\n{screen}"
    );
    press(&mut p, b"j", "main   checked out in");
    press(&mut p, b"j", "1 commit not on main");
    let refused = "a merge is in progress: finish it in Status, or stop it in a terminal";
    press(&mut p, b"\r", refused);
    let screen = p.screen();
    assert!(!screen.contains("fatal"), "{screen}");
    quits_with_q(p);
    assert_eq!(
        git(&repo.linked, &["branch", "--show-current"]).trim(),
        "linkedb"
    );
}

#[test]
fn the_real_status_list_keeps_its_title_and_folder_in_view_as_it_scrolls() {
    let mut files: Vec<String> = Vec::new();
    for folder in ["a", "b", "c"] {
        for n in 0..6 {
            files.push(format!("{folder}/{folder}{n}.txt"));
        }
    }
    let listed: Vec<(&str, &str)> = files.iter().map(|path| (path.as_str(), "one\n")).collect();
    let repo = repo_with(&listed);
    let root = repo.path();
    for path in &files {
        write(root, path, "one\ntwo\n");
    }
    let state = TempDir::new("pty-status-scroll-state");
    let state_s = state.path().display().to_string();
    let root_s = root.display().to_string();
    let mut p = spawn(
        &[&root_s, "--view", "status"],
        &[("CODEMAP_STATE_DIR", &state_s)],
        100,
        16,
    );
    wait_for_all(&p, &["not staged · 18", "a/", "a0.txt", "↓ more"]);
    wait_until_gone(&p, "↑ more");
    press(&mut p, b"G", "c5.txt");
    wait_for_all(&p, &["not staged · 18", "c/", "↑ more", "c5.txt"]);
    wait_until_gone(&p, "↓ more");
    press(&mut p, b"g", "a0.txt");
    wait_for_all(&p, &["not staged · 18", "a/", "a0.txt", "↓ more"]);
    wait_until_gone(&p, "↑ more");
    press(&mut p, b"\x04", "c/c3.txt");
    wait_for_all(&p, &["not staged · 18", "\n c/ ", "↑ more", "c4.txt"]);
    for path in ["c/c2.txt", "c/c1.txt", "c/c0.txt", "b/b5.txt"] {
        press(&mut p, b"k", path);
    }
    wait_for_all(&p, &["not staged · 18", "\n b/ ", "↑ more", "b4.txt"]);
    quits_with_q(p);
}

fn wait_until_gone(p: &Pty, gone: &str) {
    let deadline = std::time::Instant::now() + NEVER;
    while p.screen().contains(gone) {
        assert!(
            std::time::Instant::now() < deadline,
            "{gone:?} is still shown; screen:\n{}",
            p.screen()
        );
        std::thread::sleep(LOOK_AGAIN);
    }
}

fn modifier_number(held: KeyModifiers) -> u8 {
    1 + u8::from(held.contains(KeyModifiers::SHIFT))
        + 2 * u8::from(held.contains(KeyModifiers::ALT))
        + 4 * u8::from(held.contains(KeyModifiers::CONTROL))
}

fn every_way_to_send_a_held_key(key: KeyEvent) -> Vec<Vec<u8>> {
    let n = modifier_number(key.modifiers);
    let alt_alone = key.modifiers.difference(KeyModifiers::SHIFT) == KeyModifiers::ALT;
    let ctrl_alone = key.modifiers == KeyModifiers::CONTROL;
    let csi_u = |codepoint: u32| format!("\x1b[{codepoint};{n}u").into_bytes();
    let csi = |code: &str| {
        format!("\x1b[{code}")
            .replace('#', &n.to_string())
            .into_bytes()
    };
    let escaped = |bytes: &[u8]| [b"\x1b".as_slice(), bytes].concat();
    let mut ways = Vec::new();
    match key.code {
        KeyCode::Char(c) => {
            if alt_alone && !matches!(c, '[' | 'O') {
                ways.push(escaped(c.to_string().as_bytes()));
            }
            if ctrl_alone && c.is_ascii_lowercase() && !matches!(c, 'i' | 'm') {
                ways.push(vec![(c as u8) & 0x1f]);
            }
            ways.push(csi_u(c as u32));
        }
        KeyCode::Enter | KeyCode::Tab | KeyCode::Backspace => {
            let (byte, codepoint) = match key.code {
                KeyCode::Enter => (b'\r', 13),
                KeyCode::Tab => (b'\t', 9),
                _ => (0x7f, 127),
            };
            if alt_alone {
                ways.push(escaped(&[byte]));
            }
            ways.push(csi_u(codepoint));
        }
        KeyCode::Esc => ways.push(csi_u(27)),
        KeyCode::BackTab => ways.push(format!("\x1b[9;{}u", n | 1).into_bytes()),
        KeyCode::Up => ways.push(csi("1;#A")),
        KeyCode::Down => ways.push(csi("1;#B")),
        KeyCode::Right => ways.push(csi("1;#C")),
        KeyCode::Left => ways.push(csi("1;#D")),
        KeyCode::Home => ways.push(csi("1;#H")),
        KeyCode::End => ways.push(csi("1;#F")),
        KeyCode::PageUp => ways.push(csi("5;#~")),
        KeyCode::PageDown => ways.push(csi("6;#~")),
        other => panic!("no way to send {other:?} held"),
    }
    ways
}

fn held_keys_change_nothing_in_the_real_popup(
    name: &str,
    view: View,
    route: Route,
    world: &KeysWorld,
) {
    let as_it_was = world.as_it_is();
    let mut app = world.app(view);
    let first = screen_of(&mut app);
    let mut reach = Reach {
        app: &mut app,
        route: Vec::new(),
    };
    route(&mut reach);
    let opening = Opening {
        first,
        route: reach.route,
    };
    let held = held_with_alt_or_ctrl(&codemap::ui::help::keys_here(&app));
    let shown = screen_of(&mut app);
    keys::handle(
        &mut app,
        KeyEvent::new(KeyCode::Char('?'), KeyModifiers::NONE),
    );
    let with_the_box = screen_of(&mut app);
    world.put_back(as_it_was);
    let mut popup = Popup::open(name, world, view, &opening);
    for key in &held {
        for bytes in every_way_to_send_a_held_key(*key) {
            popup.pty.send(&bytes);
        }
    }
    popup.pty.send(b"?");
    popup.comes_to(&with_the_box, "the keys box, once every held key was sent");
    popup.pty.send(ESC_THAT_CANNOT_RUN_INTO_THE_NEXT_KEY);
    popup.comes_to(&shown, "the page as it was before the held keys");
    assert_eq!(world.ran(), 0, "{name}: a held key ran a program");
}

#[test]
fn keys_held_with_alt_or_ctrl_change_nothing_on_any_real_page() {
    the_clock_set_to_the_real_time();
    for (name, view) in [
        ("files, held keys", View::Files),
        ("status, held keys", View::Status),
        ("review, held keys", View::Changes),
        ("history, held keys", View::History),
        ("branches, held keys", View::Branches),
        ("worktrees, held keys", View::Worktrees),
    ] {
        let a_world_no_popup_has_run_in = keys_world();
        held_keys_change_nothing_in_the_real_popup(
            name,
            view,
            nowhere,
            &a_world_no_popup_has_run_in,
        );
    }
    let custom = custom_keys_world();
    let name = "customisations, held keys";
    held_keys_change_nothing_in_the_real_popup(name, View::Custom, nowhere, &custom);
}

#[test]
fn a_lone_escape_then_a_key_both_act_but_escape_and_a_key_in_one_write_are_one_held_key() {
    the_clock_set_to_the_real_time();
    let world = keys_world();
    let mut app = world.app(View::Files);
    let tree = screen_of(&mut app);
    let pressed = |app: &mut App, code: KeyCode| {
        keys::handle(app, KeyEvent::new(code, KeyModifiers::NONE));
        screen_of(app)
    };
    let with_the_box = pressed(&mut app, KeyCode::Char('?'));
    pressed(&mut app, KeyCode::Esc);
    let moved = pressed(&mut app, KeyCode::Char('k'));
    assert_ne!(moved, tree);
    let opening = Opening {
        first: tree.clone(),
        route: Vec::new(),
    };
    let mut popup = Popup::open("escape and a key", &world, View::Files, &opening);
    popup.pty.send(b"?");
    popup.comes_to(&with_the_box, "the keys box");
    popup.pty.send(b"\x1bq");
    popup.pty.send(ESC_THAT_CANNOT_RUN_INTO_THE_NEXT_KEY);
    popup.comes_to(
        &tree,
        "the box and the tree as they were: escape and q in one write are alt q",
    );
    popup.pty.send(b"?");
    popup.comes_to(&with_the_box, "the keys box again");
    popup.pty.send(b"\x1b");
    popup.comes_to(&tree, "the box closed by an escape sent alone");
    popup.pty.send(b"k");
    popup.comes_to(&moved, "k moving up once the escape had acted");
    assert_eq!(world.ran(), 0);
}

fn inside_the_message_of_the_second_commit(r: &mut Reach) {
    to_the_message_of_the_second_commit(r);
    r.code(KeyCode::Enter);
}

#[test]
fn inside_the_message_of_a_real_commit_every_key_its_box_lists_works() {
    let name = "a commit, inside its message";
    let route = inside_the_message_of_the_second_commit;
    every_listed_key_works_in_the_real_popup(name, View::History, route, keys_world);
}

const REAL_SIZES: [(u16, u16); 4] = [(164, 34), (80, 24), (60, 12), (40, 8)];
const REAL_TALL_WORDS: usize = 800;

fn popup_at(root: &std::path::Path, view: &str, cols: u16, rows: u16) -> (Pty, TempDir) {
    let state = TempDir::new("pty-tall-state");
    let state_s = state.path().display().to_string();
    let root_s = root.display().to_string();
    let p = spawn(
        &[&root_s, "--view", view],
        &[("CODEMAP_STATE_DIR", &state_s)],
        cols,
        rows,
    );
    (p, state)
}

fn screen_where(p: &Pty, watch: &mut Watch, what: &str, holds: impl Fn(&str) -> bool) -> String {
    let deadline = std::time::Instant::now() + NEVER;
    loop {
        let screen = watch.text(p);
        if holds(&screen) {
            return screen;
        }
        assert!(std::time::Instant::now() < deadline, "{what}\n{screen}");
        std::thread::sleep(Duration::from_millis(3));
    }
}

fn is_a_tall_word(word: &str, mark: char) -> bool {
    word.strip_prefix(mark).is_some_and(|rest| {
        rest == "BEGIN"
            || rest == "END"
            || (rest.len() == 3 && rest.bytes().all(|b| b.is_ascii_digit()))
    })
}

fn rows_of_tall_words(screen: &str, mark: char) -> Vec<String> {
    screen
        .split('\n')
        .map(|row| {
            let words: Vec<&str> = row
                .split_whitespace()
                .filter(|word| is_a_tall_word(word, mark))
                .collect();
            words.join(" ")
        })
        .filter(|words| !words.is_empty())
        .collect()
}

fn a_whole_frame(rows: &[String], mark: char) -> bool {
    let words: Vec<&str> = rows
        .iter()
        .flat_map(|row| row.split(' '))
        .filter_map(|word| word.strip_prefix(mark))
        .collect();
    let numbers: Vec<u32> = words.iter().filter_map(|word| word.parse().ok()).collect();
    let begins_first = words.iter().skip(1).all(|word| *word != "BEGIN");
    let ends_last = words.iter().rev().skip(1).all(|word| *word != "END");
    begins_first && ends_last && numbers.windows(2).all(|pair| pair[1] == pair[0] + 1)
}

fn one_row_down(before: &str, now: &str) -> bool {
    let (before, now) = (
        rows_of_tall_words(before, 'v'),
        rows_of_tall_words(now, 'v'),
    );
    a_whole_frame(&now, 'v') && before.len() > 1 && before.get(1) == now.first()
}

fn one_row_up(before: &str, now: &str) -> bool {
    let (before, now) = (
        rows_of_tall_words(before, 'v'),
        rows_of_tall_words(now, 'v'),
    );
    a_whole_frame(&now, 'v') && !before.is_empty() && now.get(1) == before.first()
}

struct RowByRow<'a> {
    key: &'a [u8],
    moved: fn(&str, &str) -> bool,
    until: &'a str,
}

fn read_the_tall_line_row_by_row(p: &mut Pty, watch: &mut Watch, walk: RowByRow) {
    let mut screen = watch.text(p);
    let mut presses = 0;
    while !screen.contains(walk.until) {
        let before = screen;
        p.send(walk.key);
        presses += 1;
        assert!(presses < 2000, "{}\n{before}", walk.until);
        let what = format!("each press moves one row, up to {}", walk.until);
        screen = screen_where(p, watch, &what, |now| {
            now.contains(walk.until) || (walk.moved)(&before, now)
        });
    }
}

#[test]
fn a_tall_line_in_the_real_status_reads_to_its_end_at_every_size() {
    let repo = repo_with_tall_lines(REAL_TALL_WORDS);
    for (cols, rows) in REAL_SIZES {
        let (mut p, _state) = popup_at(repo.path(), "status", cols, rows);
        wait_for_all(&p, &["tall.txt"]);
        p.send(b"\t");
        press(&mut p, b"w", "wrapping long");
        press(&mut p, b"G", "vEND");
        press_until_gone(&mut p, b"k", "vEND");
        press(&mut p, b"G", "vEND");
        let mut watch = Watch::new(cols, rows);
        let up = RowByRow {
            key: b"k",
            moved: one_row_up,
            until: "wEND",
        };
        read_the_tall_line_row_by_row(&mut p, &mut watch, up);
        p.send(b"j");
        let what = format!("{cols}x{rows}: j from the end of one tall line to the next");
        screen_where(&p, &mut watch, &what, |now| {
            highest_word(now, 'w').is_none() && now.contains("vBEGIN")
        });
        let down = RowByRow {
            key: b"j",
            moved: one_row_down,
            until: "vEND",
        };
        read_the_tall_line_row_by_row(&mut p, &mut watch, down);
        press(&mut p, b"g", "@@ lines");
        quits_with_q(p);
    }
}

#[test]
fn a_real_commit_reads_a_tall_line_and_a_tall_message_to_their_ends_at_every_size() {
    let repo = repo_with_tall_lines(REAL_TALL_WORDS);
    for (cols, rows) in REAL_SIZES {
        let (mut p, _state) = popup_at(repo.path(), "history", cols, rows);
        wait_for_all(&p, &["initial"]);
        press(&mut p, b"\r", "Test ·");
        p.send(b"\t");
        wait_for_all(&p, &["@@ lines"]);
        press(&mut p, b"w", "wrapping long");
        press(&mut p, b"G", "wEND");
        press_until_gone(&mut p, b"k", "wEND");
        press(&mut p, b"G", "wEND");
        press(&mut p, b"g", "@@ lines");
        p.send(b"\tk\r");
        press(&mut p, b"G", "mEND");
        press_until_gone(&mut p, b"k", "mEND");
        press(&mut p, b"G", "mEND");
        press_until_gone(&mut p, b"g", "mEND");
        quits_with_q(p);
    }
}

#[test]
fn g_in_the_real_preview_of_a_cut_file_ends_just_above_its_note_at_every_size() {
    let line = |n: usize| format!("l{n:05} {}\n", "word ".repeat(18));
    let big: String = (1..=6000).map(line).collect();
    let repo = repo_with(&[("big.txt", &big)]);
    for (cols, rows) in REAL_SIZES {
        let (mut p, _state) = popup_at(repo.path(), "files", cols, rows);
        wait_for_all(&p, &["big.txt"]);
        p.send(b"\t");
        wait_for_all(&p, &["l00001"]);
        p.send(b"G");
        let mut watch = Watch::new(cols, rows);
        let what = format!("{cols}x{rows}: the note on the last row, the last row read above it");
        screen_where(&p, &mut watch, &what, |screen| {
            let shown: Vec<&str> = screen.split('\n').collect();
            let Some((last, above)) = shown.split_last() else {
                return false;
            };
            last.contains("512 KB are shown")
                && above.last().is_some_and(|row| row.contains("word"))
        });
        quits_with_q(p);
    }
}

#[test]
fn the_real_x_checks_the_path_again_when_y_answers() {
    let repo = repo_with(&[("a.txt", "a\n")]);
    let root = repo.path();
    write(root, "d/x.txt", "junk\n");
    let outside = TempDir::new("pty-beside");
    write(outside.path(), "x.txt", "precious\n");
    write(outside.path(), "other.txt", "keep\n");
    let (mut p, _state) = popup_at(root, "status", 120, 30);
    wait_for_all(&p, &["d/x.txt", "untracked"]);
    press(&mut p, b"x", "delete the untracked file d/x.txt?");
    std::fs::remove_dir_all(root.join("d")).unwrap();
    std::os::unix::fs::symlink(outside.path(), root.join("d")).unwrap();
    press(
        &mut p,
        b"y",
        "d is a link now · codeMap will not delete through it",
    );
    assert_eq!(
        std::fs::read_to_string(outside.path().join("x.txt")).unwrap(),
        "precious\n"
    );
    assert_eq!(tree_bytes(outside.path()).len(), 2);
    assert_eq!(status_without_refreshing(root), "?? d\n");
    quits_with_q(p);
}

const SHORT_POPUP: (u16, u16) = (100, 8);

#[test]
fn the_real_long_details_answer_every_key_their_box_lists() {
    with_keys_size(SHORT_POPUP, || {
        let name = "branches, in long details";
        every_listed_key_works_in_the_real_popup(name, View::Branches, tab, keys_world);
        let name = "worktrees, in long details";
        every_listed_key_works_in_the_real_popup(name, View::Worktrees, tab, keys_world);
    });
}

fn page_on(root: &std::path::Path, state: &TempDir, view: &str, cols: u16, rows: u16) -> Pty {
    let state_s = state.path().display().to_string();
    let root_s = root.display().to_string();
    spawn(
        &[&root_s, "--view", view],
        &[("CODEMAP_STATE_DIR", &state_s)],
        cols,
        rows,
    )
}

fn a_worktree_with_many_changed_files() -> TempDir {
    let names: Vec<String> = (0..43).map(|n| format!("f{n:02}.txt")).collect();
    let files: Vec<(&str, &str)> = names.iter().map(|name| (name.as_str(), "one\n")).collect();
    let repo = repo_with(&files);
    for name in &names {
        write(repo.path(), name, "one\ntwo\n");
    }
    for name in &names[..3] {
        git(repo.path(), &["add", name]);
    }
    repo
}

#[test]
fn long_worktree_details_scroll_to_their_last_line_in_the_real_popup() {
    let repo = a_worktree_with_many_changed_files();
    let state = TempDir::new("pty-long-details-state");
    let mut p = page_on(repo.path(), &state, "worktrees", 120, 16);
    wait_for_all(&p, &["worktrees · 1", "staged · 3", "↓ more"]);
    p.send(b"\t");
    press(&mut p, b"j", "↑ more");
    press(&mut p, b"G", "and 18 more");
    wait_for_all(&p, &["and 18 more", "↑ more", "M f24.txt"]);
    wait_until_gone(&p, "↓ more");
    press(&mut p, b"g", "staged · 3");
    press(&mut p, b"h", "↓ more");
    quits_with_q(p);

    let mut p = page_on(repo.path(), &state, "worktrees", 60, 12);
    wait_for_all(&p, &["worktrees · 1", "43 files"]);
    press(&mut p, b"\t", "staged · 3");
    press(&mut p, b"G", "and 18 more");
    wait_for_all(&p, &["and 18 more", "↑ more"]);
    wait_until_gone(&p, "↓ more");
    press(&mut p, b"h", "worktrees · 1");
    quits_with_q(p);
}

#[test]
fn a_worktree_whose_folder_name_holds_a_line_break_is_read_in_the_real_popup() {
    let tmp = TempDir::new("pty-line-break");
    let main = tmp.path().join("main");
    std::fs::create_dir_all(&main).unwrap();
    git(&main, &["init", "-q"]);
    commits_as_test(&main);
    commit_file(&main, "f.txt", "one\n", "base");
    let odd = tmp.path().join("two\nlines");
    git(
        &main,
        &["worktree", "add", "-q", "-b", "nlb", odd.to_str().unwrap()],
    );
    write(&odd, "added.txt", "one\n");
    let state = TempDir::new("pty-line-break-state");
    let mut p = page_on(&main, &state, "worktrees", 140, 16);
    let screen = wait_for_all(&p, &["worktrees · 2", "two·lines", "nlb", "1 file"]);
    assert!(!screen.contains("folder missing"), "{screen}");
    press(&mut p, b"j", "? added.txt");
    let screen = p.screen();
    assert!(!screen.contains("the folder is missing"), "{screen}");
    quits_with_q(p);
}

#[test]
fn the_smallest_question_box_still_says_y_deletes_and_only_y_deletes() {
    let repo = repo_with(&[("a.txt", "a\n")]);
    let root = repo.path();
    write(root, "notes.md", "my notes\n");
    let (mut p, _state) = popup_at(root, "status", 40, 8);
    wait_for_all(&p, &["notes.md"]);
    let asking = [
        "notes.md?",
        "this cannot be undone",
        "y deletes · any other key keeps",
    ];
    p.send(b"x");
    wait_for_all(&p, &asking);
    press(&mut p, b"n", "nothing discarded");
    assert!(!p.screen().contains("y deletes"), "{}", p.screen());
    assert_eq!(
        std::fs::read_to_string(root.join("notes.md")).unwrap(),
        "my notes\n"
    );
    p.send(b"x");
    wait_for_all(&p, &asking);
    press(&mut p, b"\x1b[200~y\x1b[201~", "nothing discarded");
    assert!(root.join("notes.md").exists(), "a pasted y is not typed");
    p.send(b"x");
    wait_for_all(&p, &asking);
    press(&mut p, b"y", "deleted notes.md");
    assert!(!root.join("notes.md").exists());
    quits_with_q(p);
}

#[test]
fn status_and_review_read_a_repository_whose_git_folder_cannot_be_written() {
    let repo = repo_with(&[("f.txt", "a\nb\n")]);
    write(repo.path(), "f.txt", "a\nB\n");
    let state = TempDir::new("pty-read-only-state");
    let Some(_read_only) = ModesTaken::write_from_all_of(&repo.path().join(".git")) else {
        return;
    };
    let mut p = page_on(repo.path(), &state, "status", 120, 14);
    let screen = wait_for_all(&p, &["main", "not staged · 1", "M f.txt", "hunk 1 of 1"]);
    assert!(!screen.contains("Permission denied"), "{screen}");
    press(&mut p, b"2", "since HEAD · 1 file");
    let screen = wait_for_all(&p, &["M f.txt", "0 of 1 reviewed"]);
    assert!(!screen.contains("Permission denied"), "{screen}");
    quits_with_q(p);
}

fn git_that_waits_for(gate: &std::path::Path, stubs: &std::path::Path) {
    let script = format!(
        "#!/bin/sh\nwhile [ ! -e '{}' ]; do sleep 0.01; done\nexec '{}' \"$@\"\n",
        gate.display(),
        the_real_git().display()
    );
    executable(&stubs.join("git"), &script);
}

#[test]
fn moves_pressed_while_the_real_history_reads_apply_once_it_has_read() {
    let repo = repo_with(&[("file-0.txt", "0\n")]);
    for n in 1..=6 {
        let file = format!("file-{n}.txt");
        commit_file(repo.path(), &file, "work\n", &format!("commit {n}"));
    }
    let stubs = TempDir::new("pty-gated-git");
    let gate = stubs.path().join("open");
    git_that_waits_for(&gate, stubs.path());
    let state = TempDir::new("pty-gated-state");
    let path = format!(
        "{}:{}",
        stubs.path().display(),
        std::env::var("PATH").unwrap_or_default()
    );
    let state_s = state.path().display().to_string();
    let root_s = repo.path().display().to_string();
    let mut p = spawn(
        &[&root_s, "--view", "history"],
        &[("CODEMAP_STATE_DIR", &state_s), ("PATH", &path)],
        120,
        16,
    );
    let reading = wait_for_all(&p, &["reading history…"]);
    assert!(!reading.contains("0 commits"), "{reading}");
    p.send(b"jj\rj");
    press(&mut p, b"?", "close, even while typing");
    press_until_gone(&mut p, b"\x1b", "close, even while typing");
    std::fs::write(&gate, "").unwrap();
    let screen = wait_for_all(&p, &["history · 7 commits", "A file-3.txt"]);
    for not_chosen in ["file-6.txt", "file-4.txt", "file-2.txt"] {
        assert!(!screen.contains(not_chosen), "{not_chosen}\n{screen}");
    }
    assert!(
        screen.contains("commit 1"),
        "enter opened nothing\n{screen}"
    );
    quits_with_q(p);
}

fn git_whose_history_waits_for(
    gate: &std::path::Path,
    asked: &std::path::Path,
    stubs: &std::path::Path,
) {
    let script = format!(
        "#!/bin/sh\nfor arg in \"$@\"; do\n  if [ \"$arg\" = --topo-order ]; then\n    echo history >> '{}'\n    while [ ! -e '{}' ]; do sleep 0.01; done\n  fi\ndone\nexec '{}' \"$@\"\n",
        asked.display(),
        gate.display(),
        the_real_git().display()
    );
    executable(&stubs.join("git"), &script);
}

fn times_asked(asked: &std::path::Path) -> usize {
    std::fs::read_to_string(asked)
        .map(|log| log.lines().count())
        .unwrap_or(0)
}

fn asked_until(asked: &std::path::Path, times: usize) {
    let deadline = std::time::Instant::now() + NEVER;
    while times_asked(asked) < times {
        assert!(
            std::time::Instant::now() < deadline,
            "git log was never asked again"
        );
        std::thread::sleep(Duration::from_millis(3));
    }
}

#[test]
fn r_reads_the_real_history_again_while_its_keys_keep_working() {
    let repo = repo_with(&[("file-0.txt", "0\n")]);
    for n in 1..=3 {
        let file = format!("file-{n}.txt");
        commit_file(repo.path(), &file, "work\n", &format!("commit {n}"));
    }
    let stubs = TempDir::new("pty-read-again-git");
    let gate = stubs.path().join("open");
    let asked = stubs.path().join("asked");
    std::fs::write(&gate, "").unwrap();
    git_whose_history_waits_for(&gate, &asked, stubs.path());
    let state = TempDir::new("pty-read-again-state");
    let path = format!(
        "{}:{}",
        stubs.path().display(),
        std::env::var("PATH").unwrap_or_default()
    );
    let state_s = state.path().display().to_string();
    let root_s = repo.path().display().to_string();
    let mut p = spawn(
        &[&root_s, "--view", "history"],
        &[("CODEMAP_STATE_DIR", &state_s), ("PATH", &path)],
        120,
        16,
    );
    wait_for_all(&p, &["history · 4 commits", "commit 3"]);
    let before = times_asked(&asked);
    std::fs::remove_file(&gate).unwrap();
    commit_file(repo.path(), "file-4.txt", "work\n", "commit 4");

    p.send(b"r");
    asked_until(&asked, before + 1);
    press(&mut p, b"j\r", "A file-2.txt");
    let waiting = p.screen();
    assert!(!waiting.contains("reading history…"), "{waiting}");
    p.send(b"r");
    press(&mut p, b"?", "close, even while typing");
    press_until_gone(&mut p, b"\x1b", "close, even while typing");
    std::fs::write(&gate, "").unwrap();
    let screen = wait_for_all(&p, &["read 5 commits again", "A file-2.txt"]);
    assert!(
        !screen.contains("file-4.txt"),
        "the open commit stays\n{screen}"
    );
    press(&mut p, b"\x7f", "history · 5 commits");
    let screen = wait_for_all(&p, &["commit 4", "commit 2"]);
    assert_eq!(
        times_asked(&asked),
        before + 1,
        "one read for two r\n{screen}"
    );
    quits_with_q(p);
}

fn message_of_head(repo: &std::path::Path) -> String {
    let commit = git(repo, &["cat-file", "commit", "HEAD"]);
    let (_, message) = commit.split_once("\n\n").expect("a commit has a message");
    message.to_string()
}

#[test]
fn the_real_commit_box_scrolls_a_long_message_and_commits_every_byte_of_it() {
    let repo = repo_with(&[("app.py", "x = 1\n")]);
    let root = repo.path();
    commits_as_test(root);
    write(root, "app.py", "x = 2\n");
    git(root, &["add", "app.py"]);
    let state = TempDir::new("pty-long-message-state");
    let state_s = state.path().display().to_string();
    let root_s = root.display().to_string();
    let mut p = spawn(
        &[&root_s, "--view", "status"],
        &[("CODEMAP_STATE_DIR", &state_s)],
        80,
        24,
    );
    p.wait_for(" staged · 1", 0, NEVER)
        .expect("the staged file");
    press(&mut p, b"c", "1 file staged");
    let subject = "docs: a message longer than the box";
    press(&mut p, subject.as_bytes(), "longer than the box");
    press(&mut p, b"\t", "enter new line");
    let typed: Vec<String> = (1..=12)
        .map(|n| format!("typed line {n} with 日本語 and \u{e9}"))
        .collect();
    p.send(typed.join("\r").as_bytes());
    wait_for_all(&p, &["typed line 12 with", "↑ more"]);
    p.send(b"\x1b[A\x1b[A\x1b[A\x1b[H");
    press(&mut p, b"INSERTED ", "INSERTED typed line 9 with");
    p.send(b"\x1b[F");
    let pasted: String = (1..=60).map(|n| format!("\npasted line {n}")).collect();
    p.send(format!("\x1b[200~{pasted}\x1b[201~").as_bytes());
    wait_for_all(&p, &["pasted line 60", "↑ more", "↓ more"]);
    press(&mut p, b"\t", "enter commit");
    press(&mut p, b"\r", "committed ");
    let mut body = typed.clone();
    body[8] = format!("INSERTED {}", typed[8]);
    body.splice(9..9, (1..=60).map(|n| format!("pasted line {n}")));
    assert_eq!(
        message_of_head(root),
        format!("{subject}\n\n{}\n", body.join("\n")),
        "the whole message, byte for byte"
    );
    assert!(!p.screen().contains("commit to main"), "{}", p.screen());
    quits_with_q(p);
}

struct WritesOnce {
    gate: std::path::PathBuf,
    wrote: std::path::PathBuf,
}

const WRITTEN_BY_THE_AGENT: &str = "written by the agent\n";

fn git_that_writes_once_after(
    stubs: &std::path::Path,
    call: &str,
    file: &std::path::Path,
) -> WritesOnce {
    let gate = stubs.join("write-now");
    let wrote = stubs.join("written");
    let script = format!(
        "#!/bin/sh\ncase \" $* \" in\n  {call})\n    if [ -e '{gate}' ]; then\n      rm -f '{gate}'\n      '{git}' \"$@\"\n      said=$?\n      printf '{line}' >> '{file}'\n      : > '{wrote}'\n      exit $said\n    fi\n    ;;\nesac\nexec '{git}' \"$@\"\n",
        gate = gate.display(),
        wrote = wrote.display(),
        git = the_real_git().display(),
        line = WRITTEN_BY_THE_AGENT.replace('\n', "\\n"),
        file = file.display(),
    );
    executable(&stubs.join("git"), &script);
    WritesOnce { gate, wrote }
}

const LAST_CALL_OF_A_STATUS_READ: &str = "*\" for-each-ref \"*\" -- refs/heads/\"*";
const FIRST_CALL_OF_A_STATUS_READ: &str = "*\" ls-files -u -z \"*";

fn status_page_with_git(root: &std::path::Path, stubs: &TempDir, state: &TempDir) -> Pty {
    let path = format!(
        "{}:{}",
        stubs.path().display(),
        std::env::var("PATH").unwrap_or_default()
    );
    let state_s = state.path().display().to_string();
    let root_s = root.display().to_string();
    spawn(
        &[&root_s, "--view", "status"],
        &[("CODEMAP_STATE_DIR", &state_s), ("PATH", &path)],
        120,
        16,
    )
}

fn wait_for_one_of(p: &Pty, needles: &[&str]) -> String {
    let deadline = std::time::Instant::now() + NEVER;
    loop {
        let screen = p.screen();
        if needles.iter().any(|n| screen.contains(n)) {
            return screen;
        }
        assert!(
            std::time::Instant::now() < deadline,
            "none of {needles:?}\n{screen}"
        );
        std::thread::sleep(Duration::from_millis(3));
    }
}

const CHANGED_ONCE: &str = "one\ntwo CHANGED\nthree\n";

fn a_repo_with_one_changed_file() -> TempDir {
    let repo = repo_with(&[("f.txt", "one\ntwo\nthree\n"), ("g.txt", "keep\n")]);
    write(repo.path(), "f.txt", CHANGED_ONCE);
    repo
}

#[test]
fn x_and_y_on_a_tracked_file_the_agent_keeps_writing() {
    let repo = a_repo_with_one_changed_file();
    let root = repo.path();
    let stubs = TempDir::new("pty-y-checks-git");
    let file = root.join("f.txt");
    let writes = git_that_writes_once_after(stubs.path(), LAST_CALL_OF_A_STATUS_READ, &file);
    let state = TempDir::new("pty-y-checks-state");
    let mut p = status_page_with_git(root, &stubs, &state);
    wait_for_all(&p, &["M f.txt", "hunk 1 of 1"]);
    p.send(b"x");
    wait_for_all(&p, &["discard 2 changed lines in f.txt?", "y discards"]);
    std::fs::write(&writes.gate, "").unwrap();
    p.send(b"y");
    let screen = wait_for_one_of(&p, &["nothing discarded", "discarded the changes"]);
    assert!(writes.wrote.exists(), "the stand-in never wrote\n{screen}");
    assert!(
        screen.contains("f.txt changed since the question was asked · nothing discarded"),
        "{screen}"
    );
    assert_eq!(
        std::fs::read_to_string(&file).unwrap(),
        format!("{CHANGED_ONCE}{WRITTEN_BY_THE_AGENT}")
    );
    quits_with_q(p);
}

#[test]
fn x_and_y_on_an_untracked_file_the_agent_keeps_writing() {
    let repo = repo_with(&[("g.txt", "keep\n")]);
    let root = repo.path();
    write(root, "u.txt", "scratch note\n");
    let stubs = TempDir::new("pty-y-checks-untracked-git");
    let file = root.join("u.txt");
    let writes = git_that_writes_once_after(stubs.path(), LAST_CALL_OF_A_STATUS_READ, &file);
    let state = TempDir::new("pty-y-checks-untracked-state");
    let mut p = status_page_with_git(root, &stubs, &state);
    wait_for_all(&p, &["? u.txt"]);
    p.send(b"x");
    wait_for_all(&p, &["delete the untracked file u.txt?", "y deletes"]);
    std::fs::write(&writes.gate, "").unwrap();
    p.send(b"y");
    let screen = wait_for_one_of(&p, &["nothing deleted", "deleted u.txt"]);
    assert!(writes.wrote.exists(), "the stand-in never wrote\n{screen}");
    assert!(
        screen.contains("u.txt changed since the question was asked · nothing deleted"),
        "{screen}"
    );
    assert_eq!(
        std::fs::read_to_string(&file).unwrap(),
        format!("scratch note\n{WRITTEN_BY_THE_AGENT}")
    );
    quits_with_q(p);
}

#[test]
fn a_file_written_while_x_reads_it_is_discarded_as_the_question_counts() {
    let repo = a_repo_with_one_changed_file();
    let root = repo.path();
    let stubs = TempDir::new("pty-x-reads-git");
    let file = root.join("f.txt");
    let writes = git_that_writes_once_after(stubs.path(), FIRST_CALL_OF_A_STATUS_READ, &file);
    let state = TempDir::new("pty-x-reads-state");
    let mut p = status_page_with_git(root, &stubs, &state);
    wait_for_all(&p, &["M f.txt", "hunk 1 of 1"]);
    std::fs::write(&writes.gate, "").unwrap();
    p.send(b"x");
    wait_for_all(&p, &["discard 3 changed lines in f.txt?", "y discards"]);
    assert!(writes.wrote.exists());
    p.send(b"y");
    let screen = wait_for_one_of(&p, &["nothing discarded", "discarded the changes"]);
    assert!(
        screen.contains("discarded the changes to f.txt"),
        "{screen}"
    );
    assert_eq!(std::fs::read_to_string(&file).unwrap(), "one\ntwo\nthree\n");
    quits_with_q(p);
}

#[test]
fn x_and_y_on_a_file_the_agent_writes_as_x_asks() {
    let repo = a_repo_with_one_changed_file();
    let root = repo.path();
    let stubs = TempDir::new("pty-x-read-git");
    let file = root.join("f.txt");
    let writes = git_that_writes_once_after(stubs.path(), LAST_CALL_OF_A_STATUS_READ, &file);
    let state = TempDir::new("pty-x-read-state");
    let mut p = status_page_with_git(root, &stubs, &state);
    wait_for_all(&p, &["M f.txt", "hunk 1 of 1"]);
    std::fs::write(&writes.gate, "").unwrap();
    p.send(b"x");
    wait_for_all(&p, &["discard 2 changed lines in f.txt?", "y discards"]);
    assert!(writes.wrote.exists());
    p.send(b"y");
    let screen = wait_for_one_of(&p, &["nothing discarded", "discarded the changes"]);
    assert!(
        screen.contains("f.txt changed since the question was asked · nothing discarded"),
        "{screen}"
    );
    assert_eq!(
        std::fs::read_to_string(&file).unwrap(),
        format!("{CHANGED_ONCE}{WRITTEN_BY_THE_AGENT}")
    );
    quits_with_q(p);
}

#[test]
fn the_real_discard_question_names_a_hidden_character_as_the_list_does() {
    let hidden = "a\u{200b}b.txt";
    let repo = repo_with(&[(hidden, "base\n"), ("ab.txt", "other\n")]);
    let root = repo.path();
    write(root, hidden, "changed\n");
    let (mut p, _state) = popup_at(root, "status", 120, 16);
    wait_for_all(&p, &["M a·b.txt"]);
    p.send(b"x");
    let screen = wait_for_all(&p, &["discard 2 changed lines in a·b.txt?", "y discards"]);
    assert!(!screen.contains("in ab.txt?"), "{screen}");
    press(&mut p, b"y", "discarded the changes to a·b.txt");
    assert_eq!(
        std::fs::read_to_string(root.join(hidden)).unwrap(),
        "base\n"
    );
    assert_eq!(
        std::fs::read_to_string(root.join("ab.txt")).unwrap(),
        "other\n"
    );
    quits_with_q(p);
}

const DELETE: &[u8] = b"\x1b[3~";

fn pasted(text: &str) -> Vec<u8> {
    format!("\x1b[200~{text}\x1b[201~").into_bytes()
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct DrawnFrame {
    left: usize,
    right: usize,
    top: usize,
    bottom: usize,
    keys_start: usize,
}

fn column_of(row: &str, needle: &str) -> Option<usize> {
    row.find(needle).map(|at| codemap::util::width(&row[..at]))
}

fn commit_frame(screen: &str) -> Option<DrawnFrame> {
    let rows: Vec<&str> = screen.split('\n').collect();
    let top = rows.iter().position(|row| row.contains("╭─ commit"))?;
    let left = column_of(rows[top], "╭")?;
    let right = column_of(rows[top], "╮")?;
    let bottom = (top + 1..rows.len()).find(|&y| column_of(rows[y], "╰") == Some(left))?;
    let keys_start = column_of(rows[bottom - 1], "enter ")?;
    (column_of(rows[bottom], "╯") == Some(right)).then_some(DrawnFrame {
        left,
        right,
        top,
        bottom,
        keys_start,
    })
}

fn frame_with(p: &Pty, watch: &mut Watch, shown: &str) -> DrawnFrame {
    let screen = screen_where(p, watch, shown, |screen| {
        screen.contains(shown) && commit_frame(screen).is_some()
    });
    commit_frame(&screen).expect("a whole frame")
}

#[test]
fn the_real_commit_box_takes_whole_characters_both_ways_and_keeps_its_frame_on_tab() {
    let repo = repo_with(&[("app.py", "x = 1\n")]);
    let root = repo.path();
    commits_as_test(root);
    write(root, "app.py", "x = 2\n");
    git(root, &["add", "app.py"]);
    let (mut p, _state) = popup_at(root, "status", 80, 24);
    let mut watch = Watch::new(80, 24);
    p.wait_for(" staged · 1", 0, NEVER)
        .expect("the staged file");
    press(&mut p, b"c", "1 file staged");
    let frame = frame_with(&p, &mut watch, "tab body");
    press(&mut p, b"abcdef", "subject  abcdef");
    p.send(b"\x1b[D\x1b[D");
    p.send(DELETE);
    wait_for_all(&p, &["subject  abcdf "]);
    p.send(b"\x1b[F");
    p.send(&pasted("b🇯🇵"));
    wait_for_all(&p, &["subject  abcdfb🇯🇵█"]);
    p.send(b"\x7f");
    wait_for_all(&p, &["subject  abcdfb█"]);
    let family = "👨\u{200d}👩\u{200d}👧";
    p.send(&pasted(&format!("c{family}")));
    wait_for_all(&p, &[&format!("subject  abcdfbc{family}█")]);
    p.send(b"\x1b[D");
    p.send(DELETE);
    wait_for_all(&p, &["subject  abcdfbc█"]);
    assert_eq!(frame_with(&p, &mut watch, "subject  abcdfbc█"), frame);
    p.send(b"\t");
    assert_eq!(frame_with(&p, &mut watch, "tab subject"), frame);
    press(&mut p, b"line", "body     line");
    p.send(b"\x7f");
    wait_for_all(&p, &["body     lin█"]);
    p.send(b"\t");
    assert_eq!(frame_with(&p, &mut watch, "tab body"), frame);
    press(&mut p, b"\r", "committed ");
    assert_eq!(message_of_head(root), "abcdfbc\n\nlin\n", "byte for byte");
    quits_with_q(p);
}

#[test]
fn the_real_find_line_takes_back_a_whole_character_with_backspace_and_with_delete() {
    let repo = repo_with(&[("app.py", "x = 1\n")]);
    let (mut p, _state) = popup_at(repo.path(), "history", 80, 24);
    p.wait_for("initial", 0, NEVER).expect("the history");
    press(&mut p, b"/", "/ █");
    p.send(&pasted("b🇯🇵"));
    wait_for_all(&p, &["/ b🇯🇵█"]);
    p.send(b"\x7f");
    wait_for_all(&p, &["/ b█"]);
    p.send(&pasted("c👨\u{200d}👩\u{200d}👧"));
    wait_for_all(&p, &["/ bc👨"]);
    p.send(DELETE);
    wait_for_all(&p, &["/ bc█"]);
    press(&mut p, "de\u{301}".as_bytes(), "/ bcde\u{301}█");
    p.send(DELETE);
    wait_for_all(&p, &["/ bcd█"]);
    press_until_gone(&mut p, ESC_THAT_CANNOT_RUN_INTO_THE_NEXT_KEY, "/ bcd█");
    quits_with_q(p);
}

fn index_copies_under(state: &std::path::Path) -> Vec<String> {
    let mut found = Vec::new();
    let mut folders = vec![state.to_path_buf()];
    while let Some(folder) = folders.pop() {
        for entry in std::fs::read_dir(&folder).unwrap().flatten() {
            let name = entry.file_name().to_string_lossy().into_owned();
            if entry.file_type().unwrap().is_dir() {
                if name != "shadow.git" {
                    folders.push(entry.path());
                }
            } else if name.starts_with("index.") {
                found.push(name);
            }
        }
    }
    found.sort();
    found
}

#[test]
fn the_real_popup_keeps_its_copy_of_the_index_while_open_and_removes_it_when_it_closes() {
    let repo = repo_with(&[("app.py", "x = 1\n"), ("lib.py", "y = 1\n")]);
    let root = repo.path();
    write(root, "app.py", "x = 2\n");
    let state = TempDir::new("pty-kept-index-state");
    let state_s = state.path().display().to_string();
    let root_s = root.display().to_string();
    let mut p = spawn(
        &[&root_s, "--view", "status"],
        &[("CODEMAP_STATE_DIR", &state_s)],
        100,
        24,
    );
    p.wait_for("not staged · 1", 0, NEVER)
        .expect("the changed file");
    press(&mut p, b"2", "since HEAD · 1 file");
    press(&mut p, b"1", "not staged · 1");
    press(&mut p, b"r", "read 1 file again");
    let kept = index_copies_under(state.path());
    assert_eq!(kept.len(), 2, "{kept:?}");
    assert!(kept[0].starts_with("index.kept.") && kept[1].starts_with("index.source."));
    quits_with_q(p);
    assert_eq!(index_copies_under(state.path()), Vec::<String>::new());
}

fn a_merge_stopped_on_one_file_with_a_file_not_tracked() -> TempDir {
    let repo = repo_with(&[("f.txt", "a\nb\nc\n")]);
    let root = repo.path();
    commits_as_test(root);
    git(root, &["checkout", "-q", "-b", "other"]);
    write(root, "f.txt", "a\nOTHER\nc\n");
    git(root, &["commit", "-q", "-am", "other"]);
    git(root, &["checkout", "-q", "main"]);
    write(root, "f.txt", "a\nMAIN\nc\n");
    git(root, &["commit", "-q", "-am", "main"]);
    let merge = git_output(root, &["merge", "-q", "other"]);
    assert_eq!(merge.status.code(), Some(1));
    write(root, "notes.txt", "not tracked\n");
    repo
}

fn mark_after(screen: &str, name: &str) -> Option<char> {
    screen
        .lines()
        .find_map(|line| line.trim_start().strip_prefix(&format!("{name} ")))
        .and_then(|rest| rest.trim_start().chars().next())
}

#[test]
fn the_real_popups_mark_a_conflict_u_and_say_why_space_waits_from_the_review_list() {
    let repo = a_merge_stopped_on_one_file_with_a_file_not_tracked();
    let root = repo.path();
    let (p, _state) = popup_at(root, "files", 80, 24);
    let deadline = std::time::Instant::now() + NEVER;
    loop {
        let screen = p.screen();
        let marks = (
            mark_after(&screen, "f.txt"),
            mark_after(&screen, "notes.txt"),
        );
        if marks == (Some('U'), Some('?')) {
            break;
        }
        assert!(std::time::Instant::now() < deadline, "{marks:?}\n{screen}");
        std::thread::sleep(Duration::from_millis(3));
    }
    quits_with_q(p);

    let (mut p, _state) = popup_at(root, "review", 80, 24);
    wait_for_all(&p, &["U f.txt", "<<<<<<< HEAD"]);
    p.send(b"\t");
    press(&mut p, b" ", "f.txt is in conflict: resolve it first");
    quits_with_q(p);
}

fn git_whose_status_read_waits_for(
    gate: &std::path::Path,
    asked: &std::path::Path,
    stubs: &std::path::Path,
) {
    let script = format!(
        "#!/bin/sh\ncase \" $* \" in\n  *\" ls-files -u -z \"*)\n    echo status >> '{}'\n    while [ ! -e '{}' ]; do sleep 0.01; done\n    ;;\nesac\nexec '{}' \"$@\"\n",
        asked.display(),
        gate.display(),
        the_real_git().display()
    );
    executable(&stubs.join("git"), &script);
}

fn held_r_reads_once(p: &mut Pty, gate: &std::path::Path, asked: &std::path::Path, moved: &str) {
    let before = times_asked(asked);
    std::fs::remove_file(gate).unwrap();
    p.send(b"r");
    asked_until(asked, before + 1);
    p.send(b"rrrrrrrrrrj");
    std::fs::write(gate, "").unwrap();
    let screen = wait_for_all(p, &[moved]);
    assert_eq!(
        times_asked(asked),
        before + 1,
        "one read for every r held while it read\n{screen}"
    );
    p.send(b"r");
    asked_until(asked, before + 2);
}

#[test]
fn r_held_on_the_real_status_and_branches_reads_once_and_a_j_after_it_still_moves() {
    let repo = repo_with(&[
        ("one.txt", "one\n"),
        ("three.txt", "three\n"),
        ("two.txt", "two\n"),
    ]);
    let root = repo.path();
    git(root, &["branch", "other"]);
    git(root, &["branch", "side"]);
    for name in ["one", "three", "two"] {
        write(
            root,
            &format!("{name}.txt"),
            &format!("{name}\n{name} changed\n"),
        );
    }
    let stubs = TempDir::new("pty-held-r-git");
    let gate = stubs.path().join("open");
    let asked = stubs.path().join("asked");
    std::fs::write(&gate, "").unwrap();
    git_whose_status_read_waits_for(&gate, &asked, stubs.path());
    let state = TempDir::new("pty-held-r-state");
    let mut p = status_page_with_git(root, &stubs, &state);
    wait_for_all(&p, &["not staged · 3", "one changed"]);

    held_r_reads_once(&mut p, &gate, &asked, "three changed");
    wait_for_all(&p, &["read 3 files again", "three changed"]);
    every_key_before_this_one_was_read(&mut p);

    press(&mut p, b"4", "local · 3");
    wait_for_all(&p, &["main is the default branch"]);
    held_r_reads_once(&mut p, &gate, &asked, "no commits that main does not have");
    wait_for_all(&p, &["read 3 branches again", "against main"]);
    quits_with_q(p);
}

const THE_FOLDER_IS_GONE: &str = "codeMap could not run git: the folder is gone";

#[test]
fn r_after_the_real_folder_is_gone_says_so_once_and_history_keeps_no_old_commit() {
    let parent = TempDir::new("pty-folder-gone");
    let repo = repo_with(&[("a.txt", "a\n")]);
    commit_file(repo.path(), "b.txt", "b\n", "the second commit");
    write(repo.path(), "a.txt", "a changed\n");
    let root = parent.path().join("r");
    std::fs::rename(repo.path(), &root).unwrap();
    let (mut p, _state) = popup_at(&root, "status", 120, 24);
    wait_for_all(&p, &["not staged · 1"]);
    press(&mut p, b"3", "the second commit");
    press(&mut p, b"1", "not staged · 1");
    std::fs::remove_dir_all(&root).unwrap();

    press(&mut p, b"r", THE_FOLDER_IS_GONE);
    let screen = wait_for_all(&p, &[THE_FOLDER_IS_GONE]);
    for doubled in ["git: git:", "git: codeMap", "os error"] {
        assert!(!screen.contains(doubled), "{doubled}\n{screen}");
    }
    assert!(!screen.contains("a.txt"), "{screen}");

    press(&mut p, b"3", "the second commit");
    press_until_gone(&mut p, b"r", "the second commit");
    let screen = wait_for_all(&p, &["history · all branches", THE_FOLDER_IS_GONE]);
    for wrong in ["git: codeMap", "initial", "1 commit", "reading files…"] {
        assert!(!screen.contains(wrong), "{wrong}\n{screen}");
    }
    quits_with_q(p);
}

fn made_by_a_popup_under(state: &std::path::Path) -> Vec<String> {
    let mut found = index_copies_under(state);
    let mut folders = vec![state.to_path_buf()];
    while let Some(folder) = folders.pop() {
        for entry in std::fs::read_dir(&folder).unwrap().flatten() {
            let name = entry.file_name().to_string_lossy().into_owned();
            if !entry.file_type().unwrap().is_dir() || name == "shadow.git" {
                continue;
            }
            if name.starts_with("objects.") {
                found.push(format!("{name}/"));
            }
            folders.push(entry.path());
        }
    }
    found
}

#[test]
fn the_real_popup_closed_while_a_read_still_runs_leaves_no_copy_of_the_index() {
    for (key, named) in [(b"q", "q"), (b"\x03", "ctrl c")] {
        let repo = repo_with(&[("app.py", "x = 1\n"), ("lib.py", "y = 1\n")]);
        let root = repo.path();
        write(root, "app.py", "x = 2\n");
        let stubs = TempDir::new("pty-closed-mid-read-git");
        let gate = stubs.path().join("open");
        let asked = stubs.path().join("asked");
        git_whose_status_read_waits_for(&gate, &asked, stubs.path());
        let state = TempDir::new("pty-closed-mid-read-state");
        let mut p = status_page_with_git(root, &stubs, &state);
        asked_until(&asked, 1);
        let while_reading = made_by_a_popup_under(state.path());
        assert!(
            while_reading
                .iter()
                .any(|name| name.starts_with("index.kept."))
                && while_reading
                    .iter()
                    .any(|name| name.starts_with("index.source."))
                && while_reading
                    .iter()
                    .any(|name| name.starts_with("objects.")),
            "{named}: {while_reading:?}"
        );
        p.send(key);
        let ended = p.wait_exit(NEVER);
        assert!(ended.is_some(), "{named} closes the popup");
        let left = made_by_a_popup_under(state.path());
        std::fs::write(&gate, "").unwrap();
        assert_eq!(left, Vec::<String>::new(), "{named} left them behind");
    }
}

const NOT_TAKEN_WHILE_IT_READ: &str = "typed before the page was read again · nothing done";
const Y_BEFORE_THE_QUESTION: &str = "y typed before the question was shown · nothing done";
const NO_LONGER_ITS_REPOSITORY: &str = "the folder is no longer the repository that was opened";

fn every_key_before_this_one_was_read(p: &mut Pty) {
    press(p, b"?", "close, even while typing");
    press_until_gone(
        p,
        ESC_THAT_CANNOT_RUN_INTO_THE_NEXT_KEY,
        "close, even while typing",
    );
}

fn screen_once_it_holds(p: &Pty, what: &str, holds: impl Fn(&str) -> bool) -> String {
    let mut watch = Watch::new(p.cols, p.rows);
    screen_where(p, &mut watch, what, holds)
}

fn rows_joined(screen: &str) -> String {
    screen
        .lines()
        .map(str::trim)
        .filter(|row| !row.is_empty())
        .collect::<Vec<_>>()
        .join(" ")
}

fn says_it_is_no_longer_its_repository(p: &Pty) -> String {
    says_it_is_no_longer_its_repository_and_shows_none_of(p, &[])
}

fn says_it_is_no_longer_its_repository_and_shows_none_of(p: &Pty, rows: &[&str]) -> String {
    screen_once_it_holds(p, NO_LONGER_ITS_REPOSITORY, |screen| {
        rows_joined(screen).contains(NO_LONGER_ITS_REPOSITORY)
            && !rows.iter().any(|row| screen.contains(row))
    })
}

struct ReadsThatWait {
    pty: Pty,
    gate: std::path::PathBuf,
    asked: std::path::PathBuf,
    _stubs: TempDir,
    _state: TempDir,
}

impl ReadsThatWait {
    fn on_status(root: &std::path::Path) -> Self {
        let stubs = TempDir::new("pty-typed-during-a-read-git");
        let gate = stubs.path().join("open");
        let asked = stubs.path().join("asked");
        std::fs::write(&gate, "").unwrap();
        git_whose_status_read_waits_for(&gate, &asked, stubs.path());
        let state = TempDir::new("pty-typed-during-a-read-state");
        let pty = status_page_with_git(root, &stubs, &state);
        ReadsThatWait {
            pty,
            gate,
            asked,
            _stubs: stubs,
            _state: state,
        }
    }

    fn r_then(&mut self, meanwhile: impl FnOnce(&mut Pty)) {
        let before = times_asked(&self.asked);
        std::fs::remove_file(&self.gate).unwrap();
        self.pty.send(b"r");
        asked_until(&self.asked, before + 1);
        meanwhile(&mut self.pty);
        std::fs::write(&self.gate, "").unwrap();
    }
}

#[test]
fn keys_typed_while_the_real_status_reads_again_move_and_nothing_else_acts() {
    let repo = repo_with(&[("a.txt", "a\n"), ("b.txt", "b\n")]);
    let root = repo.path();
    write(root, "a.txt", "a\na changed\n");
    write(root, "u.txt", "untracked\n");
    write(root, "v.txt", "untracked too\n");
    let mut reads = ReadsThatWait::on_status(root);
    wait_for_all(&reads.pty, &["not staged · 3", "a changed"]);

    reads.r_then(|p| {
        git(root, &["checkout", "--", "a.txt"]);
        p.send(b"x");
        p.send(b"y");
        p.send(b" ");
        p.send(&pasted("y"));
    });
    let p = &mut reads.pty;
    let screen = wait_for_all(p, &[&format!("x {NOT_TAKEN_WHILE_IT_READ}")]);
    assert!(!screen.contains("y deletes"), "{screen}");
    every_key_before_this_one_was_read(p);
    let screen = wait_for_all(p, &["not staged · 2", "? u.txt", "? v.txt"]);
    assert!(!screen.contains("y deletes"), "{screen}");
    assert_eq!(status_without_refreshing(root), "?? u.txt\n?? v.txt\n");

    reads.r_then(|p| p.send(b"rj"));
    wait_for_all(&reads.pty, &["read 2 files again", "untracked too"]);
    reads.r_then(|p| p.send(b"k?"));
    let p = &mut reads.pty;
    wait_for_all(p, &["close, even while typing"]);
    press_until_gone(
        p,
        ESC_THAT_CANNOT_RUN_INTO_THE_NEXT_KEY,
        "close, even while typing",
    );
    screen_once_it_holds(p, "k moved back to u.txt", |screen| {
        screen.contains("+ untracked") && !screen.contains("untracked too")
    });
    assert_eq!(status_without_refreshing(root), "?? u.txt\n?? v.txt\n");
    reads.r_then(|p| p.send(b"q"));
    assert!(reads.pty.wait_exit(NEVER).expect("q quits").success());
}

#[test]
fn keys_typed_while_the_real_branches_and_review_read_again_move_and_nothing_else_acts() {
    let repo = repo_with(&[("f.txt", "f\n")]);
    let root = repo.path();
    git(root, &["branch", "other"]);
    git(root, &["checkout", "-q", "-b", "side"]);
    commit_file(root, "side.txt", "side\n", "work only on side");
    git(root, &["checkout", "-q", "main"]);
    write(root, "f.txt", "f\nf changed\n");
    let mut reads = ReadsThatWait::on_status(root);
    wait_for_all(&reads.pty, &["not staged · 1", "f changed"]);
    press(&mut reads.pty, b"4", "local · 3");
    press(&mut reads.pty, b"j", "no commits that main does not have");

    reads.r_then(|p| {
        git(root, &["branch", "-D", "other"]);
        p.send(b"Dy");
    });
    let p = &mut reads.pty;
    wait_for_all(p, &[&format!("D {NOT_TAKEN_WHILE_IT_READ}"), "local · 2"]);
    every_key_before_this_one_was_read(p);
    let screen = wait_for_all(p, &["local · 2", "side"]);
    assert!(!screen.contains("delete the branch"), "{screen}");
    assert_eq!(
        git(root, &["branch", "--format=%(refname:short)"]),
        "main\nside\n"
    );

    press(p, b"2", "0 of 1 reviewed");
    reads.r_then(|p| p.send(b" c"));
    let p = &mut reads.pty;
    wait_for_all(p, &[&format!("space {NOT_TAKEN_WHILE_IT_READ}")]);
    every_key_before_this_one_was_read(p);
    let screen = wait_for_all(p, &["0 of 1 reviewed"]);
    assert!(!screen.contains("comment on"), "{screen}");
    quits_with_q(reads.pty);
}

#[test]
fn the_real_questions_answer_only_to_a_key_sent_after_they_are_shown() {
    let repo = repo_with(&[("f.txt", "one\n"), ("g.txt", "keep\n")]);
    let root = repo.path();
    git(root, &["branch", "other"]);
    write(root, "f.txt", "one\ntwo\n");
    let (mut p, _state) = popup_at(root, "status", 120, 24);
    wait_for_all(&p, &["M f.txt", "+ two"]);

    p.send(b"xy");
    wait_for_all(&p, &["in f.txt?", "y discards", Y_BEFORE_THE_QUESTION]);
    assert_eq!(
        std::fs::read_to_string(root.join("f.txt")).unwrap(),
        "one\ntwo\n"
    );
    press(&mut p, b"y", "discarded the changes to f.txt");
    assert_eq!(
        std::fs::read_to_string(root.join("f.txt")).unwrap(),
        "one\n"
    );

    write(root, "u.txt", "scratch\n");
    press(&mut p, b"r", "? u.txt");
    p.send(b"xyyy");
    wait_for_all(
        &p,
        &["delete the untracked file u.txt?", Y_BEFORE_THE_QUESTION],
    );
    assert!(root.join("u.txt").exists());
    press(&mut p, b"y", "deleted u.txt");
    assert!(!root.join("u.txt").exists());

    press(&mut p, b"4", "local · 2");
    press(&mut p, b"j", "no commits that main does not have");
    p.send(b"Dy");
    wait_for_all(&p, &["delete the branch other?", Y_BEFORE_THE_QUESTION]);
    assert_eq!(
        git(root, &["branch", "--format=%(refname:short)"]),
        "main\nother\n"
    );
    press(&mut p, b"y", "deleted other");
    assert_eq!(
        git(root, &["branch", "--format=%(refname:short)"]),
        "main\n"
    );
    quits_with_q(p);
}

#[test]
fn an_enter_sent_with_the_key_that_opens_the_real_commit_or_name_box_waits_for_the_box() {
    let repo = repo_with(&[("app.py", "x = 1\n")]);
    let root = repo.path();
    commits_as_test(root);
    write(root, "app.py", "x = 2\n");
    git(root, &["add", "app.py"]);
    let head = git(root, &["rev-parse", "HEAD"]);
    let (mut p, _state) = popup_at(root, "status", 120, 24);
    p.wait_for(" staged · 1", 0, NEVER)
        .expect("the staged file");

    p.send(b"cfix: typed ahead\r");
    wait_for_all(&p, &["subject  fix: typed ahead"]);
    press(&mut p, b"!", "subject  fix: typed ahead!");
    assert_eq!(git(root, &["rev-parse", "HEAD"]), head, "nothing committed");
    press(&mut p, b"\r", "committed ");
    assert_eq!(message_of_head(root), "fix: typed ahead!\n");

    press(&mut p, b"4", "local · 1");
    p.send(b"nfeat/ahead\rjj");
    wait_for_all(&p, &["› feat/ahead"]);
    press(&mut p, b"x", "› feat/aheadx");
    assert_eq!(
        git(root, &["branch", "--format=%(refname:short)"]),
        "main\n"
    );
    press(&mut p, b"\x7f", "› feat/ahead█");
    press(
        &mut p,
        b"\r",
        "created feat/ahead from main and switched to it",
    );
    assert_eq!(
        git(root, &["branch", "--format=%(refname:short)"]),
        "feat/ahead\nmain\n"
    );
    quits_with_q(p);
}

#[test]
fn the_real_popup_reads_and_writes_only_the_repository_it_opened_on() {
    let nested = a_repository_inside_another();
    let inner = &nested.inner;
    let (mut p, _state) = popup_at(inner, "status", 164, 34);
    wait_for_all(&p, &["M m.txt", "? u.txt", "m changed"]);
    std::fs::remove_dir_all(inner.join(".git")).unwrap();

    p.send(b"r");
    let old_rows = [
        "f.txt",
        "u.txt",
        "m.txt",
        "outer",
        "initial",
        "inner",
        "git: codeMap",
    ];
    says_it_is_no_longer_its_repository_and_shows_none_of(&p, &old_rows);
    for key in [b"x".as_slice(), b"y", b" ", b"c", b"j", b"x", b"y"] {
        p.send(key);
    }
    every_key_before_this_one_was_read(&mut p);
    for tab in [b"2", b"3", b"4", b"5", b"1"] {
        p.send(tab);
        every_key_before_this_one_was_read(&mut p);
        says_it_is_no_longer_its_repository_and_shows_none_of(&p, &old_rows);
    }
    p.send(b"4");
    p.send(b"nfeat\r");
    every_key_before_this_one_was_read(&mut p);
    nested.every_file_of_the_inner_repository_is_there();
    nested.the_outer_repository_is_untouched();
    quits_with_q(p);
}

#[test]
fn the_real_popup_writes_nothing_once_its_folder_has_no_repository_of_its_own() {
    let nested = a_repository_inside_another();
    let inner = &nested.inner;
    let (mut p, _state) = popup_at(inner, "status", 164, 34);
    wait_for_all(&p, &["M m.txt", "? u.txt", "m changed"]);
    std::fs::remove_dir_all(inner.join(".git")).unwrap();

    p.send(b" ");
    every_key_before_this_one_was_read(&mut p);
    nested.the_outer_repository_is_untouched();
    press(&mut p, b"4", "local · 1");
    press(&mut p, b"n", "new branch from");
    press(&mut p, b"feat", "› feat");
    p.send(b"\r");
    says_it_is_no_longer_its_repository(&p);
    for key in [b"x".as_slice(), b"y", b"D", b"y", b"m", b"y", b"\r"] {
        p.send(key);
    }
    every_key_before_this_one_was_read(&mut p);
    nested.every_file_of_the_inner_repository_is_there();
    nested.the_outer_repository_is_untouched();
    quits_with_q(p);
}

fn a_merge_stopped_on_17_files_with_one_more_changed() -> TempDir {
    let names: Vec<String> = (0..17).map(|n| format!("c{n:02}.txt")).collect();
    let mut files: Vec<(&str, &str)> = names.iter().map(|n| (n.as_str(), "base\n")).collect();
    files.push(("clean.txt", "one\n"));
    let repo = repo_with(&files);
    let p = repo.path();
    commits_as_test(p);
    git(p, &["checkout", "-q", "-b", "other"]);
    for name in &names {
        write(p, name, "theirs\n");
    }
    git(p, &["commit", "-q", "-am", "theirs"]);
    git(p, &["checkout", "-q", "main"]);
    for name in &names {
        write(p, name, "ours\n");
    }
    git(p, &["commit", "-q", "-am", "ours"]);
    assert!(!git_output(p, &["merge", "-q", "other"]).status.success());
    write(p, "clean.txt", "two\n");
    repo
}

#[test]
fn the_real_popup_at_80_columns_names_the_files_in_conflict_on_every_row_of_a_merge() {
    let repo = a_merge_stopped_on_17_files_with_one_more_changed();
    let (mut p, _state) = popup_at(repo.path(), "status", 80, 24);
    wait_for_all(
        &p,
        &["merging · 17 in conflict", "17 conflicts · 1 not staged"],
    );
    press(&mut p, b"4", "merging · 17 conflicts");
    let branches = wait_for_all(&p, &["● main", "merging other · 17 files in conflict"]);
    let row = branches
        .lines()
        .find(|row| row.contains("● main"))
        .unwrap_or_default();
    assert!(row.contains("main    merging · 17 conflicts"), "{branches}");
    press(&mut p, b"5", "main   17 in conflict");
    let worktrees = wait_for_all(&p, &["merging other · 17 files in conflict"]);
    assert!(!worktrees.contains("1 file +1"), "{worktrees}");
    quits_with_q(p);
}

#[test]
fn the_real_popups_read_their_own_repository_whatever_git_variables_they_inherit_and_run_no_hook() {
    let repo = repo_with(&[("app.py", "x = 1\n"), ("lib.py", "y = 1\n")]);
    let root = repo.path();
    commits_as_test(root);
    write(root, "app.py", "x = 2\n");
    std::fs::File::options()
        .write(true)
        .open(root.join("lib.py"))
        .unwrap()
        .set_modified(std::time::UNIX_EPOCH + Duration::from_secs(1_700_000_000))
        .unwrap();
    let marks = TempDir::new("pty-hook-marks");
    let mark = marks.path().join("ran");
    hook(
        root,
        "post-index-change",
        &format!("#!/bin/sh\necho ran >> '{}'\n", mark.display()),
    );
    let elsewhere = repo_with(&[("other.py", "z = 1\n")]);
    write(elsewhere.path(), "other.py", "z = 2\n");
    let untouched_elsewhere = fingerprint(elsewhere.path());
    let other_git = elsewhere.path().join(".git");
    let named = |path: &std::path::Path| path.display().to_string();
    let inherited = [
        ("GIT_DIR", named(&other_git)),
        ("GIT_WORK_TREE", named(elsewhere.path())),
        ("GIT_INDEX_FILE", named(&other_git.join("index"))),
        ("GIT_OBJECT_DIRECTORY", named(&other_git.join("objects"))),
        ("GIT_COMMON_DIR", named(&other_git)),
    ];
    let state = TempDir::new("pty-inherited-state");
    let mut envs = vec![("CODEMAP_STATE_DIR", named(state.path()))];
    envs.extend(inherited.iter().cloned());
    let envs: Vec<(&str, &str)> = envs.iter().map(|(k, v)| (*k, v.as_str())).collect();
    let root_s = named(root);
    let mut p = spawn(&[&root_s, "--view", "status"], &envs, 120, 30);
    wait_for_all(&p, &[" not staged · 1", "M app.py", "x = 2"]);
    press(&mut p, b"2", "since HEAD · 1 file");
    press(&mut p, b"3", "initial");
    press(&mut p, b"5", "worktrees · 1");
    let screen = wait_for_all(&p, &["worktrees · 1"]);
    assert!(!screen.contains("other.py"), "{screen}");
    quits_with_q(p);
    let p = spawn(&[&root_s, "--view", "files"], &envs, 120, 30);
    let screen = wait_for_all(&p, &["app.py", "lib.py"]);
    assert!(!screen.contains("other.py"), "{screen}");
    quits_with_q(p);
    assert_eq!(std::fs::read_to_string(&mark).ok(), None);
    assert_eq!(fingerprint(elsewhere.path()), untouched_elsewhere);
}

const CODEMAP_COULD_NOT_RUN_GIT: &str = "codeMap could not run git:";
const AT_80_AND_164_COLUMNS: [(u16, u16); 2] = [(80, 24), (164, 34)];
const NEVER_SHOWN_ONCE_GIT_CANNOT_RUN: [&str; 7] = [
    "git: git:",
    "git: codeMap",
    "fatal:",
    "os error",
    "is not a valid branch name",
    "unreadable",
    "folder missing",
];

fn a_repository_in_a_folder_that_will_go(parent: &TempDir) -> std::path::PathBuf {
    let repo = repo_with(&[("a.txt", "a\n")]);
    commits_as_test(repo.path());
    commit_file(repo.path(), "b.txt", "b\n", "the second commit");
    write(repo.path(), "a.txt", "a changed\n");
    let root = parent.path().join("r");
    std::fs::rename(repo.path(), &root).unwrap();
    root
}

fn without_borders(rows: &str) -> String {
    rows_joined(rows)
        .replace(['│', '╭', '╰', '─', '╮', '╯'], " ")
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
}

fn said_from_where_it_starts(screen: &str, first_words: &str) -> Option<String> {
    let rows: Vec<&str> = screen.lines().collect();
    let (at, column) = rows.iter().enumerate().find_map(|(at, row)| {
        row.find(first_words)
            .map(|byte| (at, row[..byte].chars().count()))
    })?;
    let pane: Vec<String> = rows[at..]
        .iter()
        .map(|row| row.chars().skip(column).collect())
        .collect();
    Some(without_borders(&pane.join("\n")))
}

fn says_once_the_folder_is_gone(p: &Pty, never_shown: &[&str]) -> String {
    let screen = screen_once_it_holds(p, THE_FOLDER_IS_GONE, |screen| {
        said_from_where_it_starts(screen, CODEMAP_COULD_NOT_RUN_GIT)
            .is_some_and(|said| said.starts_with(THE_FOLDER_IS_GONE))
            && !never_shown.iter().any(|wrong| screen.contains(wrong))
    });
    assert_eq!(
        screen.matches(CODEMAP_COULD_NOT_RUN_GIT).count(),
        1,
        "said once\n{screen}"
    );
    for wrong in NEVER_SHOWN_ONCE_GIT_CANNOT_RUN.iter().chain(never_shown) {
        assert!(!screen.contains(wrong), "{wrong}\n{screen}");
    }
    screen
}

fn says_once_the_folder_is_gone_after_every_key_was_read(p: &mut Pty, never_shown: &[&str]) {
    says_once_the_folder_is_gone(p, never_shown);
    every_key_before_this_one_was_read(p);
    says_once_the_folder_is_gone(p, never_shown);
}

#[test]
fn the_real_popup_says_once_that_its_folder_is_gone_after_a_stage_and_a_worktrees_read() {
    for (cols, rows) in AT_80_AND_164_COLUMNS {
        let parent = TempDir::new("pty-gone-stage");
        let root = a_repository_in_a_folder_that_will_go(&parent);
        let (mut p, _state) = popup_at(&root, "status", cols, rows);
        wait_for_all(&p, &["not staged · 1"]);
        std::fs::remove_dir_all(&root).unwrap();

        p.send(b" ");
        says_once_the_folder_is_gone_after_every_key_was_read(&mut p, &[]);
        p.send(b"5");
        says_once_the_folder_is_gone_after_every_key_was_read(&mut p, &["a.txt"]);
        quits_with_q(p);
    }
}

#[test]
fn the_real_popup_says_once_that_its_folder_is_gone_when_a_new_branch_is_asked_for() {
    for (cols, rows) in AT_80_AND_164_COLUMNS {
        let parent = TempDir::new("pty-gone-branch");
        let root = a_repository_in_a_folder_that_will_go(&parent);
        let (mut p, _state) = popup_at(&root, "branches", cols, rows);
        wait_for_all(&p, &["● main"]);
        std::fs::remove_dir_all(&root).unwrap();

        press(&mut p, b"n", "new branch from");
        press(&mut p, b"newb", "› newb");
        p.send(b"\r");
        says_once_the_folder_is_gone_after_every_key_was_read(&mut p, &["› newb"]);
        quits_with_q(p);
    }
}

#[test]
fn the_real_popup_says_why_the_files_of_a_commit_cannot_be_read_once_its_folder_is_gone() {
    for (cols, rows) in AT_80_AND_164_COLUMNS {
        let parent = TempDir::new("pty-gone-history");
        let root = a_repository_in_a_folder_that_will_go(&parent);
        let (mut p, _state) = popup_at(&root, "history", cols, rows);
        wait_for_all(&p, &["the second commit", "initial", "b.txt"]);
        std::fs::remove_dir_all(&root).unwrap();

        p.send(b"j");
        says_once_the_folder_is_gone_after_every_key_was_read(&mut p, &["reading files…"]);
        p.send(b"\r");
        says_once_the_folder_is_gone_after_every_key_was_read(
            &mut p,
            &["reading files…", "reading the diff…", "the second commit"],
        );
        quits_with_q(p);
    }
}

#[test]
fn the_real_commit_box_says_once_that_its_folder_is_gone_and_keeps_the_subject() {
    for (cols, rows) in AT_80_AND_164_COLUMNS {
        let parent = TempDir::new("pty-gone-commit");
        let root = a_repository_in_a_folder_that_will_go(&parent);
        let (mut p, _state) = popup_at(&root, "status", cols, rows);
        wait_for_all(&p, &["not staged · 1"]);
        press(&mut p, b" ", "staged a.txt");
        std::fs::remove_dir_all(&root).unwrap();

        press(&mut p, b"c", "commit to main");
        press(&mut p, b"a subject", "subject  a subject");
        p.send(b"\r");
        says_once_the_folder_is_gone(&p, &[]);
        p.send(b"\t");
        says_once_the_folder_is_gone(&p, &["a subject█"]);
        press_until_gone(
            &mut p,
            ESC_THAT_CANNOT_RUN_INTO_THE_NEXT_KEY,
            "commit to main",
        );
        quits_with_q(p);
    }
}

const COULD_NOT_READ_IT: &str = "codeMap could not read it";
const STILL_READING: [&str; 2] = ["reading files…", "reading the diff…"];

fn says_once_it_could_not_read_it_and_reads_no_more(p: &mut Pty) {
    let holds = |screen: &str| {
        said_from_where_it_starts(screen, COULD_NOT_READ_IT).is_some()
            && !STILL_READING.iter().any(|reading| screen.contains(reading))
    };
    screen_once_it_holds(p, COULD_NOT_READ_IT, holds);
    every_key_before_this_one_was_read(p);
    let screen = screen_once_it_holds(p, COULD_NOT_READ_IT, holds);
    assert_eq!(
        screen.matches(COULD_NOT_READ_IT).count(),
        1,
        "said once\n{screen}"
    );
    assert!(!screen.contains("git: codeMap"), "{screen}");
}

#[test]
fn the_real_popup_says_once_why_a_partial_clone_cannot_show_a_commits_files() {
    for (cols, rows) in AT_80_AND_164_COLUMNS {
        let partial = a_partial_clone_of_three_commits();
        let (mut p, _state) = popup_at(&partial.clone, "history", cols, rows);
        let screen = wait_for_one_of(&p, &[COULD_NOT_READ_IT, "1 file"]);
        if !screen.contains(COULD_NOT_READ_IT) {
            eprintln!("skipped: this git downloads what a partial clone left on its remote");
            quits_with_q(p);
            return;
        }
        says_once_it_could_not_read_it_and_reads_no_more(&mut p);
        p.send(b"j");
        says_once_it_could_not_read_it_and_reads_no_more(&mut p);
        p.send(b"\r");
        says_once_it_could_not_read_it_and_reads_no_more(&mut p);
        quits_with_q(p);
    }
}

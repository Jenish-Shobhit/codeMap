mod common;

use std::io::Write;
use std::process::{Command, Stdio};
use std::sync::{Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use codemap::app::{App, Options, View};
use codemap::git;
use codemap::syntax::{self, Lang};
use common::*;

fn big_history(dir: &std::path::Path) {
    git(dir, &["init", "-q"]);
    let mut s = String::new();
    let mut mark = 0;
    let mut main_tip = 0;
    for i in 0..2000 {
        mark += 1;
        let content = format!("line {i}\n");
        let parent = if main_tip > 0 {
            format!("from :{main_tip}\n")
        } else {
            String::new()
        };
        s.push_str(&format!(
            "commit refs/heads/main\nmark :{mark}\ncommitter T <t@t> {} +0000\ndata {}\ncommit {i}\n{parent}M 100644 inline file{}.txt\ndata {}\n{content}\n",
            1_700_000_000 + i,
            format!("commit {i}").len(),
            i % 50,
            content.len()
        ));
        main_tip = mark;
        if i % 50 == 49 {
            mark += 1;
            let b1 = mark;
            s.push_str(&format!(
                "commit refs/heads/side{i}\nmark :{b1}\ncommitter T <t@t> {} +0000\ndata 4\nside\nfrom :{main_tip}\nM 100644 inline side{i}.txt\ndata 2\ns\n\n",
                1_700_000_000 + i
            ));
            mark += 1;
            s.push_str(&format!(
                "commit refs/heads/main\nmark :{mark}\ncommitter T <t@t> {} +0000\ndata 5\nmerge\nfrom :{main_tip}\nmerge :{b1}\n\n",
                1_700_000_000 + i
            ));
            main_tip = mark;
        }
    }
    let mut child = Command::new("git")
        .current_dir(dir)
        .args(["fast-import", "--quiet"])
        .stdin(Stdio::piped())
        .spawn()
        .unwrap();
    child
        .stdin
        .as_mut()
        .unwrap()
        .write_all(s.as_bytes())
        .unwrap();
    assert!(child.wait().unwrap().success());
    git(dir, &["reset", "-q", "--hard", "main"]);
}

static ONE_AT_A_TIME: Mutex<()> = Mutex::new(());

fn alone() -> MutexGuard<'static, ()> {
    ONE_AT_A_TIME.lock().unwrap_or_else(PoisonError::into_inner)
}

#[test]
#[ignore]
fn history_of_2000_commits_renders_within_150ms() {
    let _alone = alone();
    let t = TempDir::new("perf-history");
    big_history(t.path());
    let state = TempDir::new("perf-history-state");
    let t0 = Instant::now();
    let commits = git::graph::log(t.path(), 2000).unwrap();
    let t_log = t0.elapsed();
    let rows = git::graph::layout(&commits);
    let t_layout = t0.elapsed();
    assert_eq!(commits.len(), 2000);
    let mut app = App::new(Options {
        path: Some(t.path().to_path_buf()),
        view: View::History,
        context: None,
        client: None,
        store: codemap::store::Store::new(state.path()),
        theme: dracula(),
        gh: no_gh(),
    });
    app.load_blocking();
    let t1 = Instant::now();
    let _ = codemap::ui::render_text(&mut app, 180, 50);
    let t_render = t1.elapsed();
    println!(
        "perf: git log 2000 commits {:.1} ms, lanes {:.1} ms ({} rows), frame {:.1} ms; log+lanes+frame {:.1} ms",
        t_log.as_secs_f64() * 1000.0,
        (t_layout - t_log).as_secs_f64() * 1000.0,
        rows.len(),
        t_render.as_secs_f64() * 1000.0,
        (t_layout + t_render).as_secs_f64() * 1000.0
    );
    assert!(t_layout + t_render < std::time::Duration::from_millis(150));
}

#[test]
#[ignore]
fn a_preview_of_512_kib_is_read_and_coloured_within_100ms() {
    let _alone = alone();
    let samples = [
        ("big.txt", "fn main() { let s = \"x\"; } // comment\n"),
        ("big.rs", "fn main() { let s = \"x\"; } // comment\n"),
        (
            "big.md",
            "# Title\nSome **bold** and `code` with a [link](https://x.y).\n",
        ),
        (
            "big.min.js",
            "a=<div className=\"x\">{b/2} text</div>;let re=/x+/g;",
        ),
        (
            "big.json",
            "{\"key\": \"value\", \"n\": 1.5, \"list\": [null, 2]}",
        ),
        (
            "big.toml",
            "[table]\nkey = \"value\" # c\nlist = [1, { a = true }]\n",
        ),
    ];
    let bytes = codemap::files::PREVIEW_BYTES as usize;
    let files: Vec<(&str, String)> = samples
        .iter()
        .map(|(name, sample)| (*name, sample.repeat((bytes - 1024) / sample.len())))
        .collect();
    let refs: Vec<(&str, &str)> = files.iter().map(|(n, t)| (*n, t.as_str())).collect();
    let repo = repo_with(&refs);
    for (name, _) in samples {
        let t0 = Instant::now();
        let preview = codemap::files::preview(repo.path(), name);
        let took = t0.elapsed();
        println!(
            "perf: preview of {name} {:.1} ms",
            took.as_secs_f64() * 1000.0
        );
        assert_eq!(preview.colours.is_empty(), name.ends_with(".txt"), "{name}");
        assert!(took < Duration::from_millis(100), "{name} took {took:?}");
    }
    let fills = [
        "a", "\"", "'", "`", "[", "](", "*", "**", "_", "/*", "<!--", "<", "<a ", "#", "{", "-",
        "|", "\\", "$", "(", "r#\"", "'a", "<<A ", "漢", "e\u{301}", "`` ", "[a](", "<x>{",
    ];
    let mut slowest = Duration::ZERO;
    for fill in fills {
        let line = fill.repeat(bytes / fill.len());
        for lang in Lang::ALL {
            let t0 = Instant::now();
            let spans = syntax::highlight(lang, [line.as_str()]);
            let took = t0.elapsed();
            slowest = slowest.max(took);
            assert!(syntax::spans_fit(&line, &spans[0]));
            assert!(
                took < Duration::from_millis(100),
                "{fill:?} in {lang:?} took {took:?}"
            );
        }
    }
    println!(
        "perf: slowest single line of 512 KiB {:.1} ms",
        slowest.as_secs_f64() * 1000.0
    );
}

#![no_main]

use codemap::git::graph::{self, check, is_object_id, Commit, Fit, GraphRow};
use libfuzzer_sys::fuzz_target;

const MOST_COMMITS: usize = 400;
const BUDGETS: [usize; 7] = [0, 1, 2, 4, 7, 13, 60];

fn sha(i: usize) -> String {
    format!("{i:040x}")
}

fn history_of(data: &[u8]) -> Vec<Commit> {
    let mut bytes = data.iter().copied();
    let mut commits = Vec::new();
    while let Some(head) = bytes.next() {
        if commits.len() == MOST_COMMITS {
            break;
        }
        let i = commits.len();
        let parents = (0..head % 6)
            .map_while(|_| bytes.next())
            .map(|to| match to {
                255 => sha(1_000_000 + i),
                250..=254 => sha(i.saturating_sub(usize::from(to - 249))),
                _ => sha(i + 1 + usize::from(to % 9)),
            })
            .collect();
        commits.push(Commit {
            sha: sha(i),
            parents,
            refs: if head & 0x80 != 0 {
                vec!["HEAD -> refs/heads/main".into()]
            } else {
                Vec::new()
            },
            ..Commit::default()
        });
    }
    commits
}

fn assert_drawn_right(commits: &[Commit]) {
    let rows = graph::layout(commits);
    assert_eq!(rows.len(), commits.len());
    let problems = check::problems(commits, &rows);
    assert!(problems.is_empty(), "{problems:#?}");
    let widest = rows.iter().map(|row| row.slots.len()).max().unwrap_or(1);
    for budget in BUDGETS {
        let fit = Fit::new(widest, budget);
        let grid: Vec<_> = rows
            .iter()
            .zip(commits)
            .map(|(row, commit)| row.glyphs(fit, commit.is_head()))
            .collect();
        let breaks = check::breaks(&grid);
        assert!(breaks.is_empty(), "{breaks:#?}");
        assert!(grid
            .iter()
            .all(|row| row.len() == fit.width() && row.len() <= budget.max(1)));
    }
    for row in &rows {
        let _ = GraphRow::text(row);
    }
}

fuzz_target!(|data: &[u8]| {
    let out = String::from_utf8_lossy(data);
    let commits = graph::parse_log(&out);
    for commit in &commits {
        assert!(is_object_id(&commit.sha));
        assert_eq!(commit.short().len(), 7);
        let _ = commit.is_head();
        let _ = commit.labels();
        let _ = commit.chips();
    }
    assert_drawn_right(&commits);
    assert_drawn_right(&history_of(data));
});

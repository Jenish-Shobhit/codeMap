mod common;

use codemap::git::graph::{self, check, Commit, Fit, Glyph, GraphRow, Mark};
use common::*;

struct Rng(u64);

impl Rng {
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0
    }

    fn below(&mut self, n: usize) -> usize {
        (self.next() % n.max(1) as u64) as usize
    }

    fn chance(&mut self, percent: usize) -> bool {
        self.below(100) < percent
    }
}

fn sha(i: usize) -> String {
    format!("{i:040x}")
}

fn commit(i: usize, parents: Vec<String>) -> Commit {
    Commit {
        sha: sha(i),
        parents,
        subject: format!("commit {i}"),
        ..Commit::default()
    }
}

fn parent_count(rng: &mut Rng) -> usize {
    match rng.below(100) {
        0..=6 => 0,
        7..=74 => 1,
        75..=93 => 2,
        94..=97 => 3,
        _ => 4 + rng.below(3),
    }
}

fn random_history(rng: &mut Rng, n: usize) -> Vec<Commit> {
    (0..n)
        .map(|i| {
            let parents = (0..parent_count(rng))
                .map(|_| {
                    let later = n - i - 1;
                    if rng.chance(4) || later == 0 {
                        sha(n + 1 + rng.below(5))
                    } else if rng.chance(2) && i > 0 {
                        sha(rng.below(i))
                    } else if rng.chance(70) {
                        sha(i + 1 + rng.below(later.min(3)))
                    } else {
                        sha(i + 1 + rng.below(later))
                    }
                })
                .collect();
            commit(i, parents)
        })
        .collect()
}

fn grid(rows: &[GraphRow], commits: &[Commit], fit: Fit) -> Vec<Vec<Glyph>> {
    rows.iter()
        .zip(commits)
        .map(|(row, c)| row.glyphs(fit, c.is_head()))
        .collect()
}

fn assert_drawn_right(commits: &[Commit]) -> Vec<GraphRow> {
    let rows = graph::layout(commits);
    assert_eq!(rows.len(), commits.len(), "one row per commit");
    let problems = check::problems(commits, &rows);
    let text: Vec<String> = rows.iter().map(GraphRow::text).collect();
    assert!(problems.is_empty(), "{problems:#?}\n{}", text.join("\n"));
    let widest = rows.iter().map(|r| r.slots.len()).max().unwrap_or(1);
    for budget in [0, 1, 2, 3, 4, 5, 7, 9, 12, 20, 40, 200] {
        let fit = Fit::new(widest, budget);
        let drawn = grid(&rows, commits, fit);
        let breaks = check::breaks(&drawn);
        assert!(breaks.is_empty(), "budget {budget}: {breaks:#?}");
        for row in &drawn {
            assert!(
                row.len() <= budget.max(1),
                "budget {budget}: {} wide",
                row.len()
            );
            assert_eq!(row.len(), fit.width());
        }
        let commits_drawn = drawn
            .iter()
            .filter(|row| row.iter().filter(|g| g.mark == Mark::Commit).count() == 1)
            .count();
        assert_eq!(
            commits_drawn,
            commits.len(),
            "budget {budget}: one dot per row"
        );
    }
    rows
}

#[test]
fn every_random_history_is_drawn_with_lines_that_meet_and_lead_to_the_parents() {
    let mut rng = Rng(0x9e37_79b9_7f4a_7c15);
    for round in 0..3000 {
        let n = 1 + rng.below(if round % 10 == 0 { 120 } else { 40 });
        let commits = random_history(&mut rng, n);
        assert_drawn_right(&commits);
    }
}

#[test]
fn a_wrong_drawing_is_caught_by_the_checks() {
    let commits = vec![
        commit(0, vec![sha(1), sha(2)]),
        commit(1, vec![sha(3)]),
        commit(2, vec![sha(3)]),
        commit(3, vec![]),
    ];
    let rows = graph::layout(&commits);
    assert!(check::problems(&commits, &rows).is_empty());

    let mut cut = rows.clone();
    cut[1].slots[1].down = false;
    assert!(
        !check::problems(&commits, &cut).is_empty(),
        "a line that stops"
    );

    let mut swapped = commits.clone();
    swapped[0].parents = vec![sha(1)];
    assert!(
        !check::problems(&swapped, &rows).is_empty(),
        "a lane to a commit that is not a parent"
    );

    let mut short = rows.clone();
    short.pop();
    assert!(
        !check::problems(&commits, &short).is_empty(),
        "a row is missing"
    );

    let mut joined = rows.clone();
    joined[1].slots[0].right = true;
    joined[1].slots[1].left = true;
    assert!(
        !check::problems(&commits, &joined).is_empty(),
        "a join that is not there"
    );

    let fit = Fit::new(2, 10);
    let mut drawn = grid(&rows, &commits, fit);
    drawn[1][3].ch = '┤';
    assert!(
        !check::breaks(&drawn).is_empty(),
        "a glyph that does not match its lines"
    );
}

fn drawn(commits: &[Commit]) -> Vec<String> {
    assert_drawn_right(commits)
        .iter()
        .map(GraphRow::text)
        .collect()
}

fn named(name: &str, parents: &[&str]) -> Commit {
    let id = |s: &str| {
        format!(
            "{:0>40}",
            s.bytes().map(|b| format!("{b:02x}")).collect::<String>()
        )
    };
    Commit {
        sha: id(name),
        parents: parents.iter().map(|p| id(p)).collect(),
        subject: name.to_string(),
        ..Commit::default()
    }
}

#[test]
fn a_crossing_and_a_fork_point_that_is_also_a_merge_keep_every_line_whole() {
    let commits = vec![
        named("x", &["m"]),
        named("y", &["w"]),
        named("m", &["p", "q"]),
        named("q", &["w"]),
        named("p", &["w"]),
        named("w", &["root"]),
        named("root", &[]),
    ];
    assert_eq!(
        drawn(&commits),
        ["●", "│  ●", "●──┼──╮", "│  │  ●", "●  │  │", "●──┴──╯", "●"]
    );
}

#[test]
fn two_merges_in_a_row_reuse_the_lanes_that_ended() {
    let commits = vec![
        named("m2", &["m1", "c"]),
        named("c", &["b"]),
        named("m1", &["a", "b"]),
        named("b", &["a"]),
        named("a", &[]),
    ];
    assert_eq!(
        drawn(&commits),
        ["●──╮", "│  ●", "●──┼──╮", "│  ●──╯", "●──╯"]
    );
}

fn repo_of_every_shape() -> TempDir {
    let repo = repo_with(&[("a.txt", "0\n")]);
    let p = repo.path();
    for branch in ["one", "two", "three"] {
        git(p, &["checkout", "-q", "-b", branch, "main"]);
        commit_file(
            p,
            &format!("{branch}.txt"),
            "1\n",
            &format!("feat: {branch}"),
        );
    }
    git(p, &["checkout", "-q", "main"]);
    git(
        p,
        &[
            "merge",
            "-q",
            "--no-ff",
            "one",
            "two",
            "three",
            "-m",
            "Merge branches one, two and three",
        ],
    );
    git(p, &["checkout", "-q", "--orphan", "pages"]);
    git(p, &["rm", "-rqf", "."]);
    commit_file(p, "index.html", "<p>\n", "docs: start the pages");
    git(p, &["checkout", "-q", "-f", "main"]);
    git(p, &["checkout", "-q", "-b", "side", "main~1"]);
    commit_file(p, "side.txt", "1\n", "fix: side");
    git(p, &["checkout", "-q", "main"]);
    commit_file(p, "a.txt", "1\n", "feat: after the octopus");
    repo
}

#[test]
fn a_real_history_with_an_octopus_an_orphan_and_a_side_branch_is_drawn_right() {
    let repo = repo_of_every_shape();
    let p = repo.path();
    let all = graph::log(&looking(p), 100).unwrap();
    assert_eq!(all.len(), 8);
    let text = drawn(&all);
    let octopus = all
        .iter()
        .position(|c| c.subject.starts_with("Merge branches"))
        .unwrap();
    assert!(text[octopus].contains("┬──"), "{text:#?}");
    assert!(text.iter().any(|row| row.contains("┴")), "{text:#?}");
    let roots = all.iter().filter(|c| c.parents.is_empty()).count();
    assert_eq!(roots, 2);

    for limit in 1..all.len() {
        let cut = graph::log(&looking(p), limit).unwrap();
        assert_eq!(cut.len(), limit);
        let rows = assert_drawn_right(&cut);
        let open_below = rows.last().unwrap().slots.iter().filter(|j| j.down).count();
        assert!(limit == all.len() || open_below > 0 || cut.last().unwrap().parents.is_empty());
    }

    let only = graph::log_reaching(&looking(p), 100, graph::Reach::OnlyHead).unwrap();
    assert_eq!(
        only.len(),
        6,
        "{:?}",
        only.iter().map(|c| &c.subject).collect::<Vec<_>>()
    );
    assert!(!only
        .iter()
        .any(|c| c.subject == "fix: side" || c.subject == "docs: start the pages"));
    drawn(&only);
    assert_eq!(
        graph::count_reaching(&looking(p), graph::Reach::OnlyHead),
        6
    );
    assert_eq!(
        graph::count_reaching(&looking(p), graph::Reach::AllBranches),
        8
    );
}

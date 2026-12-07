#![no_main]

use codemap::git::graph::{self, check, is_object_id, Commit, Fit, GraphRow};
use codemap::theme::Theme;
use codemap::ui::parts;
use codemap::util;
use libfuzzer_sys::fuzz_target;

const MOST_COMMITS: usize = 400;
const BUDGETS: [usize; 7] = [0, 1, 2, 4, 7, 13, 60];
const ROOMS: [usize; 8] = [0, 1, 4, 9, 13, 27, 40, 65];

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

fn assert_names_fit(commit: &Commit, t: &Theme) {
    let labels = commit.chips();
    let names: String = parts::in_chip_order(&labels)
        .iter()
        .map(|label| parts::shown(&label.name))
        .collect();
    for room in ROOMS {
        let subject = parts::subject_spans(&commit.subject, t, t.rail, false);
        let wanted = parts::spans_width(&subject).min(room.div_ceil(2));
        let row = parts::subject_beside_chips(subject, &labels, None, room, t, t.rail);
        assert!(parts::spans_width(&row) <= room, "{room}: {row:?}");
        let beside_the_subject: usize = row
            .iter()
            .skip_while(|(text, look)| {
                look.fg != Some(t.on_accent) && !(look.fg == Some(t.muted) && text == " ")
            })
            .map(|(text, _)| util::width(text))
            .sum();
        assert!(beside_the_subject + wanted <= room, "{room}: {row:?}");
        let rows = parts::chip_rows(&labels, room, room, t, t.body);
        let pieces: String = rows
            .iter()
            .flatten()
            .filter(|(_, look)| look.fg == Some(t.on_accent))
            .map(|(text, _)| &text[1..text.len() - 1])
            .collect();
        assert_eq!(pieces, names, "{room}");
    }
}

fn assert_merge_subject_read_right(subject: &str) {
    let Some(said) = graph::merge_subject(subject) else {
        return;
    };
    assert!(subject.starts_with("Merge "), "{subject:?}");
    assert!(!said.merged.is_empty(), "{subject:?}");
    for name in &said.merged {
        assert!(
            !name.is_empty() && !name.contains('\''),
            "{name:?} in {subject:?}"
        );
        assert!(
            subject.contains(&format!("'{name}'")),
            "{name:?} in {subject:?}"
        );
    }
    if let Some(into) = &said.into {
        assert!(!into.is_empty(), "{subject:?}");
        assert!(!into.contains(['\'', ' ']), "{into:?} in {subject:?}");
        assert!(
            subject.contains(&format!(" into {into}"))
                || subject.contains(&format!(" into '{into}'"))
        );
    }
}

fuzz_target!(|data: &[u8]| {
    let out = String::from_utf8_lossy(data);
    assert_merge_subject_read_right(&out);
    let commits = graph::parse_log(&out);
    let theme = Theme::from_config_text("");
    for commit in &commits {
        assert_merge_subject_read_right(&commit.subject);
        assert!(is_object_id(&commit.sha));
        assert_eq!(commit.short().len(), 7);
        let _ = commit.is_head();
        let _ = commit.labels();
        let chips = commit.chips();
        assert!(chips.len() <= commit.refs.len());
        let notes = commit.notes();
        for note in &notes {
            assert!(!note.is_empty() && !note.starts_with("refs/"), "{note:?}");
            assert!(*note != "HEAD" && !note.starts_with("tag: "), "{note:?}");
            assert!(!note.starts_with("HEAD -> "), "{note:?}");
        }
        assert_eq!(commit.history_ends_here(), notes.contains(&"grafted"));
        let message: Vec<&str> = commit.message_lines().collect();
        assert_eq!(message[0], commit.subject);
        assert_eq!(message.len() > 1, commit.has_body());
        assert_names_fit(commit, &theme);
    }
    assert_drawn_right(&commits);
    assert_drawn_right(&history_of(data));
});

use super::{Commit, Glyph, GraphRow, Joins, Mark};

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Reached {
    Row(usize),
    BelowTheList,
    Nowhere,
}

fn joins_at(row: &GraphRow, slot: usize) -> Joins {
    row.slots.get(slot).copied().unwrap_or_default()
}

pub fn problems(commits: &[Commit], rows: &[GraphRow]) -> Vec<String> {
    if rows.len() != commits.len() {
        return vec![format!(
            "{} rows for {} commits: one row per commit",
            rows.len(),
            commits.len()
        )];
    }
    let mut found = Vec::new();
    for (r, row) in rows.iter().enumerate() {
        if row.column >= row.slots.len() {
            found.push(format!("row {r}: the commit is outside its lanes"));
            continue;
        }
        found.extend(run_problems(r, row));
        found.extend(seam_problems(r, r.checked_sub(1).map(|q| &rows[q]), row));
    }
    if !found.is_empty() {
        return found;
    }
    let targets: Vec<Vec<Reached>> = commits
        .iter()
        .enumerate()
        .map(|(q, child)| {
            child
                .distinct_parents()
                .into_iter()
                .map(|parent| target(commits, q, parent))
                .collect()
        })
        .collect();
    let mut children = vec![0usize; commits.len()];
    for reached in targets.iter().flatten() {
        if let Reached::Row(r) = reached {
            children[*r] += 1;
        }
    }
    for (r, wanted) in targets.iter().enumerate() {
        found.extend(edge_problems(rows, r, wanted, children[r]));
    }
    found
}

fn seam_problems(r: usize, above: Option<&GraphRow>, row: &GraphRow) -> Vec<String> {
    let width = row.slots.len().max(above.map_or(0, |a| a.slots.len()));
    (0..width)
        .filter(|&s| above.is_some_and(|a| joins_at(a, s).down) != joins_at(row, s).up)
        .map(|s| format!("row {r}, lane {s}: a line leaves one row and does not enter the next"))
        .collect()
}

fn run_problems(r: usize, row: &GraphRow) -> Vec<String> {
    let mut found = Vec::new();
    let slots = &row.slots;
    if slots.first().is_some_and(|j| j.left) || slots.last().is_some_and(|j| j.right) {
        found.push(format!("row {r}: a line runs off the side"));
    }
    for (s, pair) in slots.windows(2).enumerate() {
        if pair[0].right != pair[1].left {
            found.push(format!("row {r}, lane {s}: a line stops between two lanes"));
        }
    }
    let horizontal: Vec<usize> = (0..slots.len())
        .filter(|&s| slots[s].left || slots[s].right)
        .collect();
    if let (Some(&lo), Some(&hi)) = (horizontal.first(), horizontal.last()) {
        let joined = (lo..hi).all(|s| slots[s].right);
        if !joined || row.column < lo || row.column > hi {
            found.push(format!(
                "row {r}: a sideways line is not joined to the row's commit"
            ));
        }
        for &end in [lo, hi].iter().filter(|&&s| s != row.column) {
            if !slots[end].ends_or_starts_a_lane() {
                found.push(format!(
                    "row {r}, lane {end}: a sideways line ends without turning into a lane"
                ));
            }
        }
    }
    for (s, joins) in slots.iter().enumerate().filter(|(s, _)| *s != row.column) {
        let sideways = joins.left as u8 + joins.right as u8;
        let upright = joins.up as u8 + joins.down as u8;
        if upright == 2 && sideways == 1 {
            found.push(format!(
                "row {r}, lane {s}: a lane that passes touches the commit's line, which reads as a join"
            ));
        }
        if upright + sideways == 1 {
            found.push(format!("row {r}, lane {s}: a line ends in the open"));
        }
    }
    found
}

fn starts(row: &GraphRow) -> Vec<usize> {
    let own = row.slots[row.column].down.then_some(row.column);
    let branched = row
        .slots
        .iter()
        .enumerate()
        .filter(|(s, j)| *s != row.column && j.down && !j.up && (j.left || j.right))
        .map(|(s, _)| s);
    own.into_iter().chain(branched).collect()
}

fn ends(row: &GraphRow) -> usize {
    row.slots
        .iter()
        .enumerate()
        .filter(|(s, j)| j.up && (*s == row.column || (!j.down && (j.left || j.right))))
        .count()
}

fn follow(rows: &[GraphRow], from: usize, slot: usize) -> Reached {
    for (q, row) in rows.iter().enumerate().skip(from + 1) {
        let joins = joins_at(row, slot);
        if !joins.up {
            return Reached::Nowhere;
        }
        if slot == row.column || !joins.down {
            return Reached::Row(q);
        }
    }
    Reached::BelowTheList
}

fn target(commits: &[Commit], from: usize, parent: &str) -> Reached {
    commits
        .iter()
        .enumerate()
        .skip(from + 1)
        .find(|(_, c)| c.sha == parent)
        .map_or(Reached::BelowTheList, |(q, _)| Reached::Row(q))
}

fn edge_problems(rows: &[GraphRow], r: usize, wanted: &[Reached], children: usize) -> Vec<String> {
    let mut found = Vec::new();
    let mut reached: Vec<Reached> = starts(&rows[r])
        .into_iter()
        .map(|slot| follow(rows, r, slot))
        .collect();
    let mut wanted = wanted.to_vec();
    reached.sort();
    wanted.sort();
    if reached != wanted {
        found.push(format!(
            "row {r}: its lines lead to {reached:?}, its parents are at {wanted:?}"
        ));
    }
    if ends(&rows[r]) != children {
        found.push(format!(
            "row {r}: {} lines end in it, {children} children name it",
            ends(&rows[r])
        ));
    }
    found
}

fn glyph_at(row: &[Glyph], x: usize) -> Joins {
    row.get(x).map(|g| g.joins).unwrap_or_default()
}

pub fn breaks(grid: &[Vec<Glyph>]) -> Vec<String> {
    let mut found = Vec::new();
    for (r, row) in grid.iter().enumerate() {
        for (x, glyph) in row.iter().enumerate() {
            if glyph.mark == Mark::Line && glyph.ch != glyph.joins.line() {
                found.push(format!(
                    "row {r}, column {x}: {:?} drawn for {:?}",
                    glyph.ch, glyph.joins
                ));
            }
            if glyph.mark == Mark::Hidden && (glyph.joins.up || glyph.joins.down) {
                found.push(format!(
                    "row {r}, column {x}: the mark for hidden lanes carries a line"
                ));
            }
        }
        for (x, pair) in row.windows(2).enumerate() {
            if pair[0].joins.right != pair[1].joins.left {
                found.push(format!("row {r}, column {x}: a sideways line breaks"));
            }
        }
        let above = r.checked_sub(1).map(|q| grid[q].as_slice()).unwrap_or(&[]);
        for x in 0..row.len().max(above.len()) {
            let leaves = r > 0 && glyph_at(above, x).down;
            if leaves != glyph_at(row, x).up {
                found.push(format!(
                    "rows {} and {r}, column {x}: a line leaves the bottom of one row and does not enter the top of the next",
                    r.saturating_sub(1)
                ));
            }
        }
    }
    found
}

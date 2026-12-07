pub mod check;

use std::path::Path;

use super::diff::unquote;
use super::{run, GitError};

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Commit {
    pub sha: String,
    pub parents: Vec<String>,
    pub refs: Vec<String>,
    pub author: String,
    pub time: i64,
    pub subject: String,
    pub body: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RefKind {
    Local,
    Remote,
    Tag,
    Other,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Label {
    pub name: String,
    pub kind: RefKind,
    pub current: bool,
}

impl Commit {
    pub fn short(&self) -> &str {
        &self.sha[..self.sha.len().min(7)]
    }

    pub fn is_head(&self) -> bool {
        self.refs
            .iter()
            .any(|r| r == "HEAD" || r.starts_with("HEAD -> "))
    }

    pub fn history_ends_here(&self) -> bool {
        self.refs.iter().any(|r| r == SHALLOW_END)
    }

    pub fn notes(&self) -> Vec<&str> {
        let mut notes: Vec<&str> = Vec::new();
        for note in self.refs.iter().filter(|r| is_a_note(r)) {
            if !notes.contains(&note.as_str()) {
                notes.push(note);
            }
        }
        notes
    }

    pub fn has_body(&self) -> bool {
        !self.body.is_empty()
    }

    pub fn message_lines(&self) -> impl Iterator<Item = &str> {
        let body = self.has_body().then_some(self.body.as_str());
        let after_the_subject = body
            .into_iter()
            .flat_map(|body| std::iter::once("").chain(body.lines()));
        std::iter::once(self.subject.as_str()).chain(after_the_subject)
    }

    pub fn chips(&self) -> Vec<Label> {
        self.refs.iter().filter_map(|r| label_of(r)).collect()
    }

    pub fn labels(&self) -> Vec<String> {
        self.chips()
            .into_iter()
            .map(|label| match label.kind {
                RefKind::Tag => format!("tag: {}", label.name),
                _ => label.name,
            })
            .collect()
    }

    pub fn distinct_parents(&self) -> Vec<&str> {
        let mut seen: Vec<&str> = Vec::with_capacity(self.parents.len());
        for parent in &self.parents {
            if !seen.contains(&parent.as_str()) {
                seen.push(parent);
            }
        }
        seen
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MergeSubject {
    pub merged: Vec<String>,
    pub into: Option<String>,
}

const MERGED_KINDS: [&str; 7] = [
    "branch",
    "branches",
    "remote-tracking",
    "tag",
    "tags",
    "commit",
    "commits",
];

fn in_gits_merge_wording(between_the_names: &str) -> bool {
    let mut words = between_the_names.split_whitespace();
    while let Some(word) = words.next() {
        match word.trim_end_matches([',', ';']) {
            "" | "and" => {}
            "of" if words.next().is_some() => {}
            kind if MERGED_KINDS.contains(&kind) => {}
            _ => return false,
        }
    }
    true
}

fn merged_into(destination: &str) -> Option<String> {
    let bare = destination
        .strip_prefix('\'')
        .and_then(|quoted| quoted.strip_suffix('\''))
        .unwrap_or(destination);
    let plain = !bare.is_empty() && !bare.contains(['\'', ' ']);
    plain.then(|| bare.to_string())
}

pub fn merge_subject(subject: &str) -> Option<MergeSubject> {
    let said = subject.strip_prefix("Merge ")?;
    let (said, into) = match said.rsplit_once(" into ") {
        Some((before, destination)) => match merged_into(destination) {
            Some(into) => (before, Some(into)),
            None => (said, None),
        },
        None => (said, None),
    };
    let mut pieces = said.split('\'');
    let mut between = pieces.next()?;
    if between.trim().is_empty() {
        return None;
    }
    let mut merged = Vec::new();
    loop {
        if !in_gits_merge_wording(between) {
            return None;
        }
        let Some(name) = pieces.next() else {
            break;
        };
        between = pieces.next()?;
        if name.is_empty() {
            return None;
        }
        merged.push(name.to_string());
    }
    (!merged.is_empty()).then_some(MergeSubject { merged, into })
}

pub const SHALLOW_END: &str = "grafted";
pub const REPLACED: &str = "replaced";

fn is_a_note(decoration: &str) -> bool {
    let a_ref = decoration == "HEAD"
        || decoration.starts_with("HEAD -> ")
        || decoration.starts_with("tag: ")
        || decoration.starts_with("refs/");
    !a_ref && !decoration.is_empty()
}

fn label_of(decoration: &str) -> Option<Label> {
    let (current, name) = match decoration.strip_prefix("HEAD -> ") {
        Some(branch) => (true, branch),
        None => (false, decoration),
    };
    let label = |name: &str, kind: RefKind| {
        Some(Label {
            name: name.to_string(),
            kind,
            current,
        })
    };
    if name == "HEAD" || is_a_note(name) {
        return None;
    }
    if let Some(tag) = name.strip_prefix("tag: ") {
        return label(tag.strip_prefix("refs/tags/").unwrap_or(tag), RefKind::Tag);
    }
    if let Some(local) = name.strip_prefix("refs/heads/") {
        return label(local, RefKind::Local);
    }
    if let Some(remote) = name.strip_prefix("refs/remotes/") {
        if remote.ends_with("/HEAD") {
            return None;
        }
        return label(remote, RefKind::Remote);
    }
    label(name.strip_prefix("refs/")?, RefKind::Other)
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum Reach {
    #[default]
    AllBranches,
    OnlyHead,
}

impl Reach {
    pub fn other(self) -> Reach {
        match self {
            Reach::AllBranches => Reach::OnlyHead,
            Reach::OnlyHead => Reach::AllBranches,
        }
    }

    fn revisions(self) -> &'static [&'static str] {
        match self {
            Reach::AllBranches => &[
                "--branches",
                "--remotes",
                "--tags",
                "--end-of-options",
                "HEAD",
                "--",
            ],
            Reach::OnlyHead => &["--end-of-options", "HEAD", "--"],
        }
    }
}

pub const LOG_FORMAT: &str = "--format=%H%x00%P%x00%D%x00%an%x00%at%x00%s%x00%b%x00";
const LOG_FIELDS: usize = 7;

pub fn log(root: &Path, limit: usize) -> Result<Vec<Commit>, GitError> {
    log_reaching(root, limit, Reach::AllBranches)
}

pub fn log_reaching(root: &Path, limit: usize, reach: Reach) -> Result<Vec<Commit>, GitError> {
    let n = format!("-n{limit}");
    let mut args = vec![
        "log",
        "--topo-order",
        "--decorate=full",
        "--no-show-signature",
        &n,
        LOG_FORMAT,
    ];
    args.extend(reach.revisions());
    Ok(parse_log(&run(root, &args)?))
}

pub fn count_reaching(root: &Path, reach: Reach) -> usize {
    let mut args = vec!["rev-list", "--count"];
    args.extend(reach.revisions());
    run(root, &args)
        .ok()
        .and_then(|s| s.trim().parse().ok())
        .unwrap_or(0)
}

pub fn count_branches(root: &Path) -> usize {
    run(
        root,
        &["for-each-ref", "--format=%(refname)", "refs/heads/"],
    )
    .map(|out| out.lines().filter(|line| !line.is_empty()).count())
    .unwrap_or(0)
}

pub fn parse_log(out: &str) -> Vec<Commit> {
    let mut fields = out.split('\0');
    let mut commits = Vec::new();
    loop {
        let record: Vec<&str> = fields.by_ref().take(LOG_FIELDS).collect();
        if record.len() < LOG_FIELDS {
            return commits;
        }
        commits.extend(commit_of(&record));
    }
}

fn commit_of(fields: &[&str]) -> Option<Commit> {
    let [sha, parents, refs, author, time, subject, body] = fields else {
        return None;
    };
    let sha = sha.trim_start_matches('\n').trim();
    if !is_object_id(sha) {
        return None;
    }
    Some(Commit {
        sha: sha.to_string(),
        parents: parents.split_whitespace().map(str::to_string).collect(),
        refs: decorations(refs),
        author: author.to_string(),
        time: time.trim().parse().unwrap_or(0),
        subject: subject.trim_end().to_string(),
        body: body.trim_start_matches('\n').trim_end().to_string(),
    })
}

fn decorations(refs: &str) -> Vec<String> {
    refs.split(", ")
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string)
        .collect()
}

pub fn is_object_id(sha: &str) -> bool {
    matches!(sha.len(), 40 | 64) && sha.bytes().all(|b| b.is_ascii_hexdigit())
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FileCommit {
    pub commit: Commit,
    pub paths: Vec<String>,
    pub copied: bool,
}

pub fn renamed_from(paths: &[String]) -> Option<&str> {
    match paths {
        [from, to] if from != to => Some(from),
        _ => None,
    }
}

pub fn file_log(root: &Path, path: &str, limit: usize) -> Result<Vec<FileCommit>, GitError> {
    let n = format!("-n{limit}");
    let out = run(
        root,
        &[
            "--literal-pathspecs",
            "log",
            "--follow",
            "--decorate=full",
            "--no-show-signature",
            "--name-status",
            &n,
            FILE_LOG_FORMAT,
            "--",
            path,
        ],
    )?;
    Ok(parse_file_log(&out, path))
}

const FILE_LOG_FORMAT: &str = "--format=%x00%H%x00%P%x00%D%x00%an%x00%at%x00%s";
const FILE_RECORD_START: &str = "\n\0";
const FILE_LOG_FIELDS: usize = 6;

pub fn parse_file_log(out: &str, path: &str) -> Vec<FileCommit> {
    let mut known_as = path.to_string();
    let mut commits = Vec::new();
    for record in file_records(out) {
        let Some((commit, name_status)) = file_commit_of(record) else {
            continue;
        };
        let (mut paths, copied) = changed_paths(name_status);
        match paths.first() {
            Some(older_name) => known_as = older_name.clone(),
            None => paths.push(known_as.clone()),
        }
        commits.push(FileCommit {
            commit,
            paths,
            copied,
        });
    }
    commits
}

fn file_records(out: &str) -> impl Iterator<Item = &str> {
    let mut chunks = out.split(FILE_RECORD_START);
    let first = chunks.next().and_then(|chunk| chunk.strip_prefix('\0'));
    first.into_iter().chain(chunks)
}

fn file_commit_of(record: &str) -> Option<(Commit, &str)> {
    let fields: Vec<&str> = record.splitn(FILE_LOG_FIELDS, '\0').collect();
    let [sha, parents, refs, author, time, subject_and_changes] = fields[..] else {
        return None;
    };
    let (subject, name_status) = subject_and_changes
        .split_once('\n')
        .unwrap_or((subject_and_changes, ""));
    let commit = commit_of(&[sha, parents, refs, author, time, subject, ""])?;
    Some((commit, name_status))
}

fn changed_paths(name_status: &str) -> (Vec<String>, bool) {
    let mut paths = Vec::new();
    let mut copied = false;
    for line in name_status.split('\n').filter(|line| !line.is_empty()) {
        let mut fields = line.split('\t');
        let status = fields.next().unwrap_or_default();
        copied |= status.starts_with('C');
        let named = if status.starts_with(['R', 'C']) { 2 } else { 1 };
        paths.extend(
            fields
                .take(named)
                .filter(|name| !name.is_empty())
                .map(unquote),
        );
    }
    (paths, copied)
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Joins {
    pub up: bool,
    pub down: bool,
    pub left: bool,
    pub right: bool,
}

impl Joins {
    pub const ACROSS: Joins = Joins {
        up: false,
        down: false,
        left: true,
        right: true,
    };

    pub fn is_empty(self) -> bool {
        self == Joins::default()
    }

    pub fn crosses(self) -> bool {
        self.up && self.down && self.left && self.right
    }

    pub fn ends_or_starts_a_lane(self) -> bool {
        self.up != self.down
    }

    pub fn line(self) -> char {
        match (self.up, self.down, self.left, self.right) {
            (false, false, false, false) => ' ',
            (true, true, false, false) => '│',
            (false, false, true, true) => '─',
            (true, true, true, true) => '┼',
            (false, true, true, false) => '╮',
            (true, false, true, false) => '╯',
            (false, true, false, true) => '╭',
            (true, false, false, true) => '╰',
            (true, true, false, true) => '├',
            (true, true, true, false) => '┤',
            (false, true, true, true) => '┬',
            (true, false, true, true) => '┴',
            (true, false, false, false) => '╵',
            (false, true, false, false) => '╷',
            (false, false, true, false) => '╴',
            (false, false, false, true) => '╶',
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GraphRow {
    pub column: usize,
    pub slots: Vec<Joins>,
}

pub const COMMIT: char = '●';
pub const HEAD_COMMIT: char = '◉';
pub const HIDDEN_LANES: char = '…';
pub const LANE_SPACING: usize = 3;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Mark {
    Line,
    Commit,
    Hidden,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Glyph {
    pub ch: char,
    pub joins: Joins,
    pub lane: usize,
    pub mark: Mark,
}

impl Glyph {
    const BLANK: Glyph = Glyph {
        ch: ' ',
        joins: Joins {
            up: false,
            down: false,
            left: false,
            right: false,
        },
        lane: 0,
        mark: Mark::Line,
    };

    pub fn commit(head: bool, lane: usize) -> Glyph {
        Glyph {
            ch: if head { HEAD_COMMIT } else { COMMIT },
            joins: Joins::default(),
            lane,
            mark: Mark::Commit,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Fit {
    pub spacing: usize,
    pub lanes: usize,
    pub capped: bool,
}

impl Fit {
    pub const PLAIN: Fit = Fit {
        spacing: 1,
        lanes: 0,
        capped: true,
    };

    pub fn new(widest: usize, budget: usize) -> Fit {
        for spacing in [LANE_SPACING, 2, 1] {
            if lanes_width(widest, spacing) <= budget {
                return Fit {
                    spacing,
                    lanes: widest,
                    capped: false,
                };
            }
        }
        Fit {
            spacing: 1,
            lanes: budget.saturating_sub(1),
            capped: true,
        }
    }

    pub fn width(self) -> usize {
        if self.capped {
            self.lanes + 1
        } else {
            lanes_width(self.lanes, self.spacing)
        }
    }
}

fn lanes_width(lanes: usize, spacing: usize) -> usize {
    match lanes {
        0 => 0,
        n => (n - 1) * spacing + 1,
    }
}

impl GraphRow {
    pub fn glyphs(&self, fit: Fit, head: bool) -> Vec<Glyph> {
        let mut out = vec![Glyph::BLANK; fit.width()];
        let drawn = fit.lanes.min(self.slots.len());
        for (s, joins) in self.slots.iter().enumerate().take(drawn) {
            let x = s * fit.spacing;
            out[x] = if s == self.column {
                Glyph {
                    joins: *joins,
                    ..Glyph::commit(head, s)
                }
            } else {
                Glyph {
                    ch: joins.line(),
                    joins: *joins,
                    lane: s,
                    mark: Mark::Line,
                }
            };
            if joins.right {
                let owner = self.run_owner(s);
                for cell in out.iter_mut().skip(x + 1).take(fit.spacing - 1) {
                    *cell = Glyph {
                        ch: '─',
                        joins: Joins::ACROSS,
                        lane: owner,
                        mark: Mark::Line,
                    };
                }
            }
        }
        if fit.capped {
            out[fit.lanes] = self.overflow(fit.lanes, head);
        }
        out
    }

    fn overflow(&self, from: usize, head: bool) -> Glyph {
        let joined = from
            .checked_sub(1)
            .and_then(|s| self.slots.get(s))
            .is_some_and(|j| j.right);
        let joins = Joins {
            left: joined,
            ..Joins::default()
        };
        if self.column >= from {
            return Glyph {
                joins,
                ..Glyph::commit(head, self.column)
            };
        }
        let hidden = self.slots.iter().skip(from).any(|j| !j.is_empty());
        match hidden {
            true => Glyph {
                ch: HIDDEN_LANES,
                joins,
                lane: from,
                mark: Mark::Hidden,
            },
            false => Glyph::BLANK,
        }
    }

    fn run_owner(&self, s: usize) -> usize {
        self.slots
            .iter()
            .enumerate()
            .skip(s + 1)
            .find(|(_, j)| j.ends_or_starts_a_lane())
            .map_or(s + 1, |(t, _)| t)
    }

    pub fn text(&self) -> String {
        let fit = Fit {
            spacing: LANE_SPACING,
            lanes: self.slots.len(),
            capped: false,
        };
        let drawn: String = self.glyphs(fit, false).iter().map(|g| g.ch).collect();
        drawn.trim_end().to_string()
    }
}

pub fn layout(commits: &[Commit]) -> Vec<GraphRow> {
    let mut lanes: Vec<Option<&str>> = Vec::new();
    commits
        .iter()
        .map(|commit| place(&mut lanes, commit))
        .collect()
}

fn place<'a>(lanes: &mut Vec<Option<&'a str>>, commit: &'a Commit) -> GraphRow {
    let sha = commit.sha.as_str();
    let ending: Vec<usize> = lanes
        .iter()
        .enumerate()
        .filter(|(_, lane)| **lane == Some(sha))
        .map(|(s, _)| s)
        .collect();
    let column = match ending.first() {
        Some(&s) => s,
        None => free_slot(lanes, 0, &[]),
    };
    let parents = commit.distinct_parents();
    let mut starting: Vec<usize> = Vec::new();
    for _ in parents.iter().skip(1) {
        let slot = free_slot(lanes, column + 1, &starting);
        starting.push(slot);
    }
    let slots = joins_of(lanes, sha, column, &ending, &starting, !parents.is_empty());
    for &s in &ending {
        lanes[s] = None;
    }
    lanes[column] = parents.first().copied();
    for (&s, &parent) in starting.iter().zip(parents.iter().skip(1)) {
        lanes[s] = Some(parent);
    }
    while lanes.last().is_some_and(Option::is_none) {
        lanes.pop();
    }
    GraphRow { column, slots }
}

fn free_slot(lanes: &mut Vec<Option<&str>>, from: usize, taken: &[usize]) -> usize {
    let slot = (from..)
        .find(|s| !taken.contains(s) && lanes.get(*s).is_none_or(Option::is_none))
        .unwrap_or(from);
    if lanes.len() <= slot {
        lanes.resize(slot + 1, None);
    }
    slot
}

fn joins_of(
    lanes: &[Option<&str>],
    sha: &str,
    column: usize,
    ending: &[usize],
    starting: &[usize],
    has_parent: bool,
) -> Vec<Joins> {
    let mut slots: Vec<Joins> = lanes
        .iter()
        .map(|lane| match lane {
            Some(target) if *target == sha => Joins {
                up: true,
                ..Joins::default()
            },
            Some(_) => Joins {
                up: true,
                down: true,
                ..Joins::default()
            },
            None => Joins::default(),
        })
        .collect();
    slots[column].down = has_parent;
    for &s in starting {
        slots[s].down = true;
    }
    if let Some(&end) = ending.iter().skip(1).chain(starting).max() {
        for s in column..end {
            slots[s].right = true;
            slots[s + 1].left = true;
        }
    }
    slots
}

#[cfg(test)]
mod tests {
    use super::*;

    fn c(sha: &str, parents: &[&str]) -> Commit {
        Commit {
            sha: format!("{sha:0<40}"),
            parents: parents.iter().map(|p| format!("{p:0<40}")).collect(),
            author: "a".into(),
            subject: sha.into(),
            ..Commit::default()
        }
    }

    fn drawn(commits: &[Commit]) -> Vec<String> {
        let rows = layout(commits);
        let problems = check::problems(commits, &rows);
        assert!(problems.is_empty(), "{problems:#?}");
        rows.iter().map(GraphRow::text).collect()
    }

    #[test]
    fn linear_history_is_one_lane() {
        let commits = vec![c("c3", &["c2"]), c("c2", &["c1"]), c("c1", &[])];
        assert_eq!(drawn(&commits), ["●", "●", "●"]);
    }

    #[test]
    fn a_side_branch_ends_into_the_commit_it_started_from() {
        let commits = vec![
            c("a1", &["b0"]),
            c("s1", &["b0"]),
            c("b0", &["z"]),
            c("z", &[]),
        ];
        assert_eq!(drawn(&commits), ["●", "│  ●", "●──╯", "●"]);
    }

    #[test]
    fn three_branches_from_one_commit_end_in_one_row() {
        let commits = vec![
            c("a1", &["b0"]),
            c("a2", &["b0"]),
            c("a3", &["b0"]),
            c("b0", &["z"]),
            c("z", &[]),
        ];
        assert_eq!(drawn(&commits), ["●", "│  ●", "│  │  ●", "●──┴──╯", "●"]);
    }

    #[test]
    fn a_merge_opens_a_lane_that_ends_at_the_base() {
        let commits = vec![
            c("m", &["a", "b"]),
            c("b", &["base"]),
            c("a", &["base"]),
            c("base", &[]),
        ];
        assert_eq!(drawn(&commits), ["●──╮", "│  ●", "●  │", "●──╯"]);
    }

    #[test]
    fn an_octopus_merge_opens_a_lane_for_each_parent() {
        let commits = vec![
            c("o", &["p1", "p2", "p3", "p4"]),
            c("p1", &["r"]),
            c("p2", &["r"]),
            c("p3", &["r"]),
            c("p4", &["r"]),
            c("r", &[]),
        ];
        assert_eq!(
            drawn(&commits),
            [
                "●──┬──┬──╮",
                "●  │  │  │",
                "│  ●  │  │",
                "│  │  ●  │",
                "│  │  │  ●",
                "●──┴──┴──╯",
            ]
        );
    }

    #[test]
    fn a_new_lane_crosses_a_lane_that_passes() {
        let commits = vec![
            c("x", &["m"]),
            c("y", &["z"]),
            c("m", &["p", "q"]),
            c("q", &["z"]),
            c("p", &["z"]),
            c("z", &[]),
        ];
        assert_eq!(
            drawn(&commits),
            ["●", "│  ●", "●──┼──╮", "│  │  ●", "●  │  │", "●──┴──╯"]
        );
    }

    #[test]
    fn an_ending_lane_crosses_a_lane_that_passes() {
        let commits = vec![
            c("a", &["m"]),
            c("b", &["z"]),
            c("s", &["m"]),
            c("m", &["z"]),
            c("z", &[]),
        ];
        assert_eq!(drawn(&commits), ["●", "│  ●", "│  │  ●", "●──┼──╯", "●──╯"]);
    }

    #[test]
    fn a_merge_that_is_also_a_fork_point_ends_and_opens_lanes_in_one_run() {
        let commits = vec![
            c("main", &["m"]),
            c("topic", &["m"]),
            c("m", &["a", "b"]),
            c("b", &["a"]),
            c("a", &[]),
        ];
        assert_eq!(
            drawn(&commits),
            ["●", "│  ●", "●──┴──╮", "│     ●", "●─────╯"]
        );
    }

    #[test]
    fn roots_end_their_lanes_and_unrelated_histories_sit_side_by_side() {
        let commits = vec![
            c("a1", &["a0"]),
            c("b1", &["b0"]),
            c("a0", &[]),
            c("b0", &[]),
            c("c0", &[]),
        ];
        assert_eq!(drawn(&commits), ["●", "│  ●", "●  │", "   ●", "●"]);
        let rows = layout(&commits);
        assert!(!rows[2].slots[0].down && !rows[3].slots[0].up);
    }

    #[test]
    fn a_history_cut_by_the_limit_leaves_its_lanes_open_at_the_bottom() {
        let commits = vec![c("m", &["a", "b"]), c("a", &["older"])];
        assert_eq!(drawn(&commits), ["●──╮", "●  │"]);
        let rows = layout(&commits);
        assert!(rows[1].slots[0].down && rows[1].slots[1].down);
    }

    #[test]
    fn a_parent_named_twice_gets_one_lane() {
        let commits = vec![c("m", &["a", "a"]), c("a", &[])];
        assert_eq!(drawn(&commits), ["●", "●"]);
    }

    #[test]
    fn head_is_drawn_as_a_ring() {
        let rows = layout(&[c("a", &[])]);
        let fit = Fit::new(1, 10);
        assert_eq!(rows[0].glyphs(fit, true)[0].ch, HEAD_COMMIT);
        assert_eq!(rows[0].glyphs(fit, false)[0].ch, COMMIT);
    }

    #[test]
    fn lanes_narrow_before_they_are_capped_with_a_mark() {
        let commits = vec![
            c("o", &["p1", "p2", "p3", "p4"]),
            c("p1", &["r"]),
            c("p2", &["r"]),
            c("p3", &["r"]),
            c("p4", &["r"]),
            c("r", &[]),
        ];
        let rows = layout(&commits);
        let widest = rows.iter().map(|r| r.slots.len()).max().unwrap();
        assert_eq!(widest, 4);
        let at = |budget: usize| -> Vec<String> {
            let fit = Fit::new(widest, budget);
            rows.iter()
                .map(|r| r.glyphs(fit, false).iter().map(|g| g.ch).collect())
                .collect()
        };
        assert_eq!(at(10)[0], "●──┬──┬──╮");
        assert_eq!(at(9)[0], "●─┬─┬─╮");
        assert_eq!(at(6)[0], "●┬┬╮");
        assert_eq!(
            at(3),
            ["●┬…", "●│…", "│●…", "││●", "││●", "●┴…"],
            "the third lane and beyond fold into the last column"
        );
        assert_eq!(at(1), ["●"; 6], "no room for lanes: a plain commit each");
        for budget in 0..16 {
            let fit = Fit::new(widest, budget);
            let grid: Vec<Vec<Glyph>> = rows.iter().map(|r| r.glyphs(fit, false)).collect();
            assert!(check::breaks(&grid).is_empty(), "{budget}");
            assert!(grid.iter().all(|g| g.len() <= budget.max(1)), "{budget}");
        }
    }

    #[test]
    fn a_file_log_keeps_the_name_the_file_had_in_each_commit() {
        let sha = |c: char| c.to_string().repeat(40);
        let record = |c: char, subject: &str, changes: &str| {
            let head = [sha(c).as_str(), "", "", "Test", "1789000000", subject].join("\0");
            format!("\0{head}\n{changes}")
        };
        let out = [
            record('5', "tidy", "\nM\t\"[a]\\t*.rs\"\n"),
            record('4', "edit", "\nR100\tnew name.rs\t\"[a]\\t*.rs\"\n"),
            record('3', "merge", ""),
            record('2', "rename", "\nR100\t[a]*.rs\tnew name.rs\n"),
            record('1', "add", "\nA\t[a]*.rs\n"),
        ]
        .concat();
        let commits = parse_file_log(&out, "[a]\t*.rs");
        let shown: Vec<(&str, Vec<&str>, Option<&str>)> = commits
            .iter()
            .map(|c| {
                (
                    c.commit.subject.as_str(),
                    c.paths.iter().map(String::as_str).collect(),
                    renamed_from(&c.paths),
                )
            })
            .collect();
        assert_eq!(
            shown,
            [
                ("tidy", vec!["[a]\t*.rs"], None),
                (
                    "edit",
                    vec!["new name.rs", "[a]\t*.rs"],
                    Some("new name.rs")
                ),
                ("merge", vec!["new name.rs"], None),
                ("rename", vec!["[a]*.rs", "new name.rs"], Some("[a]*.rs")),
                ("add", vec!["[a]*.rs"], None),
            ]
        );
        assert_eq!(commits[0].commit.sha, sha('5'));
        assert!(parse_file_log("", "a.rs").is_empty());
    }

    #[test]
    fn a_file_log_record_starts_only_at_a_nul_that_begins_a_line() {
        let sha = |c: char| c.to_string().repeat(40);
        let subject = format!("a\u{1e}{}\u{1f}\u{1f}\u{1f}x\u{1f}0\u{1f}b\tc\0d", sha('9'));
        let head = |c: char, subject: &str| {
            [sha(c).as_str(), "", "", "Test", "1789000000", subject].join("\0")
        };
        let out = format!(
            "\0{}\n\nM\ta.rs\n\0{}\n\nA\ta.rs\n",
            head('2', &subject),
            head('1', "first")
        );
        let commits = parse_file_log(&out, "a.rs");
        let read: Vec<(&str, &str)> = commits
            .iter()
            .map(|c| (c.commit.sha.as_str(), c.commit.subject.as_str()))
            .collect();
        assert_eq!(
            read,
            [
                (sha('2').as_str(), subject.as_str()),
                (sha('1').as_str(), "first")
            ]
        );
        assert!(parse_file_log(&format!("{}\n", head('3', "s")), "a.rs").is_empty());
    }

    #[test]
    fn parses_log_records_with_their_whole_message() {
        let out = [
            "1111111111111111111111111111111111111111",
            "2222222222222222222222222222222222222222",
            "HEAD -> refs/heads/main, refs/remotes/origin/main, refs/remotes/origin/HEAD, tag: refs/tags/v1, refs/heads/feat/x",
            "Jenish",
            "1789000000",
            "fix: things",
            "Why it matters.\n\n\u{1e}\u{1f} Closes #4.\n",
            "\n",
        ]
        .join("\0");
        let commits = parse_log(&out);
        assert_eq!(commits.len(), 1);
        let commit = &commits[0];
        assert!(commit.is_head());
        assert_eq!(
            commit.labels(),
            ["main", "origin/main", "tag: v1", "feat/x"]
        );
        let kinds: Vec<(RefKind, bool)> =
            commit.chips().iter().map(|l| (l.kind, l.current)).collect();
        assert_eq!(
            kinds,
            [
                (RefKind::Local, true),
                (RefKind::Remote, false),
                (RefKind::Tag, false),
                (RefKind::Local, false)
            ]
        );
        assert_eq!(commit.short(), "1111111");
        assert_eq!(commit.body, "Why it matters.\n\n\u{1e}\u{1f} Closes #4.");
    }

    #[test]
    fn a_message_is_its_subject_a_blank_line_and_its_body() {
        let mut commit = Commit {
            sha: "a".repeat(40),
            parents: Vec::new(),
            refs: Vec::new(),
            author: "Test".into(),
            time: 0,
            subject: "feat: a subject".into(),
            body: String::new(),
        };
        assert!(!commit.has_body());
        assert_eq!(
            commit.message_lines().collect::<Vec<_>>(),
            ["feat: a subject"]
        );
        commit.body = "Why.\n\n  - and how".into();
        assert!(commit.has_body());
        assert_eq!(
            commit.message_lines().collect::<Vec<_>>(),
            ["feat: a subject", "", "Why.", "", "  - and how"]
        );
    }

    #[test]
    fn grafted_marks_where_a_shallow_history_ends_and_is_no_branch() {
        let record = |sha: char, refs: &str| {
            let sha = sha.to_string().repeat(40);
            [sha.as_str(), "", refs, "Ada", "1789000000", "s", "", "\n"].join("\0")
        };
        let out = [
            record('1', "grafted"),
            record('2', "refs/heads/grafted, grafted, tag: refs/tags/v1"),
            record('3', "refs/heads/main"),
        ]
        .concat();
        let commits = parse_log(&out);
        let read: Vec<(bool, Vec<String>)> = commits
            .iter()
            .map(|c| (c.history_ends_here(), c.labels()))
            .collect();
        assert_eq!(
            read,
            [
                (true, vec![]),
                (true, vec!["grafted".to_string(), "tag: v1".to_string()]),
                (false, vec!["main".to_string()]),
            ]
        );
    }

    #[test]
    fn a_decoration_that_is_no_ref_is_a_note_and_never_a_branch() {
        let record = |sha: char, refs: &str| {
            let sha = sha.to_string().repeat(40);
            [sha.as_str(), "", refs, "Ada", "1789000000", "s", "", "\n"].join("\0")
        };
        let out = [
            record('1', "replaced"),
            record('2', "refs/heads/replaced, replaced, refs/stash"),
            record('3', "grafted, replaced, something new, replaced"),
            record('4', "HEAD -> refs/heads/main, tag: refs/tags/v1"),
        ]
        .concat();
        let commits = parse_log(&out);
        let read: Vec<(Vec<String>, Vec<&str>)> =
            commits.iter().map(|c| (c.labels(), c.notes())).collect();
        assert_eq!(
            read,
            [
                (vec![], vec!["replaced"]),
                (
                    vec!["replaced".to_string(), "stash".to_string()],
                    vec!["replaced"]
                ),
                (vec![], vec!["grafted", "replaced", "something new"]),
                (vec!["main".to_string(), "tag: v1".to_string()], vec![]),
            ]
        );
        let kinds: Vec<RefKind> = commits[1].chips().iter().map(|l| l.kind).collect();
        assert_eq!(kinds, [RefKind::Local, RefKind::Other]);
    }

    #[test]
    fn a_record_cut_short_or_with_a_bad_sha_is_dropped() {
        let whole = |sha: &str| format!("{sha}\0\0\0a\00\0s\0b\0\n");
        let out = format!("{}{}", whole("not a sha"), whole(&"3".repeat(40)));
        let commits = parse_log(&out);
        assert_eq!(commits.len(), 1);
        assert_eq!(commits[0].sha, "3".repeat(40));
        assert!(parse_log(&"4".repeat(40)).is_empty());
        assert!(parse_log("").is_empty());
    }

    fn said(merged: &[&str], into: Option<&str>) -> Option<MergeSubject> {
        Some(MergeSubject {
            merged: merged.iter().map(|name| name.to_string()).collect(),
            into: into.map(str::to_string),
        })
    }

    #[test]
    fn a_merge_subject_in_gits_own_words_names_what_was_merged_and_where() {
        assert_eq!(
            merge_subject("Merge branches 'b1', 'b2', 'b3' and 'b4'"),
            said(&["b1", "b2", "b3", "b4"], None)
        );
        assert_eq!(
            merge_subject("Merge branches 'b2' and 'b3' into develop"),
            said(&["b2", "b3"], Some("develop"))
        );
        assert_eq!(
            merge_subject("Merge branch 'feature/x' of https://example.invalid/r into dev"),
            said(&["feature/x"], Some("dev"))
        );
        assert_eq!(
            merge_subject("Merge remote-tracking branch 'origin/main'"),
            said(&["origin/main"], None)
        );
        assert_eq!(
            merge_subject("Merge tag 'v1.0'; commit 'abc1234' into 'release'"),
            said(&["v1.0", "abc1234"], Some("release"))
        );
        assert_eq!(
            merge_subject("Merge branches 'a', 'b' and tag 'v2'"),
            said(&["a", "b", "v2"], None)
        );
    }

    #[test]
    fn a_merge_subject_in_other_words_names_nothing() {
        for subject in [
            "merge feature",
            "Merge pull request #12 from someone/branch",
            "Merge the 'a' and 'b' work",
            "Merge branch 'unclosed",
            "Merge branch '' into main",
            "Merge",
            "Merge branch",
            "Merge 'a'",
            "Revert \"Merge branch 'a'\"",
        ] {
            assert_eq!(merge_subject(subject), None, "{subject}");
        }
        assert_eq!(
            merge_subject("Merge branch 'a' into two words"),
            None,
            "a destination with a space is not git's"
        );
    }
}

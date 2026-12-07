use crate::app::{App, Location, Msg};
use crate::files::colours_of;
use crate::git::blame::{self, BlameCommit, BlameLine, BlameRead, Blamed};
use crate::git::{self, FileDiff};
use crate::history::{HistoryFile, NoFile};
use crate::reading::Reading;
use crate::scroll::At;
use crate::syntax::Span;
use crate::util;

pub const NOT_COMMITTED: &str = "this line is not committed yet";
pub const AGE_STEPS: u8 = 5;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Block {
    pub start: usize,
    pub commit: Option<usize>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Blocks {
    list: Vec<Block>,
}

impl Blocks {
    pub fn of(blamed: &Blamed) -> Blocks {
        let mut list: Vec<Block> = Vec::new();
        for (at, line) in blamed.lines.iter().enumerate() {
            if list.last().is_none_or(|block| block.commit != line.commit) {
                list.push(Block {
                    start: at,
                    commit: line.commit,
                });
            }
        }
        Blocks { list }
    }

    pub fn as_slice(&self) -> &[Block] {
        &self.list
    }

    pub fn holding(&self, line: usize) -> Option<&Block> {
        let after = self.list.partition_point(|block| block.start <= line);
        self.list.get(after.checked_sub(1)?)
    }

    pub fn starts_at(&self, line: usize) -> bool {
        self.holding(line).is_some_and(|block| block.start == line)
    }
}

pub fn age_steps(commits: &[BlameCommit]) -> Vec<u8> {
    let newest = commits.iter().map(|c| c.time).max().unwrap_or(0);
    let oldest = commits.iter().map(|c| c.time).min().unwrap_or(0);
    let span = i128::from(newest) - i128::from(oldest);
    let last = i128::from(AGE_STEPS - 1);
    commits
        .iter()
        .map(|c| match span {
            0 => AGE_STEPS - 1,
            span => {
                let since_oldest = i128::from(c.time) - i128::from(oldest);
                ((since_oldest * last + span / 2) / span) as u8
            }
        })
        .collect()
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Marked {
    pub path: String,
    pub line: u32,
}

#[derive(Debug)]
pub struct LineDiff {
    pub sha: String,
    pub files: Option<Vec<FileDiff>>,
    pub scroll: At,
    pub marked: Marked,
    pub landed: bool,
}

#[derive(Debug)]
pub struct BlamePage {
    pub path: String,
    pub was: Option<String>,
    pub read: Option<Result<BlameRead, String>>,
    pub sel: usize,
    pub wanted: u32,
    pub centre: bool,
    pub author_width: usize,
    pub diff: Option<LineDiff>,
    pub ask: u64,
    pub blocks: Blocks,
    pub ages: Vec<u8>,
    pub text: Option<Reading>,
    pub built: usize,
}

impl BlamePage {
    fn new(file: HistoryFile, wanted: u32, ask: u64) -> Self {
        BlamePage {
            path: file.path,
            was: file.was,
            read: None,
            sel: 0,
            wanted: wanted.max(1),
            centre: true,
            author_width: 0,
            diff: None,
            ask,
            blocks: Blocks::default(),
            ages: Vec::new(),
            text: None,
            built: 0,
        }
    }

    pub fn blamed(&self) -> Option<&Blamed> {
        match &self.read {
            Some(Ok(BlameRead::Lines(blamed))) => Some(blamed),
            _ => None,
        }
    }

    pub fn line_count(&self) -> usize {
        self.blamed().map_or(0, |b| b.lines.len())
    }

    pub fn selected_line(&self) -> Option<&BlameLine> {
        self.blamed()?.lines.get(self.sel)
    }

    pub fn selected_commit(&self) -> Option<&BlameCommit> {
        let blamed = self.blamed()?;
        blamed.commit_of(blamed.lines.get(self.sel)?)
    }

    pub fn on_a_committed_line(&self) -> bool {
        self.selected_commit().is_some()
    }

    pub fn selected_number(&self) -> u32 {
        self.selected_line().map_or(self.wanted, |l| l.number)
    }

    pub fn age_of(&self, commit: usize) -> u8 {
        self.ages.get(commit).copied().unwrap_or(0)
    }

    pub fn move_by(&mut self, delta: i64) {
        let count = self.line_count();
        if count == 0 {
            return;
        }
        self.sel = (self.sel as i64)
            .saturating_add(delta)
            .clamp(0, count as i64 - 1) as usize;
    }

    pub fn sideways(&mut self, step: fn(&mut Reading)) {
        if let Some(text) = self.text.as_mut() {
            step(text);
        }
    }

    pub fn columns(&self) -> usize {
        self.text.as_ref().map_or(0, |text| text.columns)
    }

    fn land_on_wanted_line(&mut self, colours: Vec<Vec<Span>>) {
        let Some(blamed) = self.blamed() else {
            return;
        };
        let last = blamed.lines.len().saturating_sub(1);
        let at = blamed.lines.iter().position(|l| l.number >= self.wanted);
        let author_width = blamed
            .commits
            .iter()
            .map(|c| util::width(&crate::ui::parts::shown(&c.author)))
            .max()
            .unwrap_or(0);
        let blocks = Blocks::of(blamed);
        let ages = age_steps(&blamed.commits);
        let lines: Vec<String> = blamed.lines.iter().map(|l| l.text.clone()).collect();
        self.sel = at.unwrap_or(last);
        self.author_width = author_width;
        self.blocks = blocks;
        self.ages = ages;
        self.text = Some(Reading::new(&self.path, lines, colours, 0));
    }
}

fn not_a_file_to_blame(why: NoFile) -> String {
    match why {
        NoFile::NotARepository => "not a git repository · nothing to blame",
        NoFile::NothingSelected => "no file is selected",
        NoFile::Folder => "A blames a file · this is a folder",
        NoFile::OutsideTheRepository => "this file is not in the repository · nothing to blame",
    }
    .to_string()
}

fn colours_of_the_text(path: &str, read: &Result<BlameRead, String>) -> Vec<Vec<Span>> {
    let Ok(BlameRead::Lines(blamed)) = read else {
        return Vec::new();
    };
    let lines: Vec<String> = blamed.lines.iter().map(|l| l.text.clone()).collect();
    colours_of(path, &lines)
}

impl App {
    pub fn file_for_blame(&self) -> Result<HistoryFile, String> {
        self.selected_repo_file().map_err(not_a_file_to_blame)
    }

    pub fn open_blame(&mut self) {
        let file = match self.file_for_blame() {
            Ok(file) => file,
            Err(why) => {
                self.message = Some(why);
                return;
            }
        };
        let wanted = self.location().and_then(|l| l.line).unwrap_or(1);
        self.blame_asks += 1;
        self.blame = Some(BlamePage::new(file, wanted, self.blame_asks));
        self.request_blame();
        self.drain_if_sync();
    }

    pub fn leave_blame(&mut self) {
        let Some(page) = self.blame.as_mut() else {
            return;
        };
        if page.diff.take().is_none() {
            self.blame = None;
        }
    }

    pub fn blame_to_history(&mut self) {
        let Some(page) = self.blame.take() else {
            return;
        };
        if self.file_history.is_none() {
            self.show_file_history(HistoryFile {
                path: page.path,
                was: page.was,
            });
        }
    }

    pub fn blame_location(&self) -> Option<Location> {
        let page = self.blame.as_ref()?;
        Some(Location {
            path: page.path.clone(),
            line: Some(page.selected_number()),
            dir: false,
        })
    }

    fn request_blame(&mut self) {
        let (Some(repo), Some(page)) = (self.repo.clone(), self.blame.as_ref()) else {
            return;
        };
        let (ask, path, was) = (page.ask, page.path.clone(), page.was.clone());
        let scratch = self.store.shadow(&repo).dir;
        self.spawn(move |tx| {
            let read = blame::blame(&repo, &scratch, &path, was.as_deref()).map_err(|e| e.0);
            let colours = colours_of_the_text(&path, &read);
            let _ = tx.send(Msg::Blame { ask, read, colours });
        });
    }

    pub(crate) fn blame_read(
        &mut self,
        ask: u64,
        read: Result<BlameRead, String>,
        colours: Vec<Vec<Span>>,
    ) {
        let Some(page) = self.blame.as_mut().filter(|p| p.ask == ask) else {
            return;
        };
        page.read = Some(read);
        page.land_on_wanted_line(colours);
    }

    pub fn toggle_blame_wrap(&mut self) {
        self.blame_wraps = !self.blame_wraps;
        if let Some(text) = self.blame.as_mut().and_then(|page| page.text.as_mut()) {
            text.wrap_changed();
        }
        self.message = Some(match self.blame_wraps {
            true => "wrapping long lines in blame".to_string(),
            false => "not wrapping long lines in blame".to_string(),
        });
    }

    pub fn blame_commit(&self) -> Result<&BlameCommit, String> {
        let page = self.blame.as_ref().ok_or("no file is blamed")?;
        match (page.selected_line(), page.selected_commit()) {
            (_, Some(commit)) => Ok(commit),
            (Some(_), None) => Err(NOT_COMMITTED.to_string()),
            (None, None) => Err("no line is selected".to_string()),
        }
    }

    pub fn blame_commit_link(&self) -> Result<String, String> {
        let sha = self.blame_commit()?.sha.clone();
        self.commit_link_for(&sha)
    }

    pub fn open_blame_diff(&mut self) {
        let commit = match self.blame_commit() {
            Ok(commit) => commit,
            Err(why) => {
                self.message = Some(why);
                return;
            }
        };
        let (sha, paths) = (commit.sha.clone(), commit.paths());
        let path = commit.filename.clone();
        let (Some(repo), Some(page)) = (self.repo.clone(), self.blame.as_mut()) else {
            return;
        };
        let line = page.selected_line().map_or(1, |l| l.original);
        page.diff = Some(LineDiff {
            sha: sha.clone(),
            files: None,
            scroll: At::START,
            marked: Marked { path, line },
            landed: false,
        });
        let ask = page.ask;
        self.spawn(move |tx| {
            let read = git::show_commit_paths(&repo.root, &sha, &paths).map_err(|e| e.0);
            let _ = tx.send(Msg::BlameDiff { ask, sha, read });
        });
        self.drain_if_sync();
    }

    pub(crate) fn blame_diff_read(
        &mut self,
        ask: u64,
        sha: String,
        read: Result<Vec<FileDiff>, String>,
    ) {
        let Some(page) = self.blame.as_mut().filter(|p| p.ask == ask) else {
            return;
        };
        let Some(diff) = page.diff.as_mut().filter(|d| d.sha == sha) else {
            return;
        };
        match read {
            Ok(files) => {
                diff.files = Some(files);
                diff.landed = false;
            }
            Err(e) => {
                page.diff = None;
                self.message = Some(util::kept_apart(&format!(
                    "could not read that commit\n{e}"
                )));
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn line(number: u32, commit: Option<usize>) -> BlameLine {
        BlameLine {
            number,
            original: number,
            commit,
            text: String::new(),
        }
    }

    fn commit_at(time: i64) -> BlameCommit {
        BlameCommit {
            sha: "a".repeat(40),
            time,
            ..Default::default()
        }
    }

    #[test]
    fn lines_of_one_commit_in_a_row_make_one_block() {
        let blamed = Blamed {
            commits: vec![commit_at(1), commit_at(2)],
            lines: vec![
                line(1, Some(0)),
                line(2, Some(0)),
                line(3, None),
                line(4, None),
                line(5, Some(1)),
                line(6, Some(0)),
            ],
        };
        let blocks = Blocks::of(&blamed);
        let starts: Vec<(usize, Option<usize>)> = blocks
            .as_slice()
            .iter()
            .map(|b| (b.start, b.commit))
            .collect();
        assert_eq!(
            starts,
            [(0, Some(0)), (2, None), (4, Some(1)), (5, Some(0))]
        );
        let starting: Vec<bool> = (0..7).map(|at| blocks.starts_at(at)).collect();
        assert_eq!(starting, [true, false, true, false, true, true, false]);
        assert_eq!(blocks.holding(3).map(|b| b.start), Some(2));
        assert_eq!(blocks.holding(99).map(|b| b.start), Some(5));
        assert_eq!(Blocks::of(&Blamed::default()).holding(0), None);
    }

    #[test]
    fn the_age_of_a_commit_is_a_step_between_the_oldest_and_the_newest() {
        let commits: Vec<BlameCommit> = [100, 0, 50, 99, 1].map(commit_at).to_vec();
        assert_eq!(age_steps(&commits), [4, 0, 2, 4, 0]);
        assert_eq!(age_steps(&[commit_at(7)]), [AGE_STEPS - 1]);
        assert_eq!(age_steps(&[]), Vec::<u8>::new());
        let far = [commit_at(i64::MIN), commit_at(i64::MAX), commit_at(0)];
        assert_eq!(age_steps(&far), [0, 4, 2]);
    }
}

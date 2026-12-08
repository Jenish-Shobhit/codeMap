use crate::again::Page;
use crate::app::{
    App, Detail, Focus, HistoryState, Input, InputKind, Location, Msg, View, HISTORY_LIMIT,
};
use crate::git::{self, branch, graph, Commit, FileCommit, FileDiff};
use crate::open;
use crate::scroll::At;
use crate::ui::commit_page::message_lines;
use crate::ui::diff::{Heights, Rows};
use crate::util;

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Find {
    pub matches: Vec<usize>,
    pub before: usize,
}

pub fn matches_words(commit: &Commit, query: &str) -> bool {
    let words: Vec<String> = query.split_whitespace().map(str::to_lowercase).collect();
    if words.is_empty() {
        return true;
    }
    let message = format!("{}\n{}", commit.subject, commit.body).to_lowercase();
    let author = commit.author.to_lowercase();
    let sha = commit.sha.to_ascii_lowercase();
    words.iter().all(|word| {
        sha.starts_with(word.as_str())
            || message.contains(word.as_str())
            || author.contains(word.as_str())
    })
}

pub fn hunk_starts(file: &FileDiff) -> Vec<usize> {
    let mut row = rows_before_hunks(file);
    file.hunks
        .iter()
        .map(|hunk| {
            let start = row;
            row += 1 + hunk.lines.len();
            start
        })
        .collect()
}

pub fn diff_row_count(file: &FileDiff) -> usize {
    rows_before_hunks(file) + file.hunks.iter().map(|h| 1 + h.lines.len()).sum::<usize>()
}

fn rows_before_hunks(file: &FileDiff) -> usize {
    usize::from(file.old_path.is_some()) + usize::from(file.binary)
}

#[derive(Debug)]
pub struct FileHistory {
    pub path: String,
    pub renamed_in_the_tree: Option<String>,
    pub back: View,
    pub log: HistoryState,
    pub paths: Vec<Vec<String>>,
    pub copied: Vec<bool>,
    pub loaded: bool,
    pub ask: u64,
}

impl FileHistory {
    fn new(file: HistoryFile, back: View, ask: u64) -> Self {
        FileHistory {
            path: file.path,
            renamed_in_the_tree: file.was,
            back,
            log: HistoryState::default(),
            paths: Vec::new(),
            copied: Vec::new(),
            loaded: false,
            ask,
        }
    }

    pub fn renamed_from(&self, commit: usize) -> Option<&str> {
        graph::renamed_from(self.paths.get(commit)?)
    }

    pub fn copied_from(&self, commit: usize) -> bool {
        self.copied.get(commit).copied().unwrap_or(false)
    }

    fn paths_at(&self, sha: &str) -> Vec<String> {
        self.log
            .commits
            .iter()
            .position(|c| c.sha == sha)
            .and_then(|i| self.paths.get(i).cloned())
            .unwrap_or_else(|| vec![self.path.clone()])
    }
}

pub struct HistoryFile {
    pub path: String,
    pub was: Option<String>,
}

impl HistoryFile {
    fn named(path: String) -> Self {
        HistoryFile { path, was: None }
    }

    fn of(file: &FileDiff) -> Self {
        HistoryFile {
            path: file.path.clone(),
            was: file.old_path.clone(),
        }
    }
}

pub enum NoFile {
    NotARepository,
    NothingSelected,
    Folder,
    OutsideTheRepository,
}

fn not_a_file(dir: bool) -> Result<(), NoFile> {
    if dir {
        Err(NoFile::Folder)
    } else {
        Ok(())
    }
}

fn read_file_log(
    looking: &git::Looking,
    path: &str,
    was: Option<&str>,
) -> Result<Vec<FileCommit>, String> {
    let log = graph::file_log(looking, path, HISTORY_LIMIT).map_err(|e| e.0)?;
    match was {
        Some(old) if log.is_empty() => {
            graph::file_log(looking, old, HISTORY_LIMIT).map_err(|e| e.0)
        }
        _ => Ok(log),
    }
}

impl App {
    pub fn page(&self) -> View {
        if self.blame.is_some() {
            View::Blame
        } else if self.file_history.is_some() {
            View::History
        } else {
            self.view
        }
    }

    pub fn shown_history(&self) -> &HistoryState {
        match &self.file_history {
            Some(file) => &file.log,
            None => &self.history,
        }
    }

    pub fn shown_history_mut(&mut self) -> &mut HistoryState {
        match &mut self.file_history {
            Some(file) => &mut file.log,
            None => &mut self.history,
        }
    }

    pub fn shown_history_loaded(&self) -> bool {
        match &self.file_history {
            Some(file) => file.loaded,
            None => self.history_loaded,
        }
    }

    pub fn selected_commit(&self) -> Option<&Commit> {
        let shown = self.shown_history();
        shown.commits.get(shown.sel)
    }

    pub fn selected_repo_file(&self) -> Result<HistoryFile, NoFile> {
        let repo = self.repo.as_ref().ok_or(NoFile::NotARepository)?;
        if let Some(page) = &self.blame {
            return Ok(HistoryFile {
                path: page.path.clone(),
                was: page.was.clone(),
            });
        }
        if let Some(file) = &self.file_history {
            return Ok(HistoryFile {
                path: file.path.clone(),
                was: file.renamed_in_the_tree.clone(),
            });
        }
        let nothing = || NoFile::NothingSelected;
        match self.view {
            View::Files => {
                let row = self.selected_file_row().ok_or_else(nothing)?;
                not_a_file(row.dir)?;
                let was = self.file_diff(&row.path).and_then(|d| d.old_path.clone());
                Ok(HistoryFile {
                    path: row.path,
                    was,
                })
            }
            View::Status => self
                .status
                .selected()
                .map(HistoryFile::of)
                .ok_or_else(nothing),
            View::Changes => self
                .diffs
                .get(self.changes.file)
                .map(HistoryFile::of)
                .ok_or_else(nothing),
            View::Custom => {
                let item = self.custom.selected().ok_or_else(nothing)?;
                not_a_file(item.dir)?;
                let inside = item
                    .path
                    .strip_prefix(&repo.root)
                    .map_err(|_| NoFile::OutsideTheRepository)?;
                Ok(HistoryFile::named(inside.to_string_lossy().into_owned()))
            }
            View::History if self.commit_is_open() => self
                .open_commit_file()
                .map(|f| HistoryFile::named(f.path.clone()))
                .ok_or_else(nothing),
            View::History | View::Branches | View::Worktrees | View::Blame => Err(nothing()),
        }
    }

    pub fn file_for_history(&self) -> Result<HistoryFile, String> {
        self.selected_repo_file().map_err(|why| {
            match why {
                NoFile::NotARepository => "not a git repository · no history to show",
                NoFile::NothingSelected => "no file is selected",
                NoFile::Folder => "L shows the history of a file · this is a folder",
                NoFile::OutsideTheRepository => {
                    "this file is not in the repository · no history to show"
                }
            }
            .to_string()
        })
    }

    pub fn open_file_history(&mut self) {
        match self.file_for_history() {
            Ok(file) => self.show_file_history(file),
            Err(why) => self.message = Some(why),
        }
    }

    pub(crate) fn show_file_history(&mut self, file: HistoryFile) {
        self.file_history_asks += 1;
        let back = self.view;
        if View::GIT_TABS.contains(&back) {
            self.view = View::History;
        }
        self.file_history = Some(FileHistory::new(file, back, self.file_history_asks));
        self.request_file_history();
        self.drain_if_sync();
    }

    pub fn leave_file_history(&mut self) {
        if let Some(file) = self.file_history.take() {
            self.view = file.back;
        }
    }

    pub fn file_history_location(&self) -> Option<Location> {
        self.file_history.as_ref().map(|file| Location {
            path: file.path.clone(),
            line: None,
            dir: false,
        })
    }

    pub(crate) fn request_file_history(&mut self) {
        let (Some(repo), Some(file)) = (self.repo.clone(), self.file_history.as_ref()) else {
            return;
        };
        let (ask, path, was) = (
            file.ask,
            file.path.clone(),
            file.renamed_in_the_tree.clone(),
        );
        let looking = self.store.looking(&repo);
        self.spawn(move |tx| {
            let read = if repo.head.is_none() {
                Ok(Vec::new())
            } else {
                read_file_log(&looking, &path, was.as_deref())
            };
            let _ = tx.send(Msg::FileHistory { ask, read });
        });
    }

    pub(crate) fn file_history_read(&mut self, ask: u64, read: Result<Vec<FileCommit>, String>) {
        let Some(file) = self.file_history.as_mut().filter(|f| f.ask == ask) else {
            return;
        };
        file.loaded = true;
        let asked_again = file.log.again.answered();
        match read {
            Ok(touched) => {
                let shown = file.log.commits.get(file.log.sel).map(|c| c.sha.clone());
                file.copied = touched.iter().map(|t| t.copied).collect();
                let (commits, paths) = touched.into_iter().map(|t| (t.commit, t.paths)).unzip();
                file.log.commits_read(commits);
                file.paths = paths;
                file.log.total = file.log.commits.len();
                file.log.select_again(shown);
            }
            Err(e) => {
                file.log.unread(e);
                file.paths.clear();
                file.copied.clear();
                file.log.select_again(None);
            }
        }
        if asked_again && file.log.error.is_none() {
            self.message = Some(Page::FileHistory.read_again(file.log.commits.len()));
        }
    }

    pub(crate) fn request_file_commit_diff(&mut self, sha: String) {
        let (Some(looking), Some(file)) = (self.looking(), self.file_history.as_mut()) else {
            return;
        };
        file.log.loading_detail = true;
        let (ask, paths) = (file.ask, file.paths_at(&sha));
        self.spawn(move |tx| {
            let read = git::show_commit_paths(&looking, &sha, &paths).map_err(|e| e.0);
            let _ = tx.send(Msg::FileCommitDiff { ask, sha, read });
        });
    }

    pub(crate) fn file_commit_diff_read(
        &mut self,
        ask: u64,
        sha: String,
        read: Result<Vec<FileDiff>, String>,
    ) {
        if let Some(file) = self.file_history.as_mut().filter(|f| f.ask == ask) {
            file.log.detail_read(sha, read);
        }
    }

    pub fn commit_is_open(&self) -> bool {
        self.file_history.is_none() && self.history.show_diff
    }

    pub fn start_find(&mut self) {
        self.history.details = false;
        self.history.find = Some(Find {
            matches: (0..self.history.commits.len()).collect(),
            before: self.history.sel,
        });
        self.input = Some(Input {
            kind: InputKind::FindCommit,
            text: String::new(),
        });
    }

    pub fn update_find(&mut self, query: &str) {
        if let Some(&first) = self.narrow(query).first() {
            self.select_commit(first);
        }
    }

    fn narrow(&mut self, query: &str) -> &[usize] {
        let Some(find) = self.history.find.as_mut() else {
            return &[];
        };
        find.matches = self
            .history
            .commits
            .iter()
            .enumerate()
            .filter(|(_, c)| matches_words(c, query))
            .map(|(i, _)| i)
            .collect();
        &find.matches
    }

    pub fn find_move(&mut self, delta: i64) {
        let Some(find) = &self.history.find else {
            return;
        };
        let Some(last) = find.matches.len().checked_sub(1) else {
            return;
        };
        let at = find
            .matches
            .iter()
            .position(|&i| i == self.history.sel)
            .unwrap_or(0);
        let to = (at as i64).saturating_add(delta).clamp(0, last as i64) as usize;
        let picked = find.matches[to];
        self.select_commit(picked);
    }

    pub fn finish_find(&mut self, go: bool) {
        let Some(find) = self.history.find.take() else {
            return;
        };
        if !(go && find.matches.contains(&self.history.sel)) {
            self.select_commit(find.before);
        }
    }

    pub(crate) fn refresh_find(&mut self) {
        let Some(find) = self.history.find.as_mut() else {
            return;
        };
        find.before = find
            .before
            .min(self.history.commits.len().saturating_sub(1));
        let query = self
            .input
            .as_ref()
            .filter(|input| input.kind == InputKind::FindCommit)
            .map(|input| input.text.clone())
            .unwrap_or_default();
        let sel = self.history.sel;
        let matches = self.narrow(&query);
        if !matches.contains(&sel) {
            if let Some(&first) = matches.first() {
                self.select_commit(first);
            }
        }
    }

    pub fn toggle_reach(&mut self) {
        let history = &mut self.history;
        history.reach = history.reach.other();
        history.keep = history.commits.get(history.sel).map(|c| c.sha.clone());
        history.sel = 0;
        history.show_diff = false;
        history.find = None;
        self.history_loaded = false;
        self.request_history();
        self.drain_if_sync();
    }

    pub fn open_commit_detail(&self) -> Detail<'_> {
        let history = &self.history;
        match history.commits.get(history.sel) {
            Some(commit) => history.detail_of(&commit.sha),
            None => Detail::Reading,
        }
    }

    pub fn open_commit_files(&self) -> Option<&[FileDiff]> {
        match self.open_commit_detail() {
            Detail::Files(files) => Some(files),
            Detail::Reading | Detail::Unread(_) => None,
        }
    }

    pub fn open_commit_file(&self) -> Option<&FileDiff> {
        if self.message_chosen() {
            return None;
        }
        let files = self.open_commit_files()?;
        files.get(self.history.file.min(files.len().checked_sub(1)?))
    }

    pub fn open_commit_has_a_body(&self) -> bool {
        let history = &self.history;
        history
            .commits
            .get(history.sel)
            .is_some_and(Commit::has_body)
    }

    pub fn message_chosen(&self) -> bool {
        self.commit_is_open() && self.history.on_message && self.open_commit_has_a_body()
    }

    pub fn commit_file_move(&mut self, delta: i64) {
        let Some(files) = self.open_commit_files().map(<[FileDiff]>::len) else {
            return;
        };
        let above = usize::from(self.open_commit_has_a_body());
        let Some(last) = (files + above).checked_sub(1) else {
            return;
        };
        let at = match self.message_chosen() {
            true => 0,
            false => self.history.file.min(files.saturating_sub(1)) + above,
        };
        let to = (at as i64).saturating_add(delta).clamp(0, last as i64) as usize;
        if to != at {
            self.history.on_message = above > 0 && to == 0;
            self.history.file = to.saturating_sub(above);
            self.history.diff_scroll = At::START;
        }
    }

    pub fn commit_diff_scroll(&mut self, delta: i64) {
        let from = self.history.diff_scroll;
        let to = match self.message_chosen() {
            true => {
                let Some(commit) = self.selected_commit() else {
                    return;
                };
                let lines: Vec<&str> = commit.message_lines().collect();
                let to = message_lines(&lines, self.sideways.room).moved(from, delta);
                to
            }
            false => {
                let Some(file) = self.open_commit_file() else {
                    return;
                };
                let mut heights = Heights::new(&self.paint, &self.sideways);
                Rows::new(std::slice::from_ref(file), false).moved(from, delta, &mut heights)
            }
        };
        self.history.diff_scroll = to;
    }

    pub fn shown_diff_scroll(&mut self, by: i64) {
        let to = {
            let shown = self.shown_history();
            let sha = shown.commits.get(shown.sel).map(|c| c.sha.as_str());
            let Some((_, files)) = shown
                .detail
                .as_ref()
                .filter(|(of, _)| Some(of.as_str()) == sha)
            else {
                return;
            };
            let mut heights = Heights::new(&self.paint, &self.sideways);
            Rows::new(files, files.len() > 1).moved(shown.diff_scroll, by, &mut heights)
        };
        self.shown_history_mut().diff_scroll = to;
    }

    pub fn commit_hunk(&mut self, forward: bool) {
        let Some(starts) = self.open_commit_file().map(hunk_starts) else {
            return;
        };
        let at = self.history.diff_scroll;
        let to = if forward {
            starts.iter().find(|&&s| At::line(s) > at)
        } else {
            starts.iter().rev().find(|&&s| At::line(s) < at)
        };
        if let Some(&row) = to {
            self.history.diff_scroll = At::line(row);
        }
    }

    pub fn commit_focus_other(&mut self) {
        self.history.focus = match self.history.focus {
            Focus::Rail => Focus::Body,
            Focus::Body => Focus::Rail,
        };
    }

    pub fn commit_link(&self) -> Result<String, String> {
        let commit = self.selected_commit().ok_or("no commit is selected")?;
        self.commit_link_for(&commit.sha)
    }

    pub fn commit_link_for(&self, sha: &str) -> Result<String, String> {
        let looking = self
            .looking_or_why()
            .map_err(|_| "this repository has no origin remote · nothing to open")?;
        let origin = looking
            .run(&["remote", "get-url", "origin"])
            .map_err(|_| "this repository has no origin remote · nothing to open")?;
        let page = open::github_commit_url(&origin, sha)
            .ok_or("origin is not on GitHub · nothing to open")?;
        match branch::on_origin(&looking, sha) {
            Ok(true) => Ok(page),
            Ok(false) => Err("this commit is not on origin yet · nothing to open".into()),
            Err(e) => Err(util::kept_apart(&format!(
                "could not tell whether origin has this commit\n{}",
                e.0
            ))),
        }
    }
}

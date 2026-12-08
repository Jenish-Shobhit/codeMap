use std::collections::BTreeMap;

use crate::app::{App, Input, InputKind, Msg, View, NO_WORKING_FOLDER};
use crate::ask::Ask;
use crate::details::Details;
use crate::gh::{PullRequest, PullRequests};
use crate::git::branch::{self, short_name, short_sha, Branch, Branches, Deletion, Merged, Remote};
use crate::git::progress::{self, Doing};
use crate::git::refusal::{would_be_overwritten, Overwritten};
use crate::git::GitError;
use crate::open;
use crate::util;

pub const SHOWN_COMMITS: usize = 30;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Ahead {
    Reading,
    Known(branch::Unique),
    Failed(String),
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub enum Pulls {
    #[default]
    NotAsked,
    Reading,
    Known(PullRequests),
    Unknown(String),
}

#[derive(Debug, Default)]
pub struct BranchesState {
    pub local: Vec<Branch>,
    pub remotes: Vec<Remote>,
    pub default: Option<String>,
    pub loaded: bool,
    pub error: Option<String>,
    pub sel: usize,
    pub scroll: usize,
    pub ahead: BTreeMap<String, Ahead>,
    pub pulls: Pulls,
    pub reads: u64,
    pub details: bool,
    pub pane: Details,
}

impl BranchesState {
    fn at(&self, name: &str) -> Option<usize> {
        self.local.iter().position(|b| b.name == name)
    }

    pub fn load(&mut self, result: Result<Branches, String>, select: Option<&str>) {
        let kept = self.selected().map(|b| b.name.clone());
        let first_read = !self.loaded;
        match result {
            Ok(read) => {
                self.local = read.local;
                self.remotes = read.remotes;
                self.default = read.default;
                self.error = None;
            }
            Err(e) => {
                self.local.clear();
                self.remotes.clear();
                self.default = None;
                self.error = Some(e);
            }
        }
        self.loaded = true;
        self.reads += 1;
        self.ahead.clear();
        let current = || self.local.iter().position(|b| b.current);
        let wanted = select
            .and_then(|name| self.at(name))
            .or_else(|| kept.and_then(|name| self.at(&name)))
            .or_else(|| first_read.then(current).flatten());
        self.sel = wanted
            .unwrap_or(self.sel)
            .min(self.local.len().saturating_sub(1));
    }

    pub fn selected(&self) -> Option<&Branch> {
        self.local.get(self.sel)
    }

    pub fn move_by(&mut self, delta: i32) {
        let last = self.local.len().saturating_sub(1) as i64;
        let chosen = (self.sel as i64 + delta as i64).clamp(0, last) as usize;
        if chosen != self.sel {
            self.pane.back_to_the_top();
        }
        self.sel = chosen;
    }

    pub fn pull(&self, branch: &str) -> Option<&PullRequest> {
        match &self.pulls {
            Pulls::Known(pulls) => pulls.get(branch),
            _ => None,
        }
    }

    pub fn default_name(&self) -> Option<&str> {
        self.default.as_deref().map(short_name)
    }

    pub fn is_default(&self, branch: &Branch) -> bool {
        self.default.as_deref() == Some(format!("refs/heads/{}", branch.name).as_str())
    }
}

pub(crate) fn told(said: &str) -> String {
    let one_line = said.split_whitespace().collect::<Vec<_>>().join(" ");
    util::sanitize_line(&one_line)
}

const MOST_NAMED: usize = 6;

fn names(files: &[String]) -> String {
    let shown: Vec<String> = files
        .iter()
        .take(MOST_NAMED)
        .map(|f| util::shown_name(f))
        .collect();
    let left = files.len() - shown.len();
    match (shown.as_slice(), left) {
        ([one], 0) => one.clone(),
        ([rest @ .., last], 0) => format!("{} and {last}", rest.join(", ")),
        (all, _) => format!(
            "{} and {}",
            all.join(", "),
            util::plural(left, "more file", "more files")
        ),
    }
}

fn overwritten_words(block: &Overwritten, by: &str) -> String {
    let one = block.files.len() == 1;
    let named = names(&block.files);
    match (block.untracked, one) {
        (false, true) => {
            format!("{named} has changes that {by} would overwrite. Commit or discard them first.")
        }
        (false, false) => {
            format!("{named} have changes that {by} would overwrite. Commit or discard them first.")
        }
        (true, true) => format!(
            "the untracked file {named} would be overwritten by {by}. Move or remove it first."
        ),
        (true, false) => format!(
            "the untracked files {named} would be overwritten by {by}. Move or remove them first."
        ),
    }
}

fn stops_a_switch(doing: &Doing) -> bool {
    !matches!(doing, Doing::Bisecting)
}

fn stops_a_merge(doing: &Doing) -> bool {
    matches!(doing, Doing::Merging { .. } | Doing::CherryPicking { .. })
}

fn under_way_refusal(doing: &Doing) -> String {
    match doing {
        Doing::Applying { .. } => {
            "patches are being applied: finish or stop them in a terminal".to_string()
        }
        _ if doing.finished_by_a_commit() => format!(
            "a {} is in progress: finish it in Status, or stop it in a terminal",
            doing.noun()
        ),
        _ => format!(
            "a {} is in progress: finish it or stop it in a terminal",
            doing.noun()
        ),
    }
}

fn in_conflict_refusal(files: usize) -> String {
    match files {
        1 => "1 file is in conflict: resolve it in Status first".to_string(),
        many => format!("{many} files are in conflict: resolve them in Status first"),
    }
}

fn being_rebased(name: &str) -> String {
    let name = util::shown_name(name);
    format!("{name} is being rebased: finish or stop the rebase in a terminal first")
}

pub(crate) fn refused(said: &str, verb: &str, by: &str) -> String {
    let blocks = would_be_overwritten(said);
    if blocks.is_empty() {
        return said.to_string();
    }
    let sentences: Vec<String> = blocks.iter().map(|b| overwritten_words(b, by)).collect();
    format!("cannot {verb}: {}", sentences.join(" "))
}

fn name_on_origin(branch: &Branch) -> &str {
    branch
        .upstream
        .as_ref()
        .and_then(|upstream| upstream.name.strip_prefix("origin/"))
        .unwrap_or(&branch.name)
}

impl App {
    pub fn request_branches(&mut self) {
        if !View::GIT_TABS.contains(&self.view) {
            return;
        }
        let Some(repo) = self.repo.clone() else {
            self.branches.loaded = true;
            return;
        };
        let asked_after = self.branches.reads;
        let looking = self.store.looking(&repo);
        self.spawn(move |tx| {
            let read = branch::list(&looking).map_err(|e| e.0);
            let _ = tx.send(Msg::Branches { asked_after, read });
        });
    }

    pub fn reload_branches(&mut self, select: Option<&str>) {
        let Some(looking) = self.looking() else {
            return;
        };
        let read = branch::list(&looking).map_err(|e| e.0);
        self.branches.load(read, select);
        self.request_ahead();
    }

    pub fn branches_shown(&mut self) {
        if self.view != View::Branches {
            return;
        }
        self.request_pulls();
        self.request_ahead();
    }

    fn request_pulls(&mut self) {
        if self.branches.pulls != Pulls::NotAsked {
            return;
        }
        let Some(repo) = self.repo.clone() else {
            return;
        };
        self.branches.pulls = Pulls::Reading;
        let gh = self.gh.clone();
        let looking = self.store.looking(&repo);
        self.spawn(move |tx| {
            let read = gh.pull_requests(&looking).map_err(|e| e.why());
            let _ = tx.send(Msg::Pulls(read));
        });
    }

    pub fn request_ahead(&mut self) {
        if self.view != View::Branches {
            return;
        }
        let (Some(repo), Some(selected), Some(base)) = (
            self.repo.clone(),
            self.branches.selected(),
            self.branches.default.clone(),
        ) else {
            return;
        };
        let name = selected.name.clone();
        if self.branches.is_default(selected) || self.branches.ahead.contains_key(&name) {
            return;
        }
        self.branches.ahead.insert(name.clone(), Ahead::Reading);
        let read = self.branches.reads;
        let looking = self.store.looking(&repo);
        self.spawn(move |tx| {
            let found = branch::unique_commits(&looking, &name, &base, SHOWN_COMMITS);
            let _ = tx.send(Msg::Ahead {
                read,
                branch: name,
                found: found.map_err(|e| e.0),
            });
        });
    }

    pub fn ahead_read(&mut self, read: u64, branch: String, found: Result<branch::Unique, String>) {
        if read != self.branches.reads {
            return;
        }
        let ahead = match found {
            Ok(unique) => Ahead::Known(unique),
            Err(e) => Ahead::Failed(e),
        };
        self.branches.ahead.insert(branch, ahead);
    }

    pub fn branches_move(&mut self, delta: i32) {
        self.branches.move_by(delta);
        self.request_ahead();
        self.drain_if_sync();
    }

    pub fn head_label(&self) -> String {
        match self.repo.as_ref() {
            Some(repo) => match (&repo.branch, &repo.head) {
                (Some(branch), _) => branch.clone(),
                (None, Some(head)) => format!("the detached HEAD at {}", short_sha(head)),
                (None, None) => "HEAD".into(),
            },
            None => "HEAD".into(),
        }
    }

    fn agent_is_working(&self) -> bool {
        self.agent.as_ref().is_some_and(|agent| agent.is_working())
    }

    fn after_branch_write(&mut self, select: Option<&str>, result: Result<String, GitError>) {
        self.reload_git();
        self.reload_branches(select.filter(|_| result.is_ok()));
        self.drain_if_sync();
        if result.is_err() && self.lost.is_some() {
            return;
        }
        let (Ok(said) | Err(GitError(said))) = result;
        self.message = Some(util::kept_apart(&said));
    }

    fn under_way_here(&self) -> Option<Doing> {
        let repo = self.repo.as_ref()?;
        progress::parse(&progress::read(&repo.git_dir))
    }

    fn switch_refusal(&self) -> Option<String> {
        self.under_way_here()
            .filter(stops_a_switch)
            .map(|doing| under_way_refusal(&doing))
    }

    fn merge_refusal(&self) -> Option<String> {
        let doing = self.under_way_here();
        if let Some(stopping) = doing.as_ref().filter(|doing| stops_a_merge(doing)) {
            return Some(under_way_refusal(stopping));
        }
        match self
            .looking()
            .map_or(0, |looking| branch::conflicted(&looking))
        {
            0 => None,
            files => Some(
                doing
                    .as_ref()
                    .map_or_else(|| in_conflict_refusal(files), under_way_refusal),
            ),
        }
    }

    fn exact_name_stops_at(&self, name: &str) -> Option<String> {
        self.stops_here(|looking| branch::exact_name_stops_at(looking, name))
    }

    fn stopped_by(&mut self, why: Option<String>) -> bool {
        let refused = why.is_some();
        if refused {
            self.message = why;
        }
        refused
    }

    fn needs_a_working_folder(&mut self, refused: &str) -> bool {
        let bare = self.is_bare();
        if bare {
            self.message = Some(format!("{NO_WORKING_FOLDER}: {refused}"));
        }
        bare
    }

    pub fn switch_selected(&mut self) {
        if self.branches.selected().is_some() && self.needs_a_working_folder("nothing switched") {
            return;
        }
        let Some(selected) = self.branches.selected() else {
            return;
        };
        let name = selected.name.clone();
        if selected.current {
            self.message = Some(format!("already on {}", util::shown_name(&name)));
            return;
        }
        if self.stopped_by(self.switch_refusal()) {
            return;
        }
        if self.stopped_by(self.exact_name_stops_at(&name)) {
            return;
        }
        if self.agent_is_working() {
            self.confirm = Some(Ask::Switch { branch: name });
        } else {
            self.switch_to(&name);
        }
    }

    pub(crate) fn switch_to(&mut self, name: &str) {
        let shown = util::shown_name(name);
        let result = self
            .looking_or_why()
            .and_then(|looking| branch::switch(&looking, name))
            .map(|()| format!("switched to {shown}"))
            .map_err(|e| GitError(refused(&e.0, "switch", &shown)));
        self.after_branch_write(Some(name), result);
    }

    pub fn start_new_branch(&mut self) {
        if self.repo.is_none() || !self.branches.loaded {
            return;
        }
        if self.needs_a_working_folder("nothing created") {
            return;
        }
        if self.stopped_by(self.switch_refusal()) {
            return;
        }
        self.input = Some(Input {
            kind: InputKind::BranchName,
            text: String::new(),
        });
    }

    pub fn create_branch(&mut self, typed: &str) {
        let name = typed.trim();
        if name.is_empty() {
            self.message = Some("a branch needs a name · nothing created".into());
            return;
        }
        let from = util::shown_name(&self.head_label());
        let shown = util::shown_name(name);
        let result = self
            .looking_or_why()
            .and_then(|looking| branch::create(&looking, name))
            .map(|()| format!("created {shown} from {from} and switched to it"));
        self.after_branch_write(Some(name), result);
    }

    pub fn ask_merge(&mut self) {
        if self.branches.selected().is_some() && self.needs_a_working_folder("nothing merged") {
            return;
        }
        let Some(selected) = self.branches.selected() else {
            return;
        };
        let name = selected.name.clone();
        if selected.current {
            self.message = Some(format!(
                "{} is the current branch · a branch does not merge into itself",
                util::shown_name(&name)
            ));
            return;
        }
        if self.stopped_by(self.merge_refusal()) {
            return;
        }
        if self.stopped_by(self.exact_name_stops_at(&name)) {
            return;
        }
        self.confirm = Some(Ask::Merge {
            branch: name,
            into: self.head_label(),
            agent_working: self.agent_is_working(),
        });
    }

    pub(crate) fn merge(&mut self, name: &str) {
        let into = util::shown_name(&self.head_label());
        let shown = util::shown_name(name);
        let merged = self
            .looking_or_why()
            .and_then(|looking| branch::merge(&looking, name));
        let result = merged.map(|merged| match merged {
            Merged::AlreadyUpToDate => format!("{into} already has everything on {shown}"),
            Merged::FastForward => format!("fast-forwarded {into} to {shown}"),
            Merged::Commit => format!("merged {shown} into {into}"),
            Merged::Conflicts(files) => format!(
                "the merge of {shown} stopped on conflicts in {} · the Status tab (1) lists them",
                util::plural(files, "file", "files")
            ),
            Merged::Unfinished(why) => format!(
                "the merge of {shown} is not committed · the Status tab (1) shows it\n{why}"
            ),
        });
        let by = format!("the merge of {shown}");
        let result = result.map_err(|e| GitError(refused(&e.0, "merge", &by)));
        self.after_branch_write(Some(name), result);
    }

    pub fn ask_delete(&mut self) {
        let Some(selected) = self.branches.selected() else {
            return;
        };
        let name = selected.name.clone();
        let doing = self.under_way_here();
        if doing.as_ref().and_then(Doing::rebased_branch) == Some(name.as_str()) {
            self.message = Some(being_rebased(&name));
            return;
        }
        let home = self.settings.home.as_deref();
        let asked = self
            .looking_or_why()
            .and_then(|looking| branch::deletion(&looking, &name, home));
        match asked {
            Ok(deletion) => self.confirm = Some(Ask::Delete(deletion)),
            Err(e) => self.message = Some(util::kept_apart(&e.0)),
        }
    }

    pub(crate) fn delete(&mut self, asked: &Deletion) {
        let done = format!(
            "deleted {} (was {})",
            util::shown_name(&asked.branch),
            short_sha(&asked.tip)
        );
        let home = self.settings.home.as_deref();
        let result = self
            .looking_or_why()
            .and_then(|looking| branch::delete(&looking, asked, home))
            .map(|()| done);
        self.after_branch_write(None, result);
    }

    pub fn branch_link(&self) -> Result<String, String> {
        let selected = self.branches.selected().ok_or("no branch is selected")?;
        let pull_request = self.branches.pull(&selected.name).and_then(|p| p.link());
        if let Some(page) = pull_request {
            return Ok(page.to_string());
        }
        let origin = self
            .looking_or_why()
            .and_then(|looking| looking.run(&["remote", "get-url", "origin"]))
            .map_err(|_| "this repository has no origin remote · nothing to open")?;
        open::github_branch_url(&origin, name_on_origin(selected))
            .ok_or_else(|| "origin is not on GitHub · nothing to open".to_string())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const LOCAL: &str =
        "error: Your local changes to the following files would be overwritten by checkout:\n";
    const AFTER: &str =
        "Please commit your changes or stash them before you switch branches.\nAborting\n";

    fn listing(files: &[&str]) -> String {
        files.iter().map(|f| format!("\t{f}\n")).collect()
    }

    #[test]
    fn a_refused_switch_names_the_files_in_plain_words() {
        let said = format!("{LOCAL}{}{AFTER}", listing(&["f.txt"]));
        assert_eq!(
            refused(&said, "switch", "feature"),
            "cannot switch: f.txt has changes that feature would overwrite. Commit or discard them first."
        );
        let said = format!("{LOCAL}{}{AFTER}", listing(&["a", "b", "c"]));
        assert_eq!(
            refused(&said, "switch", "feature"),
            "cannot switch: a, b and c have changes that feature would overwrite. Commit or discard them first."
        );
        let many: Vec<String> = (1..=9).map(|n| format!("f{n}")).collect();
        let many: Vec<&str> = many.iter().map(String::as_str).collect();
        let said = format!("{LOCAL}{}{AFTER}", listing(&many));
        assert!(refused(&said, "switch", "x")
            .starts_with("cannot switch: f1, f2, f3, f4, f5, f6 and 3 more files have changes"));
    }

    #[test]
    fn a_refused_merge_tells_untracked_files_from_changed_ones() {
        let said = "error: The following untracked working tree files would be overwritten by merge:\n\tnew.txt\nPlease move or remove them before you merge.\nAborting\n";
        assert_eq!(
            refused(said, "merge", "the merge of feature"),
            "cannot merge: the untracked file new.txt would be overwritten by the merge of feature. Move or remove it first."
        );
        let said = format!("{LOCAL}\tline\nbreak.txt\n{AFTER}");
        assert_eq!(
            refused(&said, "switch", "x"),
            "cannot switch: line has changes that x would overwrite. Commit or discard them first."
        );
        let odd = "error: Your local changes to the following files would be overwritten by checkout:\n\tlink\u{202e}txt\n";
        assert!(refused(odd, "switch", "x").contains("link·txt"));
    }

    #[test]
    fn a_refusal_in_other_words_is_git_s_own_lines() {
        let said = "fatal: invalid reference: nope\nhint: try again\n";
        assert_eq!(refused(said, "switch", "nope"), said);
    }

    fn named(name: &str, current: bool) -> Branch {
        Branch {
            name: name.into(),
            tip: format!("{name}-tip"),
            current,
            elsewhere: None,
            upstream: None,
            time: 0,
            author: String::new(),
        }
    }

    fn read(names: &[&str], current: &str) -> Result<Branches, String> {
        Ok(Branches {
            local: names.iter().map(|n| named(n, *n == current)).collect(),
            remotes: Vec::new(),
            default: Some("refs/heads/main".into()),
        })
    }

    fn on(state: &BranchesState) -> &str {
        state.selected().map(|b| b.name.as_str()).unwrap_or("")
    }

    #[test]
    fn the_list_opens_on_the_current_branch() {
        let mut state = BranchesState::default();
        state.load(read(&["docs", "feat/x", "main"], "main"), None);
        assert_eq!((on(&state), state.sel), ("main", 2));
        let mut detached = BranchesState::default();
        detached.load(read(&["docs", "main"], ""), None);
        assert_eq!(on(&detached), "docs");
    }

    #[test]
    fn a_later_read_keeps_the_selected_branch_or_takes_the_one_asked_for() {
        let mut state = BranchesState::default();
        state.load(read(&["docs", "feat/x", "main"], "main"), None);
        state.move_by(-1);
        state.load(read(&["a-new-one", "docs", "feat/x", "main"], "main"), None);
        assert_eq!(on(&state), "feat/x", "by name, not by row");
        state.load(
            read(&["docs", "feat/x", "feat/y", "main"], "feat/y"),
            Some("feat/y"),
        );
        assert_eq!(on(&state), "feat/y");
        state.load(read(&["docs", "feat/x", "main"], "main"), None);
        assert_eq!(on(&state), "main", "the row a deleted branch was on");
        state.move_by(1);
        state.load(read(&["docs"], "docs"), None);
        assert_eq!(on(&state), "docs");
        state.load(read(&[], ""), None);
        assert_eq!((state.sel, state.selected()), (0, None));
    }

    #[test]
    fn the_selection_stops_at_both_ends() {
        let mut state = BranchesState::default();
        state.move_by(3);
        assert_eq!(state.sel, 0);
        state.load(read(&["docs", "feat/x", "main"], "docs"), None);
        state.move_by(i32::MAX / 2);
        assert_eq!(on(&state), "main");
        state.move_by(-(i32::MAX / 2));
        assert_eq!(on(&state), "docs");
    }

    #[test]
    fn a_read_that_fails_keeps_the_error_and_no_branches() {
        let mut state = BranchesState::default();
        state.load(read(&["docs", "main"], "main"), None);
        state.ahead.insert("docs".into(), Ahead::Reading);
        let before = state.reads;
        state.load(Err("unknown field name: worktreepath".into()), None);
        assert!(state.loaded && state.local.is_empty() && state.ahead.is_empty());
        assert_eq!(
            state.error.as_deref(),
            Some("unknown field name: worktreepath")
        );
        assert_eq!(state.reads, before + 1);
    }

    #[test]
    fn the_default_branch_is_named_without_its_namespace() {
        let mut state = BranchesState::default();
        state.load(read(&["docs", "main"], "main"), None);
        assert_eq!(state.default_name(), Some("main"));
        assert!(state.is_default(&named("main", true)));
        assert!(!state.is_default(&named("docs", false)));
        state.default = Some("refs/remotes/origin/trunk".into());
        assert_eq!(state.default_name(), Some("origin/trunk"));
        assert!(!state.is_default(&named("trunk", false)));
    }

    #[test]
    fn the_page_on_github_is_named_by_the_upstream_branch() {
        let mut pushed = named("local-name", false);
        assert_eq!(name_on_origin(&pushed), "local-name");
        pushed.upstream = Some(branch::Upstream {
            name: "origin/feat/x".into(),
            ahead: 0,
            behind: 0,
            gone: false,
        });
        assert_eq!(name_on_origin(&pushed), "feat/x");
        pushed.upstream.as_mut().unwrap().name = "fork/feat/y".into();
        assert_eq!(name_on_origin(&pushed), "local-name");
    }

    #[test]
    fn what_git_said_fits_one_line_without_control_characters() {
        assert_eq!(
            told("error: Your local changes\n\tf.txt\u{1b}[0m\nAborting\n"),
            "error: Your local changes f.txt·[0m Aborting"
        );
    }

    #[test]
    fn what_is_under_way_stops_only_what_git_stops_and_says_where_to_finish_it() {
        let merging = Doing::Merging {
            with: vec!["other".into()],
        };
        let rebasing = Doing::Rebasing {
            branch: Some("topic".into()),
            onto: None,
            step: None,
        };
        let applying = Doing::Applying { step: None };
        let picking = Doing::CherryPicking { commit: None };
        let reverting = Doing::Reverting { commit: None };
        let every = [&merging, &rebasing, &applying, &picking, &reverting];
        assert!(every.iter().all(|doing| stops_a_switch(doing)));
        assert!(!stops_a_switch(&Doing::Bisecting));
        assert!(stops_a_merge(&merging) && stops_a_merge(&picking));
        assert!(![&rebasing, &applying, &reverting, &Doing::Bisecting]
            .iter()
            .any(|doing| stops_a_merge(doing)));
        assert_eq!(
            under_way_refusal(&merging),
            "a merge is in progress: finish it in Status, or stop it in a terminal"
        );
        assert_eq!(
            under_way_refusal(&picking),
            "a cherry-pick is in progress: finish it in Status, or stop it in a terminal"
        );
        assert_eq!(
            under_way_refusal(&reverting),
            "a revert is in progress: finish it in Status, or stop it in a terminal"
        );
        assert_eq!(
            under_way_refusal(&rebasing),
            "a rebase is in progress: finish it or stop it in a terminal"
        );
        assert_eq!(
            under_way_refusal(&applying),
            "patches are being applied: finish or stop them in a terminal"
        );
        assert_eq!(
            in_conflict_refusal(1),
            "1 file is in conflict: resolve it in Status first"
        );
        assert_eq!(
            in_conflict_refusal(3),
            "3 files are in conflict: resolve them in Status first"
        );
        assert_eq!(
            being_rebased("topic"),
            "topic is being rebased: finish or stop the rebase in a terminal first"
        );
    }
}

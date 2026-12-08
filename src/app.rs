use std::cell::RefCell;
use std::collections::HashSet;
use std::path::PathBuf;
use std::sync::mpsc::{self, Receiver, Sender};
use std::time::Instant;

use serde_json::Value;

use crate::again::{Page, ReadAgain};
use crate::ask::Ask;
use crate::blame::BlamePage;
use crate::branches::{BranchesState, Pulls};
use crate::commit::CommitBox;
use crate::custom::{self, CustomState, Group};
use crate::files::{Counted, Entry, FilesState, MAX_FILES};
use crate::gh::{Gh, PullRequests};
use crate::git::blame::BlameRead;
use crate::git::branch::{Branches, Unique};
use crate::git::graph::Reach;
use crate::git::{self, graph, Commit, FileCommit, FileDiff, GraphRow, LineKind, RepoInfo};
use crate::herdr::{Client, PluginContext};
use crate::history::{FileHistory, Find};
use crate::paint::Paint;
use crate::scroll::{At, Lines};
use crate::settings::Settings;
use crate::sideways::Sideways;
use crate::status::StatusState;
use crate::store::{Comment, PaneState, Reviews, Store};
use crate::syntax::Span;
use crate::theme::Theme;
use crate::ui::changes::comment_lines;
use crate::ui::diff::Heights;
use crate::util;
use crate::worktrees::{Listing, WorktreesState};

pub const HISTORY_LIMIT: usize = 2_000;
pub const NO_WORKING_FOLDER: &str = "a bare repository has no working folder";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum View {
    Files,
    Custom,
    Status,
    Changes,
    History,
    Branches,
    Worktrees,
    Blame,
}

impl View {
    pub const ALL: [View; 7] = [
        View::Files,
        View::Custom,
        View::Status,
        View::Changes,
        View::History,
        View::Branches,
        View::Worktrees,
    ];

    pub(crate) const GIT_TABS: [View; 5] = [
        View::Status,
        View::Changes,
        View::History,
        View::Branches,
        View::Worktrees,
    ];

    pub fn name(self) -> &'static str {
        match self {
            View::Files => "files",
            View::Custom => "customisations",
            View::Status => "status",
            View::Changes => "changes",
            View::History => "history",
            View::Branches => "branches",
            View::Worktrees => "worktrees",
            View::Blame => "blame",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            View::Changes => "review",
            other => other.name(),
        }
    }

    pub fn parse(s: &str) -> Option<View> {
        match s.to_ascii_lowercase().as_str() {
            "files" => Some(View::Files),
            "customisations" | "customizations" | "custom" => Some(View::Custom),
            "status" | "git" => Some(View::Status),
            "changes" | "review" => Some(View::Changes),
            "history" | "graph" => Some(View::History),
            "branches" | "branch" => Some(View::Branches),
            "worktrees" | "worktree" => Some(View::Worktrees),
            _ => None,
        }
    }

    pub fn tabs(self) -> &'static [View] {
        match self {
            View::Files => &[View::Files],
            View::Custom => &[View::Custom],
            View::Status | View::Changes | View::History | View::Branches | View::Worktrees => {
                &View::GIT_TABS
            }
            View::Blame => &[],
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Scope {
    Turn,
    Session,
    Head,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct AgentInfo {
    pub pane_id: Option<String>,
    pub terminal_id: Option<String>,
    pub agent: Option<String>,
    pub status: Option<String>,
    pub workspace_label: Option<String>,
    pub tab_label: Option<String>,
}

impl AgentInfo {
    pub fn from_context(ctx: &PluginContext) -> Self {
        AgentInfo {
            pane_id: ctx.focused_pane_id.clone(),
            terminal_id: None,
            agent: ctx.focused_pane_agent.clone().filter(|a| !a.is_empty()),
            status: ctx.focused_pane_status.clone(),
            workspace_label: ctx.workspace_label.clone(),
            tab_label: ctx.tab_label.clone(),
        }
    }

    pub fn label(&self) -> Option<String> {
        match (&self.workspace_label, &self.tab_label) {
            (Some(w), Some(t)) if w != t => Some(format!("{w} · {t}")),
            (Some(w), _) => Some(w.clone()),
            (None, Some(t)) => Some(t.clone()),
            _ => self.agent.clone(),
        }
    }

    pub fn is_working(&self) -> bool {
        self.status.as_deref() == Some("working")
    }

    pub fn has_agent(&self) -> bool {
        self.agent.is_some()
    }
}

#[derive(Debug, Clone)]
pub struct Options {
    pub path: Option<PathBuf>,
    pub view: View,
    pub context: Option<PluginContext>,
    pub client: Option<Client>,
    pub store: Store,
    pub theme: Theme,
    pub gh: Gh,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ScopeInfo {
    pub header: String,
    pub rail: String,
    pub noun: String,
    pub fallback_note: Option<String>,
    pub turn_n: Option<u32>,
    pub open: bool,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct AgentRow {
    pub pane_key: String,
    pub label: String,
    pub working: bool,
    pub files: usize,
    pub adds: usize,
    pub dels: usize,
    pub selected: bool,
}

pub struct RepoLoad {
    pub root: PathBuf,
    pub repo: Result<RepoInfo, Option<String>>,
    pub agent: Option<AgentInfo>,
}

pub enum Msg {
    Repo(Box<RepoLoad>),
    Files {
        files: Vec<(String, Entry)>,
        truncated: bool,
    },
    Lines(Counted),
    Custom {
        scanned: Vec<(custom::Scope, Vec<Group>)>,
        first: custom::Scope,
    },
    Changes(Box<ChangeSet>),
    Status(Result<git::Status, String>),
    History {
        reach: Reach,
        commits: Result<Vec<Commit>, String>,
        total: usize,
        branches: usize,
        worktrees: usize,
    },
    CommitDiff(String, Result<Vec<FileDiff>, String>),
    FileHistory {
        ask: u64,
        read: Result<Vec<FileCommit>, String>,
    },
    FileCommitDiff {
        ask: u64,
        sha: String,
        read: Result<Vec<FileDiff>, String>,
    },
    Blame {
        ask: u64,
        read: Result<BlameRead, String>,
        colours: Vec<Vec<Span>>,
    },
    BlameDiff {
        ask: u64,
        sha: String,
        read: Result<Vec<FileDiff>, String>,
    },
    Committed(Result<(String, String), String>),
    Branches {
        asked_after: u64,
        read: Result<Branches, String>,
    },
    Ahead {
        read: u64,
        branch: String,
        found: Result<Unique, String>,
    },
    Pulls(Result<PullRequests, String>),
    Worktrees {
        ask: u64,
        read: Result<Listing, String>,
    },
    Notice(String),
}

impl Msg {
    fn carries_diffs(&self) -> bool {
        matches!(
            self,
            Msg::Repo(_)
                | Msg::Changes(_)
                | Msg::Status(_)
                | Msg::CommitDiff(..)
                | Msg::FileCommitDiff { .. }
                | Msg::BlameDiff { .. }
        )
    }

    fn read_in_the_repository(&self) -> bool {
        match self {
            Msg::Changes(_)
            | Msg::Status(_)
            | Msg::History { .. }
            | Msg::CommitDiff(..)
            | Msg::FileHistory { .. }
            | Msg::FileCommitDiff { .. }
            | Msg::Blame { .. }
            | Msg::BlameDiff { .. }
            | Msg::Branches { .. }
            | Msg::Ahead { .. }
            | Msg::Pulls(_)
            | Msg::Worktrees { .. } => true,
            Msg::Repo(_)
            | Msg::Files { .. }
            | Msg::Lines(_)
            | Msg::Custom { .. }
            | Msg::Committed(_)
            | Msg::Notice(_) => false,
        }
    }

    fn failed_in_the_repository(&self) -> bool {
        match self {
            Msg::Changes(set) => set.diffs.is_err(),
            Msg::Status(read) => read.is_err(),
            Msg::History { commits, .. } => commits.is_err(),
            Msg::CommitDiff(_, read)
            | Msg::FileCommitDiff { read, .. }
            | Msg::BlameDiff { read, .. } => read.is_err(),
            Msg::FileHistory { read, .. } => read.is_err(),
            Msg::Blame { read, .. } => read.is_err(),
            Msg::Branches { read, .. } => read.is_err(),
            Msg::Ahead { found, .. } => found.is_err(),
            Msg::Worktrees { read, .. } => read.is_err(),
            Msg::Repo(_)
            | Msg::Files { .. }
            | Msg::Lines(_)
            | Msg::Custom { .. }
            | Msg::Committed(_)
            | Msg::Pulls(_)
            | Msg::Notice(_) => false,
        }
    }
}

pub struct ChangeSet {
    pub scope: Scope,
    pub pane_key: Option<String>,
    pub diffs: Result<Vec<FileDiff>, String>,
    pub info: ScopeInfo,
    pub agents: Vec<AgentRow>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Focus {
    #[default]
    Body,
    Rail,
}

#[derive(Debug, Default)]
pub struct ChangesState {
    pub file: usize,
    pub row: usize,
    pub scroll: At,
    pub anchor: Option<usize>,
    pub focus: Focus,
    pub list_scroll: usize,
    pub keep: Option<String>,
    pub again: ReadAgain,
}

#[derive(Debug, Default)]
pub struct HistoryState {
    pub commits: Vec<Commit>,
    pub rows: Vec<GraphRow>,
    pub total: usize,
    pub sel: usize,
    pub scroll: usize,
    pub branches: usize,
    pub worktrees: usize,
    pub error: Option<String>,
    pub detail: Option<(String, Vec<FileDiff>)>,
    pub show_diff: bool,
    pub diff_scroll: At,
    pub loading_detail: bool,
    pub unreadable_detail: Option<(String, String)>,
    pub reach: Reach,
    pub keep: Option<String>,
    pub find: Option<Find>,
    pub file: usize,
    pub on_message: bool,
    pub focus: Focus,
    pub details: bool,
    pub again: ReadAgain,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Detail<'a> {
    Reading,
    Files(&'a [FileDiff]),
    Unread(&'a str),
}

impl HistoryState {
    pub(crate) fn detail_read(&mut self, sha: String, read: Result<Vec<FileDiff>, String>) {
        self.loading_detail = false;
        match read {
            Ok(diff) => self.detail = Some((sha, diff)),
            Err(why) => self.unreadable_detail = Some((sha, why)),
        }
    }

    pub fn detail_of(&self, sha: &str) -> Detail<'_> {
        if let Some((_, files)) = self.detail.as_ref().filter(|(of, _)| of == sha) {
            return Detail::Files(files);
        }
        match self.unreadable_detail.as_ref().filter(|(of, _)| of == sha) {
            Some((_, why)) => Detail::Unread(why),
            None => Detail::Reading,
        }
    }

    pub(crate) fn commits_read(&mut self, commits: Vec<Commit>) {
        self.commits = commits;
        self.error = None;
        self.unreadable_detail = None;
    }

    pub(crate) fn unread(&mut self, why: String) {
        self.commits.clear();
        self.rows.clear();
        self.detail = None;
        self.error = Some(why);
    }

    pub(crate) fn select_again(&mut self, sha: Option<String>) {
        let found = sha.and_then(|sha| self.commits.iter().position(|c| c.sha == sha));
        if found.is_none() {
            self.show_diff = false;
        }
        let last = self.commits.len().saturating_sub(1);
        self.sel = found.unwrap_or(self.sel.min(last));
    }

    fn should_read_detail_of(&self, sha: &str) -> bool {
        !self.loading_detail && self.detail_of(sha) == Detail::Reading
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum InputKind {
    Filter,
    FindCommit,
    FindEntry,
    Comment {
        path: String,
        start: u32,
        end: u32,
        hunk: String,
    },
    BranchName,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Input {
    pub kind: InputKind,
    pub text: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Outcome {
    Quit,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Location {
    pub path: String,
    pub line: Option<u32>,
    pub dir: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CRow {
    Hunk(usize),
    Line(usize, usize),
    Comment(usize),
}

pub struct App {
    pub theme: Theme,
    pub view: View,
    pub store: Store,
    pub client: Option<Client>,
    pub context: Option<PluginContext>,
    pub root: PathBuf,
    pub repo: Option<RepoInfo>,
    pub repo_known: bool,
    pub repo_error: Option<String>,
    pub lost: Option<RepoInfo>,
    pub agent: Option<AgentInfo>,
    pub scope: Scope,
    pub scope_info: ScopeInfo,
    pub pane_key: Option<String>,
    pub diffs: Vec<FileDiff>,
    pub listed_for_their_conflict: Vec<String>,
    pub diffs_loaded: bool,
    pub diff_error: Option<String>,
    pub agents: Vec<AgentRow>,
    pub files: FilesState,
    pub custom: CustomState,
    pub status: StatusState,
    pub commit: CommitBox,
    pub confirm: Option<Ask>,
    pub changes: ChangesState,
    pub history: HistoryState,
    pub history_loaded: bool,
    pub file_history: Option<FileHistory>,
    pub(crate) file_history_asks: u64,
    pub blame: Option<BlamePage>,
    pub(crate) blame_asks: u64,
    pub blame_wraps: bool,
    pub branches: BranchesState,
    pub worktrees: WorktreesState,
    pub gh: Gh,
    pub reviews: Reviews,
    pub drafts: Vec<Comment>,
    pub input: Option<Input>,
    pub message: Option<String>,
    pub show_help: bool,
    pub help_scroll: usize,
    pub outcome: Option<Outcome>,
    pub started: Instant,
    pub first_paint_ms: Option<f64>,
    pub pinned: bool,
    pub settings: Settings,
    pub narrow: bool,
    pub(crate) review_opened: bool,
    pub repaint: bool,
    pub paint: RefCell<Paint>,
    pub sideways: Sideways,
    pub(crate) held: crate::keys::HeldMoves,
    pub(crate) key_thread_read: ReadAgain,
    tx: Sender<Msg>,
    rx: Receiver<Msg>,
    sync: bool,
    root_chosen: bool,
}

impl App {
    pub fn new(opts: Options) -> App {
        App::with_settings(opts, Settings::from_env())
    }

    pub fn with_settings(opts: Options, settings: Settings) -> App {
        let (tx, rx) = mpsc::channel();
        let agent = opts.context.as_ref().map(AgentInfo::from_context);
        let root = opts
            .path
            .clone()
            .or_else(|| {
                opts.context.as_ref().and_then(|c| {
                    c.candidate_dirs()
                        .into_iter()
                        .map(PathBuf::from)
                        .find(|p| p.is_dir())
                })
            })
            .or_else(|| std::env::current_dir().ok())
            .unwrap_or_else(|| PathBuf::from("."));
        let root = root.canonicalize().unwrap_or(root);
        let scope = if agent.as_ref().is_some_and(|a| a.pane_id.is_some()) {
            Scope::Turn
        } else {
            Scope::Head
        };
        App {
            theme: opts.theme,
            view: opts.view,
            store: opts.store,
            client: opts.client,
            context: opts.context,
            root,
            repo: None,
            repo_known: false,
            repo_error: None,
            lost: None,
            agent,
            scope,
            scope_info: ScopeInfo::default(),
            pane_key: None,
            diffs: Vec::new(),
            listed_for_their_conflict: Vec::new(),
            diffs_loaded: false,
            diff_error: None,
            agents: Vec::new(),
            files: FilesState {
                focus: Focus::Rail,
                ..Default::default()
            },
            custom: CustomState::default(),
            status: StatusState {
                focus: Focus::Rail,
                ..Default::default()
            },
            commit: CommitBox::default(),
            confirm: None,
            changes: ChangesState::default(),
            history: HistoryState::default(),
            history_loaded: false,
            file_history: None,
            file_history_asks: 0,
            blame: None,
            blame_asks: 0,
            blame_wraps: false,
            branches: BranchesState::default(),
            worktrees: WorktreesState::default(),
            gh: opts.gh,
            reviews: Reviews::default(),
            drafts: Vec::new(),
            input: None,
            message: None,
            show_help: false,
            help_scroll: 0,
            outcome: None,
            started: Instant::now(),
            first_paint_ms: None,
            pinned: settings.pinned,
            settings,
            narrow: false,
            review_opened: false,
            repaint: false,
            paint: RefCell::default(),
            sideways: Sideways::default(),
            held: crate::keys::HeldMoves::default(),
            key_thread_read: ReadAgain::default(),
            tx,
            rx,
            sync: false,
            root_chosen: false,
        }
    }

    pub fn tilde(&self, path: &std::path::Path) -> String {
        crate::worktrees::shown_path(path, self.settings.home.as_deref())
    }

    fn successor(&self, root: PathBuf, context: Option<PluginContext>) -> App {
        let options = Options {
            path: Some(root),
            view: self.view,
            context,
            client: self.client.clone(),
            store: self.store.clone(),
            theme: self.theme,
            gh: self.gh.clone(),
        };
        let mut next = App::with_settings(options, self.settings.clone());
        next.pinned = self.pinned;
        next.sync = self.sync;
        next.narrow = self.narrow;
        next
    }

    fn load(&mut self) {
        if self.sync {
            self.load_blocking();
        } else {
            self.start();
        }
    }

    pub fn follow_pane(&mut self, root: PathBuf, context: PluginContext) {
        *self = self.successor(root, Some(context));
        self.load();
    }

    pub(crate) fn show_worktree(
        &mut self,
        root: PathBuf,
        context: Option<PluginContext>,
        worktrees: WorktreesState,
    ) {
        let mut next = self.successor(root, context);
        next.root_chosen = true;
        next.worktrees = worktrees;
        *self = next;
        self.load();
    }

    pub fn repo_key(&self) -> String {
        Store::repo_key(&self.root)
    }

    pub fn not_a_repo(&self) -> bool {
        self.repo_known && self.repo.is_none() && self.lost.is_none()
    }

    pub fn is_bare(&self) -> bool {
        self.repo.as_ref().is_some_and(|repo| repo.bare)
    }

    pub fn no_working_folder(&self) -> Option<String> {
        self.is_bare()
            .then(|| format!("{NO_WORKING_FOLDER} · {}", self.tilde(&self.root)))
    }

    pub fn is_loading(&self) -> bool {
        !self.repo_known || (self.repo.is_some() && !self.diffs_loaded)
    }

    pub fn start(&mut self) {
        let tx = self.tx.clone();
        let root = self.root.clone();
        let client = self.client.clone();
        let agent = self.agent.clone();
        let root_from = self.root_from();
        std::thread::spawn(move || load_repo(&tx, root, client, agent, root_from));
    }

    fn root_from(&self) -> RootFrom {
        if self.root_chosen {
            RootFrom::TheChoice
        } else {
            RootFrom::ThePane
        }
    }

    pub fn load_blocking(&mut self) {
        self.sync = true;
        let (tx, rx) = mpsc::channel();
        load_repo(
            &tx,
            self.root.clone(),
            self.client.clone(),
            self.agent.clone(),
            self.root_from(),
        );
        drop(tx);
        let msgs: Vec<Msg> = rx.into_iter().collect();
        for m in msgs {
            self.apply(m);
        }
        self.drain();
    }

    pub fn drain(&mut self) {
        for _ in 0..16 {
            let msgs: Vec<Msg> = self.rx.try_iter().collect();
            if msgs.is_empty() {
                break;
            }
            for m in msgs {
                self.apply(m);
            }
        }
        crate::keys::caught_up(self);
    }

    pub fn poll(&mut self) -> bool {
        let msgs: Vec<Msg> = self.rx.try_iter().collect();
        let changed = !msgs.is_empty();
        for m in msgs {
            self.apply(m);
        }
        crate::keys::caught_up(self) || changed
    }

    pub(crate) fn spawn<F: FnOnce(&Sender<Msg>) + Send + 'static>(&self, f: F) {
        let tx = self.tx.clone();
        if self.sync {
            f(&tx);
        } else {
            std::thread::spawn(move || f(&tx));
        }
    }

    pub fn apply(&mut self, msg: Msg) {
        if self.lost.is_some() && msg.read_in_the_repository() {
            return;
        }
        let failed = msg.failed_in_the_repository();
        self.take(msg);
        if failed {
            self.rediscover();
        }
    }

    fn take(&mut self, msg: Msg) {
        if msg.carries_diffs() {
            self.paint.get_mut().forget();
        }
        match msg {
            Msg::Repo(load) => {
                let RepoLoad { root, repo, agent } = *load;
                self.root = root;
                self.repo_known = true;
                match repo {
                    Ok(info) => self.repo = Some(info),
                    Err(e) => {
                        self.repo = None;
                        self.repo_error = e;
                        self.scope = Scope::Head;
                    }
                }
                if let Some(a) = agent {
                    self.agent = Some(a);
                }
                self.reviews = self.store.load_reviews(&self.repo_key());
                self.drafts = self.store.load_drafts(&self.repo_key());
                self.request_files();
                self.request_custom();
                self.request_changes();
                self.request_status();
                self.request_history();
                self.request_branches();
                self.branches_shown();
                self.worktrees_shown();
            }
            Msg::Custom { scanned, first } => {
                self.custom.scanned = scanned;
                self.custom.loaded = true;
                self.custom.set_scope(first);
            }
            Msg::Files { files, truncated } => {
                self.files.tree = crate::files::Tree::of(files);
                self.files.truncated = truncated;
                self.files.loaded = true;
                self.place_files();
            }
            Msg::Lines(counted) => self.lines_counted(counted),
            Msg::Changes(set) => {
                let set = *set;
                if set.scope != self.scope {
                    return;
                }
                let asked_again = self.changes.again.answered();
                let shown = self
                    .changes
                    .keep
                    .take()
                    .or_else(|| self.selected_diff_path());
                self.pane_key = set.pane_key;
                self.scope_info = set.info;
                self.agents = set.agents;
                match set.diffs {
                    Ok(d) => {
                        self.diffs = d;
                        self.diff_error = None;
                    }
                    Err(e) => {
                        self.diffs = Vec::new();
                        self.diff_error = Some(e);
                    }
                }
                self.listed_for_their_conflict.clear();
                self.list_the_files_in_conflict();
                self.diffs_loaded = true;
                self.select_again(shown);
                self.place_files();
                if asked_again && self.diff_error.is_none() && !self.says_a_key_was_not_taken() {
                    self.message = Some(Page::Review.read_again(self.diffs.len()));
                }
            }
            Msg::Status(result) => {
                self.status.load(result);
                self.review_the_files_in_conflict();
            }
            Msg::History {
                reach,
                commits,
                total,
                branches,
                worktrees,
            } => self.history_read(reach, commits, total, branches, worktrees),
            Msg::CommitDiff(sha, read) => self.history.detail_read(sha, read),
            Msg::FileHistory { ask, read } => self.file_history_read(ask, read),
            Msg::FileCommitDiff { ask, sha, read } => self.file_commit_diff_read(ask, sha, read),
            Msg::Blame { ask, read, colours } => self.blame_read(ask, read, colours),
            Msg::BlameDiff { ask, sha, read } => self.blame_diff_read(ask, sha, read),
            Msg::Committed(result) => self.commit_finished(result),
            Msg::Branches { asked_after, read } => {
                if asked_after == self.branches.reads {
                    self.branches.load(read, None);
                    self.request_ahead();
                }
            }
            Msg::Ahead {
                read,
                branch,
                found,
            } => self.ahead_read(read, branch, found),
            Msg::Pulls(read) => {
                self.branches.pulls = match read {
                    Ok(pulls) => Pulls::Known(pulls),
                    Err(why) => Pulls::Unknown(why),
                }
            }
            Msg::Worktrees { ask, read } => self.worktrees_read(ask, read),
            Msg::Notice(s) => self.message = Some(s),
        }
    }

    pub fn request_files(&mut self) {
        if self.is_bare() {
            self.files.loaded = true;
            return;
        }
        let root = self.root.clone();
        let looking = self.looking();
        self.spawn(move |tx| {
            let mut files = crate::files::listing(&root, looking.as_ref());
            let truncated = files.len() > MAX_FILES;
            files.truncate(MAX_FILES);
            let _ = tx.send(Msg::Files { files, truncated });
        });
    }

    pub fn request_custom(&mut self) {
        if self.view != View::Custom {
            return;
        }
        let roots = self
            .custom
            .roots
            .clone()
            .unwrap_or_else(|| self.settings.roots(&self.root));
        self.custom.roots = Some(roots.clone());
        self.spawn(move |tx| {
            let scanned = custom::Scope::ALL
                .map(|scope| (scope, custom::scan(scope, &roots)))
                .to_vec();
            let first = roots.first_scope();
            let _ = tx.send(Msg::Custom { scanned, first });
        });
    }

    pub fn request_changes(&mut self) {
        self.diffs_loaded = false;
        if !self.read_changes() {
            self.diffs_loaded = true;
        }
    }

    pub(crate) fn read_changes(&mut self) -> bool {
        let Some(repo) = self.repo.clone().filter(|repo| !repo.bare) else {
            return false;
        };
        let scope = self.scope.clone();
        let store = self.store.clone();
        let agent = self.agent.clone();
        let wanted = self.pane_key.clone();
        self.spawn(move |tx| {
            let set = compute_changes(&store, &repo, &scope, agent.as_ref(), wanted);
            let _ = tx.send(Msg::Changes(Box::new(set)));
        });
        true
    }

    pub fn request_status(&mut self) {
        if !View::GIT_TABS.contains(&self.view) {
            return;
        }
        let Some(repo) = self.repo.clone().filter(|repo| !repo.bare) else {
            self.status.loaded = true;
            return;
        };
        let scratch = self.store.shadow(&repo).dir;
        self.spawn(move |tx| {
            let status = git::status(&repo, &scratch).map_err(|e| e.0);
            let _ = tx.send(Msg::Status(status));
        });
    }

    pub fn reload_status(&mut self) {
        self.worktrees.outdated = true;
        let Some(repo) = self.repo.clone().filter(|repo| !repo.bare) else {
            return;
        };
        let scratch = self.store.shadow(&repo).dir;
        self.paint.get_mut().forget();
        self.status
            .load(git::status(&repo, &scratch).map_err(|e| e.0));
        self.review_the_files_in_conflict();
        if self.status.error.is_some() {
            self.rediscover();
        }
    }

    pub fn reload_review(&mut self) {
        self.request_changes();
        self.drain_if_sync();
    }

    pub(crate) fn looking(&self) -> Option<git::Looking> {
        self.repo.as_ref().map(|repo| self.store.looking(repo))
    }

    pub(crate) fn looking_or_why(&self) -> Result<git::Looking, git::GitError> {
        self.looking()
            .ok_or_else(|| git::not_the_repository_opened(&self.root))
    }

    pub(crate) fn stops_here(
        &self,
        check: impl FnOnce(&git::Looking) -> Option<String>,
    ) -> Option<String> {
        match self.looking_or_why() {
            Ok(looking) => check(&looking),
            Err(why) => Some(why.0),
        }
    }

    pub(crate) fn opened(&self) -> Option<&RepoInfo> {
        self.repo.as_ref().or(self.lost.as_ref())
    }

    pub(crate) fn rediscover(&mut self) {
        let Some(opened) = self.opened().cloned() else {
            return;
        };
        if !self.root.is_dir() {
            return;
        }
        match git::discover(&self.root) {
            Ok(found) if found.is_the_repository(&opened) => {
                self.repo = Some(found);
                if self.lost.take().is_some() {
                    self.read_every_page_again();
                }
            }
            Ok(_) | Err(None) => self.lose_the_repository(opened),
            Err(Some(_)) => {}
        }
    }

    fn read_every_page_again(&mut self) {
        self.request_status();
        self.request_changes();
        self.request_history();
        self.request_branches();
        self.worktrees.outdated = true;
    }

    fn lose_the_repository(&mut self, opened: RepoInfo) {
        let said = git::not_the_repository_opened(&self.root).0;
        self.repo = None;
        self.lost = Some(opened);
        self.confirm = None;
        self.blame = None;
        self.status.load(Err(said.clone()));
        self.diffs.clear();
        self.listed_for_their_conflict.clear();
        self.diff_error = Some(said.clone());
        self.diffs_loaded = true;
        self.changes.again.answered();
        self.history.again.answered();
        self.history.unread(said.clone());
        self.history_loaded = true;
        if let Some(file) = self.file_history.as_mut() {
            file.loaded = true;
            file.log.again.answered();
            file.log.unread(said.clone());
            file.paths.clear();
            file.copied.clear();
        }
        self.branches.load(Err(said.clone()), None);
        self.worktrees.again.answered();
        let showing = self.root.clone();
        self.worktrees.load(Err(said), &showing);
    }

    pub(crate) fn reload_git(&mut self) {
        self.rediscover();
        self.reload_status();
        self.request_changes();
        self.request_history();
    }

    pub fn reload_after_commit(&mut self) {
        self.reload_git();
        self.request_branches();
    }

    pub fn request_commit(&mut self, subject: String, body: String) {
        let Some(looking) = self.looking() else {
            return;
        };
        self.spawn(move |tx| {
            let done = git::write::commit(&looking, &subject, &body)
                .map(|short| (short, subject))
                .map_err(|e| e.0);
            let _ = tx.send(Msg::Committed(done));
        });
        self.drain_if_sync();
    }

    pub fn request_history(&mut self) {
        let Some(repo) = self.repo.clone() else {
            self.history_loaded = true;
            return;
        };
        let reach = self.history.reach;
        let looking = self.store.looking(&repo);
        self.spawn(move |tx| {
            let (commits, total) = if repo.head.is_none() {
                (Ok(Vec::new()), 0)
            } else {
                (
                    graph::log_reaching(&looking, HISTORY_LIMIT, reach).map_err(|e| e.0),
                    graph::count_reaching(&looking, reach),
                )
            };
            let branches = graph::count_branches(&looking);
            let worktrees = git::worktrees(&looking)
                .map(|listed| listed.iter().filter(|worktree| !worktree.bare).count())
                .unwrap_or(0);
            let _ = tx.send(Msg::History {
                reach,
                commits,
                total,
                branches,
                worktrees,
            });
        });
    }

    fn history_read(
        &mut self,
        reach: Reach,
        commits: Result<Vec<Commit>, String>,
        total: usize,
        branches: usize,
        worktrees: usize,
    ) {
        if reach != self.history.reach {
            return;
        }
        let asked_again = self.history.again.answered();
        self.history.branches = branches;
        self.history_loaded = true;
        let shown = self.history.commits.get(self.history.sel);
        let shown = shown.map(|c| c.sha.clone());
        let kept = self.history.keep.take().or(shown);
        match commits {
            Ok(c) => {
                self.history.rows = graph::layout(&c);
                self.history.commits_read(c);
            }
            Err(e) => self.history.unread(e),
        }
        self.history.select_again(kept);
        self.history.total = total;
        self.history.worktrees = worktrees;
        self.refresh_find();
        if asked_again && self.history.error.is_none() {
            self.message = Some(Page::History.read_again(self.history.commits.len()));
        }
    }

    pub fn request_commit_diff(&mut self, sha: String) {
        if self.file_history.is_some() {
            self.request_file_commit_diff(sha);
            return;
        }
        let Some(looking) = self.looking() else {
            return;
        };
        self.history.loading_detail = true;
        self.spawn(move |tx| {
            let r = git::show_commit(&looking, &sha).map_err(|e| e.0);
            let _ = tx.send(Msg::CommitDiff(sha, r));
        });
    }

    pub fn set_scope(&mut self, scope: Scope) {
        if self.scope == scope {
            return;
        }
        self.scope = scope;
        let keep = self
            .changes
            .keep
            .take()
            .or_else(|| self.selected_diff_path());
        self.changes = ChangesState {
            focus: self.changes.focus,
            keep,
            ..Default::default()
        };
        self.request_changes();
        self.drain_if_sync();
    }

    pub fn cycle_scope(&mut self) {
        if self.repo.is_none() {
            return;
        }
        let next = match self.scope {
            Scope::Turn => Scope::Session,
            Scope::Session => Scope::Head,
            Scope::Head => Scope::Turn,
        };
        self.set_scope(next);
        self.message = Some(format!("scope: {}", scope_name(&self.scope)));
    }

    pub fn next_agent(&mut self) {
        if self.agents.len() < 2 {
            self.message = Some("no other agent has checkpoints in this repository".into());
            return;
        }
        let cur = self.agents.iter().position(|a| a.selected).unwrap_or(0);
        let next = &self.agents[(cur + 1) % self.agents.len()];
        self.pane_key = Some(next.pane_key.clone());
        if self.scope == Scope::Head {
            self.scope = Scope::Turn;
        }
        self.request_changes();
        self.drain_if_sync();
    }

    pub(crate) fn drain_if_sync(&mut self) {
        if self.sync {
            self.drain();
        }
    }

    pub fn change_rows(&self, file: usize) -> Vec<CRow> {
        let Some(f) = self.diffs.get(file) else {
            return Vec::new();
        };
        let mut rows = Vec::new();
        for (hi, h) in f.hunks.iter().enumerate() {
            rows.push(CRow::Hunk(hi));
            for (li, l) in h.lines.iter().enumerate() {
                rows.push(CRow::Line(hi, li));
                if let Some(n) = l.new_no {
                    for (ci, c) in self.drafts.iter().enumerate() {
                        if c.path == f.path && c.end == n && l.kind != LineKind::Del {
                            rows.push(CRow::Comment(ci));
                        }
                    }
                }
            }
        }
        rows
    }

    fn hunk_at_row(&self, row: usize) -> Option<usize> {
        let rows = self.change_rows(self.changes.file);
        rows.iter().take(row + 1).rev().find_map(|r| match r {
            CRow::Hunk(h) | CRow::Line(h, _) => Some(*h),
            CRow::Comment(_) => None,
        })
    }

    pub fn changes_move(&mut self, by: i64) {
        let rows = self.change_rows(self.changes.file);
        let Some(f) = self.diffs.get(self.changes.file) else {
            return;
        };
        let comment_room = self.sideways.room;
        let drafts = &self.drafts;
        let mut heights = Heights::new(&self.paint, &self.sideways);
        let mut lines = Lines::new(rows.len(), |i| match rows[i] {
            CRow::Hunk(_) => 1,
            CRow::Line(h, l) => heights.of(&f.path, &f.hunks[h], l),
            CRow::Comment(c) => drafts
                .get(c)
                .map_or(1, |c| comment_lines(c, comment_room).len()),
        });
        let room = self.sideways.height;
        let (top, row) = lines.steps(self.changes.scroll, self.changes.row, by, room);
        self.changes.scroll = top;
        self.changes.row = row;
    }

    pub fn changes_to_the_start(&mut self) {
        self.changes.row = 0;
        self.changes.scroll = At::START;
    }

    pub fn changes_to_the_end(&mut self) {
        let rows = self.change_rows(self.changes.file).len();
        self.changes.row = rows.saturating_sub(1);
        self.changes.scroll = At::END;
    }

    pub fn select_file(&mut self, i: usize) {
        if i < self.diffs.len() {
            self.changes.file = i;
            self.changes.row = 0;
            self.changes.scroll = At::START;
            self.changes.anchor = None;
        }
    }

    fn selected_diff_path(&self) -> Option<String> {
        self.diffs.get(self.changes.file).map(|f| f.path.clone())
    }

    fn list_the_files_in_conflict(&mut self) {
        let listed_before: HashSet<String> = self.listed_for_their_conflict.drain(..).collect();
        self.diffs.retain(|f| !listed_before.contains(&f.path));
        if self.diff_error.is_none() {
            let changed: HashSet<&str> = self.diffs.iter().map(|f| f.path.as_str()).collect();
            let unchanged: Vec<FileDiff> = self
                .status
                .conflicts
                .iter()
                .filter(|entry| !changed.contains(entry.path()))
                .map(|entry| git::diff::unchanged(entry.path()))
                .collect();
            self.listed_for_their_conflict = unchanged.iter().map(|f| f.path.clone()).collect();
            self.diffs.extend(unchanged);
        }
        crate::status::by_folder_then_path(&mut self.diffs);
    }

    fn review_the_files_in_conflict(&mut self) {
        if !self.diffs_loaded {
            return;
        }
        let at_the_top = self.changes.file == 0;
        let shown = self.selected_diff_path();
        let before = self.listed_for_their_conflict.clone();
        self.list_the_files_in_conflict();
        if self.listed_for_their_conflict == before {
            return;
        }
        let first = self.diffs.first().map(|f| f.path.clone());
        match at_the_top && first != shown {
            true => self.select_file(0),
            false => self.select_again(shown),
        }
    }

    fn select_again(&mut self, path: Option<String>) {
        let found = path.and_then(|p| self.diffs.iter().position(|f| f.path == p));
        match (found, self.diffs.len()) {
            (Some(at), _) => self.changes.file = at,
            (None, 0) => {
                self.changes = ChangesState {
                    focus: self.changes.focus,
                    ..Default::default()
                }
            }
            (None, n) => self.select_file(self.changes.file.min(n - 1)),
        }
    }

    pub fn next_file(&mut self, delta: i32) {
        if self.diffs.is_empty() {
            return;
        }
        let n = self.diffs.len() as i32;
        let i = (self.changes.file as i32 + delta).clamp(0, n - 1) as usize;
        self.select_file(i);
    }

    pub fn next_hunk(&mut self, delta: i32) {
        let rows = self.change_rows(self.changes.file);
        let hunk_rows: Vec<usize> = rows
            .iter()
            .enumerate()
            .filter(|(_, r)| matches!(r, CRow::Hunk(_)))
            .map(|(i, _)| i)
            .collect();
        let cur = self.changes.row;
        let target = if delta > 0 {
            hunk_rows.iter().find(|&&r| r > cur).copied()
        } else {
            hunk_rows.iter().rev().find(|&&r| r < cur).copied()
        };
        match target {
            Some(r) => {
                self.changes.row = r;
                self.changes.scroll = At::line(r);
            }
            None => {
                if delta > 0 && self.changes.file + 1 < self.diffs.len() {
                    self.select_file(self.changes.file + 1);
                } else if delta < 0 && self.changes.file > 0 {
                    self.select_file(self.changes.file - 1);
                    let rows = self.change_rows(self.changes.file);
                    self.changes.row = rows
                        .iter()
                        .rposition(|r| matches!(r, CRow::Hunk(_)))
                        .unwrap_or(0);
                    self.changes.scroll = At::line(self.changes.row);
                }
            }
        }
    }

    pub fn toggle_reviewed(&mut self) {
        let Some(f) = self.diffs.get(self.changes.file) else {
            return;
        };
        let path = f.path.clone();
        if self.status.conflict_of(&path).is_some() {
            let said = format!("{path} is in conflict: resolve it first, then review it");
            self.message = Some(said);
            return;
        }
        let Some(hi) = self.hunk_at_row(self.changes.row) else {
            return;
        };
        let hash = f.hunks[hi].hash();
        let now = self.reviews.toggle(&path, &hash);
        let _ = self.store.save_reviews(&self.repo_key(), &self.reviews);
        if now {
            let (file, top) = (self.changes.file, self.changes.scroll);
            self.next_hunk(1);
            if self.changes.file == file {
                self.changes.scroll = top;
            }
        }
    }

    pub fn reviewed_count(&self, file: usize) -> (usize, usize) {
        let Some(f) = self.diffs.get(file) else {
            return (0, 0);
        };
        let done = f
            .hunks
            .iter()
            .filter(|h| self.reviews.is_reviewed(&f.path, &h.hash()))
            .count();
        (done, f.hunks.len())
    }

    fn line_range(&self, a: usize, b: usize) -> Option<(u32, u32, String)> {
        let f = self.diffs.get(self.changes.file)?;
        let rows = self.change_rows(self.changes.file);
        let (lo, hi) = (a.min(b), a.max(b));
        let mut lines = Vec::new();
        let mut hunk = None;
        for r in rows.iter().take(hi + 1).skip(lo) {
            if let CRow::Line(h, l) = r {
                hunk.get_or_insert(*h);
                let dl = &f.hunks[*h].lines[*l];
                let n = dl
                    .new_no
                    .or_else(|| f.hunks[*h].lines[*l..].iter().find_map(|x| x.new_no));
                if let Some(n) = n {
                    lines.push(n);
                }
            }
        }
        if lines.is_empty() {
            let h = self.hunk_at_row(lo)?;
            let hk = &f.hunks[h];
            return Some((hk.new_start.max(1), hk.new_end().max(1), hk.hash()));
        }
        let h = hunk.unwrap_or(0);
        Some((
            *lines.iter().min().unwrap(),
            *lines.iter().max().unwrap(),
            f.hunks[h].hash(),
        ))
    }

    pub fn start_comment(&mut self) {
        let Some(f) = self.diffs.get(self.changes.file) else {
            return;
        };
        let path = f.path.clone();
        let anchor = self.changes.anchor.unwrap_or(self.changes.row);
        let Some((start, end, hunk)) = self.line_range(anchor, self.changes.row) else {
            return;
        };
        self.input = Some(Input {
            kind: InputKind::Comment {
                path,
                start,
                end,
                hunk,
            },
            text: String::new(),
        });
    }

    pub fn add_comment(&mut self, path: String, start: u32, end: u32, hunk: String, text: String) {
        if text.trim().is_empty() {
            return;
        }
        self.drafts.push(Comment {
            path,
            start,
            end,
            text: text.trim().to_string(),
            hunk,
        });
        let _ = self.store.save_drafts(&self.repo_key(), &self.drafts);
        self.changes.anchor = None;
        self.message = Some(format!(
            "{} in the draft · P types it into the agent's prompt",
            util::plural(self.drafts.len(), "comment", "comments")
        ));
    }

    pub fn target_pane(&self) -> Option<String> {
        self.agent.as_ref().and_then(|a| a.pane_id.clone())
    }

    pub fn send_draft(&mut self, submit: bool) -> Result<(), String> {
        if self.drafts.is_empty() {
            return Err("no comments yet · c writes one".into());
        }
        let Some(client) = self.client.clone() else {
            return Err("not inside herdr · comments stay in the draft".into());
        };
        let Some(pane) = self.target_pane() else {
            return Err("focused pane has no agent".into());
        };
        let text = crate::store::format_comments(&self.drafts);
        let result = if submit {
            client.agent_prompt(&pane, &crate::herdr::Outgoing::prompt(&text))
        } else {
            client.send_text(&pane, &crate::herdr::Outgoing::paste(&text))
        };
        match result {
            Ok(()) => {
                let n = self.drafts.len();
                self.drafts.clear();
                let _ = self.store.save_drafts(&self.repo_key(), &self.drafts);
                if self.pinned {
                    let _ = client.pane_focus(&pane);
                    self.message = Some(format!("sent {}", util::plural(n, "comment", "comments")));
                } else {
                    self.outcome = Some(Outcome::Quit);
                }
                Ok(())
            }
            Err(e) if e.code == "agent_blocked" => {
                Err("agent is waiting on a question · P pastes instead".into())
            }
            Err(e) if e.code == "agent_not_ready" || e.code == "agent_not_found" => Err(format!(
                "the agent is not ready ({}) · P pastes instead",
                e.code
            )),
            Err(e) => Err(format!("send failed: {e}")),
        }
    }

    pub fn delete_comment_at_cursor(&mut self) {
        let rows = self.change_rows(self.changes.file);
        if let Some(CRow::Comment(ci)) = rows.get(self.changes.row) {
            self.drafts.remove(*ci);
            let _ = self.store.save_drafts(&self.repo_key(), &self.drafts);
            self.message = Some("comment removed".into());
        }
    }

    pub fn location(&self) -> Option<Location> {
        if self.blame.is_some() {
            return self.blame_location();
        }
        if self.file_history.is_some() {
            return self.file_history_location();
        }
        match self.view {
            View::Files => self.file_location(),
            View::Custom => self.custom.selected().map(|item| Location {
                path: item.path.display().to_string(),
                line: self.custom.line(),
                dir: item.dir,
            }),
            View::Status => self.status.location(),
            View::Changes => {
                let f = self.diffs.get(self.changes.file)?;
                let (start, _, _) = self
                    .line_range(self.changes.row, self.changes.row)
                    .unwrap_or((1, 1, String::new()));
                Some(Location {
                    path: f.path.clone(),
                    line: Some(start),
                    dir: false,
                })
            }
            View::History => self
                .open_commit_file()
                .filter(|f| self.commit_is_open() && f.status != git::FileStatus::Deleted)
                .map(|f| Location {
                    path: f.path.clone(),
                    line: None,
                    dir: false,
                }),
            View::Branches | View::Blame => None,
            View::Worktrees => self.worktrees.location(),
        }
    }

    pub fn history_open(&mut self) {
        let shown = self.shown_history_mut();
        let Some(c) = shown.commits.get(shown.sel) else {
            return;
        };
        let sha = c.sha.clone();
        shown.show_diff = true;
        shown.diff_scroll = At::START;
        shown.file = 0;
        shown.on_message = false;
        shown.focus = Focus::Rail;
        if shown.detail.as_ref().map(|(s, _)| s) != Some(&sha) {
            self.request_commit_diff(sha);
            self.drain_if_sync();
        }
    }

    pub fn ensure_commit_detail(&mut self) {
        let shown = self.shown_history();
        let Some(c) = shown.commits.get(shown.sel) else {
            return;
        };
        if shown.should_read_detail_of(&c.sha) {
            let sha = c.sha.clone();
            self.request_commit_diff(sha);
            self.drain_if_sync();
        }
    }

    pub fn history_move(&mut self, delta: i32) {
        let shown = self.shown_history_mut();
        if shown.commits.is_empty() {
            return;
        }
        let n = shown.commits.len() as i32;
        let sel = (shown.sel as i64 + delta as i64).clamp(0, n as i64 - 1) as usize;
        self.select_commit(sel);
    }

    pub fn select_commit(&mut self, sel: usize) {
        let shown = self.shown_history_mut();
        let Some(sha) = shown.commits.get(sel).map(|c| c.sha.clone()) else {
            return;
        };
        if sel != shown.sel {
            shown.file = 0;
            shown.on_message = false;
        }
        shown.sel = sel;
        shown.show_diff = false;
        if shown.detail.as_ref().map(|(s, _)| s) != Some(&sha) {
            self.request_commit_diff(sha);
            self.drain_if_sync();
        }
    }
}

pub fn scope_name(s: &Scope) -> String {
    match s {
        Scope::Turn => "last turn".into(),
        Scope::Session => "this agent's session".into(),
        Scope::Head => "since HEAD".into(),
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum RootFrom {
    ThePane,
    TheChoice,
}

fn load_repo(
    tx: &Sender<Msg>,
    root: PathBuf,
    client: Option<Client>,
    agent: Option<AgentInfo>,
    root_from: RootFrom,
) {
    let mut root = root;
    let mut agent = agent;
    if let (Some(client), Some(a)) = (&client, agent.as_mut()) {
        if let Some(pane_id) = a.pane_id.clone() {
            if let Ok(pane) = client.pane_get(&pane_id) {
                let cwd = pane
                    .get("foreground_cwd")
                    .and_then(Value::as_str)
                    .or_else(|| pane.get("cwd").and_then(Value::as_str))
                    .map(PathBuf::from);
                if let Some(cwd) = cwd.filter(|p| p.is_dir() && root_from == RootFrom::ThePane) {
                    root = cwd;
                }
                a.terminal_id = pane
                    .get("terminal_id")
                    .and_then(Value::as_str)
                    .map(str::to_string);
                if a.agent.is_none() {
                    a.agent = pane
                        .get("agent")
                        .and_then(Value::as_str)
                        .map(str::to_string);
                }
                if let Some(s) = pane.get("agent_status").and_then(Value::as_str) {
                    a.status = Some(s.to_string());
                }
            }
        }
    }
    let (repo, root) = match git::discover(&root) {
        Ok(info) => {
            let r = info.root.clone();
            (Ok(info), r)
        }
        Err(e) => {
            let root = root.canonicalize().unwrap_or(root);
            (Err(e.map(|e| e.0)), root)
        }
    };
    let _ = tx.send(Msg::Repo(Box::new(RepoLoad { root, repo, agent })));
}

pub fn compute_changes(
    store: &Store,
    repo: &RepoInfo,
    scope: &Scope,
    agent: Option<&AgentInfo>,
    wanted: Option<String>,
) -> ChangeSet {
    let panes = store.panes_for_repo(&repo.root);
    let focused_key = agent.and_then(|a| {
        panes
            .iter()
            .find(|p| p.matches_pane(a.pane_id.as_deref(), a.terminal_id.as_deref()))
            .map(|p| p.pane_key.clone())
    });
    let chosen: Option<&PaneState> = wanted
        .as_ref()
        .and_then(|k| panes.iter().find(|p| &p.pane_key == k))
        .or_else(|| {
            focused_key
                .as_ref()
                .and_then(|k| panes.iter().find(|p| &p.pane_key == k))
        })
        .or_else(|| {
            if agent.is_none_or(|a| a.pane_id.is_none()) {
                panes.first()
            } else {
                None
            }
        });
    let shadow = store.shadow(repo);
    let mut now_tree: Option<String> = None;
    let mut now = |shadow: &crate::store::Shadow| -> Option<String> {
        if now_tree.is_none() {
            now_tree = shadow.snapshot("codeMap: now").ok().map(|c| c.tree);
        }
        now_tree.clone()
    };

    let mut agents = Vec::new();
    for p in panes.iter().take(6) {
        let Some(t) = p.last_turn(&repo.root) else {
            continue;
        };
        let (Some(start), end) = (&t.start, &t.end) else {
            continue;
        };
        let target = if t.open {
            now(&shadow)
        } else {
            end.as_ref().map(|e| e.tree.clone())
        };
        let (files, adds, dels) = match target.and_then(|to| shadow.diff(&start.tree, &to).ok()) {
            Some(d) => (
                d.len(),
                d.iter().map(FileDiff::adds).sum(),
                d.iter().map(FileDiff::dels).sum(),
            ),
            None => (0, 0, 0),
        };
        let label = p.agent.clone().unwrap_or_else(|| "agent".into());
        let label = if p.pane_id.is_empty() {
            label
        } else {
            format!("{label} {}", p.pane_id)
        };
        agents.push(AgentRow {
            pane_key: p.pane_key.clone(),
            label,
            working: t.open,
            files,
            adds,
            dels,
            selected: chosen.is_some_and(|c| c.pane_key == p.pane_key),
        });
    }

    let mut info = ScopeInfo::default();
    let diffs: Result<Vec<FileDiff>, String> = match scope {
        Scope::Turn | Scope::Session => {
            let turn_pair = chosen.and_then(|p| {
                let last = p.last_turn(&repo.root)?;
                let first = if *scope == Scope::Session {
                    p.first_turn(&repo.root)?
                } else {
                    last
                };
                let start = first.start.clone()?;
                Some((p, first.clone(), last.clone(), start))
            });
            match turn_pair {
                Some((_p, first, last, start)) => {
                    let (to, to_label) = if last.open {
                        (now(&shadow), None)
                    } else {
                        (
                            last.end.as_ref().map(|e| e.tree.clone()),
                            last.end.as_ref().map(|e| e.at),
                        )
                    };
                    let when = to_label.unwrap_or(start.at);
                    let ago = util::ago(when, util::now_unix());
                    info.turn_n = Some(last.n);
                    info.open = last.open;
                    info.header = match (scope, first.n == last.n) {
                        (Scope::Session, false) => {
                            format!("session · turns {}–{} · {ago}", first.n, last.n)
                        }
                        (Scope::Session, true) => format!("session · turn {} · {ago}", last.n),
                        _ => format!("turn {} · {ago}", last.n),
                    };
                    info.noun = if *scope == Scope::Session {
                        "this session".into()
                    } else {
                        "this turn".into()
                    };
                    info.rail = if *scope == Scope::Session {
                        String::new()
                    } else if last.open {
                        format!("last turn · working since {}", util::clock(start.at))
                    } else {
                        format!("last turn · done {}", util::clock(when))
                    };
                    match to {
                        Some(to) => shadow.diff(&start.tree, &to).map_err(|e| e.0),
                        None => Err("could not snapshot the work tree".into()),
                    }
                }
                None => {
                    info.fallback_note = Some("no turn checkpoint yet · showing since HEAD".into());
                    let changes = head_changes(store, repo, &mut info);
                    info.header = "since HEAD · no turn checkpoint yet".into();
                    changes
                }
            }
        }
        Scope::Head => head_changes(store, repo, &mut info),
    };
    ChangeSet {
        scope: scope.clone(),
        pane_key: chosen.map(|p| p.pane_key.clone()),
        diffs,
        info,
        agents,
    }
}

fn head_changes(
    store: &Store,
    repo: &RepoInfo,
    info: &mut ScopeInfo,
) -> Result<Vec<FileDiff>, String> {
    info.noun = "since HEAD".into();
    (info.header, info.rail) = match &repo.head {
        Some(h) => (
            format!("since HEAD · {}", &h[..h.len().min(7)]),
            String::new(),
        ),
        None => ("no commits yet".into(), "no commits yet".into()),
    };
    let scratch = store.shadow(repo).dir;
    git::diff_head(repo, &scratch).map_err(|e| e.0)
}

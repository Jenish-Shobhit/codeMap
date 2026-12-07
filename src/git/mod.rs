pub mod blame;
pub mod branch;
pub mod conflict;
pub mod diff;
pub mod graph;
pub mod names;
pub mod on_disk;
pub mod progress;
pub mod refusal;
pub mod submodule;
pub mod tip;
pub mod worktree;
pub mod write;

use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};
use std::sync::atomic::{AtomicU64, Ordering};

use crate::contents::Unread;

pub use diff::{
    Cut, DiffLine, FileDiff, FileStatus, Hunk, LineEndings, LineKind, Modes, ADDED_FILE_BYTES,
};
pub use graph::{Commit, FileCommit, GraphRow};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GitError(pub String);

impl std::fmt::Display for GitError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for GitError {}

pub fn git_cmd(cwd: &Path) -> Command {
    let mut cmd = Command::new("git");
    cmd.current_dir(cwd)
        .env("GIT_OPTIONAL_LOCKS", "0")
        .env("GIT_TERMINAL_PROMPT", "0")
        .env("GIT_PAGER", "cat")
        .env("LC_ALL", "C")
        .env_remove("GIT_DIR")
        .env_remove("GIT_WORK_TREE")
        .env_remove("GIT_INDEX_FILE")
        .args(["-c", "core.quotePath=false", "-c", "color.ui=false"])
        .stdin(Stdio::null());
    cmd
}

pub fn run_cmd(mut cmd: Command) -> Result<Vec<u8>, GitError> {
    let output = cmd
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .output()
        .map_err(|e| GitError(format!("git: {e}")))?;
    stdout_of(output)
}

fn stdout_of(output: Output) -> Result<Vec<u8>, GitError> {
    if !output.status.success() {
        let err = String::from_utf8_lossy(&output.stderr).trim().to_string();
        return Err(GitError(if err.is_empty() {
            format!("git exited with {}", output.status)
        } else {
            err
        }));
    }
    Ok(output.stdout)
}

pub fn run(cwd: &Path, args: &[&str]) -> Result<String, GitError> {
    let mut cmd = git_cmd(cwd);
    cmd.args(args);
    run_cmd(cmd).map(|out| String::from_utf8_lossy(&out).into_owned())
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RepoInfo {
    pub root: PathBuf,
    pub git_dir: PathBuf,
    pub common_dir: PathBuf,
    pub head: Option<String>,
    pub branch: Option<String>,
    pub bare: bool,
}

impl RepoInfo {
    pub fn is_empty(&self) -> bool {
        self.head.is_none()
    }

    pub fn objects_dir(&self) -> PathBuf {
        self.common_dir.join("objects")
    }

    pub fn name(&self) -> String {
        self.root
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_else(|| self.root.display().to_string())
    }
}

pub fn discover(path: &Path) -> Result<RepoInfo, Option<GitError>> {
    let dir = if path.is_dir() {
        path.to_path_buf()
    } else {
        path.parent().map(Path::to_path_buf).unwrap_or_default()
    };
    if !dir.is_dir() {
        return Err(Some(GitError(format!("{} does not exist", dir.display()))));
    }
    let asked = ["--show-toplevel", "--absolute-git-dir", "--git-common-dir"];
    let [root, git_dir, common] = match three_answers(&dir, asked) {
        Ok(answers) => answers,
        Err(err) if err.0.contains("not a git repository") => return Err(None),
        Err(err) => return bare(&dir).ok_or(Some(err)),
    };
    if root.is_empty() {
        return Err(None);
    }
    Ok(found(
        PathBuf::from(root),
        PathBuf::from(git_dir),
        absolute(&dir, &common),
        false,
    ))
}

fn path_said(said: &str) -> &str {
    said.strip_suffix('\n').unwrap_or(said)
}

fn one_path(dir: &Path, asked: &str) -> Result<String, GitError> {
    run(dir, &["rev-parse", asked]).map(|said| path_said(&said).to_string())
}

fn one_line_each(said: &str) -> Option<[String; 3]> {
    let lines: Vec<&str> = said.strip_suffix('\n')?.split('\n').collect();
    let lines: [&str; 3] = lines.try_into().ok()?;
    Some(lines.map(str::to_string))
}

fn three_answers(dir: &Path, asked: [&str; 3]) -> Result<[String; 3], GitError> {
    let said = run(dir, &["rev-parse", asked[0], asked[1], asked[2]])?;
    match one_line_each(&said) {
        Some(answers) => Ok(answers),
        None => Ok([
            one_path(dir, asked[0])?,
            one_path(dir, asked[1])?,
            one_path(dir, asked[2])?,
        ]),
    }
}

fn absolute(dir: &Path, common: &str) -> PathBuf {
    let p = PathBuf::from(common);
    let p = if p.is_absolute() { p } else { dir.join(p) };
    p.canonicalize().unwrap_or(p)
}

fn bare(dir: &Path) -> Option<RepoInfo> {
    let asked = [
        "--is-bare-repository",
        "--absolute-git-dir",
        "--git-common-dir",
    ];
    let [is_bare, git_dir, common] = three_answers(dir, asked).ok()?;
    if is_bare != "true" || git_dir.is_empty() {
        return None;
    }
    let git_dir = PathBuf::from(git_dir);
    let common_dir = absolute(dir, &common);
    let root = git_dir.canonicalize().unwrap_or_else(|_| git_dir.clone());
    Some(found(root, git_dir, common_dir, true))
}

fn found(root: PathBuf, git_dir: PathBuf, common_dir: PathBuf, bare: bool) -> RepoInfo {
    let head = run(&root, &["rev-parse", "-q", "--verify", "HEAD^{commit}"])
        .ok()
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty());
    let branch = run(&root, &["symbolic-ref", "-q", "--short", "HEAD"])
        .ok()
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty());
    RepoInfo {
        root,
        git_dir,
        common_dir,
        head,
        branch,
        bare,
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Listed {
    Path(String),
    Submodule(String, Option<String>),
    Unreadable(String),
}

impl Listed {
    pub fn path(&self) -> &str {
        match self {
            Listed::Path(path) | Listed::Submodule(path, _) | Listed::Unreadable(path) => path,
        }
    }
}

const COULD_NOT_OPEN: &str = "warning: could not open directory '";
const END_OF_THE_NAME: &str = "': ";

pub fn parse_unreadable(warnings: &[u8]) -> Vec<Listed> {
    String::from_utf8_lossy(warnings)
        .split('\n')
        .filter_map(|line| {
            let named = line.strip_prefix(COULD_NOT_OPEN)?;
            let (folder, _) = named.rsplit_once(END_OF_THE_NAME)?;
            let folder = folder.trim_end_matches('/');
            stays_inside(folder).then(|| Listed::Unreadable(folder.to_string()))
        })
        .collect()
}

fn stays_inside(rel: &str) -> bool {
    !rel.is_empty()
        && Path::new(rel)
            .components()
            .all(|part| matches!(part, std::path::Component::Normal(_)))
}

fn holds_a_listed_path(folder: &str, listed: &[Listed]) -> bool {
    let inside = format!("{folder}/");
    let from = listed.partition_point(|other| other.path() < inside.as_str());
    listed
        .get(from)
        .is_some_and(|other| other.path().starts_with(&inside))
}

const GITLINK_MODE: &str = "160000";

fn nul_separated(out: &[u8]) -> impl Iterator<Item = String> + '_ {
    out.split(|b| *b == 0)
        .filter(|s| !s.is_empty())
        .map(|s| String::from_utf8_lossy(s).into_owned())
}

pub fn parse_staged(out: &[u8]) -> Vec<Listed> {
    nul_separated(out)
        .filter_map(|record| {
            let (about, path) = record.split_once('\t')?;
            let mut words = about.split(' ');
            let (mode, object) = (words.next()?, words.next()?);
            let path = path.to_string();
            Some(match mode == GITLINK_MODE && graph::is_object_id(object) {
                true => Listed::Submodule(path, Some(object.to_string())),
                false => Listed::Path(path),
            })
        })
        .filter(|listed| !listed.path().is_empty())
        .collect()
}

pub fn parse_untracked(out: &[u8]) -> Vec<Listed> {
    nul_separated(out)
        .map(|path| match path.strip_suffix('/') {
            Some(repository) => Listed::Submodule(repository.to_string(), None),
            None => Listed::Path(path),
        })
        .filter(|listed| !listed.path().is_empty())
        .collect()
}

fn with_warnings(mut cmd: Command) -> Result<(Vec<u8>, Vec<u8>), GitError> {
    let output = cmd
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .output()
        .map_err(|e| GitError(format!("git: {e}")))?;
    let warnings = output.stderr.clone();
    Ok((stdout_of(output)?, warnings))
}

pub fn list_files(root: &Path) -> Result<Vec<Listed>, GitError> {
    let ls = |args: &[&str]| {
        let mut cmd = git_cmd(root);
        cmd.args(args);
        with_warnings(cmd)
    };
    let (staged, untracked) = std::thread::scope(|scope| {
        let untracked = scope.spawn(|| ls(&["ls-files", "-z", "--others", "--exclude-standard"]));
        let staged = ls(&["ls-files", "-z", "--stage", "--cached"]);
        let untracked = untracked
            .join()
            .unwrap_or_else(|_| Err(GitError("git ls-files stopped".into())));
        (staged, untracked)
    });
    let (untracked, warnings) = untracked?;
    let mut listed = parse_staged(&staged?.0);
    listed.extend(parse_untracked(&untracked));
    listed.sort_by(|a, b| a.path().cmp(b.path()));
    listed.dedup_by(|a, b| a.path() == b.path());
    let unreadable: Vec<Listed> = parse_unreadable(&warnings)
        .into_iter()
        .filter(|folder| !holds_a_listed_path(folder.path(), &listed))
        .collect();
    listed.extend(unreadable);
    listed.sort_by(|a, b| a.path().cmp(b.path()));
    listed.dedup_by(|a, b| a.path() == b.path());
    Ok(listed)
}

const HERE: &str = "./";

pub fn ignored(root: &Path, paths: &[String]) -> Result<Vec<String>, GitError> {
    let mut cmd = git_cmd(root);
    cmd.args(["check-ignore", "-z", "--stdin"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    let mut child = cmd.spawn().map_err(|e| GitError(format!("git: {e}")))?;
    let input: Vec<u8> = paths
        .iter()
        .flat_map(|path| HERE.bytes().chain(path.bytes()).chain([0]))
        .collect();
    let stdin = child.stdin.take();
    let writer = std::thread::spawn(move || {
        if let Some(mut stdin) = stdin {
            let _ = std::io::Write::write_all(&mut stdin, &input);
        }
    });
    let output = child
        .wait_with_output()
        .map_err(|e| GitError(format!("git: {e}")))?;
    let _ = writer.join();
    const SOME_IGNORED: i32 = 0;
    const NONE_IGNORED: i32 = 1;
    match output.status.code() {
        Some(SOME_IGNORED | NONE_IGNORED) => Ok(nul_separated(&output.stdout)
            .filter_map(|path| path.strip_prefix(HERE).map(str::to_string))
            .collect()),
        _ => stdout_of(output).map(|_| Vec::new()),
    }
}

const SKIP_DIRS: &[&str] = &[
    ".git",
    "node_modules",
    "target",
    "__pycache__",
    ".venv",
    "venv",
    "dist",
    "build",
    ".mypy_cache",
    ".pytest_cache",
    ".tox",
    ".idea",
    ".next",
];

const WALK_DEPTH: usize = 32;
const WALK_FOLDERS: usize = 50_000;

pub fn walk_files(root: &Path, limit: usize) -> Vec<String> {
    walk(root, limit)
        .into_iter()
        .filter_map(|listed| match listed {
            Listed::Path(path) => Some(path),
            _ => None,
        })
        .collect()
}

pub fn walk(root: &Path, limit: usize) -> Vec<Listed> {
    let mut out = Vec::new();
    let mut unreadable = Vec::new();
    let mut stack = vec![(root.to_path_buf(), 1)];
    let mut folders_left = WALK_FOLDERS;
    while let Some((dir, depth)) = stack.pop() {
        if folders_left == 0 {
            break;
        }
        folders_left -= 1;
        let Ok(entries) = std::fs::read_dir(&dir) else {
            if let Some(rel) = dir
                .strip_prefix(root)
                .ok()
                .filter(|rel| *rel != Path::new(""))
            {
                unreadable.push(Listed::Unreadable(rel.to_string_lossy().into_owned()));
            }
            continue;
        };
        let mut entries: Vec<_> = entries.flatten().collect();
        entries.sort_by_key(|e| e.file_name());
        for entry in entries.into_iter().rev() {
            let name = entry.file_name().to_string_lossy().into_owned();
            let Ok(ft) = entry.file_type() else { continue };
            if ft.is_dir() {
                if name.starts_with('.')
                    || SKIP_DIRS.contains(&name.as_str())
                    || depth >= WALK_DEPTH
                {
                    continue;
                }
                stack.push((entry.path(), depth + 1));
            } else {
                if let Ok(rel) = entry.path().strip_prefix(root) {
                    out.push(rel.to_string_lossy().into_owned());
                }
                if out.len() >= limit {
                    break;
                }
            }
        }
        if out.len() >= limit {
            break;
        }
    }
    out.sort();
    let mut walked: Vec<Listed> = out.into_iter().map(Listed::Path).collect();
    walked.extend(unreadable);
    walked.sort_by(|a, b| a.path().cmp(b.path()));
    walked
}

pub fn diff_trees(root: &Path, from: &str, to: &str) -> Result<Vec<FileDiff>, GitError> {
    let out = run(
        root,
        &[
            "diff",
            "--no-color",
            "--no-ext-diff",
            "--no-textconv",
            "-M",
            "-U3",
            "--src-prefix=a/",
            "--dst-prefix=b/",
            from,
            to,
        ],
    )?;
    Ok(diff::parse(&out))
}

const DIFF_FORMAT: [&str; 7] = [
    "--no-color",
    "--no-ext-diff",
    "--no-textconv",
    "-M",
    "-U3",
    "--src-prefix=a/",
    "--dst-prefix=b/",
];

const STAGED_DIFF: &[&str] = &["--cached"];
const UNSTAGED_DIFF: &[&str] = &["--ours"];

static INDEX_COPIES: AtomicU64 = AtomicU64::new(0);

fn is_running(process: u32) -> bool {
    let Ok(pid) = libc::pid_t::try_from(process) else {
        return false;
    };
    if pid <= 0 {
        return false;
    }
    let signalled = unsafe { libc::kill(pid, 0) };
    signalled == 0 || std::io::Error::last_os_error().raw_os_error() != Some(libc::ESRCH)
}

fn process_of_copy(file_name: &str) -> Option<u32> {
    let mut parts = file_name.split('.');
    let (index, kind) = (parts.next()?, parts.next()?);
    let (process, serial) = (parts.next()?, parts.next()?);
    if index != "index" || kind.is_empty() || parts.next().is_some() {
        return None;
    }
    digits(serial)?.parse::<u64>().ok()?;
    digits(process)?.parse().ok()
}

fn digits(part: &str) -> Option<&str> {
    (!part.is_empty() && part.bytes().all(|b| b.is_ascii_digit())).then_some(part)
}

fn remove_copies_of_ended_processes(scratch: &Path) {
    let Ok(entries) = std::fs::read_dir(scratch) else {
        return;
    };
    for entry in entries.flatten() {
        let name = entry.file_name();
        let owner = name.to_str().and_then(process_of_copy);
        if owner.is_some_and(|process| !is_running(process)) {
            let _ = std::fs::remove_file(entry.path());
        }
    }
}

struct IndexCopy<'a> {
    info: &'a RepoInfo,
    path: PathBuf,
}

const OWN_FILE_MODE: u32 = 0o600;

const COPYING_CHUNK: usize = 256 * 1024;

#[derive(Debug)]
enum CopyFailed {
    Reading(String),
    Writing(std::io::Error),
}

pub const NOT_SAID_BY_GIT: &str = "codeMap could not ";

pub fn lead_for(said: &str) -> &'static str {
    match said.starts_with(NOT_SAID_BY_GIT) {
        true => "",
        false => "git: ",
    }
}

impl CopyFailed {
    fn said(self, scratch: &Path) -> GitError {
        GitError(match self {
            CopyFailed::Reading(why) => format!("{NOT_SAID_BY_GIT}read the index: {why}"),
            CopyFailed::Writing(e) => format!(
                "{NOT_SAID_BY_GIT}copy the index into {}: {e}",
                scratch.display()
            ),
        })
    }
}

fn reading(e: std::io::Error) -> CopyFailed {
    CopyFailed::Reading(e.to_string())
}

fn copy_with_its_time(theirs: &Path, ours: &Path) -> Result<(), CopyFailed> {
    use std::os::unix::fs::OpenOptionsExt;
    let mut source = match crate::contents::open_regular(theirs) {
        Ok((source, _)) => source,
        Err(Unread::Missing | Unread::NotRegular) => return Ok(()),
        Err(Unread::Failed(why)) => return Err(CopyFailed::Reading(why)),
        Err(other) => return Err(CopyFailed::Reading(other.says())),
    };
    let time = source
        .metadata()
        .and_then(|m| m.modified())
        .map_err(reading)?;
    let mut copy = std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .mode(OWN_FILE_MODE)
        .open(ours)
        .map_err(CopyFailed::Writing)?;
    let mut chunk = vec![0; COPYING_CHUNK];
    loop {
        let n = match std::io::Read::read(&mut source, &mut chunk) {
            Ok(0) => break,
            Ok(n) => n,
            Err(e) if e.kind() == std::io::ErrorKind::Interrupted => continue,
            Err(e) => return Err(reading(e)),
        };
        std::io::Write::write_all(&mut copy, &chunk[..n]).map_err(CopyFailed::Writing)?;
    }
    copy.set_modified(time).map_err(CopyFailed::Writing)
}

impl<'a> IndexCopy<'a> {
    fn new(info: &'a RepoInfo, scratch: &Path, kind: &str) -> Result<Self, GitError> {
        std::fs::create_dir_all(scratch).map_err(|e| CopyFailed::Writing(e).said(scratch))?;
        remove_copies_of_ended_processes(scratch);
        let serial = INDEX_COPIES.fetch_add(1, Ordering::Relaxed);
        let name = format!("index.{kind}.{}.{serial}", std::process::id());
        let copy = IndexCopy {
            info,
            path: scratch.join(name),
        };
        let _ = std::fs::remove_file(&copy.path);
        copy_with_its_time(&info.git_dir.join("index"), &copy.path)
            .map_err(|failed| failed.said(scratch))?;
        Ok(copy)
    }

    fn git(&self, args: &[&str]) -> Result<Vec<u8>, GitError> {
        let mut cmd = git_cmd(&self.info.root);
        cmd.env("GIT_INDEX_FILE", &self.path).args(args);
        run_cmd(cmd)
    }

    fn diff(&self, against: &[&str]) -> Result<Vec<FileDiff>, GitError> {
        let args = [&["diff"], &DIFF_FORMAT[..], against, &["--"]].concat();
        match self.git(&args) {
            Ok(out) => Ok(diff::parse(&String::from_utf8_lossy(&out))),
            Err(failed) => self.diff_around_what_git_cannot_read(against, failed),
        }
    }

    fn diff_around_what_git_cannot_read(
        &self,
        against: &[&str],
        failed: GitError,
    ) -> Result<Vec<FileDiff>, GitError> {
        let names = [
            &["diff", "--name-only", "--no-renames", "-z"],
            against,
            &["--"],
        ]
        .concat();
        let unreadable: Vec<String> = nul_separated(&self.git(&names)?)
            .filter(|rel| is_not_a_file_git_reads(&self.info.root.join(rel)))
            .collect();
        if unreadable.is_empty() {
            return Err(failed);
        }
        let left_out: Vec<String> = unreadable
            .iter()
            .map(|rel| format!(":(exclude,literal){rel}"))
            .collect();
        let mut args = [&["diff"], &DIFF_FORMAT[..], against, &["--", "."]].concat();
        args.extend(left_out.iter().map(String::as_str));
        let out = self.git(&args)?;
        let mut files = diff::parse(&String::from_utf8_lossy(&out));
        files.extend(unreadable.iter().map(|rel| diff::not_read_by_git(rel)));
        Ok(files)
    }

    fn submodules(&self) -> Vec<submodule::Entry> {
        let listed = self.git(&[
            "config",
            "-z",
            "--blob",
            ":.gitmodules",
            "--get-regexp",
            r"^submodule\..*\.path$",
        ]);
        let paths = listed
            .map(|out| submodule::paths_listed(&out))
            .unwrap_or_default();
        if paths.is_empty() {
            return Vec::new();
        }
        let mut args = vec![
            "--literal-pathspecs",
            "status",
            "--porcelain=v2",
            "-z",
            "--",
        ];
        args.extend(paths.iter().map(String::as_str));
        self.git(&args)
            .map(|out| submodule::parse_status(&out))
            .unwrap_or_default()
    }

    fn untracked(&self) -> Result<Vec<String>, GitError> {
        let out = self.git(&["ls-files", "-z", "--others", "--exclude-standard"])?;
        Ok(out
            .split(|b| *b == 0)
            .filter(|s| !s.is_empty())
            .map(|s| String::from_utf8_lossy(s).into_owned())
            .collect())
    }
}

impl Drop for IndexCopy<'_> {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.path);
    }
}

pub fn diff_head(info: &RepoInfo, scratch: &Path) -> Result<Vec<FileDiff>, GitError> {
    let index = IndexCopy::new(info, scratch, "head")?;
    let mut files = Vec::new();
    if info.head.is_some() {
        files = index.diff(&["HEAD"])?;
        for rel in index.untracked()? {
            files.push(diff::added_file(&info.root, &rel));
        }
    } else {
        for listed in list_files(&info.root)? {
            if is_a_file_or_a_link(&info.root.join(listed.path())) {
                files.push(diff::added_file(&info.root, listed.path()));
            }
        }
    }
    files.sort_by(|a, b| a.path.cmp(&b.path));
    Ok(files)
}

fn is_a_file_or_a_link(path: &Path) -> bool {
    std::fs::symlink_metadata(path).is_ok_and(|m| m.is_file() || m.file_type().is_symlink())
}

fn is_not_a_file_git_reads(path: &Path) -> bool {
    std::fs::symlink_metadata(path).is_ok_and(|m| {
        let kind = m.file_type();
        !kind.is_file() && !kind.is_symlink() && !kind.is_dir()
    })
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Status {
    pub conflicts: Vec<conflict::InConflict>,
    pub staged: Vec<FileDiff>,
    pub unstaged: Vec<FileDiff>,
    pub tip: tip::Tip,
    pub doing: Option<progress::Doing>,
}

pub fn status(info: &RepoInfo, scratch: &Path) -> Result<Status, GitError> {
    let index = IndexCopy::new(info, scratch, "status")?;
    let unmerged = conflict::parse_unmerged(&index.git(&["ls-files", "-u", "-z"])?);
    let mut staged = index.diff(STAGED_DIFF)?;
    let mut unstaged = index.diff(UNSTAGED_DIFF)?;
    let conflicts = conflict::take_conflicts(&info.root, unmerged, &mut unstaged);
    staged.retain(|file| conflicts.iter().all(|c| c.path() != file.path));
    submodule::mark(&mut staged, &mut unstaged, &index.submodules());
    for rel in index.untracked()? {
        unstaged.push(FileDiff {
            status: FileStatus::Untracked,
            ..diff::added_file(&info.root, &rel)
        });
    }
    staged.sort_by(|a, b| a.path.cmp(&b.path));
    unstaged.sort_by(|a, b| a.path.cmp(&b.path));
    Ok(Status {
        conflicts,
        staged,
        unstaged,
        tip: tip::tip(info),
        doing: progress::doing(&info.root, &info.git_dir),
    })
}

pub fn show_commit(root: &Path, sha: &str) -> Result<Vec<FileDiff>, GitError> {
    let out = run(
        root,
        &[
            "show",
            "--format=",
            "--no-color",
            "--no-ext-diff",
            "--no-textconv",
            "-M",
            "-U3",
            "--src-prefix=a/",
            "--dst-prefix=b/",
            "--first-parent",
            "--end-of-options",
            sha,
        ],
    )?;
    Ok(diff::parse(&out))
}

pub fn show_commit_paths(
    root: &Path,
    sha: &str,
    paths: &[String],
) -> Result<Vec<FileDiff>, GitError> {
    let mut args = vec!["--literal-pathspecs", "show", "--format="];
    args.extend(DIFF_FORMAT);
    args.extend(["--first-parent", "--end-of-options", sha, "--"]);
    args.extend(paths.iter().map(String::as_str));
    Ok(diff::parse(&run(root, &args)?))
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Worktree {
    pub path: PathBuf,
    pub head: Option<String>,
    pub branch: Option<String>,
    pub detached: bool,
    pub bare: bool,
    pub locked: Option<String>,
    pub prunable: Option<String>,
}

pub fn worktrees(root: &Path) -> Result<Vec<Worktree>, GitError> {
    match run(root, &["worktree", "list", "--porcelain", "-z"]) {
        Ok(out) => Ok(parse_worktrees_z(&out)),
        Err(_) => run(root, &["worktree", "list", "--porcelain"]).map(|out| parse_worktrees(&out)),
    }
}

fn reason_after(line: &str, word: &str) -> Option<String> {
    let rest = line.strip_prefix(word)?;
    (rest.is_empty() || rest.starts_with(' ')).then(|| rest.trim().to_string())
}

pub fn parse_worktrees(out: &str) -> Vec<Worktree> {
    worktrees_from_fields(out.lines())
}

pub fn parse_worktrees_z(out: &str) -> Vec<Worktree> {
    worktrees_from_fields(out.split('\0'))
}

fn worktrees_from_fields<'a>(fields: impl Iterator<Item = &'a str>) -> Vec<Worktree> {
    let mut list = Vec::new();
    let mut cur: Option<Worktree> = None;
    for line in fields {
        if let Some(path) = line.strip_prefix("worktree ") {
            if let Some(w) = cur.take() {
                list.push(w);
            }
            cur = Some(Worktree {
                path: PathBuf::from(path),
                ..Default::default()
            });
        } else if let Some(w) = cur.as_mut() {
            if let Some(head) = line.strip_prefix("HEAD ") {
                w.head = Some(head.to_string());
            } else if let Some(branch) = line.strip_prefix("branch ") {
                w.branch = Some(branch.trim_start_matches("refs/heads/").to_string());
            } else if line == "detached" {
                w.detached = true;
            } else if line == "bare" {
                w.bare = true;
            } else if let Some(why) = reason_after(line, "locked") {
                w.locked = Some(why);
            } else if let Some(why) = reason_after(line, "prunable") {
                w.prunable = Some(why);
            }
        }
    }
    if let Some(w) = cur.take() {
        list.push(w);
    }
    list
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn worktree_porcelain() {
        let out = "worktree /a/repo\nHEAD 1111\nbranch refs/heads/main\n\nworktree /a/wt\nHEAD 2222\ndetached\n\n";
        let w = parse_worktrees(out);
        assert_eq!(w.len(), 2);
        assert_eq!(w[0].branch.as_deref(), Some("main"));
        assert!(w[1].detached);
        assert_eq!(w[1].head.as_deref(), Some("2222"));
        assert!(w.iter().all(|w| w.locked.is_none() && w.prunable.is_none()));
    }

    #[test]
    fn a_locked_and_a_prunable_worktree_keep_what_git_said_about_them() {
        let out = "worktree /a/repo\nHEAD 1111\nbranch refs/heads/main\n\nworktree /a/usb\nHEAD 2222\nbranch refs/heads/usb\nlocked on a removable disk\n\nworktree /a/kept\nHEAD 3333\ndetached\nlocked\n\nworktree /a/gone\nHEAD 4444\nbranch refs/heads/gone\nprunable gitdir file points to non-existent location\n\nworktree /a/bare.git\nbare\n";
        let w = parse_worktrees(out);
        let paths: Vec<_> = w.iter().map(|w| w.path.display().to_string()).collect();
        assert_eq!(
            paths,
            ["/a/repo", "/a/usb", "/a/kept", "/a/gone", "/a/bare.git"]
        );
        assert_eq!(w[1].locked.as_deref(), Some("on a removable disk"));
        assert_eq!(w[2].locked.as_deref(), Some(""));
        assert_eq!(
            w[3].prunable.as_deref(),
            Some("gitdir file points to non-existent location")
        );
        assert_eq!((w[0].locked.as_ref(), w[0].prunable.as_ref()), (None, None));
        assert!(w[4].bare && !w[3].bare);
    }

    #[test]
    fn nul_fields_keep_a_reason_and_a_path_as_git_wrote_them() {
        let out = "worktree /a/repo\0HEAD 1111\0branch refs/heads/main\0\0\
                   worktree /a/odd\nname\0HEAD 2222\0branch refs/heads/odd\0\0\
                   worktree /a/usb\0HEAD 3333\0detached\0locked on a USB stick \u{1b}[31mred\nnext \"q\"\0\0\
                   worktree /a/gone\0HEAD 4444\0prunable gitdir file points to non-existent location\0\0";
        let w = parse_worktrees_z(out);
        let paths: Vec<_> = w.iter().map(|w| w.path.display().to_string()).collect();
        assert_eq!(paths, ["/a/repo", "/a/odd\nname", "/a/usb", "/a/gone"]);
        assert_eq!(w[1].branch.as_deref(), Some("odd"));
        assert_eq!(
            w[2].locked.as_deref(),
            Some("on a USB stick \u{1b}[31mred\nnext \"q\"")
        );
        assert!(w[2].detached);
        assert_eq!(
            w[3].prunable.as_deref(),
            Some("gitdir file points to non-existent location")
        );
    }

    #[test]
    fn the_index_names_submodules_by_their_mode_and_untracked_repositories_by_a_slash() {
        let sha = "49c30a32667e70b91b8985f10920783cef88b6d6";
        let staged = format!(
            "100644 {sha} 0\tsrc/a.rs\0160000 {sha} 0\tvendor/lib\0120000 {sha} 0\tlink\0\
             100644 {sha} 1\tboth.rs\0100644 {sha} 2\tboth.rs\0160000 nothex 0\tfake\0\
             no tab here\0160000 {sha} 0\t\0"
        );
        assert_eq!(
            parse_staged(staged.as_bytes()),
            [
                Listed::Path("src/a.rs".into()),
                Listed::Submodule("vendor/lib".into(), Some(sha.into())),
                Listed::Path("link".into()),
                Listed::Path("both.rs".into()),
                Listed::Path("both.rs".into()),
                Listed::Path("fake".into()),
            ]
        );
        let untracked = format!("new.txt\0nested/\0160000 {sha} 0\tforged\0/\0tab\there\0");
        assert_eq!(
            parse_untracked(untracked.as_bytes()),
            [
                Listed::Path("new.txt".into()),
                Listed::Submodule("nested".into(), None),
                Listed::Path(format!("160000 {sha} 0\tforged")),
                Listed::Path("tab\there".into()),
            ],
            "an untracked name that looks like an index line stays a name"
        );
    }

    #[test]
    fn a_folder_git_could_not_open_is_named_from_its_warning() {
        let warnings = "warning: could not open directory 'locked/': Permission denied\n\
             warning: could not open directory 'deep/er/': Permission denied\n\
             warning: could not open directory 'it': s/': Permission denied\n\
             warning: could not open directory '../outside/': Permission denied\n\
             warning: could not open directory '/abs/': Permission denied\n\
             warning: could not open directory '/': Permission denied\n\
             warning: could not open directory 'no end\n\
             warning: something else 'x/': Permission denied\n\
             fatal: could not open directory 'other/': Permission denied\n";
        assert_eq!(
            parse_unreadable(warnings.as_bytes()),
            [
                Listed::Unreadable("locked".into()),
                Listed::Unreadable("deep/er".into()),
                Listed::Unreadable("it': s".into()),
            ]
        );
    }

    #[test]
    fn a_folder_that_holds_listed_paths_is_not_also_a_row() {
        let listed = [
            Listed::Path("a.txt".into()),
            Listed::Path("tracked/inside.txt".into()),
            Listed::Path("trackedness".into()),
        ];
        assert!(holds_a_listed_path("tracked", &listed));
        assert!(!holds_a_listed_path("track", &listed));
        assert!(!holds_a_listed_path("a.txt", &listed));
        assert!(!holds_a_listed_path("zzz", &listed));
    }

    #[test]
    fn an_index_copy_is_named_after_the_process_that_made_it() {
        assert_eq!(process_of_copy("index.status.4242.7"), Some(4242));
        assert_eq!(process_of_copy("index.head.1.0"), Some(1));
        for other in [
            "index.status",
            "index.head",
            "index",
            "shadow.git",
            "notes.4242.7",
            "index.4242.7",
            "index.status.4242.7.lock",
            "old.index.status.4242.7",
            "index..4242.7",
            "index.status.x.7",
            "index.status.4242.x",
            "index.status.+4242.7",
            "index.status.4242.+7",
            "index.status.-1.7",
            "index.status.4242.-1",
            "index.status..7",
            "index.status.4242.",
            "index.status.42 42.7",
            "index.status.4242.7 ",
            "index.status.٤٢٤٢.7",
            "index.status.4242.٧",
            "index.status.4294967296.7",
            "index.status.4242.18446744073709551616",
        ] {
            assert_eq!(process_of_copy(other), None, "{other}");
        }
        assert!(is_running(std::process::id()));
        assert!(!is_running(0));
        assert!(!is_running(u32::MAX));
    }

    #[test]
    fn three_answers_are_taken_from_one_call_only_when_each_is_one_line() {
        let three = |said: &str| one_line_each(said).map(|lines| lines.to_vec());
        assert_eq!(
            three("/a/repo\n/a/repo/.git\n.git\n"),
            Some(vec![
                "/a/repo".to_string(),
                "/a/repo/.git".to_string(),
                ".git".to_string()
            ])
        );
        assert_eq!(three("/a/two\nlines\n/a/two\nlines/.git\n.git\n"), None);
        assert_eq!(three("/a/ends in a break\n\n/g\n.git\n"), None);
        assert_eq!(three("/a/repo\n/a/repo/.git\n"), None);
        assert_eq!(three("/a/repo\n/a/repo/.git\n.git"), None);
        assert_eq!(three(""), None);
        assert_eq!(
            three("/a/return\r\n/g\n.git\n").map(|lines| lines[0].clone()),
            Some("/a/return\r".to_string())
        );
    }

    struct Scratch(PathBuf);

    impl Scratch {
        fn new(name: &str) -> Scratch {
            let dir = std::env::temp_dir()
                .join(format!("codemap-index-copy-{name}-{}", std::process::id()));
            let _ = std::fs::remove_dir_all(&dir);
            std::fs::create_dir_all(&dir).unwrap();
            Scratch(dir)
        }
    }

    impl Drop for Scratch {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    fn mode_of(path: &Path) -> u32 {
        use std::os::unix::fs::PermissionsExt;
        std::fs::metadata(path).unwrap().permissions().mode() & 0o777
    }

    #[test]
    fn the_copy_of_a_read_only_index_is_ours_to_write_and_keeps_the_time_of_the_index() {
        use std::os::unix::fs::PermissionsExt;
        let scratch = Scratch::new("read-only");
        let theirs = scratch.0.join("index");
        std::fs::write(&theirs, b"DIRC index bytes").unwrap();
        let long_ago = std::time::UNIX_EPOCH + std::time::Duration::from_secs(1_700_000_000);
        std::fs::File::options()
            .write(true)
            .open(&theirs)
            .unwrap()
            .set_modified(long_ago)
            .unwrap();
        std::fs::set_permissions(&theirs, std::fs::Permissions::from_mode(0o444)).unwrap();
        let ours = scratch.0.join("copy");
        copy_with_its_time(&theirs, &ours).unwrap();
        assert_eq!(std::fs::read(&ours).unwrap(), b"DIRC index bytes");
        assert_eq!(mode_of(&ours), OWN_FILE_MODE);
        assert_eq!(mode_of(&theirs), 0o444);
        let time = |path: &Path| std::fs::metadata(path).unwrap().modified().unwrap();
        assert_eq!(time(&ours), long_ago);
        assert_eq!(time(&theirs), long_ago);
        assert!(matches!(
            copy_with_its_time(&theirs, &ours),
            Err(CopyFailed::Writing(_))
        ));
    }

    #[test]
    fn no_copy_is_made_of_an_index_that_is_missing_or_not_a_regular_file() {
        let scratch = Scratch::new("not-a-file");
        let ours = scratch.0.join("copy");
        copy_with_its_time(&scratch.0.join("missing"), &ours).unwrap();
        assert!(!ours.exists());
        let pipe = scratch.0.join("pipe");
        let made = Command::new("mkfifo").arg(&pipe).status().unwrap();
        assert!(made.success());
        let (tx, rx) = std::sync::mpsc::channel();
        let (from, to) = (pipe.clone(), ours.clone());
        std::thread::spawn(move || {
            let _ = tx.send(copy_with_its_time(&from, &to).is_ok());
        });
        let copied = rx.recv_timeout(std::time::Duration::from_secs(20));
        assert_eq!(copied, Ok(true), "a pipe is never opened to be read");
        assert!(!ours.exists());
    }

    #[test]
    fn an_error_codemap_met_itself_is_not_said_to_come_from_git() {
        let scratch = Scratch::new("said");
        let reading = CopyFailed::Reading("Permission denied (os error 13)".into());
        let said = reading.said(&scratch.0);
        assert_eq!(
            said.0,
            "codeMap could not read the index: Permission denied (os error 13)"
        );
        assert_eq!(lead_for(&said.0), "");
        let writing = CopyFailed::Writing(std::io::Error::from_raw_os_error(libc::ENOSPC));
        let said = writing.said(&scratch.0);
        assert!(said.0.starts_with("codeMap could not copy the index into "));
        assert!(said.0.contains(&scratch.0.display().to_string()));
        assert_eq!(lead_for(&said.0), "");
        assert_eq!(lead_for("fatal: unable to read tree"), "git: ");
    }

    #[test]
    fn a_path_git_prints_keeps_every_line_break_but_the_one_git_adds() {
        assert_eq!(path_said("/a/repo\n"), "/a/repo");
        assert_eq!(path_said("/a/two\nlines\n"), "/a/two\nlines");
        assert_eq!(path_said("/a/ends in a break\n\n"), "/a/ends in a break\n");
        assert_eq!(path_said("/a/no break"), "/a/no break");
        assert_eq!(path_said(""), "");
    }
}

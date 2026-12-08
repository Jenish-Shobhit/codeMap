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

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError};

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

fn git_cmd(cwd: &Path) -> Command {
    let mut cmd = git_cmd_that_looks_up(cwd);
    looks_no_higher_than(&mut cmd, cwd);
    cmd
}

pub(crate) fn looks_no_higher_than(cmd: &mut Command, folder: &Path) {
    if let Some(above) = folder.parent().filter(|_| folder.is_absolute()) {
        cmd.env("GIT_CEILING_DIRECTORIES", above);
    }
}

pub const POINT_GIT_ELSEWHERE: [&str; 18] = [
    "GIT_DIR",
    "GIT_WORK_TREE",
    "GIT_INDEX_FILE",
    "GIT_OBJECT_DIRECTORY",
    "GIT_ALTERNATE_OBJECT_DIRECTORIES",
    "GIT_COMMON_DIR",
    "GIT_IMPLICIT_WORK_TREE",
    "GIT_PREFIX",
    "GIT_NAMESPACE",
    "GIT_SHALLOW_FILE",
    "GIT_GRAFT_FILE",
    "GIT_REPLACE_REF_BASE",
    "GIT_NO_REPLACE_OBJECTS",
    "GIT_QUARANTINE_PATH",
    "GIT_LITERAL_PATHSPECS",
    "GIT_GLOB_PATHSPECS",
    "GIT_NOGLOB_PATHSPECS",
    "GIT_ICASE_PATHSPECS",
];

pub(crate) fn without_what_points_git_elsewhere(cmd: &mut Command) {
    for inherited in POINT_GIT_ELSEWHERE {
        cmd.env_remove(inherited);
    }
}

fn git_cmd_that_looks_up(cwd: &Path) -> Command {
    let mut cmd = Command::new("git");
    cmd.current_dir(cwd)
        .env("GIT_OPTIONAL_LOCKS", "0")
        .env("GIT_TERMINAL_PROMPT", "0")
        .env("GIT_PAGER", "cat")
        .env("LC_ALL", "C");
    without_what_points_git_elsewhere(&mut cmd);
    cmd.args(["-c", "core.quotePath=false", "-c", "color.ui=false"])
        .stdin(Stdio::null());
    cmd
}

pub const NO_HOOKS: [&str; 6] = [
    "-c",
    "core.hooksPath=/dev/null",
    "-c",
    "hook.post-index-change.enabled=false",
    "-c",
    "hook.reference-transaction.enabled=false",
];
pub const NO_LAZY_FETCH: &str = "GIT_NO_LAZY_FETCH";

fn neither_fetching_nor_running_hooks(cmd: &mut Command) {
    cmd.env(NO_LAZY_FETCH, "1").args(NO_HOOKS);
}

pub fn git_that_writes(root: &Path) -> Command {
    git_cmd(root)
}

pub fn git_in_codemaps_own_repository(cwd: &Path) -> Command {
    let mut cmd = git_cmd(cwd);
    neither_fetching_nor_running_hooks(&mut cmd);
    cmd
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Looking {
    root: PathBuf,
    objects: PathBuf,
    scratch: PathBuf,
}

impl Looking {
    pub fn at(repo: &RepoInfo, scratch: &Path) -> Looking {
        Looking {
            root: repo.root.clone(),
            objects: repo.objects_dir(),
            scratch: scratch.to_path_buf(),
        }
    }

    pub fn root(&self) -> &Path {
        &self.root
    }

    pub fn git(&self) -> Result<Command, GitError> {
        let aside = objects_aside(&self.scratch)?;
        let mut cmd = git_cmd(&self.root);
        neither_fetching_nor_running_hooks(&mut cmd);
        objects_kept_aside(&mut cmd, &aside, &self.objects);
        Ok(cmd)
    }

    pub fn run(&self, args: &[&str]) -> Result<String, GitError> {
        self.output(args)
            .map(|out| String::from_utf8_lossy(&out).into_owned())
    }

    pub fn output(&self, args: &[&str]) -> Result<Vec<u8>, GitError> {
        let mut cmd = self.git()?;
        cmd.args(args);
        self.ran(cmd)
    }

    pub fn ran(&self, cmd: Command) -> Result<Vec<u8>, GitError> {
        run_cmd(cmd).map_err(|failed| self.said_after(failed))
    }

    fn said_after(&self, failed: GitError) -> GitError {
        let codemaps_own = failed.0.starts_with(NOT_SAID_BY_GIT);
        match codemaps_own || !leaves_objects_on_a_remote(&self.objects) {
            true => failed,
            false => GitError(format!(
                "{NOT_FETCHED}\n{}{}",
                lead_for(&failed.0),
                failed.0
            )),
        }
    }
}

pub const NOT_FETCHED: &str =
    "codeMap could not read it: this partial clone may lack it, and codeMap downloads nothing";

const PROMISOR_PACK: &str = ".promisor";

fn leaves_objects_on_a_remote(objects: &Path) -> bool {
    use std::os::unix::ffi::OsStrExt;
    std::fs::read_dir(objects.join("pack")).is_ok_and(|mut packs| {
        packs.any(|pack| {
            pack.is_ok_and(|pack| {
                pack.file_name()
                    .as_bytes()
                    .ends_with(PROMISOR_PACK.as_bytes())
            })
        })
    })
}

fn objects_aside(scratch: &Path) -> Result<PathBuf, GitError> {
    let not_made = |failed: CopyFailed| failed.said_for_objects(scratch);
    let folder = private_folder(scratch).map_err(not_made)?;
    let aside = objects_kept_aside_in(&folder);
    made_while_open(&folder, || made_private(&aside)).map_err(not_made)?;
    Ok(aside)
}

pub fn run_cmd(mut cmd: Command) -> Result<Vec<u8>, GitError> {
    let output = cmd
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .output()
        .map_err(|e| not_started(&cmd, &e))?;
    stdout_of(output).map_err(|said| failed(&cmd, said))
}

fn not_started(cmd: &Command, e: &std::io::Error) -> GitError {
    its_folder_is_gone(cmd).unwrap_or_else(|| GitError(format!("{NOT_SAID_BY_GIT}run git: {e}")))
}

fn failed(cmd: &Command, said: GitError) -> GitError {
    its_folder_is_gone(cmd).unwrap_or(said)
}

fn its_folder_is_gone(cmd: &Command) -> Option<GitError> {
    cmd.get_current_dir()
        .filter(|folder| !folder.is_dir())
        .map(the_folder_is_gone)
}

pub(crate) fn the_folder_is_gone(folder: &Path) -> GitError {
    GitError(format!(
        "{NOT_SAID_BY_GIT}run git: the folder is gone · {}",
        crate::util::shown_name(&folder.to_string_lossy())
    ))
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

fn finding_the_repository(mut cmd: Command, args: &[&str]) -> Result<String, GitError> {
    neither_fetching_nor_running_hooks(&mut cmd);
    cmd.args(args);
    run_cmd(cmd).map(|out| String::from_utf8_lossy(&out).into_owned())
}

fn found_at(root: &Path, args: &[&str]) -> Result<String, GitError> {
    finding_the_repository(git_cmd(root), args)
}

fn run_looking_up(cwd: &Path, args: &[&str]) -> Result<String, GitError> {
    finding_the_repository(git_cmd_that_looks_up(cwd), args)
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

    pub fn is_the_repository(&self, opened: &RepoInfo) -> bool {
        self.root == opened.root
            && self.git_dir == opened.git_dir
            && self.common_dir == opened.common_dir
            && self.bare == opened.bare
    }
}

pub fn not_the_repository_opened(folder: &Path) -> GitError {
    GitError(format!(
        "{NOT_SAID_BY_GIT}run git: the folder is no longer the repository that was opened · {}",
        crate::util::shown_name(&folder.to_string_lossy())
    ))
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
    run_looking_up(dir, &["rev-parse", asked]).map(|said| path_said(&said).to_string())
}

fn one_line_each(said: &str) -> Option<[String; 3]> {
    let lines: Vec<&str> = said.strip_suffix('\n')?.split('\n').collect();
    let lines: [&str; 3] = lines.try_into().ok()?;
    Some(lines.map(str::to_string))
}

fn three_answers(dir: &Path, asked: [&str; 3]) -> Result<[String; 3], GitError> {
    let said = run_looking_up(dir, &["rev-parse", asked[0], asked[1], asked[2]])?;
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
    let head = found_at(&root, &["rev-parse", "-q", "--verify", "HEAD^{commit}"])
        .ok()
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty());
    let branch = found_at(&root, &["symbolic-ref", "-q", "--short", "HEAD"])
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
const SPARSE_DIRECTORY_MODE: &str = "040000";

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
            if mode == SPARSE_DIRECTORY_MODE {
                return None;
            }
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
        .map_err(|e| not_started(&cmd, &e))?;
    let warnings = output.stderr.clone();
    let out = stdout_of(output).map_err(|said| failed(&cmd, said))?;
    Ok((out, warnings))
}

pub fn list_files(looking: &Looking) -> Result<Vec<Listed>, GitError> {
    let ls = |args: &[&str]| {
        let mut cmd = looking.git()?;
        cmd.args(args);
        with_warnings(cmd)
    };
    let staged = ["ls-files", "-z", "--stage", "--cached"];
    let (staged, untracked) = std::thread::scope(|scope| {
        let untracked = scope.spawn(|| ls(&["ls-files", "-z", "--others", "--exclude-standard"]));
        let staged = ls(&[&staged[..], &["--sparse"]].concat()).or_else(|_| ls(&staged));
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

pub fn ignored(looking: &Looking, paths: &[String]) -> Result<Vec<String>, GitError> {
    let mut cmd = looking.git()?;
    cmd.args(["check-ignore", "--no-index", "-z", "--stdin"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    let mut child = cmd.spawn().map_err(|e| not_started(&cmd, &e))?;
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
        .map_err(|e| not_started(&cmd, &e))?;
    let _ = writer.join();
    const SOME_IGNORED: i32 = 0;
    const NONE_IGNORED: i32 = 1;
    match output.status.code() {
        Some(SOME_IGNORED | NONE_IGNORED) => Ok(nul_separated(&output.stdout)
            .filter_map(|path| path.strip_prefix(HERE).map(str::to_string))
            .collect()),
        _ => stdout_of(output)
            .map(|_| Vec::new())
            .map_err(|said| failed(&cmd, said)),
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

const OBJECTS_KEPT_ASIDE: &str = "objects.";

fn process_of_objects(file_name: &str) -> Option<u32> {
    digits(file_name.strip_prefix(OBJECTS_KEPT_ASIDE)?)?
        .parse()
        .ok()
}

fn owner_of(file_name: &str) -> Option<u32> {
    process_of_objects(file_name)
        .or_else(|| process_of_copy(file_name.strip_suffix(LOCK).unwrap_or(file_name)))
}

fn objects_kept_aside_in(folder: &Path) -> PathBuf {
    folder.join(format!("{OBJECTS_KEPT_ASIDE}{}", std::process::id()))
}

fn remove_entry(path: &Path) {
    match std::fs::symlink_metadata(path) {
        Ok(about) if about.is_dir() => {
            let _ = std::fs::remove_dir_all(path);
        }
        Ok(_) => {
            let _ = std::fs::remove_file(path);
        }
        Err(_) => {}
    }
}

fn remove_copies_of(folder: &Path, whose: impl Fn(u32) -> bool) {
    let Ok(entries) = std::fs::read_dir(folder) else {
        return;
    };
    for entry in entries.flatten() {
        let name = entry.file_name();
        if name.to_str().and_then(owner_of).is_some_and(&whose) {
            remove_entry(&entry.path());
        }
    }
}

fn remove_copies_of_ended_processes(scratch: &Path) {
    remove_copies_of(scratch, |process| !is_running(process));
}

const LOCK: &str = ".lock";

fn lock_of(path: &Path) -> PathBuf {
    let mut name = path.as_os_str().to_os_string();
    name.push(LOCK);
    PathBuf::from(name)
}

fn remove_with_its_lock(path: &Path) {
    let _ = std::fs::remove_file(path);
    let _ = std::fs::remove_file(lock_of(path));
}

const COPIES_FOLDER: &str = "index-copies";
const OWN_FOLDER_MODE: u32 = 0o700;

fn private_folder(scratch: &Path) -> Result<PathBuf, CopyFailed> {
    std::fs::create_dir_all(scratch).map_err(CopyFailed::Writing)?;
    let folder = scratch.join(COPIES_FOLDER);
    made_private(&folder)?;
    Ok(folder)
}

fn made_private(folder: &Path) -> Result<(), CopyFailed> {
    use std::os::unix::fs::{DirBuilderExt, PermissionsExt};
    match std::fs::DirBuilder::new()
        .mode(OWN_FOLDER_MODE)
        .create(folder)
    {
        Err(e) if e.kind() != std::io::ErrorKind::AlreadyExists => {
            return Err(CopyFailed::Writing(e))
        }
        _ => {}
    }
    let about = std::fs::symlink_metadata(folder).map_err(CopyFailed::Writing)?;
    if !about.is_dir() {
        let not_a_folder = std::io::Error::from_raw_os_error(libc::ENOTDIR);
        return Err(CopyFailed::Writing(not_a_folder));
    }
    if about.permissions().mode() & 0o777 != OWN_FOLDER_MODE {
        let own = std::fs::Permissions::from_mode(OWN_FOLDER_MODE);
        std::fs::set_permissions(folder, own).map_err(CopyFailed::Writing)?;
    }
    Ok(())
}

fn alternate_entry(objects: &Path) -> std::ffi::OsString {
    use std::os::unix::ffi::{OsStrExt, OsStringExt};
    let bytes = objects.as_os_str().as_bytes();
    if !bytes.contains(&b':') && !bytes.starts_with(b"\"") && !bytes.starts_with(b"#") {
        return objects.as_os_str().to_os_string();
    }
    let mut quoted = vec![b'"'];
    for &byte in bytes {
        if byte == b'"' || byte == b'\\' {
            quoted.push(b'\\');
        }
        quoted.push(byte);
    }
    quoted.push(b'"');
    std::ffi::OsString::from_vec(quoted)
}

fn objects_kept_aside(cmd: &mut Command, aside: &Path, borrowed: &Path) {
    cmd.env("GIT_OBJECT_DIRECTORY", aside).env(
        "GIT_ALTERNATE_OBJECT_DIRECTORIES",
        alternate_entry(borrowed),
    );
}

pub fn objects_borrowed_from(objects: &Path) -> std::ffi::OsString {
    alternate_entry(objects)
}

fn filled(file: &mut std::fs::File, chunk: &mut [u8]) -> std::io::Result<usize> {
    let mut at = 0;
    while at < chunk.len() {
        match std::io::Read::read(file, &mut chunk[at..]) {
            Ok(0) => break,
            Ok(n) => at += n,
            Err(e) if e.kind() == std::io::ErrorKind::Interrupted => continue,
            Err(e) => return Err(e),
        }
    }
    Ok(at)
}

fn same_bytes(theirs: &Path, ours: &Path) -> bool {
    let Ok((mut theirs, size)) = crate::contents::open_regular(theirs) else {
        return false;
    };
    let Ok((mut ours, our_size)) = crate::contents::open_regular(ours) else {
        return false;
    };
    if size != our_size {
        return false;
    }
    let (mut a, mut b) = (vec![0; COPYING_CHUNK], vec![0; COPYING_CHUNK]);
    loop {
        match (filled(&mut theirs, &mut a), filled(&mut ours, &mut b)) {
            (Ok(0), Ok(0)) => return true,
            (Ok(n), Ok(m)) if n == m && a[..n] == b[..m] => {}
            _ => return false,
        }
    }
}

const SHARED_INDEX: &[u8] = b"sharedindex.";

fn holds_a_shared_index(folder: &Path) -> bool {
    use std::os::unix::ffi::OsStrExt;
    std::fs::read_dir(folder).map_or(true, |mut entries| {
        entries.any(|entry| {
            entry.map_or(true, |entry| {
                entry.file_name().as_bytes().starts_with(SHARED_INDEX)
            })
        })
    })
}

fn may_be_split(info: &RepoInfo, looking: &Looking) -> bool {
    let shared_index_beside =
        holds_a_shared_index(&info.git_dir) || holds_a_shared_index(&info.common_dir);
    shared_index_beside && !git_says_the_index_is_whole(looking)
}

fn git_says_the_index_is_whole(looking: &Looking) -> bool {
    looking
        .output(&["rev-parse", "--shared-index-path"])
        .is_ok_and(|said| said.is_empty())
}

struct Kept {
    folder: PathBuf,
    copy: String,
    source: String,
}

impl Kept {
    fn copy_path(&self) -> PathBuf {
        self.folder.join(&self.copy)
    }

    fn source_path(&self) -> PathBuf {
        self.folder.join(&self.source)
    }

    fn made(folder: &Path, theirs: &Path) -> Result<Option<Kept>, CopyFailed> {
        let serial = INDEX_COPIES.fetch_add(1, Ordering::Relaxed);
        let process = std::process::id();
        let kept = Kept {
            folder: folder.to_path_buf(),
            copy: format!("index.kept.{process}.{serial}"),
            source: format!("index.source.{process}.{serial}"),
        };
        kept.remove();
        let made =
            copy_with_its_time(theirs, &kept.source_path()).and_then(|copied| match copied {
                true => copy_with_its_time(&kept.source_path(), &kept.copy_path()),
                false => Ok(false),
            });
        match made {
            Ok(true) => Ok(Some(kept)),
            Ok(false) => {
                kept.remove();
                Ok(None)
            }
            Err(failed) => {
                kept.remove();
                Err(failed)
            }
        }
    }

    fn is_current(&self, theirs: &Path) -> bool {
        let copy_is_a_file =
            std::fs::symlink_metadata(self.copy_path()).is_ok_and(|about| about.is_file());
        copy_is_a_file && same_bytes(theirs, &self.source_path())
    }

    fn remove(&self) {
        remove_with_its_lock(&self.copy_path());
        remove_with_its_lock(&self.source_path());
    }
}

#[derive(Default)]
struct Slot {
    readers: usize,
    kept: Option<Arc<Kept>>,
}

type Shelf = Arc<Mutex<Slot>>;

type ShelfKey = (PathBuf, PathBuf);

static SHELVES: Mutex<BTreeMap<ShelfKey, Shelf>> = Mutex::new(BTreeMap::new());

fn locked<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

struct Share {
    shelf: Shelf,
    kept: Arc<Kept>,
}

fn shared(shelf: &Shelf, slot: &mut Slot, kept: Arc<Kept>) -> Share {
    slot.readers += 1;
    Share {
        shelf: Arc::clone(shelf),
        kept,
    }
}

fn share_of(
    folder: &Path,
    theirs: &Path,
    info: &RepoInfo,
    looking: &Looking,
) -> Result<Option<Share>, CopyFailed> {
    let key = (folder.to_path_buf(), theirs.to_path_buf());
    let shelf = Arc::clone(locked(&SHELVES).entry(key).or_default());
    let mut slot = locked(&shelf);
    let current = slot.kept.as_ref().filter(|kept| kept.is_current(theirs));
    if let Some(kept) = current.cloned() {
        if slot.readers == 0 {
            let _ = std::fs::remove_file(lock_of(&kept.copy_path()));
        }
        return Ok(Some(shared(&shelf, &mut slot, kept)));
    }
    if slot.readers > 0 {
        return Ok(None);
    }
    if let Some(old) = slot.kept.take() {
        old.remove();
    }
    if may_be_split(info, looking) {
        return Ok(None);
    }
    let Some(kept) = made_while_open(folder, || Kept::made(folder, theirs))? else {
        return Ok(None);
    };
    let kept = Arc::new(kept);
    slot.kept = Some(Arc::clone(&kept));
    Ok(Some(shared(&shelf, &mut slot, kept)))
}

impl Drop for Share {
    fn drop(&mut self) {
        let mut slot = locked(&self.shelf);
        slot.readers = slot.readers.saturating_sub(1);
    }
}

struct Making {
    closed: bool,
    now: usize,
    folders: BTreeSet<PathBuf>,
}

static MAKING: Mutex<Making> = Mutex::new(Making {
    closed: false,
    now: 0,
    folders: BTreeSet::new(),
});

static MADE: Condvar = Condvar::new();

struct StillMaking;

impl Drop for StillMaking {
    fn drop(&mut self) {
        let mut making = locked(&MAKING);
        making.now = making.now.saturating_sub(1);
        MADE.notify_all();
    }
}

fn made_while_open<T>(
    folder: &Path,
    make: impl FnOnce() -> Result<T, CopyFailed>,
) -> Result<T, CopyFailed> {
    let still_making = {
        let mut making = locked(&MAKING);
        if making.closed {
            return Err(CopyFailed::Writing(std::io::Error::other(
                "the popup is closing",
            )));
        }
        making.now += 1;
        making.folders.insert(folder.to_path_buf());
        StillMaking
    };
    let made = make();
    drop(still_making);
    made
}

pub fn remove_this_popups_index_copies() {
    let folders = {
        let mut making = locked(&MAKING);
        making.closed = true;
        while making.now > 0 {
            making = MADE.wait(making).unwrap_or_else(PoisonError::into_inner);
        }
        std::mem::take(&mut making.folders)
    };
    remove_this_popups_copies_in(&folders);
}

pub fn remove_this_popups_index_copies_under(state: &Path) {
    let folders: BTreeSet<PathBuf> = locked(&MAKING)
        .folders
        .iter()
        .filter(|folder| folder.starts_with(state))
        .cloned()
        .collect();
    remove_this_popups_copies_in(&folders);
}

fn remove_this_popups_copies_in(folders: &BTreeSet<PathBuf>) {
    let shelves: Vec<Shelf> = locked(&SHELVES)
        .iter()
        .filter(|((folder, _), _)| folders.contains(folder))
        .map(|(_, shelf)| Arc::clone(shelf))
        .collect();
    for shelf in shelves {
        locked(&shelf).kept = None;
    }
    let this_popup = std::process::id();
    for folder in folders {
        remove_copies_of(folder, |owner| owner == this_popup);
    }
}

pub struct IndexCopiesRemovedWhenDropped;

impl Drop for IndexCopiesRemovedWhenDropped {
    fn drop(&mut self) {
        remove_this_popups_index_copies();
    }
}

const FOR_EVERY_COPY: [&str; 2] = ["-c", "core.splitIndex=false"];

const EVERY_STAT_FIELD: [&str; 6] = [
    "-c",
    "core.trustctime=true",
    "-c",
    "core.checkStat=default",
    "-c",
    "core.ignoreStat=false",
];

struct IndexCopy<'a> {
    info: &'a RepoInfo,
    looking: Looking,
    path: PathBuf,
    share: Option<Share>,
}

const OWN_FILE_MODE: u32 = 0o600;

const COPYING_CHUNK: usize = 256 * 1024;

#[derive(Debug)]
enum CopyFailed {
    Reading(String),
    Writing(std::io::Error),
}

pub const NOT_SAID_BY_GIT: &str = "codeMap could not ";

pub fn said_by_git(said: &str) -> bool {
    !said.starts_with(NOT_SAID_BY_GIT)
}

pub fn refused_by_git(said: &str) -> bool {
    said_by_git(said) || said.starts_with(NOT_FETCHED)
}

pub fn lead_for(said: &str) -> &'static str {
    match said_by_git(said) {
        true => "git: ",
        false => "",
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

    fn said_for_objects(self, scratch: &Path) -> GitError {
        let why = match self {
            CopyFailed::Reading(why) => why,
            CopyFailed::Writing(e) => e.to_string(),
        };
        GitError(format!(
            "{NOT_SAID_BY_GIT}make a folder for git's objects in {}: {why}",
            scratch.display()
        ))
    }
}

fn reading(e: std::io::Error) -> CopyFailed {
    CopyFailed::Reading(e.to_string())
}

fn copy_with_its_time(theirs: &Path, ours: &Path) -> Result<bool, CopyFailed> {
    use std::os::unix::fs::OpenOptionsExt;
    let mut source = match crate::contents::open_regular(theirs) {
        Ok((source, _)) => source,
        Err(Unread::Missing | Unread::NotRegular) => return Ok(false),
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
    copy.set_modified(time).map_err(CopyFailed::Writing)?;
    Ok(true)
}

impl<'a> IndexCopy<'a> {
    fn new(info: &'a RepoInfo, scratch: &Path, kind: &str) -> Result<Self, GitError> {
        let folder = private_folder(scratch).map_err(|failed| failed.said(scratch))?;
        remove_copies_of_ended_processes(scratch);
        remove_copies_of_ended_processes(&folder);
        let looking = Looking::at(info, scratch);
        let theirs = info.git_dir.join("index");
        match share_of(&folder, &theirs, info, &looking).map_err(|failed| failed.said(scratch))? {
            Some(share) => Ok(IndexCopy {
                info,
                looking,
                path: share.kept.copy_path(),
                share: Some(share),
            }),
            None => Self::thrown_away_after(info, &folder, looking, kind, scratch),
        }
    }

    fn thrown_away_after(
        info: &'a RepoInfo,
        folder: &Path,
        looking: Looking,
        kind: &str,
        scratch: &Path,
    ) -> Result<Self, GitError> {
        let serial = INDEX_COPIES.fetch_add(1, Ordering::Relaxed);
        let name = format!("index.{kind}.{}.{serial}", std::process::id());
        let copy = IndexCopy {
            info,
            looking,
            path: folder.join(name),
            share: None,
        };
        remove_with_its_lock(&copy.path);
        made_while_open(folder, || {
            copy_with_its_time(&info.git_dir.join("index"), &copy.path)
        })
        .map_err(|failed| failed.said(scratch))?;
        Ok(copy)
    }

    fn git(&self, args: &[&str]) -> Result<Vec<u8>, GitError> {
        let mut cmd = self.looking.git()?;
        cmd.env("GIT_INDEX_FILE", &self.path).args(FOR_EVERY_COPY);
        if self.share.is_some() {
            cmd.args(EVERY_STAT_FIELD);
        }
        cmd.args(args);
        self.looking.ran(cmd)
    }

    fn listed(&self, asked: &[&str], paths: &[&str]) -> Result<Vec<u8>, GitError> {
        let after = match paths.is_empty() {
            true => Vec::new(),
            false => [&["--"], paths].concat(),
        };
        let keeping_a_sparse_index_sparse = [&["ls-files"], asked, &["--sparse"], &after].concat();
        self.git(&keeping_a_sparse_index_sparse)
            .or_else(|_| self.git(&[&["ls-files"], asked, &after].concat()))
    }

    fn unmerged(&self) -> Result<Vec<u8>, GitError> {
        self.listed(&["-u", "-z"], &[])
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

    fn gitmodules(&self) -> Option<String> {
        match self.listed(&["--stage", "-z"], &[submodule::GITMODULES]) {
            Ok(listed) => submodule::staged_blob(&listed, submodule::GITMODULES),
            Err(_) => Some(format!(":{}", submodule::GITMODULES)),
        }
    }

    fn submodules(&self) -> Vec<submodule::Entry> {
        let Some(gitmodules) = self.gitmodules() else {
            return Vec::new();
        };
        let listed = self.git(&[
            "config",
            "-z",
            "--blob",
            &gitmodules,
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
        if self.share.is_none() {
            remove_with_its_lock(&self.path);
        }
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
        for listed in list_files(&index.looking)? {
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
    let unmerged = conflict::parse_unmerged(&index.unmerged()?);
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
        tip: tip::tip(&index.looking, info),
        doing: progress::doing(&index.looking, &info.git_dir),
    })
}

pub fn show_commit(looking: &Looking, sha: &str) -> Result<Vec<FileDiff>, GitError> {
    let out = looking.run(&[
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
    ])?;
    Ok(diff::parse(&out))
}

pub fn show_commit_paths(
    looking: &Looking,
    sha: &str,
    paths: &[String],
) -> Result<Vec<FileDiff>, GitError> {
    let mut args = vec!["--literal-pathspecs", "show", "--format="];
    args.extend(DIFF_FORMAT);
    args.extend(["--first-parent", "--end-of-options", sha, "--"]);
    args.extend(paths.iter().map(String::as_str));
    Ok(diff::parse(&looking.run(&args)?))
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

pub fn worktrees(looking: &Looking) -> Result<Vec<Worktree>, GitError> {
    match looking.run(&["worktree", "list", "--porcelain", "-z"]) {
        Ok(out) => Ok(parse_worktrees_z(&out)),
        Err(_) => looking
            .run(&["worktree", "list", "--porcelain"])
            .map(|out| parse_worktrees(&out)),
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
             040000 {sha} 0\tnot/checked/out/\0no tab here\0160000 {sha} 0\t\0"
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

    #[test]
    fn git_that_cannot_start_says_so_once_in_codemaps_own_words() {
        let scratch = Scratch::new("gone");
        let gone = scratch.0.join("r\u{202e}x");
        let opened = RepoInfo {
            root: gone.clone(),
            ..a_git_folder(&scratch, b"DIRC")
        };
        let said = Looking::at(&opened, &scratch.0)
            .run(&["status"])
            .unwrap_err();
        let shown = crate::util::shown_name(&gone.to_string_lossy());
        assert!(shown.ends_with("/r·x"), "{shown}");
        assert_eq!(
            said.0,
            format!("codeMap could not run git: the folder is gone · {shown}")
        );
        assert_eq!(lead_for(&said.0), "");

        let mut nowhere = git_cmd(&scratch.0);
        nowhere.env("PATH", scratch.0.join("no-programs-here"));
        let said = run_cmd(nowhere).unwrap_err();
        assert!(said.0.starts_with("codeMap could not run git: "), "{said}");
        assert!(!said.0.contains("the folder is gone"), "{said}");
        assert_eq!(lead_for(&said.0), "");
    }

    fn a_git_that_says(scratch: &Scratch, name: &str, script: &str) -> std::ffi::OsString {
        use std::os::unix::fs::PermissionsExt;
        let programs = scratch.0.join(name);
        std::fs::create_dir_all(&programs).unwrap();
        let fake = programs.join("git");
        std::fs::write(&fake, script).unwrap();
        std::fs::set_permissions(&fake, std::fs::Permissions::from_mode(0o755)).unwrap();
        std::env::join_paths([programs, PathBuf::from("/bin"), PathBuf::from("/usr/bin")]).unwrap()
    }

    #[test]
    fn git_whose_folder_goes_while_it_runs_says_the_folder_is_gone_not_what_git_said() {
        let scratch = Scratch::new("goes-while-it-runs");
        let goes = a_git_that_says(
            &scratch,
            "goes",
            "#!/bin/sh\nrm -rf \"$PWD\"\necho 'fatal: Unable to read current working directory' >&2\nexit 128\n",
        );
        let in_a_folder = |name: &str, programs: &std::ffi::OsString| {
            let folder = scratch.0.join(name);
            std::fs::create_dir_all(&folder).unwrap();
            let mut cmd = git_cmd(&folder);
            cmd.env("PATH", programs).arg("status");
            (folder, cmd)
        };
        let (folder, cmd) = in_a_folder("read", &goes);
        assert_eq!(run_cmd(cmd).unwrap_err(), the_folder_is_gone(&folder));
        let (folder, cmd) = in_a_folder("listed", &goes);
        assert_eq!(with_warnings(cmd).unwrap_err(), the_folder_is_gone(&folder));

        let refuses = a_git_that_says(
            &scratch,
            "refuses",
            "#!/bin/sh\necho 'fatal: bad object HEAD' >&2\nexit 128\n",
        );
        let (folder, cmd) = in_a_folder("stays", &refuses);
        let said = run_cmd(cmd).unwrap_err();
        assert!(folder.is_dir());
        assert_eq!(said.0, "fatal: bad object HEAD");
        assert_eq!(lead_for(&said.0), "git: ");
        assert!(said_by_git(&said.0));
        assert!(!said_by_git(&the_folder_is_gone(&folder).0));
    }

    #[test]
    fn a_partial_clone_whose_folder_is_gone_says_only_that_the_folder_is_gone() {
        let scratch = Scratch::new("partial-gone");
        let partial = a_git_folder(&scratch, b"DIRC");
        let packs = partial.objects_dir().join("pack");
        std::fs::create_dir_all(&packs).unwrap();
        std::fs::write(packs.join("pack-0123.promisor"), b"").unwrap();
        let opened = |name: &str| {
            let root = scratch.0.join(name);
            std::fs::create_dir_all(&root).unwrap();
            let repo = RepoInfo {
                root: root.clone(),
                ..partial.clone()
            };
            (root, Looking::at(&repo, &scratch.0))
        };
        let goes = a_git_that_says(
            &scratch,
            "goes",
            "#!/bin/sh\nrm -rf \"$PWD\"\necho 'fatal: Unable to read current working directory' >&2\nexit 128\n",
        );
        let refuses = a_git_that_says(
            &scratch,
            "refuses",
            "#!/bin/sh\necho 'fatal: bad object HEAD' >&2\nexit 128\n",
        );
        let ran_with = |looking: &Looking, programs: &std::ffi::OsString| {
            let mut cmd = looking.git().unwrap();
            cmd.env("PATH", programs).arg("status");
            looking.ran(cmd).unwrap_err()
        };

        let (root, looking) = opened("goes-while-it-runs");
        assert_eq!(ran_with(&looking, &goes), the_folder_is_gone(&root));

        let (root, looking) = opened("gone-before");
        std::fs::remove_dir_all(&root).unwrap();
        let said = looking.run(&["status"]).unwrap_err();
        assert_eq!(said, the_folder_is_gone(&root));
        assert_eq!(lead_for(&said.0), "");
        assert!(!refused_by_git(&said.0));

        let (_, looking) = opened("stays");
        let said = ran_with(&looking, &refuses);
        assert_eq!(
            said.0,
            format!("{NOT_FETCHED}\ngit: fatal: bad object HEAD")
        );
        assert!(refused_by_git(&said.0));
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
        assert!(copy_with_its_time(&theirs, &ours).unwrap());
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
        assert!(!copy_with_its_time(&scratch.0.join("missing"), &ours).unwrap());
        assert!(!ours.exists());
        let pipe = scratch.0.join("pipe");
        let made = Command::new("mkfifo").arg(&pipe).status().unwrap();
        assert!(made.success());
        let (tx, rx) = std::sync::mpsc::channel();
        let (from, to) = (pipe.clone(), ours.clone());
        std::thread::spawn(move || {
            let _ = tx.send(copy_with_its_time(&from, &to).ok());
        });
        let copied = rx.recv_timeout(std::time::Duration::from_secs(20));
        assert_eq!(copied, Ok(Some(false)), "a pipe is never opened to be read");
        assert!(!ours.exists());
    }

    #[test]
    fn only_the_same_bytes_count_as_the_same_index_whatever_the_size_and_the_time() {
        let scratch = Scratch::new("same-bytes");
        let at = |name: &str, bytes: &[u8]| {
            let path = scratch.0.join(name);
            std::fs::write(&path, bytes).unwrap();
            std::fs::File::options()
                .write(true)
                .open(&path)
                .unwrap()
                .set_modified(std::time::UNIX_EPOCH + std::time::Duration::from_secs(1))
                .unwrap();
            path
        };
        let long: Vec<u8> = (0..3 * COPYING_CHUNK + 7)
            .map(|n| (n % 251) as u8)
            .collect();
        let mut late_change = long.clone();
        late_change[2 * COPYING_CHUNK + 3] ^= 1;
        let theirs = at("theirs", &long);
        assert!(same_bytes(&theirs, &at("same", &long)));
        assert!(!same_bytes(&theirs, &at("late-change", &late_change)));
        assert!(!same_bytes(
            &theirs,
            &at("shorter", &long[..long.len() - 1])
        ));
        assert!(!same_bytes(&theirs, &scratch.0.join("missing")));
        assert!(!same_bytes(&scratch.0.join("missing"), &theirs));
        assert!(!same_bytes(&theirs, &scratch.0));
        assert!(same_bytes(&at("empty", b""), &at("empty too", b"")));
    }

    #[test]
    fn the_folder_of_index_copies_is_made_private_and_must_be_a_folder() {
        use std::os::unix::fs::PermissionsExt;
        let scratch = Scratch::new("private-folder");
        let made = private_folder(&scratch.0.join("deeper")).unwrap();
        assert_eq!(made, scratch.0.join("deeper").join(COPIES_FOLDER));
        assert_eq!(mode_of(&made), OWN_FOLDER_MODE);
        std::fs::set_permissions(&made, std::fs::Permissions::from_mode(0o755)).unwrap();
        assert_eq!(
            mode_of(&private_folder(&scratch.0.join("deeper")).unwrap()),
            OWN_FOLDER_MODE
        );
        let elsewhere = scratch.0.join("elsewhere");
        std::fs::create_dir_all(&elsewhere).unwrap();
        std::os::unix::fs::symlink(&elsewhere, scratch.0.join(COPIES_FOLDER)).unwrap();
        assert!(matches!(
            private_folder(&scratch.0),
            Err(CopyFailed::Writing(e)) if e.raw_os_error() == Some(libc::ENOTDIR)
        ));
    }

    fn a_git_folder(scratch: &Scratch, index: &[u8]) -> RepoInfo {
        let git_dir = scratch.0.join("git");
        std::fs::create_dir_all(&git_dir).unwrap();
        std::fs::write(git_dir.join("index"), index).unwrap();
        RepoInfo {
            root: scratch.0.clone(),
            git_dir: git_dir.clone(),
            common_dir: git_dir,
            head: None,
            branch: None,
            bare: false,
        }
    }

    fn shared_in_another_thread(info: &RepoInfo, folder: &Path) -> Option<PathBuf> {
        let (info, folder) = (info.clone(), folder.to_path_buf());
        std::thread::spawn(move || {
            let theirs = info.git_dir.join("index");
            let looking = Looking::at(&info, folder.parent().unwrap());
            let share = share_of(&folder, &theirs, &info, &looking).unwrap();
            share.map(|share| share.kept.copy_path())
        })
        .join()
        .unwrap()
    }

    #[test]
    fn readers_share_a_current_copy_and_one_that_finds_the_index_changed_under_it_gets_its_own() {
        let scratch = Scratch::new("shares");
        let info = a_git_folder(&scratch, b"DIRC one");
        let folder = private_folder(&scratch.0).unwrap();
        let theirs = info.git_dir.join("index");
        let first = share_of(&folder, &theirs, &info, &Looking::at(&info, &scratch.0))
            .unwrap()
            .unwrap();
        let old_copy = first.kept.copy_path();
        assert_eq!(std::fs::read(&old_copy).unwrap(), b"DIRC one");
        let second = share_of(&folder, &theirs, &info, &Looking::at(&info, &scratch.0))
            .unwrap()
            .unwrap();
        assert_eq!(second.kept.copy_path(), old_copy);
        assert_eq!(
            shared_in_another_thread(&info, &folder),
            Some(old_copy.clone())
        );
        std::fs::write(&theirs, b"DIRC two").unwrap();
        assert_eq!(shared_in_another_thread(&info, &folder), None);
        assert!(
            share_of(&folder, &theirs, &info, &Looking::at(&info, &scratch.0))
                .unwrap()
                .is_none()
        );
        assert_eq!(std::fs::read(&old_copy).unwrap(), b"DIRC one");
        drop(first);
        assert_eq!(shared_in_another_thread(&info, &folder), None);
        drop(second);
        let new_copy = shared_in_another_thread(&info, &folder).unwrap();
        assert_ne!(new_copy, old_copy);
        assert_eq!(std::fs::read(&new_copy).unwrap(), b"DIRC two");
        assert!(!old_copy.exists());
    }

    #[test]
    fn no_copy_is_kept_of_a_missing_index_or_beside_a_shared_index() {
        let scratch = Scratch::new("not-kept");
        let info = a_git_folder(&scratch, b"DIRC");
        let folder = private_folder(&scratch.0).unwrap();
        let theirs = info.git_dir.join("index");
        let shared_index = info.git_dir.join("sharedindex.0123");
        std::fs::write(&shared_index, b"").unwrap();
        assert!(
            share_of(&folder, &theirs, &info, &Looking::at(&info, &scratch.0))
                .unwrap()
                .is_none()
        );
        std::fs::remove_file(&shared_index).unwrap();
        std::fs::remove_file(&theirs).unwrap();
        assert!(
            share_of(&folder, &theirs, &info, &Looking::at(&info, &scratch.0))
                .unwrap()
                .is_none()
        );
        let kept: Vec<_> = std::fs::read_dir(&folder)
            .unwrap()
            .flatten()
            .map(|entry| entry.file_name().to_string_lossy().into_owned())
            .filter(|name| !name.starts_with(OBJECTS_KEPT_ASIDE))
            .collect();
        assert_eq!(kept, Vec::<String>::new());
        std::fs::write(&theirs, b"DIRC").unwrap();
        assert!(
            share_of(&folder, &theirs, &info, &Looking::at(&info, &scratch.0))
                .unwrap()
                .is_some()
        );
    }

    #[test]
    fn a_copy_of_an_ended_process_is_removed_with_its_lock() {
        let scratch = Scratch::new("ended-lock");
        let ended = u32::MAX;
        let ours = std::process::id();
        let names = [
            format!("index.kept.{ended}.1"),
            format!("index.kept.{ended}.1.lock"),
            format!("index.source.{ended}.1"),
            format!("index.kept.{ours}.1.lock"),
            format!("index.kept.{ended}.1.lock.lock"),
        ];
        for name in &names {
            std::fs::write(scratch.0.join(name), b"x").unwrap();
        }
        remove_copies_of_ended_processes(&scratch.0);
        let mut left: Vec<String> = std::fs::read_dir(&scratch.0)
            .unwrap()
            .flatten()
            .map(|entry| entry.file_name().to_string_lossy().into_owned())
            .collect();
        left.sort();
        let mut kept = vec![names[3].clone(), names[4].clone()];
        kept.sort();
        assert_eq!(left, kept);
    }

    #[test]
    fn every_file_and_folder_a_popup_makes_is_known_by_its_process() {
        assert_eq!(owner_of("index.kept.12.3"), Some(12));
        assert_eq!(owner_of("index.source.12.3"), Some(12));
        assert_eq!(owner_of("index.status.12.3"), Some(12));
        assert_eq!(owner_of("index.kept.12.3.lock"), Some(12));
        assert_eq!(owner_of("objects.12"), Some(12));
        for other in [
            "objects",
            "objects.",
            "objects.12.3",
            "objects.12.lock",
            "objects.x",
            "objects.+12",
            "objects.4294967296",
            "old.objects.12",
            "index-copies",
            "index.kept.12.3.lock.lock",
            "notes.txt",
        ] {
            assert_eq!(owner_of(other), None, "{other}");
        }
    }

    #[test]
    fn a_folder_of_objects_is_handed_to_git_so_it_reads_the_whole_path() {
        use std::ffi::OsString;
        let entry = |path: &str| alternate_entry(Path::new(path));
        assert_eq!(
            entry("/repo/.git/objects"),
            OsString::from("/repo/.git/objects")
        );
        assert_eq!(
            entry("/a:b/.git/objects"),
            OsString::from("\"/a:b/.git/objects\"")
        );
        assert_eq!(entry("#repo/objects"), OsString::from("\"#repo/objects\""));
        assert_eq!(entry("\"q\\b:c"), OsString::from("\"\\\"q\\\\b:c\""));
        assert_eq!(entry("/plain\\back"), OsString::from("/plain\\back"));
    }

    #[test]
    fn closing_removes_every_copy_of_this_popup_also_one_a_read_still_uses() {
        let scratch = Scratch::new("closing");
        let info = a_git_folder(&scratch, b"DIRC one");
        let folder = private_folder(&scratch.0).unwrap();
        let aside = objects_kept_aside_in(&folder);
        made_while_open(&folder, || made_private(&aside)).unwrap();
        std::fs::create_dir_all(aside.join("ab")).unwrap();
        std::fs::write(aside.join("ab").join("cdef"), b"an object").unwrap();
        let theirs = info.git_dir.join("index");
        let in_use = share_of(&folder, &theirs, &info, &Looking::at(&info, &scratch.0))
            .unwrap()
            .unwrap();
        let ours = std::process::id();
        let other = u32::MAX;
        let lock = format!("{}.lock", in_use.kept.copy);
        let others = [
            format!("index.kept.{other}.1"),
            "notes.txt".to_string(),
            format!("objects.{other}"),
        ];
        for name in [
            format!("index.status.{ours}.7"),
            format!("index.head.{ours}.8.lock"),
            lock,
        ]
        .iter()
        .chain(&others)
        {
            std::fs::write(folder.join(name), b"x").unwrap();
        }
        remove_this_popups_index_copies_under(&scratch.0);
        let mut left: Vec<String> = std::fs::read_dir(&folder)
            .unwrap()
            .flatten()
            .map(|entry| entry.file_name().to_string_lossy().into_owned())
            .collect();
        left.sort();
        assert_eq!(left, others);
        drop(in_use);
        let again = share_of(&folder, &theirs, &info, &Looking::at(&info, &scratch.0))
            .unwrap()
            .unwrap();
        assert_eq!(std::fs::read(again.kept.copy_path()).unwrap(), b"DIRC one");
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

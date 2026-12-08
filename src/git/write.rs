use std::ffi::OsStr;
use std::io::Write;
use std::os::unix::ffi::OsStrExt;
use std::path::Path;
use std::process::{Command, Output, Stdio};

use super::names;
use super::on_disk::{self, Blocked, Kind, Stop};
use super::{
    diff, git_that_writes, run_cmd, stdout_of, FileDiff, FileStatus, GitError, Hunk, Looking,
    DIFF_FORMAT, STAGED_DIFF, UNSTAGED_DIFF,
};
use crate::util;

fn on_paths(mut cmd: Command, args: &[&str], paths: &[&str]) -> Command {
    cmd.arg("--literal-pathspecs")
        .args(args)
        .arg("--")
        .args(paths);
    cmd
}

fn literal(path: &str) -> String {
    format!(":(literal){path}")
}

fn nothing_inside(path: &str) -> String {
    format!(":(exclude,literal){path}/")
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Reads {
    IndexOnly,
    TheFolder,
}

fn on_these_entries_only(root: &Path, args: &[&str], file: &FileDiff, reads: Reads) -> Command {
    let names = both_names(file);
    let mut cmd = git_that_writes(root);
    cmd.args(args)
        .arg("--")
        .args(names.iter().map(|n| literal(n)));
    let refused_beside_a_link =
        |name: &str| reads == Reads::TheFolder && kind_now(root, name) == Some(Kind::Link);
    if !git_keeps_it_as_one_entry(file) {
        cmd.args(
            names
                .iter()
                .filter(|n| !n.ends_with('/') && !refused_beside_a_link(n))
                .map(|n| nothing_inside(n)),
        );
    }
    cmd
}

fn both_names(file: &FileDiff) -> Vec<&str> {
    std::iter::once(file.path.as_str())
        .chain(file.old_path.as_deref())
        .collect()
}

fn git_keeps_it_as_one_entry(file: &FileDiff) -> bool {
    file.submodule.is_some() || [file.modes.old, file.modes.new].contains(&Some(diff::SUBMODULE))
}

fn has_commits(looking: &Looking) -> bool {
    looking
        .run(&["rev-parse", "-q", "--verify", "HEAD^{commit}"])
        .is_ok()
}

fn refused(why: Option<String>) -> Result<(), GitError> {
    why.map_or(Ok(()), |why| Err(GitError(why)))
}

fn now_a_folder(path: &str, then: &str) -> String {
    let now = if path.ends_with('/') { "" } else { " now" };
    format!("{} is a folder{now} · {then}", util::shown_name(path))
}

fn kind_now(root: &Path, path: &str) -> Option<Kind> {
    let parts = on_disk::parts_of(path)?;
    on_disk::reach(root, &parts).ok()?.kind().ok()?
}

fn index_lists(looking: &Looking, pathspecs: &[String]) -> Result<bool, GitError> {
    let mut cmd = looking.git()?;
    cmd.args(["ls-files", "-z", "--"]).args(pathspecs);
    Ok(!looking.ran(cmd)?.is_empty())
}

fn folders_above(path: &str) -> Vec<String> {
    let parts = on_disk::parts_of(path).unwrap_or_default();
    (1..parts.len()).map(|n| parts[..n].join("/")).collect()
}

fn entries_in_the_way(
    looking: &Looking,
    path: &str,
    verb: &str,
) -> Result<Option<String>, GitError> {
    let mine = path.trim_end_matches('/');
    if index_lists(looking, &[literal(&format!("{mine}/"))])? {
        return Ok(Some(format!(
            "{} is a folder in the index · {verb} the files in it first",
            util::shown_name(mine)
        )));
    }
    for above in folders_above(mine) {
        if index_lists(looking, &[literal(&above), nothing_inside(&above)])? {
            let above = util::shown_name(&above);
            return Ok(Some(format!(
                "{above} is a file in the index · {verb} {above} first"
            )));
        }
    }
    Ok(None)
}

fn one_file(path: &str, other: &str, then: &str) -> String {
    let (path, other) = (util::shown_name(path), util::shown_name(other));
    format!("{path} and {other} are one file on this disk · {then}")
}

fn same_file_in_the_index(looking: &Looking, path: &str) -> Result<Option<String>, GitError> {
    let mine = path.trim_end_matches('/');
    let here = looking.root().join(mine);
    let listed = looking.output(&["ls-files", "-z"])?;
    let found = listed
        .split(|b| *b == 0)
        .filter(|name| !name.is_empty() && *name != mine.as_bytes())
        .find(|name| {
            on_disk::may_name_one_file(&String::from_utf8_lossy(name), mine)
                && on_disk::same_entry(&here, &looking.root().join(OsStr::from_bytes(name)))
        });
    Ok(found.map(|name| String::from_utf8_lossy(name).into_owned()))
}

fn shares_its_file(looking: &Looking, path: &str, then: &str) -> Option<String> {
    match same_file_in_the_index(looking, path) {
        Ok(found) => found.map(|other| one_file(path, &other, then)),
        Err(e) => Some(e.0),
    }
}

const STAGING_ONE: &str = "staging one would stage the other's text";
const DISCARDING_ONE: &str = "discarding one would overwrite the other";
const DELETING_ONE: &str = "deleting one would delete the other";

fn every_name_git_has(looking: &Looking) -> Result<Vec<u8>, GitError> {
    let mut listed = looking.output(&[
        "ls-files",
        "-z",
        "--cached",
        "--others",
        "--exclude-standard",
    ])?;
    if let Ok(names) = looking.output(&["ls-tree", "-r", "-z", "--name-only", "HEAD"]) {
        listed.push(0);
        listed.extend(names);
    }
    Ok(listed)
}

fn exact_name_stops_at(looking: &Looking, shown: &str) -> Option<String> {
    if !names::may_stand_for_another(shown) {
        return None;
    }
    match every_name_git_has(looking) {
        Ok(listed) if names::another_reads_the_same(&listed, shown) => {
            Some(names::not_exact(shown))
        }
        Ok(_) => None,
        Err(e) => Some(e.0),
    }
}

pub fn exact_names_stop_at(looking: &Looking, file: &FileDiff) -> Option<String> {
    both_names(file)
        .into_iter()
        .find_map(|name| exact_name_stops_at(looking, name))
}

fn is_a_repository_of_its_own(root: &Path, path: &str) -> bool {
    std::fs::symlink_metadata(root.join(path).join(".git")).is_ok()
}

fn stage_name_stops_at(looking: &Looking, file: &FileDiff, name: &str) -> Option<String> {
    let kind = kind_now(looking.root(), name);
    if name.ends_with('/') && kind.is_some() && !is_a_repository_of_its_own(looking.root(), name) {
        return Some(format!(
            "{} is no longer a repository of its own · codeMap will not stage a folder",
            util::shown_name(name)
        ));
    }
    let a_deletion = file.status == FileStatus::Deleted;
    if kind == Some(Kind::Folder) && !git_keeps_it_as_one_entry(file) && !a_deletion {
        return Some(now_a_folder(name, "codeMap will not stage a folder"));
    }
    if file.status == FileStatus::Untracked {
        match entries_in_the_way(looking, name, "stage") {
            Ok(None) => {}
            Ok(Some(why)) => return Some(why),
            Err(e) => return Some(e.0),
        }
    }
    match kind {
        Some(Kind::File | Kind::Link) => shares_its_file(looking, name, STAGING_ONE),
        _ => None,
    }
}

pub fn stage_stops_at(looking: &Looking, file: &FileDiff) -> Option<String> {
    exact_names_stop_at(looking, file).or_else(|| {
        both_names(file)
            .into_iter()
            .find_map(|name| stage_name_stops_at(looking, file, name))
    })
}

pub fn stage_file(looking: &Looking, file: &FileDiff) -> Result<(), GitError> {
    refused(stage_stops_at(looking, file))?;
    run_cmd(on_these_entries_only(
        looking.root(),
        &["add", "-A"],
        file,
        Reads::TheFolder,
    ))
    .map(drop)
}

fn put_back_by_unstaging(file: &FileDiff) -> Option<&str> {
    match file.status {
        FileStatus::Deleted => Some(&file.path),
        FileStatus::Renamed => file.old_path.as_deref(),
        _ => None,
    }
}

pub fn unstage_stops_at(looking: &Looking, file: &FileDiff) -> Option<String> {
    if let Some(why) = exact_names_stop_at(looking, file) {
        return Some(why);
    }
    let name = put_back_by_unstaging(file)?;
    entries_in_the_way(looking, name, "unstage").unwrap_or_else(|e| Some(e.0))
}

pub fn unstage_file(looking: &Looking, file: &FileDiff) -> Result<(), GitError> {
    refused(exact_names_stop_at(looking, file))?;
    if !has_commits(looking) {
        let unstaging = on_paths(
            git_that_writes(looking.root()),
            &["rm", "--cached", "-q"],
            &[&file.path],
        );
        return run_cmd(unstaging).map(drop);
    }
    refused(unstage_stops_at(looking, file))?;
    run_cmd(on_these_entries_only(
        looking.root(),
        &["restore", "--staged"],
        file,
        Reads::IndexOnly,
    ))
    .map(drop)
}

pub fn resolve_stops_at(looking: &Looking, file: &FileDiff) -> Option<String> {
    if let Some(why) = exact_names_stop_at(looking, file) {
        return Some(why);
    }
    match kind_now(looking.root(), &file.path) {
        Some(Kind::Folder) if !git_keeps_it_as_one_entry(file) => Some(now_a_folder(
            &file.path,
            "codeMap will not mark a folder as resolved",
        )),
        Some(Kind::File | Kind::Link) => shares_its_file(looking, &file.path, STAGING_ONE),
        _ => None,
    }
}

pub fn resolve_file(looking: &Looking, file: &FileDiff) -> Result<(), GitError> {
    refused(resolve_stops_at(looking, file))?;
    run_cmd(on_these_entries_only(
        looking.root(),
        &["add", "-A"],
        file,
        Reads::TheFolder,
    ))
    .map(drop)
}

pub fn takes_hunks(file: &FileDiff) -> bool {
    file.status == FileStatus::Modified && !file.binary && !file.hunks.is_empty()
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Onto {
    OldSide,
    NewSide,
}

fn starts_with_any(line: &[u8], prefixes: &[&[u8]]) -> bool {
    prefixes.iter().any(|p| line.starts_with(p))
}

fn after_ranges(hunk_header: &[u8]) -> &[u8] {
    let close = b" @@";
    hunk_header
        .windows(close.len())
        .position(|w| w == close)
        .map(|at| &hunk_header[at + close.len()..])
        .unwrap_or(b"\n")
}

pub fn lone_hunk_patch(raw: &[u8], shown: &Hunk, onto: Onto) -> Option<Vec<u8>> {
    let files = diff::parse(&String::from_utf8_lossy(raw));
    let [file] = files.as_slice() else {
        return None;
    };
    let at = file.hunks.iter().position(|h| h == shown)?;
    let mut patch = Vec::new();
    let mut hunks: Vec<Vec<&[u8]>> = Vec::new();
    for line in raw.split_inclusive(|b| *b == b'\n') {
        if line.starts_with(b"@@ ") {
            hunks.push(vec![line]);
        } else if let Some(hunk) = hunks.last_mut() {
            hunk.push(line);
        } else if starts_with_any(line, &[b"diff --git ", b"--- ", b"+++ "]) {
            patch.extend_from_slice(line);
        }
    }
    if hunks.len() != file.hunks.len() {
        return None;
    }
    let grown_above: i64 = file.hunks[..at]
        .iter()
        .map(|h| i64::from(h.new_lines) - i64::from(h.old_lines))
        .sum();
    let (old_start, new_start) = match onto {
        Onto::OldSide => (
            i64::from(shown.old_start),
            i64::from(shown.new_start) - grown_above,
        ),
        Onto::NewSide => (
            i64::from(shown.old_start) + grown_above,
            i64::from(shown.new_start),
        ),
    };
    if old_start < 0 || new_start < 0 {
        return None;
    }
    let (header, body) = hunks[at].split_first()?;
    patch.extend_from_slice(
        format!(
            "@@ -{old_start},{} +{new_start},{} @@",
            shown.old_lines, shown.new_lines
        )
        .as_bytes(),
    );
    patch.extend_from_slice(after_ranges(header));
    for line in body {
        patch.extend_from_slice(line);
    }
    if !patch.ends_with(b"\n") {
        patch.push(b'\n');
    }
    Some(patch)
}

fn feed(mut cmd: Command, input: &[u8]) -> Result<(), GitError> {
    let mut child = cmd
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|e| GitError(format!("git: {e}")))?;
    let sent = match child.stdin.take() {
        Some(mut stdin) => stdin.write_all(input),
        None => Ok(()),
    };
    let output = child
        .wait_with_output()
        .map_err(|e| GitError(format!("git: {e}")))?;
    stdout_of(output)?;
    sent.map_err(|e| GitError(format!("git: {e}")))
}

struct HunkWrite<'a> {
    read: &'a [&'a str],
    onto: Onto,
    apply: &'a [&'a str],
}

fn write_hunk(
    looking: &Looking,
    file: &FileDiff,
    hunk: usize,
    how: HunkWrite,
) -> Result<(), GitError> {
    refused(exact_names_stop_at(looking, file))?;
    let name = util::shown_name(&file.path);
    let shown = file
        .hunks
        .get(hunk)
        .filter(|_| takes_hunks(file))
        .ok_or_else(|| GitError(format!("{name} has no hunk to take on its own")))?;
    let read = [&["diff"], &DIFF_FORMAT[..], how.read].concat();
    let raw = looking.ran(on_paths(looking.git()?, &read, &[&file.path]))?;
    let patch = lone_hunk_patch(&raw, shown, how.onto)
        .ok_or_else(|| GitError(format!("{name} changed since this diff was read")))?;
    let mut apply = git_that_writes(looking.root());
    apply
        .arg("apply")
        .args(how.apply)
        .args(["--whitespace=nowarn", "-"]);
    feed(apply, &patch)
}

pub fn stage_hunk(looking: &Looking, file: &FileDiff, hunk: usize) -> Result<(), GitError> {
    refused(exact_names_stop_at(looking, file))?;
    refused(shares_its_file(looking, &file.path, STAGING_ONE))?;
    let how = HunkWrite {
        read: UNSTAGED_DIFF,
        onto: Onto::OldSide,
        apply: &["--cached"],
    };
    write_hunk(looking, file, hunk, how)
}

pub fn unstage_hunk(looking: &Looking, file: &FileDiff, hunk: usize) -> Result<(), GitError> {
    let how = HunkWrite {
        read: STAGED_DIFF,
        onto: Onto::NewSide,
        apply: &["--cached", "--reverse"],
    };
    write_hunk(looking, file, hunk, how)
}

pub fn discard_hunk_stops_at(looking: &Looking, file: &FileDiff) -> Option<String> {
    exact_names_stop_at(looking, file)
        .or_else(|| shares_its_file(looking, &file.path, DISCARDING_ONE))
}

pub fn discard_hunk(looking: &Looking, file: &FileDiff, hunk: usize) -> Result<(), GitError> {
    refused(discard_hunk_stops_at(looking, file))?;
    let how = HunkWrite {
        read: UNSTAGED_DIFF,
        onto: Onto::NewSide,
        apply: &["--reverse"],
    };
    write_hunk(looking, file, hunk, how)
}

pub fn restores_from_index(file: &FileDiff) -> bool {
    matches!(
        file.status,
        FileStatus::Modified | FileStatus::Deleted | FileStatus::KindChanged
    )
}

fn not_a_folder_above(at: &str, kind: Kind, then: &str) -> String {
    let at = util::shown_name(at);
    format!("{at} is {} now · codeMap will not {then}", kind.words())
}

fn failed_on(path: &str, e: impl std::fmt::Display) -> GitError {
    GitError(format!("{}: {e}", util::shown_name(path)))
}

pub fn restore_stops_at(looking: &Looking, file: &FileDiff) -> Option<String> {
    if let Some(why) = exact_names_stop_at(looking, file) {
        return Some(why);
    }
    let parts = on_disk::parts_of(&file.path)?;
    let reached = match on_disk::reach(looking.root(), &parts) {
        Ok(reached) => reached,
        Err(Blocked {
            at,
            stop: Stop::NotAFolder(kind),
        }) => return Some(not_a_folder_above(&at, kind, "replace it")),
        Err(_) => return None,
    };
    let kept_by_git = file.modes.old == Some(diff::SUBMODULE);
    match reached.kind() {
        Ok(Some(Kind::Folder)) if !kept_by_git => {
            Some(now_a_folder(&file.path, "codeMap will not delete a folder"))
        }
        Ok(Some(Kind::File | Kind::Link)) => shares_its_file(looking, &file.path, DISCARDING_ONE),
        _ => None,
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Expect {
    Anything,
    AsSeen(Option<on_disk::Seen>),
}

impl Expect {
    fn holds(self, now: Option<on_disk::Seen>) -> bool {
        match self {
            Expect::Anything => true,
            Expect::AsSeen(then) => then == now,
        }
    }
}

pub fn nothing_done(file: &FileDiff) -> &'static str {
    match file.status {
        FileStatus::Untracked => NOTHING_DELETED,
        _ => NOTHING_DISCARDED,
    }
}

const NOTHING_DELETED: &str = "nothing deleted";
const NOTHING_DISCARDED: &str = "nothing discarded";

pub fn changed_since_asked(path: &str, kept: &str) -> GitError {
    GitError(format!(
        "{} changed since the question was asked · {kept}",
        util::shown_name(path)
    ))
}

pub fn discard_file(looking: &Looking, file: &FileDiff) -> Result<(), GitError> {
    discard_file_if(looking, file, Expect::Anything)
}

pub fn discard_file_if(looking: &Looking, file: &FileDiff, expect: Expect) -> Result<(), GitError> {
    if file.status == FileStatus::Untracked {
        return delete_untracked_if(looking, &file.path, expect);
    }
    if !restores_from_index(file) {
        return Err(GitError(format!(
            "{} is new to the index · there is nothing to restore it from",
            util::shown_name(&file.path)
        )));
    }
    refused(restore_stops_at(looking, file))?;
    if !expect.holds(on_disk::seen(looking.root(), &file.path)) {
        return Err(changed_since_asked(&file.path, NOTHING_DISCARDED));
    }
    let restoring = on_paths(
        git_that_writes(looking.root()),
        &["restore", "--worktree"],
        &[&file.path],
    );
    run_cmd(restoring).map(drop)
}

fn tracked_as_named(looking: &Looking, rel: &str) -> Result<bool, GitError> {
    let mine = rel.trim_end_matches('/').as_bytes();
    let listed = looking.ran(on_paths(looking.git()?, &["ls-files", "-z"], &[rel]))?;
    Ok(listed.split(|b| *b == 0).any(|name| name == mine))
}

fn no_longer_there(rel: &str) -> GitError {
    GitError(format!("{} is no longer there", util::shown_name(rel)))
}

fn stopped_deleting(rel: &str, blocked: Blocked) -> GitError {
    match blocked.stop {
        Stop::NotAFolder(kind) => {
            GitError(not_a_folder_above(&blocked.at, kind, "delete through it"))
        }
        Stop::Gone => no_longer_there(rel),
        Stop::Failed(e) => failed_on(&blocked.at, e),
    }
}

fn untracked_to_delete(looking: &Looking, rel: &str) -> Result<on_disk::Reached, GitError> {
    let name = util::shown_name(rel);
    let parts = on_disk::parts_of(rel)
        .ok_or_else(|| GitError(format!("{name} is not a file in this repository")))?;
    refused(exact_name_stops_at(looking, rel))?;
    if tracked_as_named(looking, rel)? {
        return Err(GitError(format!(
            "{name} is tracked now · {NOTHING_DELETED}"
        )));
    }
    let reached =
        on_disk::reach(looking.root(), &parts).map_err(|blocked| stopped_deleting(rel, blocked))?;
    match reached.kind() {
        Ok(Some(Kind::Folder)) => Err(GitError(now_a_folder(
            rel,
            "codeMap will not delete a folder",
        ))),
        Ok(Some(Kind::File | Kind::Link)) => {
            refused(shares_its_file(looking, rel, DELETING_ONE))?;
            Ok(reached)
        }
        Ok(None) => Err(no_longer_there(rel)),
        Err(e) => Err(failed_on(rel, e)),
    }
}

pub fn delete_stops_at(looking: &Looking, rel: &str) -> Option<String> {
    untracked_to_delete(looking, rel).err().map(|e| e.0)
}

pub fn delete_untracked(looking: &Looking, rel: &str) -> Result<(), GitError> {
    delete_untracked_if(looking, rel, Expect::Anything)
}

fn delete_untracked_if(looking: &Looking, rel: &str, expect: Expect) -> Result<(), GitError> {
    let reached = untracked_to_delete(looking, rel)?;
    if !expect.holds(reached.seen()) {
        return Err(changed_since_asked(rel, NOTHING_DELETED));
    }
    reached.remove().map_err(|e| match reached.kind() {
        Ok(Some(Kind::Folder)) => GitError(now_a_folder(rel, "codeMap will not delete a folder")),
        Ok(None) => no_longer_there(rel),
        _ => failed_on(rel, e),
    })
}

pub(super) fn as_typed(root: &Path) -> Command {
    let mut cmd = Command::new("git");
    cmd.current_dir(root).env("GIT_TERMINAL_PROMPT", "0");
    super::without_what_points_git_elsewhere(&mut cmd);
    cmd.stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    super::looks_no_higher_than(&mut cmd, root);
    cmd
}

pub(super) fn said(subcommand: &str, output: &Output) -> Result<(), GitError> {
    if output.status.success() {
        return Ok(());
    }
    let words = [&output.stderr, &output.stdout]
        .into_iter()
        .map(|bytes| String::from_utf8_lossy(bytes).trim().to_string())
        .find(|text| !text.is_empty());
    Err(GitError(words.unwrap_or_else(|| {
        format!("git {subcommand} exited with {}", output.status)
    })))
}

fn commit_message(subject: &str, body: &str) -> String {
    match body.trim().is_empty() {
        true => subject.to_string(),
        false => format!("{subject}\n\n{}", body.trim_end()),
    }
}

fn output_fed(mut cmd: Command, input: Vec<u8>) -> Result<Output, GitError> {
    let mut child = cmd
        .stdin(Stdio::piped())
        .spawn()
        .map_err(|e| GitError(format!("git: {e}")))?;
    let stdin = child.stdin.take();
    let writer = std::thread::spawn(move || stdin.map(|mut stdin| stdin.write_all(&input)));
    let output = child
        .wait_with_output()
        .map_err(|e| GitError(format!("git: {e}")))?;
    let _ = writer.join();
    Ok(output)
}

pub fn commit(looking: &Looking, subject: &str, body: &str) -> Result<String, GitError> {
    let mut cmd = as_typed(looking.root());
    cmd.args(["commit", "--file=-"]);
    let output = output_fed(cmd, commit_message(subject, body).into_bytes())?;
    if refused_in_silence(&output) {
        return Err(GitError(String::new()));
    }
    said("commit", &output)?;
    looking
        .run(&["rev-parse", "--short", "HEAD"])
        .map(|sha| sha.trim().to_string())
}

fn refused_in_silence(output: &Output) -> bool {
    let said_nothing = [&output.stdout, &output.stderr]
        .into_iter()
        .all(|bytes| String::from_utf8_lossy(bytes).trim().is_empty());
    said_nothing && output.status.code().is_some_and(|code| code != 0)
}

#[cfg(test)]
mod tests {
    use super::*;

    const TWO_HUNKS: &str = "diff --git a/src/api.py b/src/api.py
index 1111111..2222222 100755
old mode 100644
new mode 100755
--- a/src/api.py
+++ b/src/api.py
@@ -1,4 +1,6 @@ import json
 import json
-import os
+import sys
+import time
+import zlib
 from pathlib import Path
 def main():
@@ -10,3 +12,2 @@ def main():
     x = 1
-    return x
     y = 2
\\ No newline at end of file
";

    fn shown(at: usize) -> Hunk {
        diff::parse(TWO_HUNKS).remove(0).hunks.remove(at)
    }

    fn patch(at: usize, onto: Onto) -> String {
        String::from_utf8(lone_hunk_patch(TWO_HUNKS.as_bytes(), &shown(at), onto).unwrap()).unwrap()
    }

    const NAMES: &str =
        "diff --git a/src/api.py b/src/api.py\n--- a/src/api.py\n+++ b/src/api.py\n";
    const LAST: &str = "     x = 1\n-    return x\n     y = 2\n\\ No newline at end of file\n";

    #[test]
    fn the_patch_names_the_file_and_leaves_its_mode_out() {
        let first = patch(0, Onto::OldSide);
        assert!(first.starts_with(&format!("{NAMES}@@ -1,4 +1,6 @@ import json\n")));
        assert!(first.ends_with("+import zlib\n from pathlib import Path\n def main():\n"));
        assert!(
            !first.contains("mode") && !first.contains("index"),
            "{first}"
        );
        assert_eq!(
            first,
            patch(0, Onto::NewSide),
            "nothing above the first hunk"
        );
    }

    #[test]
    fn a_hunk_on_its_own_is_numbered_as_if_the_ones_above_were_not_applied() {
        assert_eq!(
            patch(1, Onto::OldSide),
            format!("{NAMES}@@ -10,3 +10,2 @@ def main():\n{LAST}")
        );
        assert_eq!(
            patch(1, Onto::NewSide),
            format!("{NAMES}@@ -12,3 +12,2 @@ def main():\n{LAST}")
        );
    }

    #[test]
    fn a_hunk_that_is_not_in_the_diff_has_no_patch() {
        let mut other = shown(1);
        other.lines[1].text.push('!');
        assert_eq!(
            lone_hunk_patch(TWO_HUNKS.as_bytes(), &other, Onto::OldSide),
            None
        );
        let mut ends_with_newline = shown(1);
        ends_with_newline.lines[2].no_newline = false;
        assert_eq!(
            lone_hunk_patch(TWO_HUNKS.as_bytes(), &ends_with_newline, Onto::OldSide),
            None
        );
        let twice = format!("{TWO_HUNKS}{TWO_HUNKS}");
        assert_eq!(
            lone_hunk_patch(twice.as_bytes(), &shown(0), Onto::OldSide),
            None
        );
        assert_eq!(lone_hunk_patch(b"", &shown(0), Onto::OldSide), None);
    }

    #[test]
    fn bytes_the_text_cannot_hold_come_from_git_unchanged() {
        let raw = b"diff --git a/l.txt b/l.txt\n--- a/l.txt\n+++ b/l.txt\n@@ -1 +1 @@\n-caf\xe9\r\n+na\xefve\r\n";
        let hunk = diff::parse(&String::from_utf8_lossy(raw))
            .remove(0)
            .hunks
            .remove(0);
        assert_eq!(hunk.lines[0].text, "caf\u{fffd}\r");
        let patch = lone_hunk_patch(raw, &hunk, Onto::OldSide).unwrap();
        assert!(patch.ends_with(b"@@ -1,1 +1,1 @@\n-caf\xe9\r\n+na\xefve\r\n"));
    }
}

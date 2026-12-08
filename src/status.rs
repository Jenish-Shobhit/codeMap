use crate::app::{App, Focus, Location};
use crate::ask::{Ask, Question};
use crate::commit::EMPTY_SUBJECT;
use crate::contents;
use crate::git::conflict::{self, InConflict};
use crate::git::diff::{Kind, KindChange};
use crate::git::on_disk;
use crate::git::progress::{self, Doing};
use crate::git::tip::Tip;
use crate::git::write::{self, restores_from_index, takes_hunks};
use crate::git::{self, FileDiff, FileStatus, GitError, Hunk, LineKind, ADDED_FILE_BYTES};
use crate::scroll::{At, Lines};
use crate::ui::diff::Heights;
use crate::util::{self, parent_dir};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DiffRow {
    Hunk(usize),
    Line(usize, usize),
}

pub fn diff_rows(file: &FileDiff) -> Vec<DiffRow> {
    let mut rows = Vec::new();
    for (h, hunk) in file.hunks.iter().enumerate() {
        rows.push(DiffRow::Hunk(h));
        rows.extend((0..hunk.lines.len()).map(|l| DiffRow::Line(h, l)));
    }
    rows
}

fn line_after_change(hunk: &Hunk, at: usize) -> u32 {
    hunk.lines[at..]
        .iter()
        .find_map(|l| l.new_no)
        .unwrap_or(hunk.new_end())
        .max(1)
}

pub fn first_changed_line(file: &FileDiff, from_row: usize) -> Option<u32> {
    let rows = diff_rows(file);
    let changed = |row: &DiffRow| match *row {
        DiffRow::Line(h, l) if file.hunks[h].lines[l].kind != LineKind::Context => {
            Some(line_after_change(&file.hunks[h], l))
        }
        _ => None,
    };
    let from_row = from_row.min(rows.len());
    rows[from_row..]
        .iter()
        .find_map(changed)
        .or_else(|| rows[..from_row].iter().rev().find_map(changed))
}

pub fn by_folder_then_path(files: &mut [FileDiff]) {
    files.sort_by(|a, b| (parent_dir(&a.path), &a.path).cmp(&(parent_dir(&b.path), &b.path)));
}

fn conflicts_by_folder_then_path(conflicts: &mut [InConflict]) {
    conflicts
        .sort_by(|a, b| (parent_dir(a.path()), a.path()).cmp(&(parent_dir(b.path()), b.path())));
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Group {
    InConflict,
    Staged,
    NotStaged,
}

const GROUPS: [Group; 3] = [Group::InConflict, Group::Staged, Group::NotStaged];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Target {
    File,
    Hunk(usize),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Place {
    group: Group,
    at: usize,
    path: String,
    hunk: Option<usize>,
    scroll: usize,
    top: At,
}

fn changed_lines(hunks: &[Hunk]) -> String {
    let lines = hunks.iter().map(|h| h.adds() + h.dels()).sum();
    util::plural(lines, "changed line", "changed lines")
}

fn kind_question(path: &str, change: KindChange) -> Question {
    let (was, now) = (change.was.noun(), change.now.noun());
    let after = match change.now {
        Kind::File => {
            format!(" is a file now. Discard it and bring the {was} back? Its text will be lost.")
        }
        Kind::Link => format!(" is a link now. Discard the link and bring the {was} back?"),
        Kind::Submodule => format!(" is a {now} now. Discard it and bring the {was} back?"),
    };
    Question::naming("", path, after)
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Discard {
    File(FileDiff),
    Hunk(FileDiff, usize),
}

impl Discard {
    pub fn question(&self) -> Question {
        match self {
            Discard::Hunk(file, at) => Question::naming(
                format!("discard {} in ", changed_lines(&file.hunks[*at..=*at])),
                &file.path,
                format!(" (hunk {} of {})?", at + 1, file.hunks.len()),
            ),
            Discard::File(file) => match (file.status, file.kind_change()) {
                (_, Some(change)) => kind_question(&file.path, change),
                (FileStatus::Untracked, _) if file.is_link() => {
                    Question::naming("delete the untracked link ", &file.path, "?")
                }
                (FileStatus::Untracked, _) => {
                    Question::naming("delete the untracked file ", &file.path, "?")
                }
                (FileStatus::Deleted, _) => {
                    Question::naming("discard the deletion of ", &file.path, "?")
                }
                _ if file.hunks.is_empty() => {
                    Question::naming("discard the changes to ", &file.path, "?")
                }
                _ => Question::naming(
                    format!("discard {} in ", changed_lines(&file.hunks)),
                    &file.path,
                    "?",
                ),
            },
        }
    }

    pub fn verb(&self) -> &'static str {
        match self {
            Discard::File(file) if file.status == FileStatus::Untracked => "deletes",
            _ => "discards",
        }
    }

    fn done(&self) -> String {
        match self {
            Discard::Hunk(file, at) => format!(
                "discarded hunk {} of {} in {}",
                at + 1,
                file.hunks.len(),
                util::shown_name(&file.path)
            ),
            Discard::File(file) => {
                let name = util::shown_name(&file.path);
                match (file.status, file.kind_change()) {
                    (_, Some(change)) => format!("{name} is a {} again", change.was.noun()),
                    (FileStatus::Untracked, _) => format!("deleted {name}"),
                    (FileStatus::Deleted, _) => format!("restored {name}"),
                    _ => format!("discarded the changes to {name}"),
                }
            }
        }
    }
}

#[derive(Debug, Default)]
pub struct StatusState {
    pub conflicts: Vec<InConflict>,
    pub staged: Vec<FileDiff>,
    pub unstaged: Vec<FileDiff>,
    pub doing: Option<Doing>,
    pub loaded: bool,
    pub error: Option<String>,
    pub tip: Tip,
    pub sel: usize,
    pub list_scroll: usize,
    pub scroll: usize,
    pub top: At,
    pub focus: Focus,
    pub(crate) seen_when_asked: Option<Option<on_disk::Seen>>,
}

impl StatusState {
    pub fn load(&mut self, result: Result<git::Status, String>) {
        self.loaded = true;
        match result {
            Ok(status) => {
                self.conflicts = status.conflicts;
                self.staged = status.staged;
                self.unstaged = status.unstaged;
                self.doing = status.doing;
                self.tip = status.tip;
                self.error = None;
            }
            Err(e) => {
                self.conflicts.clear();
                self.staged.clear();
                self.unstaged.clear();
                self.doing = None;
                self.tip = Tip::default();
                self.error = Some(e);
            }
        }
        conflicts_by_folder_then_path(&mut self.conflicts);
        by_folder_then_path(&mut self.staged);
        by_folder_then_path(&mut self.unstaged);
        self.sel = self.sel.min(self.len().saturating_sub(1));
        self.scroll = 0;
        self.top = At::START;
    }

    pub fn len(&self) -> usize {
        self.conflicts.len() + self.staged.len() + self.unstaged.len()
    }

    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    pub fn changed_files(&self) -> usize {
        let paths: std::collections::HashSet<&str> =
            self.files().map(|file| file.path.as_str()).collect();
        paths.len()
    }

    pub fn files(&self) -> impl Iterator<Item = &FileDiff> {
        self.conflicts
            .iter()
            .map(|c| &c.file)
            .chain(&self.staged)
            .chain(&self.unstaged)
    }

    pub fn selected(&self) -> Option<&FileDiff> {
        self.files().nth(self.sel)
    }

    fn first_of(&self, group: Group) -> usize {
        match group {
            Group::InConflict => 0,
            Group::Staged => self.conflicts.len(),
            Group::NotStaged => self.conflicts.len() + self.staged.len(),
        }
    }

    fn paths_of(&self, group: Group) -> Vec<&str> {
        match group {
            Group::InConflict => self.conflicts.iter().map(InConflict::path).collect(),
            Group::Staged => self.staged.iter().map(|f| f.path.as_str()).collect(),
            Group::NotStaged => self.unstaged.iter().map(|f| f.path.as_str()).collect(),
        }
    }

    pub fn group_of(&self, at: usize) -> Group {
        match at {
            _ if at < self.first_of(Group::Staged) => Group::InConflict,
            _ if at < self.first_of(Group::NotStaged) => Group::Staged,
            _ => Group::NotStaged,
        }
    }

    pub fn selected_group(&self) -> Group {
        self.group_of(self.sel)
    }

    pub fn selected_is_staged(&self) -> bool {
        self.selected_group() == Group::Staged
    }

    pub fn selected_conflict(&self) -> Option<&InConflict> {
        self.conflicts.get(self.sel)
    }

    pub fn conflict_of(&self, path: &str) -> Option<&InConflict> {
        self.conflicts.iter().find(|c| c.path() == path)
    }

    pub fn move_by(&mut self, delta: i32) {
        if self.is_empty() {
            return;
        }
        let last = self.len() as i64 - 1;
        let next = (self.sel as i64 + delta as i64).clamp(0, last) as usize;
        if next != self.sel {
            self.sel = next;
            self.scroll = 0;
            self.top = At::START;
        }
    }

    pub fn location(&self) -> Option<Location> {
        let file = self.selected()?;
        Some(Location {
            path: file.path.clone(),
            line: first_changed_line(file, self.scroll),
            dir: false,
        })
    }

    pub fn hunk_at_cursor(&self) -> Option<usize> {
        match *diff_rows(self.selected()?).get(self.scroll)? {
            DiffRow::Hunk(h) | DiffRow::Line(h, _) => Some(h),
        }
    }

    pub fn target(&self) -> Option<Target> {
        let file = self.selected()?;
        if self.focus == Focus::Body && takes_hunks(file) {
            self.hunk_at_cursor().map(Target::Hunk)
        } else {
            Some(Target::File)
        }
    }

    pub fn next_hunk(&mut self, delta: i32) {
        let Some(file) = self.selected() else {
            return;
        };
        let rows = diff_rows(file);
        let mut headings = (0..rows.len()).filter(|i| matches!(rows[*i], DiffRow::Hunk(_)));
        let to = if delta > 0 {
            headings.find(|row| *row > self.scroll)
        } else {
            headings.rfind(|row| *row < self.scroll)
        };
        if let Some(to) = to {
            self.scroll = to;
            self.top = At::line(to);
        }
    }

    pub fn to_the_start(&mut self) {
        self.scroll = 0;
        self.top = At::START;
    }

    pub fn to_the_end(&mut self) {
        self.scroll = self
            .selected()
            .map_or(0, |f| diff_rows(f).len().saturating_sub(1));
        self.top = At::END;
    }

    pub fn place(&self) -> Place {
        let group = self.selected_group();
        Place {
            group,
            at: self.sel - self.first_of(group),
            path: self.selected().map(|f| f.path.clone()).unwrap_or_default(),
            hunk: match self.target() {
                Some(Target::Hunk(h)) => Some(h),
                _ => None,
            },
            scroll: self.scroll,
            top: self.top,
        }
    }

    pub fn place_as_it_is(&self) -> Place {
        Place {
            hunk: None,
            ..self.place()
        }
    }

    pub fn restore(&mut self, place: &Place) {
        let first = self.first_of(place.group);
        let group = self.paths_of(place.group);
        let same_entry = group.iter().position(|p| *p == place.path);
        let elsewhere = || {
            GROUPS
                .into_iter()
                .filter(|other| *other != place.group)
                .find_map(|other| {
                    let at = self.paths_of(other).iter().position(|p| *p == place.path)?;
                    Some(self.first_of(other) + at)
                })
        };
        let sel = match same_entry {
            Some(at) => first + at,
            None if !group.is_empty() => first + place.at.min(group.len() - 1),
            None => elsewhere().unwrap_or(first.min(self.len().saturating_sub(1))),
        };
        let emptied = group.is_empty();
        self.sel = sel;
        if emptied {
            self.focus = Focus::Rail;
        }
        self.scroll = 0;
        self.top = At::START;
        let (Some(_), Some(file)) = (same_entry, self.selected()) else {
            return;
        };
        let rows = diff_rows(file);
        (self.scroll, self.top) = match place.hunk {
            Some(h) => {
                let near = h.min(file.hunks.len().saturating_sub(1));
                let heading = rows
                    .iter()
                    .position(|row| *row == DiffRow::Hunk(near))
                    .unwrap_or(0);
                (heading, At::line(heading))
            }
            None => (place.scroll.min(rows.len().saturating_sub(1)), place.top),
        };
    }

    pub fn still_in_conflict(&self) -> Option<String> {
        let names: Vec<String> = self
            .conflicts
            .iter()
            .map(|c| util::shown_name(c.path()))
            .collect();
        let (one, many) = ("file is still in conflict", "files are still in conflict");
        match names.len() {
            0 => None,
            n => Some(format!(
                "{}: {}",
                util::plural(n, one, many),
                util::truncate(&names.join(", "), NAMES_IN_A_MESSAGE)
            )),
        }
    }

    fn noun(&self) -> &'static str {
        self.doing.as_ref().map_or("merge", Doing::noun)
    }
}

const NAMES_IN_A_MESSAGE: usize = 60;

fn still_has_conflict_marks(root: &std::path::Path, rel: &str) -> bool {
    contents::head(&root.join(rel), ADDED_FILE_BYTES)
        .is_ok_and(|head| conflict::has_conflict_marks(&String::from_utf8_lossy(&head.bytes)))
}

fn inside_the_submodule(verb: &str, path: &str) -> String {
    let path = util::shown_name(path);
    format!("nothing to {verb} here: the changes are inside the submodule {path}")
}

impl App {
    pub fn status_scroll(&mut self, by: i64) {
        let Some(file) = self.status.selected() else {
            return;
        };
        let rows = diff_rows(file);
        let mut heights = Heights::new(&self.paint, &self.sideways);
        let mut lines = Lines::new(rows.len(), |i| match rows[i] {
            DiffRow::Hunk(_) => 1,
            DiffRow::Line(h, l) => heights.of(&file.path, &file.hunks[h], l),
        });
        let room = self.sideways.height;
        let (top, cursor) = lines.steps(self.status.top, self.status.scroll, by, room);
        self.status.top = top;
        self.status.scroll = cursor;
    }

    fn after_write(&mut self, place: &Place, result: Result<String, GitError>) {
        self.reload_status();
        self.status.restore(place);
        if result.is_err() && self.lost.is_some() {
            return;
        }
        self.message = Some(match result {
            Ok(done) => done,
            Err(e) => util::kept_apart(&e.0),
        });
    }

    pub fn toggle_staged(&mut self) {
        let (Some(file), Some(target)) = (self.status.selected().cloned(), self.status.target())
        else {
            return;
        };
        if let Some(entry) = self.status.selected_conflict().cloned() {
            self.mark_resolved(entry, target);
            return;
        }
        let staged = self.status.selected_is_staged();
        if !staged && file.submodule.is_some_and(|inside| !inside.new_commits) {
            self.message = Some(inside_the_submodule("stage", &file.path));
            return;
        }
        let result = self
            .looking_or_why()
            .and_then(|looking| match (staged, target) {
                (false, Target::File) => write::stage_file(&looking, &file),
                (false, Target::Hunk(h)) => write::stage_hunk(&looking, &file, h),
                (true, Target::File) => write::unstage_file(&looking, &file),
                (true, Target::Hunk(h)) => write::unstage_hunk(&looking, &file, h),
            });
        let verb = if staged { "unstaged" } else { "staged" };
        let name = util::shown_name(&file.path);
        let done = match target {
            Target::File => format!("{verb} {name}"),
            Target::Hunk(h) => format!("{verb} hunk {} of {} in {name}", h + 1, file.hunks.len()),
        };
        let place = self.status.place();
        self.after_write(&place, result.map(|()| done));
    }

    fn mark_resolved(&mut self, entry: InConflict, target: Target) {
        if let Target::Hunk(_) = target {
            self.message = Some(format!(
                "{} is in conflict: a hunk cannot be staged alone, only the whole file",
                util::shown_name(entry.path())
            ));
            return;
        }
        if let Some(why) = self.stops_here(|looking| write::resolve_stops_at(looking, &entry.file))
        {
            self.message = Some(why);
            return;
        }
        if still_has_conflict_marks(&self.root, entry.path()) {
            self.confirm = Some(Ask::Resolve(entry));
            return;
        }
        self.resolve(&entry);
    }

    pub(crate) fn resolve(&mut self, entry: &InConflict) {
        let path = util::shown_name(entry.path());
        let done = match (
            conflict::in_folder(&self.root, entry.path()),
            entry.conflict.is_a_deletion(),
        ) {
            (false, _) => format!("{path} deleted"),
            (true, true) => format!("{path} kept"),
            (true, false) => format!("{path} marked as resolved"),
        };
        let result = self
            .looking_or_why()
            .and_then(|looking| write::resolve_file(&looking, &entry.file));
        let place = self.status.place();
        self.after_write(&place, result.map(|()| done));
    }

    fn unstaged_row_now(&self, path: &str) -> Result<Option<FileDiff>, GitError> {
        let Some(repo) = self.repo.clone().filter(|repo| !repo.bare) else {
            return Ok(None);
        };
        let scratch = self.store.shadow(&repo).dir;
        let now = git::status(&repo, &scratch)?;
        Ok(now.unstaged.into_iter().find(|file| file.path == path))
    }

    fn row_read_again(&mut self, listed: &FileDiff) -> Option<FileDiff> {
        let place = self.status.place();
        self.reload_status();
        self.status.restore(&place);
        let now = self.status.place();
        let same_row = now.group == place.group && now.path == place.path;
        let row = self.status.selected().filter(|_| same_row).cloned();
        match &row {
            Some(row) => self.status.seen_when_asked = Some(on_disk::seen(&self.root, &row.path)),
            None => {
                self.message = Some(format!(
                    "{} changed since the list was read · nothing asked",
                    util::shown_name(&listed.path)
                ))
            }
        }
        row
    }

    fn as_asked(&mut self, file: &FileDiff) -> Result<write::Expect, GitError> {
        let then = self.status.seen_when_asked.take();
        let stops_at = self.stops_here(|looking| match file.status {
            FileStatus::Untracked => write::delete_stops_at(looking, &file.path),
            _ => write::restore_stops_at(looking, file),
        });
        if let Some(why) = stops_at {
            return Err(GitError(why));
        }
        let same_row = self.unstaged_row_now(&file.path)?.as_ref() == Some(file);
        match then {
            Some(seen) if same_row => Ok(write::Expect::AsSeen(seen)),
            _ => Err(write::changed_since_asked(
                &file.path,
                write::nothing_done(file),
            )),
        }
    }

    fn discard_as_asked(&mut self, asked: &Discard) -> Result<(), GitError> {
        match asked {
            Discard::File(file) => {
                let expect = self.as_asked(file)?;
                write::discard_file_if(&self.looking_or_why()?, file, expect)
            }
            Discard::Hunk(file, at) => write::discard_hunk(&self.looking_or_why()?, file, *at),
        }
    }

    fn discard_stops_at(&self, file: &FileDiff, target: Target) -> Option<String> {
        if let Some(entry) = self.status.selected_conflict() {
            return Some(format!(
                "{} is in conflict: resolve it first, or stop the {} in a terminal",
                util::shown_name(entry.path()),
                self.status.noun()
            ));
        }
        if self.status.selected_is_staged() {
            return Some("x discards only what is not staged · space unstages this first".into());
        }
        if file.submodule.is_some() {
            return Some(inside_the_submodule("discard", &file.path));
        }
        match target {
            Target::Hunk(_) => {
                self.stops_here(|looking| write::discard_hunk_stops_at(looking, file))
            }
            Target::File if file.status == FileStatus::Untracked => {
                self.stops_here(|looking| write::delete_stops_at(looking, &file.path))
            }
            Target::File if restores_from_index(file) => {
                self.stops_here(|looking| write::restore_stops_at(looking, file))
            }
            Target::File => Some(format!(
                "{} is new to the index · there is nothing to restore it from",
                util::shown_name(&file.path)
            )),
        }
    }

    fn stopped_before_asking(&mut self, file: &FileDiff, target: Target) -> bool {
        let why = self.discard_stops_at(file, target);
        let stopped = why.is_some();
        if stopped {
            self.message = why;
        }
        stopped
    }

    pub fn ask_discard(&mut self) {
        let (Some(listed), Some(target)) = (self.status.selected().cloned(), self.status.target())
        else {
            return;
        };
        self.status.seen_when_asked = None;
        if self.stopped_before_asking(&listed, target) {
            return;
        }
        let asked = match target {
            Target::Hunk(h) => Discard::Hunk(listed, h),
            Target::File => {
                let Some(row) = self.row_read_again(&listed) else {
                    return;
                };
                if self.stopped_before_asking(&row, target) {
                    return;
                }
                Discard::File(row)
            }
        };
        self.confirm = Some(Ask::Discard(asked));
    }

    pub(crate) fn discard(&mut self, asked: &Discard) {
        let result = self.discard_as_asked(asked);
        let place = self.status.place();
        self.after_write(&place, result.map(|()| asked.done()));
        self.reload_review();
    }

    pub fn commit_title(&self) -> String {
        let what = match self
            .status
            .doing
            .as_ref()
            .filter(|d| d.finished_by_a_commit())
        {
            Some(Doing::Merging { .. }) if !self.commit.makes_a_merge => "commit".to_string(),
            Some(doing) => format!("commit the {}", doing.noun()),
            None => "commit".to_string(),
        };
        match self.repo.as_ref().and_then(|r| r.branch.as_deref()) {
            Some(branch) => format!("{what} to {}", util::shown_name(branch)),
            None => format!("{what} on a detached HEAD"),
        }
    }

    pub fn open_commit_box(&mut self) {
        let Some(repo) = self.repo.as_ref().filter(|_| self.status.loaded) else {
            return;
        };
        let doing = self.status.doing.as_ref();
        let refused = doing
            .and_then(Doing::goes_on_in_a_terminal)
            .map(str::to_string)
            .or_else(|| self.status.still_in_conflict());
        if let Some(why) = refused {
            self.message = Some(why);
            return;
        }
        let finishing = doing.is_some_and(Doing::finished_by_a_commit);
        if self.status.staged.is_empty() && !finishing {
            self.message = Some("nothing staged to commit · space stages the selected file".into());
            return;
        }
        if finishing && self.commit.is_empty() {
            if let Some(subject) = progress::proposed_subject(&repo.git_dir) {
                self.commit.fill_subject(subject);
            }
        }
        self.commit.makes_a_merge = matches!(doing, Some(Doing::Merging { .. }))
            && progress::commits_a_merge(&self.store.looking(repo), &repo.git_dir);
        self.commit.open();
    }

    pub fn submit_commit(&mut self) {
        match self.commit.message() {
            Some((subject, body)) => {
                self.commit.busy = true;
                self.request_commit(subject, body);
            }
            None => self.commit.refuse(EMPTY_SUBJECT),
        }
    }

    pub fn commit_finished(&mut self, result: Result<(String, String), String>) {
        self.repaint = true;
        match result {
            Ok((short, subject)) => {
                self.commit.committed();
                let place = self.status.place();
                self.reload_after_commit();
                self.status.restore(&place);
                self.message = Some(format!("committed {short} {subject}"));
            }
            Err(said) => self.commit.refuse(&said),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::git::diff;

    const TWO_HUNKS: &str = "diff --git a/src/api.py b/src/api.py
--- a/src/api.py
+++ b/src/api.py
@@ -1,4 +1,5 @@ import json
 import json
-import os
+import sys
+import time
 from pathlib import Path
 def main():
@@ -10,3 +11,2 @@ def main():
     x = 1
-    return x
     y = 2
";

    fn file(text: &str) -> FileDiff {
        diff::parse(text).remove(0)
    }

    fn named(path: &str) -> FileDiff {
        FileDiff {
            path: path.into(),
            ..file(TWO_HUNKS)
        }
    }

    fn state(staged: &[&str], unstaged: &[&str]) -> StatusState {
        let mut state = StatusState::default();
        state.load(Ok(git::Status {
            staged: staged.iter().map(|p| named(p)).collect(),
            unstaged: unstaged.iter().map(|p| named(p)).collect(),
            ..Default::default()
        }));
        state
    }

    fn paths(files: &[FileDiff]) -> Vec<&str> {
        files.iter().map(|f| f.path.as_str()).collect()
    }

    #[test]
    fn rows_are_each_hunk_header_then_its_lines() {
        let rows = diff_rows(&file(TWO_HUNKS));
        assert_eq!(rows.len(), 11);
        assert_eq!(rows[0], DiffRow::Hunk(0));
        assert_eq!(rows[1], DiffRow::Line(0, 0));
        assert_eq!(rows[7], DiffRow::Hunk(1));
        assert_eq!(rows[10], DiffRow::Line(1, 2));
    }

    #[test]
    fn the_first_changed_line_follows_the_scroll() {
        let f = file(TWO_HUNKS);
        assert_eq!(first_changed_line(&f, 0), Some(2));
        assert_eq!(first_changed_line(&f, 3), Some(2));
        assert_eq!(first_changed_line(&f, 4), Some(3));
        assert_eq!(first_changed_line(&f, 5), Some(12), "a removed line");
        assert_eq!(first_changed_line(&f, 10), Some(12), "the change above");
        assert_eq!(first_changed_line(&f, 99), Some(12));
    }

    #[test]
    fn a_removed_file_and_a_file_without_text_changes() {
        let gone = file("diff --git a/g.py b/g.py\ndeleted file mode 100644\n--- a/g.py\n+++ /dev/null\n@@ -1 +0,0 @@\n-x = 1\n");
        assert_eq!(first_changed_line(&gone, 0), Some(1));
        let renamed = file("diff --git a/a.py b/b.py\nrename from a.py\nrename to b.py\n");
        assert_eq!(first_changed_line(&renamed, 0), None);
    }

    #[test]
    fn files_are_ordered_by_folder_so_the_list_reads_top_to_bottom() {
        let s = state(&["src/ui/mod.rs", "src/app.rs", "README.md"], &["src/a.rs"]);
        assert_eq!(
            paths(&s.staged),
            ["README.md", "src/app.rs", "src/ui/mod.rs"]
        );
        assert_eq!(s.len(), 4);
    }

    #[test]
    fn one_selection_moves_through_both_lists() {
        let mut s = state(&["a.py"], &["a.py", "b.py"]);
        assert!(s.selected_is_staged());
        s.scroll = 4;
        assert_eq!(s.scroll, 4);
        s.move_by(1);
        assert_eq!((s.sel, s.scroll), (1, 0), "a new file starts at its top");
        assert!(!s.selected_is_staged());
        assert_eq!(s.selected().unwrap().path, "a.py");
        s.move_by(15);
        assert_eq!(s.selected().unwrap().path, "b.py");
        s.move_by(-(i32::MAX / 2));
        assert_eq!(s.sel, 0);
    }

    #[test]
    fn the_body_goes_to_its_last_row_and_back_to_its_first() {
        let mut s = state(&["a.py"], &[]);
        s.to_the_end();
        assert_eq!((s.scroll, s.top), (10, At::END));
        s.to_the_start();
        assert_eq!((s.scroll, s.top), (0, At::START));
    }

    #[test]
    fn the_location_is_the_selected_file_at_its_first_change() {
        let mut s = state(&["a.py"], &["b.py"]);
        s.move_by(1);
        let at = s.location().unwrap();
        assert_eq!(
            (at.path.as_str(), at.line, at.dir),
            ("b.py", Some(2), false)
        );
        s.scroll = 8;
        assert_eq!(s.location().unwrap().line, Some(12));
        assert_eq!(StatusState::default().location(), None);
    }

    fn in_diff(mut s: StatusState) -> StatusState {
        s.focus = Focus::Body;
        s
    }

    #[test]
    fn the_list_acts_on_the_file_and_the_diff_on_the_hunk_at_its_top_row() {
        let mut s = state(&["a.py"], &["b.py"]);
        s.focus = Focus::Rail;
        s.scroll = 8;
        assert_eq!(s.target(), Some(Target::File));
        let mut s = in_diff(s);
        assert_eq!(s.target(), Some(Target::Hunk(1)));
        s.scroll -= 1;
        assert_eq!(s.target(), Some(Target::Hunk(1)), "its heading");
        s.scroll -= 1;
        assert_eq!(s.target(), Some(Target::Hunk(0)), "the row above");
        assert_eq!(in_diff(StatusState::default()).target(), None);
    }

    #[test]
    fn the_diff_acts_on_the_file_when_a_hunk_alone_means_nothing() {
        let whole_file_only = [
            FileDiff {
                status: FileStatus::Untracked,
                ..named("new.py")
            },
            FileDiff {
                status: FileStatus::Added,
                ..named("added.py")
            },
            FileDiff {
                status: FileStatus::Deleted,
                ..named("gone.py")
            },
            FileDiff {
                status: FileStatus::Renamed,
                old_path: Some("before.py".into()),
                ..named("after.py")
            },
            FileDiff {
                binary: true,
                hunks: Vec::new(),
                ..named("logo.png")
            },
            FileDiff {
                hunks: Vec::new(),
                ..named("mode.sh")
            },
        ];
        for file in whole_file_only {
            let mut s = in_diff(StatusState::default());
            s.load(Ok(git::Status {
                staged: Vec::new(),
                unstaged: vec![file.clone()],
                ..Default::default()
            }));
            assert_eq!(s.target(), Some(Target::File), "{}", file.path);
        }
    }

    #[test]
    fn the_hunk_keys_step_between_hunk_headings() {
        let mut s = in_diff(state(&["a.py"], &[]));
        s.next_hunk(1);
        assert_eq!(s.scroll, 7);
        s.next_hunk(1);
        assert_eq!(s.scroll, 7, "the last hunk");
        s.scroll += 2;
        s.next_hunk(-1);
        assert_eq!(s.scroll, 7, "first to the heading of this hunk");
        s.next_hunk(-1);
        assert_eq!(s.scroll, 0);
        s.next_hunk(-1);
        assert_eq!(s.scroll, 0);
        let mut empty = in_diff(StatusState::default());
        empty.next_hunk(1);
        assert_eq!(empty.scroll, 0);
    }

    fn reloaded(mut s: StatusState, staged: &[&str], unstaged: &[&str]) -> StatusState {
        let place = s.place();
        s.load(Ok(git::Status {
            staged: staged.iter().map(|p| named(p)).collect(),
            unstaged: unstaged.iter().map(|p| named(p)).collect(),
            ..Default::default()
        }));
        s.restore(&place);
        s
    }

    fn at(s: &StatusState) -> (&str, bool) {
        (s.selected().unwrap().path.as_str(), s.selected_is_staged())
    }

    #[test]
    fn after_a_write_the_selection_stays_in_its_list() {
        let mut s = state(&["x.py"], &["a.py", "b.py", "c.py"]);
        s.focus = Focus::Rail;
        s.move_by(2);
        s.scroll = 3;
        let kept = reloaded(s, &["x.py"], &["a.py", "b.py", "c.py"]);
        assert_eq!((at(&kept), kept.scroll), (("b.py", false), 3));

        let mut s = state(&["x.py"], &["a.py", "b.py", "c.py"]);
        s.move_by(2);
        let next = reloaded(s, &["b.py", "x.py"], &["a.py", "c.py"]);
        assert_eq!((at(&next), next.scroll), (("c.py", false), 0));

        let mut s = state(&[], &["a.py", "b.py"]);
        s.move_by(1);
        let above = reloaded(s, &["b.py"], &["a.py"]);
        assert_eq!(
            at(&above),
            ("a.py", false),
            "the last one gives way upwards"
        );

        let s = state(&["a.py", "b.py"], &["c.py"]);
        let unstaged = reloaded(s, &["b.py"], &["a.py", "c.py"]);
        assert_eq!(at(&unstaged), ("b.py", true));
    }

    #[test]
    fn when_its_list_empties_the_selection_follows_the_file_or_stays_in_range() {
        let mut s = in_diff(state(&["x.py"], &["a.py"]));
        s.move_by(1);
        let followed = reloaded(s, &["a.py", "x.py"], &[]);
        assert_eq!(at(&followed), ("a.py", true));
        assert_eq!(followed.focus, Focus::Rail, "back to the list");

        let mut s = state(&["x.py", "y.py"], &["a.py"]);
        s.move_by(2);
        let discarded = reloaded(s, &["x.py", "y.py"], &[]);
        assert_eq!(at(&discarded), ("y.py", true));

        let s = state(&["x.py"], &["a.py"]);
        let committed = reloaded(s, &[], &["a.py"]);
        assert_eq!(at(&committed), ("a.py", false));

        let s = in_diff(state(&["x.py"], &[]));
        let clean = reloaded(s, &[], &[]);
        assert_eq!(
            (clean.sel, clean.selected(), clean.focus),
            (0, None, Focus::Rail)
        );
    }

    #[test]
    fn after_a_hunk_is_written_the_cursor_is_on_the_hunk_that_took_its_place() {
        let one_hunk = || FileDiff {
            hunks: file(TWO_HUNKS).hunks[1..].to_vec(),
            ..named("a.py")
        };
        let mut s = in_diff(state(&[], &["a.py"]));
        let first = s.place();
        s.load(Ok(git::Status {
            staged: vec![one_hunk()],
            unstaged: vec![one_hunk()],
            ..Default::default()
        }));
        s.restore(&first);
        assert_eq!(
            (at(&s), s.scroll, s.focus),
            (("a.py", false), 0, Focus::Body)
        );

        let mut s = in_diff(state(&[], &["a.py"]));
        s.next_hunk(1);
        let last = s.place();
        s.load(Ok(git::Status {
            staged: vec![one_hunk()],
            unstaged: vec![one_hunk()],
            ..Default::default()
        }));
        s.restore(&last);
        assert_eq!(s.target(), Some(Target::Hunk(0)), "the one above it");
    }

    #[test]
    fn a_discard_question_names_what_is_lost() {
        let modified = named("src/app.py");
        assert_eq!(
            Discard::File(modified.clone()).question(),
            "discard 4 changed lines in src/app.py?"
        );
        assert_eq!(
            Discard::Hunk(modified.clone(), 1).question(),
            "discard 1 changed line in src/app.py (hunk 2 of 2)?"
        );
        let untracked = Discard::File(FileDiff {
            status: FileStatus::Untracked,
            ..named("notes.md")
        });
        assert_eq!(untracked.question(), "delete the untracked file notes.md?");
        assert_eq!(untracked.verb(), "deletes");
        let deleted = Discard::File(FileDiff {
            status: FileStatus::Deleted,
            ..named("gone.py")
        });
        assert_eq!(deleted.question(), "discard the deletion of gone.py?");
        let binary = Discard::File(FileDiff {
            binary: true,
            hunks: Vec::new(),
            ..named("logo.png")
        });
        assert_eq!(binary.question(), "discard the changes to logo.png?");
        assert_eq!(binary.verb(), "discards");
    }

    #[test]
    fn a_failed_read_keeps_the_error_and_an_empty_list() {
        let mut s = state(&["a.py"], &["b.py"]);
        s.move_by(1);
        s.load(Err("index file corrupt".into()));
        assert!(s.loaded && s.is_empty());
        assert_eq!(s.sel, 0);
        assert_eq!(s.error.as_deref(), Some("index file corrupt"));
    }
}

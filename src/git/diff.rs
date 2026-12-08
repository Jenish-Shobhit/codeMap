use std::collections::BTreeSet;
use std::os::unix::ffi::OsStrExt;
use std::path::Path;

use super::submodule::Submodule;
use crate::contents::{self, Unread};
use crate::util;
use crate::words;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FileStatus {
    Added,
    Modified,
    Deleted,
    Renamed,
    Copied,
    Untracked,
    KindChanged,
}

impl FileStatus {
    pub fn letter(self) -> char {
        match self {
            FileStatus::Added => 'A',
            FileStatus::Modified => 'M',
            FileStatus::Deleted => 'D',
            FileStatus::Renamed => 'R',
            FileStatus::Copied => 'C',
            FileStatus::Untracked => '?',
            FileStatus::KindChanged => 'T',
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    File,
    Link,
    Submodule,
}

impl Kind {
    pub fn of(mode: u32) -> Option<Kind> {
        match mode & KIND_BITS {
            REGULAR_FILE_BITS => Some(Kind::File),
            LINK => Some(Kind::Link),
            SUBMODULE => Some(Kind::Submodule),
            _ => None,
        }
    }

    pub fn noun(self) -> &'static str {
        match self {
            Kind::File => "file",
            Kind::Link => "link",
            Kind::Submodule => "submodule",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct KindChange {
    pub was: Kind,
    pub now: Kind,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LineKind {
    Context,
    Add,
    Del,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DiffLine {
    pub kind: LineKind,
    pub old_no: Option<u32>,
    pub new_no: Option<u32>,
    pub text: String,
    pub no_newline: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Hunk {
    pub old_start: u32,
    pub old_lines: u32,
    pub new_start: u32,
    pub new_lines: u32,
    pub section: String,
    pub lines: Vec<DiffLine>,
}

impl Hunk {
    pub fn hash(&self) -> String {
        let mut bytes = Vec::new();
        for line in &self.lines {
            match line.kind {
                LineKind::Add => bytes.push(b'+'),
                LineKind::Del => bytes.push(b'-'),
                LineKind::Context => continue,
            }
            bytes.extend_from_slice(line.text.as_bytes());
            bytes.push(b'\n');
        }
        util::fnv_hex(&bytes)
    }

    pub fn adds(&self) -> usize {
        self.lines
            .iter()
            .filter(|l| l.kind == LineKind::Add)
            .count()
    }

    pub fn dels(&self) -> usize {
        self.lines
            .iter()
            .filter(|l| l.kind == LineKind::Del)
            .count()
    }

    pub fn new_end(&self) -> u32 {
        if self.new_lines == 0 {
            self.new_start
        } else {
            self.new_start.saturating_add(self.new_lines - 1)
        }
    }
}

pub const PLAIN_FILE: u32 = 0o100644;
pub const PROGRAM: u32 = 0o100755;
pub const LINK: u32 = 0o120000;
pub const SUBMODULE: u32 = 0o160000;
const KIND_BITS: u32 = 0o170000;
const REGULAR_FILE_BITS: u32 = 0o100000;

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Modes {
    pub old: Option<u32>,
    pub new: Option<u32>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LineEndings {
    ToCrlf,
    ToLf,
    Mixed,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FileDiff {
    pub path: String,
    pub old_path: Option<String>,
    pub status: FileStatus,
    pub binary: bool,
    pub hunks: Vec<Hunk>,
    pub unread: Option<Unread>,
    pub cut: Option<Cut>,
    pub modes: Modes,
    pub submodule: Option<Submodule>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Cut {
    FirstLines(usize),
    OneLongLine,
}

impl Cut {
    pub fn note(self) -> String {
        match self {
            Cut::FirstLines(n) => format!("… the first {n} lines are shown"),
            Cut::OneLongLine => "… only the start of one long line is shown".to_string(),
        }
    }
}

impl FileDiff {
    pub fn adds(&self) -> usize {
        self.hunks.iter().map(Hunk::adds).sum()
    }

    pub fn dels(&self) -> usize {
        self.hunks.iter().map(Hunk::dels).sum()
    }

    pub fn added_lines(&self) -> BTreeSet<u32> {
        self.hunks
            .iter()
            .flat_map(|h| h.lines.iter())
            .filter(|l| l.kind == LineKind::Add)
            .filter_map(|l| l.new_no)
            .collect()
    }

    pub fn touched_lines(&self) -> BTreeSet<u32> {
        let mut set = BTreeSet::new();
        for hunk in &self.hunks {
            let mut pending_del = false;
            let mut last_new = hunk.new_start.saturating_sub(1);
            for line in &hunk.lines {
                match line.kind {
                    LineKind::Add => {
                        if let Some(n) = line.new_no {
                            set.insert(n);
                            last_new = n;
                        }
                        pending_del = false;
                    }
                    LineKind::Del => pending_del = true,
                    LineKind::Context => {
                        if let Some(n) = line.new_no {
                            if pending_del {
                                set.insert(n);
                                if n > 1 {
                                    set.insert(n - 1);
                                }
                            }
                            last_new = n;
                        }
                        pending_del = false;
                    }
                }
            }
            if pending_del {
                set.insert(last_new.max(1));
                set.insert(last_new.saturating_add(1));
            }
        }
        set
    }

    pub fn mode_change(&self) -> Option<(u32, u32)> {
        match (self.modes.old, self.modes.new) {
            (Some(old), Some(new)) if old != new => Some((old, new)),
            _ => None,
        }
    }

    pub fn kind_change(&self) -> Option<KindChange> {
        let (old, new) = (self.modes.old?, self.modes.new?);
        let (was, now) = (Kind::of(old)?, Kind::of(new)?);
        (self.status == FileStatus::KindChanged && was != now).then_some(KindChange { was, now })
    }

    pub fn is_link(&self) -> bool {
        self.modes.new.or(self.modes.old) == Some(LINK)
    }

    pub fn link_target(&self) -> Option<String> {
        if self.modes.new != Some(LINK) {
            return None;
        }
        let added: Vec<&str> = self
            .hunks
            .iter()
            .flat_map(|h| &h.lines)
            .filter(|l| l.kind == LineKind::Add)
            .map(|l| l.text.as_str())
            .collect();
        (!added.is_empty()).then(|| added.join("\n"))
    }

    pub fn is_repository(&self) -> bool {
        self.modes.old.is_none() && self.modes.new == Some(SUBMODULE)
    }

    pub fn line_endings(&self) -> Option<LineEndings> {
        let (mut gained, mut lost) = (0usize, 0usize);
        for hunk in &self.hunks {
            if hunk.adds() != hunk.dels() {
                return None;
            }
            let kinds: Vec<LineKind> = hunk.lines.iter().map(|l| l.kind).collect();
            let pairs = words::pairs(&kinds);
            if pairs.len() != hunk.adds() {
                return None;
            }
            for (removed, added) in pairs {
                let (old, new) = (&hunk.lines[removed].text, &hunk.lines[added].text);
                if gains_a_carriage_return(old, new) {
                    gained += 1;
                } else if gains_a_carriage_return(new, old) {
                    lost += 1;
                } else {
                    return None;
                }
            }
        }
        match (gained, lost) {
            (0, 0) => None,
            (_, 0) => Some(LineEndings::ToCrlf),
            (0, _) => Some(LineEndings::ToLf),
            _ => Some(LineEndings::Mixed),
        }
    }

    pub fn mark_for_range(&self, start: u32, end: u32) -> Option<char> {
        if self.status == FileStatus::Added {
            return Some('A');
        }
        let added = self.added_lines();
        let touched = self.touched_lines();
        let all_added = (start..=end).all(|n| added.contains(&n));
        if all_added && end >= start {
            return Some('A');
        }
        if touched.range(start..=end).next().is_some() {
            return Some('M');
        }
        None
    }
}

pub fn gains_a_carriage_return(from: &str, to: &str) -> bool {
    to.strip_suffix('\r') == Some(from) && !from.ends_with('\r')
}

const ADDED_FILE_LINES: usize = 20_000;
pub const ADDED_FILE_BYTES: u64 = 4 * 1024 * 1024;

fn new_entry(rel: &str, new_mode: Option<u32>) -> FileDiff {
    FileDiff {
        path: rel.to_string(),
        old_path: None,
        status: FileStatus::Added,
        binary: false,
        hunks: Vec::new(),
        unread: None,
        cut: None,
        modes: Modes {
            old: None,
            new: new_mode,
        },
        submodule: None,
    }
}

fn not_shown(rel: &str, why: Unread) -> FileDiff {
    FileDiff {
        unread: Some(why),
        ..new_entry(rel, None)
    }
}

pub fn unchanged(rel: &str) -> FileDiff {
    FileDiff {
        status: FileStatus::Modified,
        ..new_entry(rel, None)
    }
}

pub fn not_read_by_git(rel: &str) -> FileDiff {
    FileDiff {
        unread: Some(Unread::NotReadByGit),
        ..unchanged(rel)
    }
}

fn added_lines(text: &str) -> Vec<DiffLine> {
    text.lines()
        .take(ADDED_FILE_LINES)
        .enumerate()
        .map(|(i, l)| DiffLine {
            kind: LineKind::Add,
            old_no: None,
            new_no: Some(i as u32 + 1),
            text: l.to_string(),
            no_newline: false,
        })
        .collect()
}

fn all_added(lines: Vec<DiffLine>) -> Hunk {
    Hunk {
        old_start: 0,
        old_lines: 0,
        new_start: 1,
        new_lines: lines.len() as u32,
        section: String::new(),
        lines,
    }
}

fn added_link(rel: &str, path: &Path) -> FileDiff {
    let target = match std::fs::read_link(path) {
        Ok(target) => target,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
            return not_shown(rel, Unread::Missing)
        }
        Err(e) => return not_shown(rel, Unread::Failed(e.to_string())),
    };
    let text = String::from_utf8_lossy(target.as_os_str().as_bytes());
    let mut lines = added_lines(&text);
    if let Some(last) = lines.last_mut() {
        last.no_newline = !text.ends_with('\n');
    }
    FileDiff {
        hunks: vec![all_added(lines)],
        ..new_entry(rel, Some(LINK))
    }
}

pub fn added_file(root: &Path, rel: &str) -> FileDiff {
    if rel.ends_with('/') {
        return new_entry(rel, Some(SUBMODULE));
    }
    let path = root.join(rel);
    if std::fs::symlink_metadata(&path).is_ok_and(|m| m.file_type().is_symlink()) {
        return added_link(rel, &path);
    }
    let head = match contents::head(&path, ADDED_FILE_BYTES) {
        Ok(head) => head,
        Err(why) => return not_shown(rel, why),
    };
    let (bytes, head_cut) = (head.bytes, head.cut);
    let probe = &bytes[..bytes.len().min(8000)];
    let binary = probe.contains(&0);
    let mut hunks = Vec::new();
    let mut cut = None;
    if !binary && !bytes.is_empty() {
        let text = String::from_utf8_lossy(&bytes);
        let (complete, one_long_line) = match (head_cut, text.rfind('\n')) {
            (false, _) => (&text[..], false),
            (true, Some(end)) => (&text[..=end], false),
            (true, None) => (text.trim_end_matches('\u{fffd}'), true),
        };
        let mut lines = added_lines(complete);
        let more_lines = complete.lines().nth(ADDED_FILE_LINES).is_some();
        cut = if one_long_line {
            Some(Cut::OneLongLine)
        } else if head_cut || more_lines {
            Some(Cut::FirstLines(lines.len()))
        } else {
            None
        };
        if let Some(last) = lines.last_mut().filter(|_| cut.is_none()) {
            last.no_newline = !complete.ends_with('\n');
        }
        hunks.push(all_added(lines));
    }
    FileDiff {
        binary,
        hunks,
        cut,
        ..new_entry(rel, None)
    }
}

pub fn parse(text: &str) -> Vec<FileDiff> {
    let mut files: Vec<FileDiff> = Vec::new();
    let mut cur: Option<FileDiff> = None;
    let mut hunk: Option<Hunk> = None;
    let mut old_no = 0u32;
    let mut new_no = 0u32;

    let flush_hunk = |cur: &mut Option<FileDiff>, hunk: &mut Option<Hunk>| {
        if let (Some(f), Some(h)) = (cur.as_mut(), hunk.take()) {
            f.hunks.push(h);
        }
    };

    for line in text.split('\n') {
        if let Some(rest) = line.strip_prefix("diff --git ") {
            flush_hunk(&mut cur, &mut hunk);
            if let Some(f) = cur.take() {
                files.push(f);
            }
            let (_, b) = split_git_header(rest);
            cur = Some(FileDiff {
                path: b,
                old_path: None,
                status: FileStatus::Modified,
                binary: false,
                hunks: Vec::new(),
                unread: None,
                cut: None,
                modes: Modes::default(),
                submodule: None,
            });
            continue;
        }
        let Some(file) = cur.as_mut() else { continue };
        if let Some(rest) = line.strip_prefix("@@ ") {
            flush_hunk(&mut cur, &mut hunk);
            if let Some(h) = parse_hunk_header(rest) {
                old_no = h.old_start;
                new_no = h.new_start;
                hunk = Some(h);
            }
            continue;
        }
        if hunk.is_none() {
            parse_header_line(file, line);
            continue;
        }
        let Some(h) = hunk.as_mut() else { continue };
        if let Some(t) = line.strip_prefix('+') {
            h.lines.push(DiffLine {
                kind: LineKind::Add,
                old_no: None,
                new_no: Some(new_no),
                text: t.to_string(),
                no_newline: false,
            });
            new_no = new_no.saturating_add(1);
        } else if let Some(t) = line.strip_prefix('-') {
            h.lines.push(DiffLine {
                kind: LineKind::Del,
                old_no: Some(old_no),
                new_no: None,
                text: t.to_string(),
                no_newline: false,
            });
            old_no = old_no.saturating_add(1);
        } else if let Some(t) = line.strip_prefix(' ') {
            h.lines.push(DiffLine {
                kind: LineKind::Context,
                old_no: Some(old_no),
                new_no: Some(new_no),
                text: t.to_string(),
                no_newline: false,
            });
            old_no = old_no.saturating_add(1);
            new_no = new_no.saturating_add(1);
        } else if line.starts_with('\\') {
            if let Some(last) = h.lines.last_mut() {
                last.no_newline = true;
            }
        }
    }
    flush_hunk(&mut cur, &mut hunk);
    if let Some(f) = cur.take() {
        files.push(f);
    }
    for f in &mut files {
        if f.status == FileStatus::Deleted {
            if let Some(old) = &f.old_path {
                if f.path.is_empty() {
                    f.path = old.clone();
                }
            }
            f.old_path = None;
        }
        if f.status == FileStatus::Added {
            f.old_path = None;
        }
    }
    join_changes_of_kind(files)
}

fn halves_of_one_change_of_kind(gone: &FileDiff, came: &FileDiff) -> bool {
    let kind = |mode: Option<u32>| mode.and_then(Kind::of);
    let kinds_differ = match (kind(gone.modes.old), kind(came.modes.new)) {
        (Some(was), Some(now)) => was != now,
        _ => false,
    };
    gone.status == FileStatus::Deleted
        && came.status == FileStatus::Added
        && gone.path == came.path
        && kinds_differ
}

fn one_change_of_kind(gone: FileDiff, came: FileDiff) -> FileDiff {
    let mut hunks = gone.hunks;
    hunks.extend(came.hunks);
    FileDiff {
        path: came.path,
        old_path: None,
        status: FileStatus::KindChanged,
        binary: gone.binary || came.binary,
        hunks,
        unread: None,
        cut: None,
        modes: Modes {
            old: gone.modes.old,
            new: came.modes.new,
        },
        submodule: None,
    }
}

fn join_changes_of_kind(files: Vec<FileDiff>) -> Vec<FileDiff> {
    let mut joined: Vec<FileDiff> = Vec::with_capacity(files.len());
    for file in files {
        match joined.pop() {
            Some(gone) if halves_of_one_change_of_kind(&gone, &file) => {
                joined.push(one_change_of_kind(gone, file));
            }
            Some(before) => joined.extend([before, file]),
            None => joined.push(file),
        }
    }
    joined
}

fn mode(text: &str) -> Option<u32> {
    let text = text.trim();
    let octal = (1..=6).contains(&text.len()) && text.bytes().all(|b| (b'0'..=b'7').contains(&b));
    octal.then(|| u32::from_str_radix(text, 8).ok()).flatten()
}

fn parse_header_line(file: &mut FileDiff, line: &str) {
    if let Some(m) = line.strip_prefix("new file mode") {
        file.status = FileStatus::Added;
        file.modes.new = mode(m);
    } else if let Some(m) = line.strip_prefix("deleted file mode") {
        file.status = FileStatus::Deleted;
        file.modes.old = mode(m);
    } else if let Some(m) = line.strip_prefix("old mode ") {
        file.modes.old = mode(m);
    } else if let Some(m) = line.strip_prefix("new mode ") {
        file.modes.new = mode(m);
    } else if let Some(ids) = line.strip_prefix("index ") {
        if let Some(m) = ids.split_once(' ').and_then(|(_, m)| mode(m)) {
            file.modes.old.get_or_insert(m);
            file.modes.new.get_or_insert(m);
        }
    } else if let Some(p) = line.strip_prefix("rename from ") {
        file.status = FileStatus::Renamed;
        file.old_path = Some(unquote(p));
    } else if let Some(p) = line.strip_prefix("rename to ") {
        file.status = FileStatus::Renamed;
        file.path = unquote(p);
    } else if let Some(p) = line.strip_prefix("copy from ") {
        file.status = FileStatus::Copied;
        file.old_path = Some(unquote(p));
    } else if let Some(p) = line.strip_prefix("copy to ") {
        file.status = FileStatus::Copied;
        file.path = unquote(p);
    } else if line.starts_with("Binary files ") || line == "GIT binary patch" {
        file.binary = true;
    } else if let Some(p) = line.strip_prefix("--- ") {
        if p == "/dev/null" {
            file.status = FileStatus::Added;
        } else if matches!(file.status, FileStatus::Renamed | FileStatus::Copied) {
            let p = unquote(p);
            file.old_path = Some(p.strip_prefix("a/").unwrap_or(&p).to_string());
        }
    } else if let Some(p) = line.strip_prefix("+++ ") {
        if p == "/dev/null" {
            file.status = FileStatus::Deleted;
        } else {
            let p = unquote(p);
            file.path = p.strip_prefix("b/").unwrap_or(&p).to_string();
        }
    }
}

fn parse_hunk_header(rest: &str) -> Option<Hunk> {
    let end = rest.find(" @@")?;
    let ranges = &rest[..end];
    let section = rest[end + 3..].trim().to_string();
    let mut parts = ranges.split_whitespace();
    let old = parts.next()?.strip_prefix('-')?;
    let new = parts.next()?.strip_prefix('+')?;
    let (old_start, old_lines) = parse_range(old)?;
    let (new_start, new_lines) = parse_range(new)?;
    Some(Hunk {
        old_start,
        old_lines,
        new_start,
        new_lines,
        section,
        lines: Vec::new(),
    })
}

fn parse_range(s: &str) -> Option<(u32, u32)> {
    match s.split_once(',') {
        Some((a, b)) => Some((a.parse().ok()?, b.parse().ok()?)),
        None => Some((s.parse().ok()?, 1)),
    }
}

fn split_git_header(rest: &str) -> (String, String) {
    if rest.starts_with('"') {
        let mut parts = Vec::new();
        let mut buf = String::new();
        let mut in_q = false;
        let mut chars = rest.chars().peekable();
        while let Some(c) = chars.next() {
            match c {
                '"' => {
                    in_q = !in_q;
                    buf.push(c);
                }
                ' ' if !in_q => {
                    if !buf.is_empty() {
                        parts.push(std::mem::take(&mut buf));
                    }
                }
                '\\' if in_q => {
                    buf.push(c);
                    if let Some(n) = chars.next() {
                        buf.push(n);
                    }
                }
                _ => buf.push(c),
            }
        }
        if !buf.is_empty() {
            parts.push(buf);
        }
        if parts.len() >= 2 {
            let a = unquote(&parts[0]);
            let b = unquote(&parts[1]);
            return (
                a.strip_prefix("a/").unwrap_or(&a).to_string(),
                b.strip_prefix("b/").unwrap_or(&b).to_string(),
            );
        }
    }
    let body = rest.strip_prefix("a/").unwrap_or(rest);
    if let Some(idx) = find_middle_split(body) {
        let a = &body[..idx];
        let b = &body[idx + 3..];
        return (a.to_string(), b.to_string());
    }
    match body.split_once(" b/") {
        Some((a, b)) => (a.to_string(), b.to_string()),
        None => (body.to_string(), body.to_string()),
    }
}

fn find_middle_split(body: &str) -> Option<usize> {
    let bytes = body.as_bytes();
    let len = bytes.len();
    if len < 4 || !(len - 3).is_multiple_of(2) {
        return None;
    }
    let half = (len - 3) / 2;
    let (a, rest) = bytes.split_at(half);
    (rest.starts_with(b" b/") && a == &rest[3..]).then_some(half)
}

pub(super) fn unquote(s: &str) -> String {
    let s = s.trim_end_matches('\t');
    if !(s.starts_with('"') && s.ends_with('"') && s.len() >= 2) {
        return s.to_string();
    }
    let inner = &s[1..s.len() - 1];
    let mut out: Vec<u8> = Vec::new();
    let bytes = inner.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'\\' && i + 1 < bytes.len() {
            let n = bytes[i + 1];
            match n {
                b'n' => {
                    out.push(b'\n');
                    i += 2;
                }
                b't' => {
                    out.push(b'\t');
                    i += 2;
                }
                b'a' | b'b' | b'f' | b'r' | b'v' => {
                    out.push(match n {
                        b'a' => 0x07,
                        b'b' => 0x08,
                        b'f' => 0x0c,
                        b'r' => b'\r',
                        _ => 0x0b,
                    });
                    i += 2;
                }
                b'"' | b'\\' => {
                    out.push(n);
                    i += 2;
                }
                b'0'..=b'7' if i + 3 < bytes.len() + 1 => {
                    let digits = &bytes[i + 1..(i + 4).min(bytes.len())];
                    let octal = std::str::from_utf8(digits)
                        .ok()
                        .and_then(|digits| u8::from_str_radix(digits, 8).ok());
                    if let Some(v) = octal {
                        out.push(v);
                        i += 4;
                    } else {
                        out.push(n);
                        i += 2;
                    }
                }
                _ => {
                    out.push(n);
                    i += 2;
                }
            }
        } else {
            out.push(bytes[i]);
            i += 1;
        }
    }
    String::from_utf8_lossy(&out).into_owned()
}

#[cfg(test)]
mod tests {
    use super::*;

    const SAMPLE: &str = "diff --git a/src/api.py b/src/api.py
index 1111111..2222222 100644
--- a/src/api.py
+++ b/src/api.py
@@ -1,4 +1,5 @@ import json
 import json
-import os
+import sys
+import time

 def main():
@@ -10,3 +11,3 @@ def main():
     x = 1
-    return x
+    return x + 1

diff --git a/new.py b/new.py
new file mode 100644
index 0000000..3333333
--- /dev/null
+++ b/new.py
@@ -0,0 +1,2 @@
+def added():
+    pass
diff --git a/gone.py b/gone.py
deleted file mode 100644
index 4444444..0000000
--- a/gone.py
+++ /dev/null
@@ -1 +0,0 @@
-x = 1
diff --git a/old name.py b/new name.py
similarity index 90%
rename from old name.py
rename to new name.py
diff --git a/logo.png b/logo.png
index 5555555..6666666 100644
Binary files a/logo.png and b/logo.png differ
";

    #[test]
    fn parses_statuses_and_hunks() {
        let files = parse(SAMPLE);
        assert_eq!(files.len(), 5);
        let api = &files[0];
        assert_eq!(api.path, "src/api.py");
        assert_eq!(api.status, FileStatus::Modified);
        assert_eq!(api.hunks.len(), 2);
        assert_eq!(api.adds(), 3);
        assert_eq!(api.dels(), 2);
        assert_eq!(api.hunks[0].section, "import json");
        assert_eq!(api.hunks[1].new_start, 11);
        let added: Vec<u32> = api.added_lines().into_iter().collect();
        assert_eq!(added, vec![2, 3, 12]);

        assert_eq!(files[1].status, FileStatus::Added);
        assert_eq!(files[1].path, "new.py");
        assert_eq!(files[2].status, FileStatus::Deleted);
        assert_eq!(files[2].path, "gone.py");
        assert_eq!(files[3].status, FileStatus::Renamed);
        assert_eq!(files[3].path, "new name.py");
        assert_eq!(files[3].old_path.as_deref(), Some("old name.py"));
        assert!(files[4].binary);
        assert_eq!(files[4].path, "logo.png");
    }

    #[test]
    fn marks_ranges() {
        let files = parse(SAMPLE);
        let api = &files[0];
        assert_eq!(api.mark_for_range(5, 13), Some('M'));
        assert_eq!(api.mark_for_range(2, 3), Some('A'));
        assert_eq!(api.mark_for_range(20, 30), None);
        assert_eq!(files[1].mark_for_range(1, 2), Some('A'));
    }

    #[test]
    fn hunk_hash_ignores_context() {
        let files = parse(SAMPLE);
        let h = &files[0].hunks[1];
        let mut h2 = h.clone();
        h2.lines[0].text = "    y = 2".into();
        assert_eq!(h.hash(), h2.hash());
        h2.lines[1].text = "    return y".into();
        assert_ne!(h.hash(), h2.hash());
    }

    #[test]
    fn quoted_paths() {
        let text = "diff --git \"a/sp\\303\\244ce.py\" \"b/sp\\303\\244ce.py\"\nnew file mode 100644\n--- /dev/null\n+++ \"b/sp\\303\\244ce.py\"\n@@ -0,0 +1 @@\n+x\n";
        let files = parse(text);
        assert_eq!(files[0].path, "späce.py");
    }

    #[test]
    fn quoted_paths_with_control_characters() {
        let text = "diff --git \"a/bell\\a tab\\t cr\\r.py\" \"b/bell\\a tab\\t cr\\r.py\"\n--- \"a/bell\\a tab\\t cr\\r.py\"\n+++ \"b/bell\\a tab\\t cr\\r.py\"\n@@ -1 +1 @@\n-x\n+y\n";
        let files = parse(text);
        assert_eq!(files[0].path, "bell\u{7} tab\t cr\r.py");
        assert_eq!(unquote("\"\\b\\f\\v\""), "\u{8}\u{c}\u{b}");
    }

    fn without_newline(text: &str) -> Vec<(LineKind, String, bool)> {
        let file = parse(text).remove(0);
        assert_eq!(file.hunks.len(), 1);
        file.hunks[0]
            .lines
            .iter()
            .map(|l| (l.kind, l.text.clone(), l.no_newline))
            .collect()
    }

    #[test]
    fn a_missing_final_newline_is_kept_on_the_line_it_follows() {
        let head = "diff --git a/f b/f\n--- a/f\n+++ b/f\n";
        let marker = "\\ No newline at end of file\n";
        let old_side = format!("{head}@@ -1,2 +1,2 @@\n one\n-last\n{marker}+last\n");
        assert_eq!(
            without_newline(&old_side),
            [
                (LineKind::Context, "one".to_string(), false),
                (LineKind::Del, "last".into(), true),
                (LineKind::Add, "last".into(), false),
            ]
        );
        let new_side = format!("{head}@@ -1,2 +1,2 @@\n one\n-last\n+last\n{marker}");
        assert_eq!(
            without_newline(&new_side)
                .iter()
                .map(|l| l.2)
                .collect::<Vec<_>>(),
            [false, false, true]
        );
        let both = format!("{head}@@ -1,2 +1,2 @@\n-one\n+ONE\n last\n{marker}");
        assert_eq!(
            without_newline(&both).last(),
            Some(&(LineKind::Context, "last".to_string(), true))
        );
        let neither = format!("{head}@@ -1,2 +1,2 @@\n-one\n+ONE\n last\n");
        assert!(without_newline(&neither).iter().all(|l| !l.2));
        let counted = parse(&both).remove(0);
        assert_eq!(
            (counted.adds(), counted.dels()),
            (1, 1),
            "the marker is no line"
        );
    }

    #[test]
    fn an_added_file_knows_whether_it_ends_with_a_newline() {
        let dir = std::env::temp_dir().join(format!("codemap-diff-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("ends.txt"), "one\ntwo\n").unwrap();
        std::fs::write(dir.join("stops.txt"), "one\ntwo").unwrap();
        let flags = |name: &str| -> Vec<bool> {
            added_file(&dir, name).hunks[0]
                .lines
                .iter()
                .map(|l| l.no_newline)
                .collect()
        };
        assert_eq!(flags("ends.txt"), [false, false]);
        assert_eq!(flags("stops.txt"), [false, true]);
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn an_added_file_over_the_line_limit_says_how_many_lines_are_shown() {
        let dir = std::env::temp_dir().join(format!("codemap-diff-lines-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("long.txt"), "x\n".repeat(ADDED_FILE_LINES + 1)).unwrap();
        std::fs::write(dir.join("exact.txt"), "x\n".repeat(ADDED_FILE_LINES)).unwrap();
        let long = added_file(&dir, "long.txt");
        assert_eq!(long.cut, Some(Cut::FirstLines(ADDED_FILE_LINES)));
        assert_eq!(
            long.cut.unwrap().note(),
            "… the first 20000 lines are shown"
        );
        assert_eq!(added_file(&dir, "exact.txt").cut, None);
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn unquoted_header_splits_in_the_middle() {
        assert_eq!(
            split_git_header("a/x b/y.py b/x b/y.py"),
            ("x b/y.py".to_string(), "x b/y.py".to_string())
        );
        assert_eq!(
            split_git_header("a/old.py b/new.py"),
            ("old.py".to_string(), "new.py".to_string())
        );
        assert_eq!(find_middle_split("ab b/ab"), Some(2));
        assert_eq!(find_middle_split("ab b/abc"), None);
        assert_eq!(find_middle_split("a b"), None);
    }

    fn changed_with_header(header: &str, name_on_the_lines: &str) -> String {
        let tab = if name_on_the_lines.contains(' ') {
            "\t"
        } else {
            ""
        };
        format!(
            "diff --git {header}\nindex 1111111..2222222 100644\n--- a/{name_on_the_lines}{tab}\n+++ b/{name_on_the_lines}{tab}\n@@ -1 +1,2 @@\n a\n+b\n"
        )
    }

    #[test]
    fn a_name_with_spaces_at_its_ends_is_not_renamed_from_itself() {
        for name in ["end ", " start", "x b/y", "x b/y ", " b/ ", "two  spaces  "] {
            let header = format!("a/{name} b/{name}");
            assert_eq!(
                split_git_header(&header),
                (name.to_string(), name.to_string()),
                "{header:?}"
            );
            let files = parse(&changed_with_header(&header, name));
            assert_eq!(files.len(), 1, "{name:?}");
            assert_eq!(files[0].path, name, "{name:?}");
            assert_eq!(files[0].old_path, None, "{name:?}");
            assert_eq!(files[0].status, FileStatus::Modified, "{name:?}");
            let mode_alone = parse(&format!(
                "diff --git {header}\nold mode 100644\nnew mode 100755\n"
            ));
            assert_eq!(mode_alone[0].path, name, "{name:?}");
            assert_eq!(mode_alone[0].old_path, None, "{name:?}");
        }
        for (header, name) in [
            ("\"a/tab\\there \" \"b/tab\\there \"", "tab\there "),
            ("\"a/q\\\"uote \" \"b/q\\\"uote \"", "q\"uote "),
        ] {
            let files = parse(&format!(
                "diff --git {header}\nold mode 100644\nnew mode 100755\n"
            ));
            assert_eq!(files[0].path, name, "{header:?}");
            assert_eq!(files[0].old_path, None, "{header:?}");
        }
        let renamed = parse(
            "diff --git a/old  b/new \nsimilarity index 100%\nrename from old \nrename to new \n",
        );
        assert_eq!(renamed[0].status, FileStatus::Renamed);
        assert_eq!(renamed[0].old_path.as_deref(), Some("old "));
        assert_eq!(renamed[0].path, "new ");
        let copied = parse(
            "diff --git a/one  b/x b/two \nsimilarity index 100%\ncopy from one \ncopy to x b/two \n",
        );
        assert_eq!(copied[0].status, FileStatus::Copied);
        assert_eq!(copied[0].old_path.as_deref(), Some("one "));
        assert_eq!(copied[0].path, "x b/two ");
    }

    #[test]
    fn an_unquoted_header_with_wide_names_splits_without_cutting_a_character() {
        for header in [
            "a/xy b/日本",
            "a/日本 b/xy",
            "a/é b/日",
            "a/ab b/éé",
            "a/x b/ü",
        ] {
            let (a, b) = split_git_header(header);
            assert_eq!(format!("a/{a} b/{b}"), header);
        }
        assert_eq!(find_middle_split("xy b/日本"), None);
        assert_eq!(find_middle_split("日本 b/日本"), Some(6));
        let renamed = parse(
            "diff --git a/xy b/日本\nsimilarity index 100%\nrename from xy\nrename to 日本\n",
        );
        assert_eq!(renamed[0].path, "日本");
        assert_eq!(renamed[0].old_path.as_deref(), Some("xy"));
        let same = parse("diff --git a/日本 b/日本\n--- a/日本\n+++ b/日本\n@@ -1 +1 @@\n-x\n+y\n");
        assert_eq!(
            (same[0].path.as_str(), same[0].old_path.as_deref()),
            ("日本", None)
        );
    }

    #[test]
    fn a_short_escape_before_a_wide_character_keeps_the_name() {
        assert_eq!(unquote(r#""\12é""#), "12é");
        assert_eq!(unquote(r#""\7日""#), "7日");
        assert_eq!(unquote(r#""sp\303\244ce""#), "späce");
        let text = "diff --git \"a/\\12é\" \"b/\\12é\"\n--- \"a/\\12é\"\n+++ \"b/\\12é\"\n@@ -1 +1 @@\n-x\n+y\n";
        assert_eq!(parse(text)[0].path, "12é");
    }

    #[test]
    fn line_numbers_at_the_top_of_the_range_stop_there() {
        let text = "diff --git a/f b/f\n@@ -4294967295 +4294967295,2 @@\n x\n+a\n-b\n+c\n";
        let file = parse(text).remove(0);
        let numbers: Vec<(Option<u32>, Option<u32>)> = file.hunks[0]
            .lines
            .iter()
            .map(|l| (l.old_no, l.new_no))
            .collect();
        let top = Some(u32::MAX);
        assert_eq!(numbers, [(top, top), (None, top), (top, None), (None, top)]);
        assert_eq!(file.hunks[0].new_end(), u32::MAX);
        assert!(file.touched_lines().contains(&u32::MAX));
        assert_eq!(file.mark_for_range(1, 2), None);
    }

    const MODES: &str = "diff --git a/run.sh b/run.sh
old mode 100644
new mode 100755
diff --git a/both.sh b/both.sh
old mode 100755
new mode 100644
index 1111111..2222222
--- a/both.sh
+++ b/both.sh
@@ -1 +1,2 @@
 echo
+more
diff --git a/same.py b/same.py
index 1111111..2222222 100644
--- a/same.py
+++ b/same.py
@@ -1 +1 @@
-a
+b
diff --git a/new.sh b/new.sh
new file mode 100755
index 0000000..3333333
--- /dev/null
+++ b/new.sh
@@ -0,0 +1 @@
+echo
diff --git a/gone b/gone
deleted file mode 120000
index 4444444..0000000
--- a/gone
+++ /dev/null
@@ -1 +0,0 @@
-target
\\ No newline at end of file
diff --git a/link b/link
index 5555555..6666666 120000
--- a/link
+++ b/link
@@ -1 +1 @@
-a.txt
\\ No newline at end of file
+b.txt
\\ No newline at end of file
";

    fn modes(old: Option<u32>, new: Option<u32>) -> Modes {
        Modes { old, new }
    }

    #[test]
    fn modes_are_read_from_every_line_that_names_one() {
        let files = parse(MODES);
        let read: Vec<(&str, Modes)> = files.iter().map(|f| (f.path.as_str(), f.modes)).collect();
        assert_eq!(
            read,
            [
                ("run.sh", modes(Some(PLAIN_FILE), Some(PROGRAM))),
                ("both.sh", modes(Some(PROGRAM), Some(PLAIN_FILE))),
                ("same.py", modes(Some(PLAIN_FILE), Some(PLAIN_FILE))),
                ("new.sh", modes(None, Some(PROGRAM))),
                ("gone", modes(Some(LINK), None)),
                ("link", modes(Some(LINK), Some(LINK))),
            ]
        );
        let changes: Vec<Option<(u32, u32)>> = files.iter().map(FileDiff::mode_change).collect();
        assert_eq!(
            changes,
            [
                Some((PLAIN_FILE, PROGRAM)),
                Some((PROGRAM, PLAIN_FILE)),
                None,
                None,
                None,
                None
            ]
        );
        assert!(files[0].hunks.is_empty() && files[0].status == FileStatus::Modified);
        assert_eq!((files[1].adds(), files[1].dels()), (1, 0));
        assert_eq!(files[3].status, FileStatus::Added);
        assert_eq!(files[4].status, FileStatus::Deleted);
        let links: Vec<(bool, Option<String>)> = files
            .iter()
            .map(|f| (f.is_link(), f.link_target()))
            .collect();
        assert_eq!(links[4], (true, None));
        assert_eq!(links[5], (true, Some("b.txt".to_string())));
        assert!(links[..4].iter().all(|l| *l == (false, None)));
    }

    #[test]
    fn a_mode_that_is_not_octal_is_not_kept() {
        for odd in [
            "old mode 1006448",
            "old mode +10064",
            "old mode 10064x",
            "old mode ",
            "old mode 100 644",
            "old mode 1009",
        ] {
            let text = format!("diff --git a/f b/f\n{odd}\nnew mode 100755\n");
            assert_eq!(parse(&text)[0].modes, modes(None, Some(PROGRAM)), "{odd}");
        }
        assert_eq!(mode("777777"), Some(0o777777));
        assert_eq!(mode(" 120000\t"), Some(LINK));
    }

    fn endings(old: &[&str], new: &[&str]) -> Option<LineEndings> {
        let mut text = format!(
            "diff --git a/f b/f\n--- a/f\n+++ b/f\n@@ -1,{} +1,{} @@\n",
            old.len(),
            new.len()
        );
        for line in old {
            text.push_str(&format!("-{line}\n"));
        }
        for line in new {
            text.push_str(&format!("+{line}\n"));
        }
        parse(&text).remove(0).line_endings()
    }

    #[test]
    fn a_change_of_line_endings_alone_is_told_apart_from_a_change_of_text() {
        assert_eq!(
            endings(&["one", "two"], &["one\r", "two\r"]),
            Some(LineEndings::ToCrlf)
        );
        assert_eq!(
            endings(&["one\r", "two\r"], &["one", "two"]),
            Some(LineEndings::ToLf)
        );
        assert_eq!(
            endings(&["one\r", "two"], &["one", "two\r"]),
            Some(LineEndings::Mixed)
        );
        assert_eq!(endings(&["one", "two"], &["one\r", "TWO\r"]), None);
        assert_eq!(endings(&["one\r"], &["ONE\r"]), None, "both sides have it");
        assert_eq!(endings(&["one", "two"], &["one\r"]), None);
        assert_eq!(endings(&[], &["one\r"]), None);
        assert_eq!(endings(&["a\rb"], &["ab"]), None, "a lone one inside");
        assert_eq!(endings(&["x\r"], &["x\r\r"]), None, "one more inside");
        let with_context = "diff --git a/f b/f\n--- a/f\n+++ b/f\n@@ -1,3 +1,3 @@\n same\r\n-two\n+two\r\n same\r\n";
        assert_eq!(
            parse(with_context)[0].line_endings(),
            Some(LineEndings::ToCrlf)
        );
        assert!(gains_a_carriage_return("x", "x\r"));
        assert!(!gains_a_carriage_return("x\r", "x"));
        assert!(!gains_a_carriage_return("x", "x"));
        assert!(!gains_a_carriage_return("x\r", "x\r\r"));
    }

    struct Scratch(std::path::PathBuf);

    impl Scratch {
        fn new(name: &str) -> Scratch {
            let dir =
                std::env::temp_dir().join(format!("codemap-diff-{name}-{}", std::process::id()));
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

    fn within<T: Send + 'static>(work: impl FnOnce() -> T + Send + 'static) -> T {
        let (tx, rx) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            let _ = tx.send(work());
        });
        rx.recv_timeout(std::time::Duration::from_secs(20))
            .expect("the read returns")
    }

    #[test]
    fn an_untracked_link_is_the_path_it_points_at_and_its_target_is_never_read() {
        let repo = Scratch::new("links-repo");
        let outside = Scratch::new("links-outside");
        std::fs::write(outside.0.join("secret.txt"), "one\ntwo\nthree\n").unwrap();
        std::fs::create_dir(repo.0.join("folder")).unwrap();
        let made = std::process::Command::new("mkfifo")
            .arg(outside.0.join("pipe"))
            .status()
            .unwrap();
        assert!(made.success());
        let secret = outside.0.join("secret.txt").display().to_string();
        let pipe = outside.0.join("pipe").display().to_string();
        let links = [
            ("out", secret.as_str()),
            ("folder-link", "folder"),
            ("nowhere", "missing/file"),
            ("zero", "/dev/zero"),
            ("pipe.txt", pipe.as_str()),
        ];
        for (name, target) in links {
            std::os::unix::fs::symlink(target, repo.0.join(name)).unwrap();
        }
        let root = repo.0.clone();
        let names = links.map(|(name, _)| name);
        let read = within(move || names.map(|name| added_file(&root, name)));
        for (file, (name, target)) in read.iter().zip(links) {
            assert_eq!(file.path, name);
            assert_eq!(file.status, FileStatus::Added);
            assert_eq!(file.modes, modes(None, Some(LINK)), "{name}");
            assert!(file.is_link() && !file.binary && file.unread.is_none());
            assert_eq!((file.adds(), file.dels()), (1, 0), "{name}");
            let line = &file.hunks[0].lines[0];
            assert_eq!((line.text.as_str(), line.no_newline), (target, true));
            assert_eq!(file.link_target().as_deref(), Some(target));
        }
        assert_eq!(
            std::fs::read_to_string(outside.0.join("secret.txt")).unwrap(),
            "one\ntwo\nthree\n"
        );
    }

    #[test]
    fn a_repository_inside_is_named_and_not_read() {
        let repo = Scratch::new("nested");
        std::fs::create_dir_all(repo.0.join("inner/.git")).unwrap();
        let file = added_file(&repo.0, "inner/");
        assert_eq!(file.path, "inner/");
        assert!(file.is_repository() && file.hunks.is_empty() && file.unread.is_none());
        assert!(!added_file(&repo.0, "other").is_repository());
    }

    fn gone(path: &str, mode: &str, lines: &[&str]) -> String {
        let mut text = format!("diff --git a/{path} b/{path}\ndeleted file mode {mode}\nindex 1111111..0000000\n--- a/{path}\n+++ /dev/null\n");
        if !lines.is_empty() {
            text.push_str(&format!("@@ -1,{} +0,0 @@\n", lines.len()));
            text.extend(lines.iter().map(|l| format!("-{l}\n")));
        }
        text
    }

    fn came(path: &str, mode: &str, lines: &[&str]) -> String {
        let mut text = format!("diff --git a/{path} b/{path}\nnew file mode {mode}\nindex 0000000..2222222\n--- /dev/null\n+++ b/{path}\n");
        if !lines.is_empty() {
            text.push_str(&format!("@@ -0,0 +1,{} @@\n", lines.len()));
            text.extend(lines.iter().map(|l| format!("+{l}\n")));
        }
        text
    }

    fn told(files: &[FileDiff]) -> Vec<(String, char, usize, usize)> {
        files
            .iter()
            .map(|f| (f.path.clone(), f.status.letter(), f.adds(), f.dels()))
            .collect()
    }

    #[test]
    fn the_two_halves_git_writes_for_a_change_of_kind_are_one_change() {
        let link_to_file = format!(
            "{}{}",
            gone("l2f", "120000", &["target.txt"]),
            came("l2f", "100644", &["now a file", "two"])
        );
        let files = parse(&link_to_file);
        assert_eq!(told(&files), [("l2f".to_string(), 'T', 2, 1)]);
        let file = &files[0];
        assert_eq!(file.status, FileStatus::KindChanged);
        assert_eq!(file.modes, modes(Some(LINK), Some(PLAIN_FILE)));
        assert_eq!(file.mode_change(), Some((LINK, PLAIN_FILE)));
        assert_eq!(
            file.kind_change(),
            Some(KindChange {
                was: Kind::Link,
                now: Kind::File
            })
        );
        assert_eq!(file.old_path, None);
        assert_eq!(file.hunks.len(), 2);
        assert_eq!(file.hunks[0].lines[0].kind, LineKind::Del, "removed first");
        assert_eq!(file.hunks[1].lines[0].text, "now a file");
        assert!(!file.is_link() && file.link_target().is_none());

        let file_to_link = format!(
            "{}{}",
            gone("f2l.txt", "100644", &["plain file"]),
            came("f2l.txt", "120000", &["target.txt"])
        );
        let file = parse(&file_to_link).remove(0);
        assert_eq!(
            file.kind_change(),
            Some(KindChange {
                was: Kind::File,
                now: Kind::Link
            })
        );
        assert_eq!(file.link_target().as_deref(), Some("target.txt"));

        let sha = "49c30a32667e70b91b8985f10920783cef88b6d6";
        let subproject = format!("Subproject commit {sha}");
        for (was, now, kinds) in [
            ("100755", "160000", (Kind::File, Kind::Submodule)),
            ("160000", "100644", (Kind::Submodule, Kind::File)),
            ("120000", "160000", (Kind::Link, Kind::Submodule)),
            ("160000", "120000", (Kind::Submodule, Kind::Link)),
        ] {
            let text = format!(
                "{}{}",
                gone("lib", was, &[&subproject]),
                came("lib", now, &[&subproject])
            );
            let file = parse(&text).remove(0);
            assert_eq!(
                file.kind_change().map(|k| (k.was, k.now)),
                Some(kinds),
                "{was} {now}"
            );
        }
    }

    #[test]
    fn only_what_git_pairs_is_joined() {
        let real_delete_then_add = format!(
            "{}{}",
            gone("a", "100644", &["x"]),
            came("a/b", "100644", &["y"])
        );
        assert_eq!(
            told(&parse(&real_delete_then_add)),
            [("a".into(), 'D', 0, 1), ("a/b".into(), 'A', 1, 0)]
        );
        let folder_then_file = format!(
            "{}{}",
            gone("a/b", "100644", &["x"]),
            came("a", "120000", &["y"])
        );
        assert_eq!(
            told(&parse(&folder_then_file)),
            [("a/b".into(), 'D', 0, 1), ("a".into(), 'A', 1, 0)]
        );
        let other_order = format!(
            "{}{}",
            came("l", "120000", &["t"]),
            gone("l", "100644", &["x"])
        );
        assert_eq!(
            told(&parse(&other_order)),
            [("l".into(), 'A', 1, 0), ("l".into(), 'D', 0, 1)]
        );
        let same_kind = format!(
            "{}{}",
            gone("p", "100644", &["x"]),
            came("p", "100755", &["y"])
        );
        assert_eq!(
            told(&parse(&same_kind)),
            [("p".into(), 'D', 0, 1), ("p".into(), 'A', 1, 0)]
        );
        let unknown_kind = format!(
            "{}{}",
            gone("t", "040000", &["x"]),
            came("t", "100644", &["y"])
        );
        assert_eq!(told(&parse(&unknown_kind)).len(), 2);
        let between = format!(
            "{}{}{}",
            gone("l", "100644", &["x"]),
            came("m", "100644", &["z"]),
            came("l", "120000", &["t"])
        );
        assert_eq!(told(&parse(&between)).len(), 3);
        let three = format!(
            "{}{}{}",
            gone("l", "100644", &["x"]),
            came("l", "120000", &["t"]),
            came("l", "100644", &["again"])
        );
        assert_eq!(
            told(&parse(&three)),
            [("l".into(), 'T', 1, 1), ("l".into(), 'A', 1, 0)],
            "a half is joined once"
        );
    }

    #[test]
    fn a_half_with_no_hunk_still_joins() {
        let empty_file_to_link = format!(
            "{}{}",
            gone("e", "100644", &[]),
            came("e", "120000", &["t"])
        );
        let file = parse(&empty_file_to_link).remove(0);
        assert_eq!(
            (file.status, file.hunks.len()),
            (FileStatus::KindChanged, 1)
        );
        let binary_to_link = "diff --git a/b b/b\ndeleted file mode 100644\nindex 1111111..0000000\nBinary files a/b and /dev/null differ\ndiff --git a/b b/b\nnew file mode 120000\nindex 0000000..2222222\n--- /dev/null\n+++ b/b\n@@ -0,0 +1 @@\n+t\n\\ No newline at end of file\n";
        let file = parse(binary_to_link).remove(0);
        assert_eq!(file.status, FileStatus::KindChanged);
        assert!(file.binary);
        assert_eq!(file.link_target().as_deref(), Some("t"));
    }

    #[test]
    fn a_rename_beside_a_change_of_kind_reads_as_git_wrote_it() {
        let text = format!(
            "diff --git a/old.txt b/new.txt\nsimilarity index 100%\nrename from old.txt\nrename to new.txt\n{}{}",
            gone("new.txt", "100644", &["x"]),
            came("new.txt", "120000", &["t"])
        );
        let files = parse(&text);
        assert_eq!(
            told(&files),
            [("new.txt".into(), 'R', 0, 0), ("new.txt".into(), 'T', 1, 1)]
        );
        assert_eq!(files[0].old_path.as_deref(), Some("old.txt"));
    }

    #[test]
    fn deletion_touches_neighbours() {
        let text =
            "diff --git a/f.py b/f.py\n--- a/f.py\n+++ b/f.py\n@@ -1,4 +1,3 @@\n a\n-b\n c\n d\n";
        let files = parse(text);
        let t: Vec<u32> = files[0].touched_lines().into_iter().collect();
        assert!(t.contains(&2));
    }
}

use std::collections::BTreeSet;

use crate::contents::{self, Unread};
use crate::util;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FileStatus {
    Added,
    Modified,
    Deleted,
    Renamed,
    Copied,
    Untracked,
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
        }
    }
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

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FileDiff {
    pub path: String,
    pub old_path: Option<String>,
    pub status: FileStatus,
    pub binary: bool,
    pub hunks: Vec<Hunk>,
    pub unread: Option<Unread>,
    pub cut: Option<Cut>,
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

const ADDED_FILE_LINES: usize = 20_000;
pub const ADDED_FILE_BYTES: u64 = 4 * 1024 * 1024;

fn not_shown(rel: &str, why: Unread) -> FileDiff {
    FileDiff {
        path: rel.to_string(),
        old_path: None,
        status: FileStatus::Added,
        binary: false,
        hunks: Vec::new(),
        unread: Some(why),
        cut: None,
    }
}

pub fn added_file(root: &std::path::Path, rel: &str) -> FileDiff {
    let head = match contents::head(&root.join(rel), ADDED_FILE_BYTES) {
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
        let mut lines: Vec<DiffLine> = complete
            .lines()
            .take(ADDED_FILE_LINES)
            .enumerate()
            .map(|(i, l)| DiffLine {
                kind: LineKind::Add,
                old_no: None,
                new_no: Some(i as u32 + 1),
                text: l.to_string(),
                no_newline: false,
            })
            .collect();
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
        let n = lines.len() as u32;
        hunks.push(Hunk {
            old_start: 0,
            old_lines: 0,
            new_start: 1,
            new_lines: n,
            section: String::new(),
            lines,
        });
    }
    FileDiff {
        path: rel.to_string(),
        old_path: None,
        status: FileStatus::Added,
        binary,
        hunks,
        unread: None,
        cut,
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
            let (a, b) = split_git_header(rest);
            cur = Some(FileDiff {
                path: b.clone(),
                old_path: if a != b { Some(a) } else { None },
                status: FileStatus::Modified,
                binary: false,
                hunks: Vec::new(),
                unread: None,
                cut: None,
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
    files
}

fn parse_header_line(file: &mut FileDiff, line: &str) {
    if line.starts_with("new file mode") {
        file.status = FileStatus::Added;
    } else if line.starts_with("deleted file mode") {
        file.status = FileStatus::Deleted;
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
    let rest = rest.trim();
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

    #[test]
    fn deletion_touches_neighbours() {
        let text =
            "diff --git a/f.py b/f.py\n--- a/f.py\n+++ b/f.py\n@@ -1,4 +1,3 @@\n a\n-b\n c\n d\n";
        let files = parse(text);
        let t: Vec<u32> = files[0].touched_lines().into_iter().collect();
        assert!(t.contains(&2));
    }
}

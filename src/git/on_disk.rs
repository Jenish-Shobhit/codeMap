use std::ffi::{CStr, CString};
use std::io;
use std::os::fd::{AsRawFd, FromRawFd, OwnedFd};
use std::os::unix::fs::{MetadataExt, OpenOptionsExt};
use std::path::Path;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Folder,
    Link,
    File,
}

impl Kind {
    fn of(mode: libc::mode_t) -> Kind {
        match mode & libc::S_IFMT {
            libc::S_IFDIR => Kind::Folder,
            libc::S_IFLNK => Kind::Link,
            _ => Kind::File,
        }
    }

    pub fn words(self) -> &'static str {
        match self {
            Kind::Folder => "a folder",
            Kind::Link => "a link",
            Kind::File => "a file",
        }
    }
}

#[derive(Debug)]
pub enum Stop {
    NotAFolder(Kind),
    Gone,
    Failed(io::Error),
}

#[derive(Debug)]
pub struct Blocked {
    pub at: String,
    pub stop: Stop,
}

struct Folder(OwnedFd);

fn owned(fd: libc::c_int) -> io::Result<OwnedFd> {
    if fd < 0 {
        return Err(io::Error::last_os_error());
    }
    Ok(unsafe { OwnedFd::from_raw_fd(fd) })
}

fn done(status: libc::c_int) -> io::Result<()> {
    match status {
        0 => Ok(()),
        _ => Err(io::Error::last_os_error()),
    }
}

impl Folder {
    fn open_following_links(path: &Path) -> io::Result<Folder> {
        let opened = std::fs::OpenOptions::new()
            .read(true)
            .custom_flags(libc::O_DIRECTORY)
            .open(path)?;
        Ok(Folder(OwnedFd::from(opened)))
    }

    fn open_folder_that_is_not_a_link(&self, name: &CStr) -> io::Result<Folder> {
        let flags = libc::O_RDONLY | libc::O_DIRECTORY | libc::O_NOFOLLOW | libc::O_CLOEXEC;
        let fd = unsafe { libc::openat(self.0.as_raw_fd(), name.as_ptr(), flags) };
        owned(fd).map(Folder)
    }

    fn about_without_following(&self, name: &CStr) -> io::Result<libc::stat> {
        let mut about = std::mem::MaybeUninit::<libc::stat>::uninit();
        let status = unsafe {
            libc::fstatat(
                self.0.as_raw_fd(),
                name.as_ptr(),
                about.as_mut_ptr(),
                libc::AT_SYMLINK_NOFOLLOW,
            )
        };
        done(status)?;
        Ok(unsafe { about.assume_init() })
    }

    fn kind_without_following(&self, name: &CStr) -> io::Result<Kind> {
        Ok(Kind::of(self.about_without_following(name)?.st_mode))
    }

    fn remove_entry_that_is_not_a_folder(&self, name: &CStr) -> io::Result<()> {
        done(unsafe { libc::unlinkat(self.0.as_raw_fd(), name.as_ptr(), 0) })
    }

    fn why_not_opened(&self, name: &CStr, failed: io::Error) -> Stop {
        match self.kind_without_following(name) {
            Ok(Kind::Folder) => Stop::Failed(failed),
            Ok(kind) => Stop::NotAFolder(kind),
            Err(e) if e.kind() == io::ErrorKind::NotFound => Stop::Gone,
            Err(e) => Stop::Failed(e),
        }
    }
}

pub fn parts_of(rel: &str) -> Option<Vec<&str>> {
    if rel.starts_with('/') {
        return None;
    }
    let parts: Vec<&str> = rel.split('/').filter(|part| !part.is_empty()).collect();
    let plain = |part: &&str| !matches!(*part, "." | "..") && !part.contains('\0');
    (!parts.is_empty() && parts.iter().all(plain)).then_some(parts)
}

pub struct Reached {
    folder: Folder,
    last: CString,
}

impl Reached {
    pub fn kind(&self) -> io::Result<Option<Kind>> {
        match self.folder.kind_without_following(&self.last) {
            Ok(kind) => Ok(Some(kind)),
            Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(None),
            Err(e) => Err(e),
        }
    }

    pub fn seen(&self) -> Option<Seen> {
        let about = self.folder.about_without_following(&self.last).ok()?;
        Some(Seen::of(&about))
    }

    pub fn remove(&self) -> io::Result<()> {
        self.folder.remove_entry_that_is_not_a_folder(&self.last)
    }
}

fn c_name(part: &str) -> CString {
    CString::new(part.as_bytes()).unwrap_or_default()
}

pub fn reach(root: &Path, parts: &[&str]) -> Result<Reached, Blocked> {
    let (last, above) = parts.split_last().ok_or_else(|| Blocked {
        at: String::new(),
        stop: Stop::Gone,
    })?;
    let mut folder = Folder::open_following_links(root).map_err(|e| Blocked {
        at: root.display().to_string(),
        stop: match e.kind() {
            io::ErrorKind::NotFound => Stop::Gone,
            _ => Stop::Failed(e),
        },
    })?;
    for (depth, part) in above.iter().enumerate() {
        let name = c_name(part);
        folder = match folder.open_folder_that_is_not_a_link(&name) {
            Ok(below) => below,
            Err(failed) => {
                return Err(Blocked {
                    at: parts[..=depth].join("/"),
                    stop: folder.why_not_opened(&name, failed),
                })
            }
        };
    }
    Ok(Reached {
        folder,
        last: c_name(last),
    })
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Seen {
    entry: (libc::dev_t, libc::ino_t),
    mode: libc::mode_t,
    size: libc::off_t,
    written: (libc::time_t, libc::c_long),
    changed: (libc::time_t, libc::c_long),
}

impl Seen {
    fn of(about: &libc::stat) -> Seen {
        Seen {
            entry: (about.st_dev, about.st_ino),
            mode: about.st_mode,
            size: about.st_size,
            written: (about.st_mtime, about.st_mtime_nsec),
            changed: (about.st_ctime, about.st_ctime_nsec),
        }
    }
}

pub fn seen(root: &Path, rel: &str) -> Option<Seen> {
    reach(root, &parts_of(rel)?).ok()?.seen()
}

pub fn same_entry(a: &Path, b: &Path) -> bool {
    let entry = |path: &Path| {
        std::fs::symlink_metadata(path)
            .ok()
            .map(|about| (about.dev(), about.ino()))
    };
    matches!((entry(a), entry(b)), (Some(x), Some(y)) if x == y)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Piece {
    Ascii(u8),
    NotAscii,
}

fn pieces(part: &str) -> Vec<Piece> {
    let mut out = Vec::with_capacity(part.len());
    for c in part.chars() {
        match u8::try_from(c) {
            Ok(byte) if byte.is_ascii() => out.push(Piece::Ascii(byte.to_ascii_lowercase())),
            _ if out.last() == Some(&Piece::NotAscii) => {}
            _ => out.push(Piece::NotAscii),
        }
    }
    out
}

fn could_be_one_name(a: &[Piece], b: &[Piece]) -> bool {
    if !a.contains(&Piece::NotAscii) && !b.contains(&Piece::NotAscii) {
        return a == b;
    }
    let width = b.len() + 1;
    let mut reach = vec![false; (a.len() + 1) * width];
    reach[0] = true;
    for i in 0..=a.len() {
        for j in 0..=b.len() {
            if !reach[i * width + j] {
                continue;
            }
            let (here, there) = (a.get(i), b.get(j));
            for (wide, ends, takes) in [
                (here, (i + 1, j), (i, j + 1)),
                (there, (i, j + 1), (i + 1, j)),
            ] {
                if wide == Some(&Piece::NotAscii) {
                    reach[ends.0 * width + ends.1] = true;
                    if takes.0 <= a.len() && takes.1 <= b.len() {
                        reach[takes.0 * width + takes.1] = true;
                    }
                }
            }
            if let (Some(Piece::Ascii(x)), Some(Piece::Ascii(y))) = (here, there) {
                if x == y {
                    reach[(i + 1) * width + j + 1] = true;
                }
            }
        }
    }
    reach[a.len() * width + b.len()]
}

pub fn may_name_one_file(a: &str, b: &str) -> bool {
    let split = |path: &str| -> Vec<Vec<Piece>> {
        path.split('/')
            .filter(|part| !part.is_empty())
            .map(pieces)
            .collect()
    };
    let (a, b) = (split(a), split(b));
    a.len() == b.len() && a.iter().zip(&b).all(|(x, y)| could_be_one_name(x, y))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_that_differ_only_by_case_may_name_one_file() {
        for (a, b) in [
            ("readme", "README"),
            ("docs/ReadMe.md", "DOCS/readme.MD"),
            ("a/b/c", "A/B/C"),
            ("nested/", "nested"),
        ] {
            assert!(may_name_one_file(a, b), "{a} {b}");
            assert!(may_name_one_file(b, a), "{b} {a}");
        }
    }

    #[test]
    fn composed_and_decomposed_letters_and_other_cases_may_name_one_file() {
        for (a, b) in [
            ("caf\u{e9}.txt", "cafe\u{301}.txt"),
            ("CAF\u{c9}.txt", "cafe\u{301}.txt"),
            ("na\u{ef}ve", "nai\u{308}ve"),
            ("\u{e9}\u{e9}", "e\u{301}e\u{301}"),
            ("\u{ac00}", "\u{1100}\u{1161}"),
            ("\u{212a}config", "kconfig"),
            ("\u{1d6}", "u\u{308}\u{304}"),
            ("x/\u{c5}/y", "X/A\u{30a}/Y"),
        ] {
            assert!(may_name_one_file(a, b), "{a:?} {b:?}");
            assert!(may_name_one_file(b, a), "{b:?} {a:?}");
        }
    }

    #[test]
    fn names_that_no_disk_takes_for_one_are_told_apart() {
        for (a, b) in [
            ("readme", "readme.md"),
            ("readme", "read"),
            ("a/readme", "readme"),
            ("a/b", "a/c"),
            ("a/b", "ab"),
            ("caf\u{e9}.txt", "cafe.md"),
            ("x\u{e9}", "y\u{e9}"),
            ("\u{e9}a", "\u{e9}b"),
        ] {
            assert!(!may_name_one_file(a, b), "{a:?} {b:?}");
            assert!(!may_name_one_file(b, a), "{b:?} {a:?}");
        }
    }

    #[test]
    fn a_part_that_climbs_or_names_nothing_is_refused() {
        for rel in [
            "",
            "/",
            "/etc/passwd",
            ".",
            "..",
            "a/../b",
            "./a",
            "a/./b",
            "a\0b",
        ] {
            assert_eq!(parts_of(rel), None, "{rel:?}");
        }
        assert_eq!(parts_of("a/b.txt"), Some(vec!["a", "b.txt"]));
        assert_eq!(parts_of("nested/"), Some(vec!["nested"]));
        assert_eq!(parts_of("-x/ \u{1b}[31m"), Some(vec!["-x", " \u{1b}[31m"]));
    }
}

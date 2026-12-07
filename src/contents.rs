use std::fs::{File, OpenOptions};
use std::io::{ErrorKind, Read};
use std::os::unix::fs::OpenOptionsExt;
use std::path::Path;

use crate::files::human_size;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Unread {
    Missing,
    NotRegular,
    TooLarge(u64),
    Failed(String),
    NotReadByGit,
}

impl Unread {
    pub fn says(&self) -> String {
        match self {
            Unread::Missing => "no such file".to_string(),
            Unread::NotRegular => "not a regular file".to_string(),
            Unread::NotReadByGit => "git cannot read it (not a regular file)".to_string(),
            Unread::TooLarge(size) => format!("too large to show · {}", human_size(*size)),
            Unread::Failed(why) => format!("cannot read this file: {why}"),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Head {
    pub bytes: Vec<u8>,
    pub size: u64,
    pub cut: bool,
}

fn unread(e: std::io::Error) -> Unread {
    if e.kind() == ErrorKind::NotFound {
        Unread::Missing
    } else {
        Unread::Failed(e.to_string())
    }
}

pub(crate) fn open_regular(path: &Path) -> Result<(File, u64), Unread> {
    if !std::fs::metadata(path).map_err(unread)?.is_file() {
        return Err(Unread::NotRegular);
    }
    let file = OpenOptions::new()
        .read(true)
        .custom_flags(libc::O_NONBLOCK | libc::O_NOCTTY)
        .open(path)
        .map_err(unread)?;
    let opened = file.metadata().map_err(unread)?;
    if !opened.is_file() {
        return Err(Unread::NotRegular);
    }
    Ok((file, opened.len()))
}

fn at_most(file: File, cap: u64) -> Result<Vec<u8>, Unread> {
    let mut bytes = Vec::new();
    file.take(cap.saturating_add(1))
        .read_to_end(&mut bytes)
        .map_err(unread)?;
    Ok(bytes)
}

pub fn head(path: &Path, cap: u64) -> Result<Head, Unread> {
    let (file, size) = open_regular(path)?;
    let mut bytes = at_most(file, cap)?;
    let cut = bytes.len() as u64 > cap;
    bytes.truncate(cap as usize);
    Ok(Head {
        size: size.max(bytes.len() as u64),
        bytes,
        cut: cut || size > cap,
    })
}

pub fn whole(path: &Path, cap: u64) -> Result<Vec<u8>, Unread> {
    let (file, size) = open_regular(path)?;
    if size > cap {
        return Err(Unread::TooLarge(size));
    }
    let bytes = at_most(file, cap)?;
    if bytes.len() as u64 > cap {
        return Err(Unread::TooLarge(bytes.len() as u64));
    }
    Ok(bytes)
}

pub fn whole_text(path: &Path, cap: u64) -> Result<String, Unread> {
    whole(path, cap).map(|bytes| String::from_utf8_lossy(&bytes).into_owned())
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LineCount {
    pub lines: u64,
    pub whole: bool,
}

const COUNTING_CHUNK: usize = 256 * 1024;

pub fn count_lines(path: &Path, cap: u64) -> Result<LineCount, Unread> {
    let (file, _) = open_regular(path)?;
    let mut counting = file.take(cap);
    let mut chunk = vec![0u8; COUNTING_CHUNK];
    let (mut breaks, mut read, mut last) = (0u64, 0u64, b'\n');
    loop {
        let got = match counting.read(&mut chunk) {
            Ok(0) => break,
            Ok(got) => got,
            Err(e) if e.kind() == ErrorKind::Interrupted => continue,
            Err(e) => return Err(unread(e)),
        };
        breaks += chunk[..got].iter().filter(|b| **b == b'\n').count() as u64;
        read += got as u64;
        last = chunk[got - 1];
    }
    let whole = read < cap || counting.into_inner().read(&mut [0u8; 1]).map_err(unread)? == 0;
    let unfinished_last_line = u64::from(whole && last != b'\n');
    Ok(LineCount {
        lines: breaks + unfinished_last_line,
        whole,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    struct Scratch(PathBuf);

    impl Scratch {
        fn new(name: &str) -> Scratch {
            let dir = std::env::temp_dir()
                .join(format!("codemap-contents-{name}-{}", std::process::id()));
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
    fn a_regular_file_and_a_link_to_one_are_read() {
        let s = Scratch::new("regular");
        std::fs::write(s.0.join("AGENTS.md"), "hello\n").unwrap();
        std::os::unix::fs::symlink("AGENTS.md", s.0.join("CLAUDE.md")).unwrap();
        assert_eq!(
            whole_text(&s.0.join("CLAUDE.md"), 100),
            Ok("hello\n".into())
        );
        assert_eq!(
            head(&s.0.join("AGENTS.md"), 3),
            Ok(Head {
                bytes: b"hel".to_vec(),
                size: 6,
                cut: true
            })
        );
        assert_eq!(whole(&s.0.join("AGENTS.md"), 5), Err(Unread::TooLarge(6)));
        assert_eq!(whole(&s.0.join("gone"), 5), Err(Unread::Missing));
    }

    #[test]
    fn pipes_devices_and_folders_are_refused_without_blocking() {
        let s = Scratch::new("odd");
        let made = std::process::Command::new("mkfifo")
            .arg(s.0.join("pipe"))
            .status()
            .unwrap();
        assert!(made.success());
        std::os::unix::fs::symlink(s.0.join("pipe"), s.0.join("pipe.txt")).unwrap();
        std::os::unix::fs::symlink("/dev/zero", s.0.join("zero")).unwrap();
        let dir = s.0.clone();
        let refused = within(move || {
            ["pipe", "pipe.txt", "zero", "."].map(|name| {
                (
                    whole(&dir.join(name), 1 << 20).err(),
                    head(&dir.join(name), 1 << 20).err(),
                )
            })
        });
        for (whole, head) in refused {
            assert_eq!(whole, Some(Unread::NotRegular));
            assert_eq!(head, Some(Unread::NotRegular));
        }
        assert_eq!(
            within(|| whole(Path::new("/dev/null"), 1)),
            Err(Unread::NotRegular)
        );
    }

    #[test]
    fn the_reason_reads_like_the_other_notes() {
        assert_eq!(Unread::NotRegular.says(), "not a regular file");
        assert_eq!(
            Unread::TooLarge(5 * 1024 * 1024).says(),
            "too large to show · 5.0 MB"
        );
    }
}

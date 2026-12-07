use std::io::ErrorKind;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};

use crate::app::App;
use crate::ask::{Ask, Opening};
use crate::util;

pub const SHOWN_AT_ONCE: &[(&str, &str)] = &[
    (
        "pictures",
        "png jpg jpeg gif webp bmp tif tiff heic heif avif ico",
    ),
    ("PDF", "pdf"),
    ("audio", "mp3 m4a aac wav aif aiff flac ogg oga opus"),
    ("video", "mp4 m4v mov webm mkv avi mpg mpeg"),
    ("text", "md markdown txt text log rst adoc org"),
];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Why {
    NotOnTheList,
    Executable,
    NamesItsApplication,
    Bundle,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Judged {
    Opens(PathBuf),
    Asks(PathBuf, Why),
    Gone,
    NotAFileOrFolder,
    Unreadable(String),
}

pub fn shown_at_once(name: &str) -> bool {
    util::extension_of(name).is_some_and(|extension| {
        SHOWN_AT_ONCE
            .iter()
            .any(|(_, listed)| listed.split_whitespace().any(|e| e == extension))
    })
}

fn name_of(path: &Path) -> String {
    path.file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_default()
}

fn folder_is_a_bundle(folder: &Path) -> bool {
    util::extension_of(&name_of(folder)).is_some() || folder.join("Contents").is_dir()
}

#[cfg(target_os = "macos")]
fn names_its_application(file: &Path) -> bool {
    use std::os::unix::ffi::OsStrExt;
    let Ok(path) = std::ffi::CString::new(file.as_os_str().as_bytes()) else {
        return true;
    };
    let attribute = c"com.apple.LaunchServices.OpenWith";
    let found = unsafe {
        libc::getxattr(
            path.as_ptr(),
            attribute.as_ptr(),
            std::ptr::null_mut(),
            0,
            0,
            libc::XATTR_NOFOLLOW,
        )
    };
    found >= 0
}

#[cfg(not(target_os = "macos"))]
fn names_its_application(_file: &Path) -> bool {
    false
}

pub fn judge(named: &Path) -> Judged {
    let real = match std::fs::canonicalize(named) {
        Ok(real) => real,
        Err(e) if e.kind() == ErrorKind::NotFound => return Judged::Gone,
        Err(e) => return Judged::Unreadable(e.to_string()),
    };
    let about = match std::fs::metadata(&real) {
        Ok(about) => about,
        Err(e) if e.kind() == ErrorKind::NotFound => return Judged::Gone,
        Err(e) => return Judged::Unreadable(e.to_string()),
    };
    if about.is_dir() {
        return match folder_is_a_bundle(&real) {
            true => Judged::Asks(real, Why::Bundle),
            false => Judged::Opens(real),
        };
    }
    if !about.is_file() {
        return Judged::NotAFileOrFolder;
    }
    if about.permissions().mode() & 0o111 != 0 {
        return Judged::Asks(real, Why::Executable);
    }
    if !shown_at_once(&name_of(&real)) {
        return Judged::Asks(real, Why::NotOnTheList);
    }
    if names_its_application(&real) {
        return Judged::Asks(real, Why::NamesItsApplication);
    }
    Judged::Opens(real)
}

fn shown(name: &str) -> String {
    util::shown_name(name)
}

impl App {
    pub fn open_in_own_app(&mut self) -> Option<PathBuf> {
        let at = self.location()?;
        let named = self.root.join(&at.path);
        let selected = shown(&name_of(&named));
        if let Some(why) = crate::files::refusal(&named, "open") {
            self.message = Some(why);
            return None;
        }
        match judge(&named) {
            Judged::Opens(real) => Some(real),
            Judged::Asks(real, why) => {
                let target = shown(&name_of(&real));
                let name = match target == selected || selected.is_empty() {
                    true => target,
                    false => format!("{selected} → {target}"),
                };
                self.confirm = Some(Ask::Open(Opening {
                    path: real,
                    name,
                    folder: why == Why::Bundle,
                }));
                None
            }
            Judged::Gone => {
                self.message = Some(format!("{selected} no longer exists"));
                None
            }
            Judged::NotAFileOrFolder => {
                self.message = Some(format!("{selected} is not a file or a folder"));
                None
            }
            Judged::Unreadable(why) => {
                self.message = Some(format!("cannot open {selected}: {why}"));
                None
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::fs::symlink;

    struct Folder(PathBuf);

    impl Folder {
        fn new(name: &str) -> Folder {
            let path =
                std::env::temp_dir().join(format!("codemap-own-app-{name}-{}", std::process::id()));
            let _ = std::fs::remove_dir_all(&path);
            std::fs::create_dir_all(&path).unwrap();
            Folder(path.canonicalize().unwrap())
        }

        fn file(&self, name: &str, mode: u32) -> PathBuf {
            let path = self.0.join(name);
            std::fs::write(&path, "x").unwrap();
            std::fs::set_permissions(&path, std::fs::Permissions::from_mode(mode)).unwrap();
            path
        }
    }

    impl Drop for Folder {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    #[derive(Debug, PartialEq, Eq)]
    enum Answer {
        Opens,
        Asks,
    }

    fn answer(judged: &Judged) -> Answer {
        match judged {
            Judged::Opens(_) => Answer::Opens,
            Judged::Asks(..) => Answer::Asks,
            other => panic!("{other:?}"),
        }
    }

    #[test]
    fn names_and_kinds_decide_whether_o_asks() {
        let folder = Folder::new("names");
        let table: &[(&str, u32, Answer)] = &[
            ("popup.png", 0o644, Answer::Opens),
            ("photo.JPG", 0o644, Answer::Opens),
            ("Report.PDF", 0o644, Answer::Opens),
            ("song.mp3", 0o644, Answer::Opens),
            ("clip.mov", 0o644, Answer::Opens),
            ("README.md", 0o644, Answer::Opens),
            ("notes.txt", 0o644, Answer::Opens),
            ("data.csv", 0o644, Answer::Asks),
            ("Cargo.toml", 0o644, Answer::Asks),
            ("ci.YML", 0o644, Answer::Asks),
            ("package.json", 0o644, Answer::Asks),
            ("install.sh", 0o644, Answer::Asks),
            ("tool.py", 0o644, Answer::Asks),
            ("main.rs", 0o644, Answer::Asks),
            ("page.html", 0o644, Answer::Asks),
            ("logo.svg", 0o644, Answer::Asks),
            ("run.command", 0o644, Answer::Asks),
            ("Run.COMMAND", 0o644, Answer::Asks),
            ("helper.tool", 0o644, Answer::Asks),
            ("setup.pkg", 0o644, Answer::Asks),
            ("disk.dmg", 0o644, Answer::Asks),
            ("app.jar", 0o644, Answer::Asks),
            ("do.workflow", 0o644, Answer::Asks),
            ("shell.terminal", 0o644, Answer::Asks),
            ("script.scpt", 0o644, Answer::Asks),
            ("link.webloc", 0o644, Answer::Asks),
            ("link.inetloc", 0o644, Answer::Asks),
            ("link.fileloc", 0o644, Answer::Asks),
            ("entry.desktop", 0o644, Answer::Asks),
            ("Tool.AppImage", 0o644, Answer::Asks),
            ("archive.zip", 0o644, Answer::Asks),
            ("report.pdf.command", 0o644, Answer::Asks),
            ("report.command.pdf", 0o644, Answer::Opens),
            ("report.pdf.", 0o644, Answer::Asks),
            ("report.pdf ", 0o644, Answer::Asks),
            ("report.pdf..", 0o644, Answer::Asks),
            ("...", 0o644, Answer::Asks),
            ("..pdf", 0o644, Answer::Opens),
            (".pdf", 0o644, Answer::Asks),
            ("Makefile", 0o644, Answer::Asks),
            ("LICENSE", 0o644, Answer::Asks),
            ("clip.m\u{212a}v", 0o644, Answer::Asks),
            ("notes\u{202e}fdp.command", 0o644, Answer::Asks),
            ("notes.txt", 0o755, Answer::Asks),
            ("readme.md", 0o744, Answer::Asks),
            ("photo.png", 0o701, Answer::Asks),
        ];
        for (name, mode, expected) in table {
            let path = folder.file(name, *mode);
            assert_eq!(
                answer(&judge(&path)),
                *expected,
                "{name:?} with mode {mode:o}"
            );
            std::fs::remove_file(&path).unwrap();
        }
    }

    #[test]
    fn a_link_is_followed_and_the_rule_judges_the_file_it_points_to() {
        let folder = Folder::new("links");
        let script = folder.file("install.sh", 0o644);
        let picture = folder.file("real.png", 0o644);
        symlink(&script, folder.0.join("notes.pdf")).unwrap();
        symlink(&picture, folder.0.join("looks.command")).unwrap();
        symlink(folder.0.join("notes.pdf"), folder.0.join("chain.txt")).unwrap();
        assert_eq!(
            judge(&folder.0.join("notes.pdf")),
            Judged::Asks(script.clone(), Why::NotOnTheList)
        );
        assert_eq!(
            judge(&folder.0.join("chain.txt")),
            Judged::Asks(script, Why::NotOnTheList)
        );
        assert_eq!(
            judge(&folder.0.join("looks.command")),
            Judged::Opens(picture)
        );
    }

    #[test]
    fn a_missing_file_or_a_broken_link_is_gone_and_a_pipe_is_refused() {
        let folder = Folder::new("gone");
        assert_eq!(judge(&folder.0.join("nothing.png")), Judged::Gone);
        symlink(folder.0.join("nowhere.png"), folder.0.join("broken.png")).unwrap();
        assert_eq!(judge(&folder.0.join("broken.png")), Judged::Gone);
        let made = std::process::Command::new("mkfifo")
            .arg(folder.0.join("pipe.txt"))
            .status()
            .unwrap();
        assert!(made.success());
        assert_eq!(judge(&folder.0.join("pipe.txt")), Judged::NotAFileOrFolder);
    }

    #[test]
    fn an_ordinary_folder_opens_and_a_bundle_asks() {
        let folder = Folder::new("folders");
        for (name, expected) in [
            ("docs", Answer::Opens),
            (".github", Answer::Opens),
            ("Tool.app", Answer::Asks),
            ("Thing.bundle", Answer::Asks),
            ("v1.2", Answer::Asks),
        ] {
            let path = folder.0.join(name);
            std::fs::create_dir_all(&path).unwrap();
            assert_eq!(answer(&judge(&path)), expected, "{name}");
        }
        let hidden_app = folder.0.join("Plain");
        std::fs::create_dir_all(hidden_app.join("Contents/MacOS")).unwrap();
        assert_eq!(
            judge(&hidden_app),
            Judged::Asks(hidden_app.clone(), Why::Bundle)
        );
        symlink(folder.0.join("Tool.app"), folder.0.join("docs-link")).unwrap();
        assert_eq!(
            judge(&folder.0.join("docs-link")),
            Judged::Asks(folder.0.join("Tool.app"), Why::Bundle)
        );
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn a_file_that_names_its_own_application_asks() {
        let folder = Folder::new("xattr");
        let path = folder.file("notes.pdf", 0o644);
        assert_eq!(answer(&judge(&path)), Answer::Opens);
        let set = std::process::Command::new("xattr")
            .args(["-w", "com.apple.LaunchServices.OpenWith", "x"])
            .arg(&path)
            .status()
            .unwrap();
        assert!(set.success());
        assert_eq!(
            judge(&path),
            Judged::Asks(path.clone(), Why::NamesItsApplication)
        );
    }

    #[test]
    fn the_list_names_each_extension_once_in_lower_case() {
        let mut seen = std::collections::BTreeSet::new();
        for (_, listed) in SHOWN_AT_ONCE {
            for extension in listed.split_whitespace() {
                assert_eq!(extension, extension.to_ascii_lowercase());
                assert!(seen.insert(extension), "{extension} twice");
            }
        }
        for never in [
            "html", "htm", "svg", "xml", "sh", "command", "app", "desktop", "csv", "json",
        ] {
            assert!(!seen.contains(never), "{never}");
        }
    }
}

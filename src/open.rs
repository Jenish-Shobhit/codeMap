use std::ffi::{OsStr, OsString};
use std::io::ErrorKind;
use std::path::Path;
use std::process::{Command, Stdio};

use crate::git::RepoInfo;
use crate::herdr::{self, Client, PaneOpen};

pub const EDIT_PATH_ENV: &str = "CODEMAP_EDIT_PATH";
pub const EDIT_LINE_ENV: &str = "CODEMAP_EDIT_LINE";
pub const BROWSER_ENV: &str = "CODEMAP_BROWSER";
pub const OPENER_ENV: &str = "CODEMAP_OPENER";
const MAC_BROWSERS: [&str; 2] = ["Google Chrome", "Safari"];
const LEAVE_THE_CHOICE_TO_THE_SYSTEM: [&str; 11] = [
    "xdg-open",
    "gio",
    "gnome-open",
    "kde-open",
    "kde-open5",
    "kde-open6",
    "exo-open",
    "mimeopen",
    "handlr",
    "wslview",
    "open",
];

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Browser {
    Apps(Vec<String>),
    Program(String),
    System,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Opener {
    VsCode,
    Browser,
    GitHub,
}

pub fn on_path(program: &str) -> bool {
    std::env::var_os("PATH")
        .is_some_and(|paths| std::env::split_paths(&paths).any(|dir| dir.join(program).is_file()))
}

pub fn editor() -> String {
    std::env::var("VISUAL")
        .or_else(|_| std::env::var("EDITOR"))
        .ok()
        .filter(|e| !e.trim().is_empty())
        .unwrap_or_else(|| if on_path("nvim") { "nvim" } else { "vi" }.to_string())
}

pub fn editor_argv(editor: &str, path: &str, line: Option<u32>) -> Vec<String> {
    let mut argv: Vec<String> = editor.split_whitespace().map(str::to_string).collect();
    let name = argv
        .first()
        .and_then(|p| Path::new(p).file_name())
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default();
    let at = |sep: &str| match line {
        Some(n) => format!("{path}{sep}{n}"),
        None => path.to_string(),
    };
    match name.as_str() {
        "code" | "cursor" => {
            argv.push("-g".into());
            argv.push(at(":"));
        }
        "zed" | "subl" | "hx" | "helix" => argv.push(at(":")),
        _ => {
            if let Some(n) = line {
                argv.push(format!("+{n}"));
            }
            argv.push(path.to_string());
        }
    }
    argv
}

pub fn editor_command(path: &Path, line: Option<u32>) -> Option<Command> {
    let argv = editor_argv(&editor(), &path.display().to_string(), line);
    let (program, args) = argv.split_first()?;
    let mut cmd = Command::new(program);
    cmd.args(args);
    Some(cmd)
}

pub fn edit_in_split(
    client: &Client,
    target_pane: &str,
    root: &Path,
    path: &Path,
    line: Option<u32>,
) -> Result<(), String> {
    let mut env = vec![(EDIT_PATH_ENV.to_string(), path.display().to_string())];
    if let Some(n) = line {
        env.push((EDIT_LINE_ENV.to_string(), n.to_string()));
    }
    let request = PaneOpen {
        plugin_id: herdr::PLUGIN_ID.to_string(),
        entrypoint: "edit".to_string(),
        placement: "split".to_string(),
        width: None,
        height: None,
        target_pane_id: Some(target_pane.to_string()),
        cwd: Some(root.display().to_string()),
        env,
        focus: true,
    };
    client
        .plugin_pane_open(&request)
        .map(|_| ())
        .map_err(|e| format!("could not open the editor in a split: {e}"))
}

fn detached<S: AsRef<OsStr>>(program: &str, args: &[S]) -> Result<(), String> {
    let status = Command::new(program)
        .args(args)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .map_err(|e| format!("{program}: {e}"))?;
    if status.success() {
        Ok(())
    } else {
        Err(format!("{program} exited with {status}"))
    }
}

pub fn vscode(path: &Path, line: Option<u32>) -> Result<String, String> {
    let argv = editor_argv("code", &path.display().to_string(), line);
    let args: Vec<&str> = argv.iter().skip(1).map(String::as_str).collect();
    detached("code", &args).map(|()| "opened in VS Code".to_string())
}

pub fn system_opener() -> String {
    std::env::var(OPENER_ENV)
        .ok()
        .filter(|program| !program.trim().is_empty())
        .unwrap_or_else(|| default_opener().to_string())
}

fn default_opener() -> &'static str {
    if cfg!(target_os = "macos") {
        "open"
    } else {
        "xdg-open"
    }
}

pub fn own_application(path: &Path) -> Result<String, String> {
    let name = path
        .file_name()
        .map(|name| crate::util::plain_line(&name.to_string_lossy()))
        .unwrap_or_default();
    if !path.is_absolute() {
        return Err(format!("could not open {name}: not a full path"));
    }
    let program = system_opener();
    detached(&program, &[path.as_os_str()]).map(|()| format!("opened {name}"))
}

fn open_with_default(target: &str) -> Result<(), String> {
    detached(default_opener(), &[target])
}

fn named(value: Option<String>) -> Option<String> {
    value.filter(|v| !v.trim().is_empty())
}

fn the_system_chooses(program: &str) -> bool {
    Path::new(program.trim())
        .file_name()
        .and_then(OsStr::to_str)
        .is_some_and(|name| LEAVE_THE_CHOICE_TO_THE_SYSTEM.contains(&name))
}

pub fn browser_named(mac: bool, chosen: Option<String>, fallback: Option<String>) -> Browser {
    let chosen = named(chosen);
    if mac {
        return Browser::Apps(match chosen {
            Some(app) => vec![app],
            None => MAC_BROWSERS.map(String::from).to_vec(),
        });
    }
    match chosen.or_else(|| named(fallback)) {
        Some(program) if !the_system_chooses(&program) => Browser::Program(program),
        _ => Browser::System,
    }
}

pub fn browser_to_use() -> Browser {
    browser_named(
        cfg!(target_os = "macos"),
        std::env::var(BROWSER_ENV).ok(),
        std::env::var("BROWSER").ok(),
    )
}

pub fn browser_launches(with: &Browser, file: &Path) -> Vec<(String, Vec<OsString>)> {
    let file = file.as_os_str().to_os_string();
    match with {
        Browser::Apps(apps) => apps
            .iter()
            .map(|app| {
                let args = vec!["-a".into(), app.into(), file.clone()];
                ("open".to_string(), args)
            })
            .collect(),
        Browser::Program(program) => vec![(program.clone(), vec![file])],
        Browser::System => Vec::new(),
    }
}

pub fn browser(path: &Path, with: &Browser) -> Result<String, String> {
    let name = path
        .file_name()
        .map(|name| crate::util::plain_line(&name.to_string_lossy()))
        .unwrap_or_default();
    let real = match std::fs::canonicalize(path) {
        Ok(real) => real,
        Err(e) if e.kind() == ErrorKind::NotFound => {
            return Err(format!("{name} no longer exists"))
        }
        Err(e) => return Err(format!("cannot open {name}: {e}")),
    };
    let launches = browser_launches(with, &real);
    match with {
        Browser::Apps(apps) => {
            for (app, (program, args)) in apps.iter().zip(&launches) {
                if detached(program, args).is_ok() {
                    return Ok(format!("opened in {app}"));
                }
            }
            Err(format!("could not open {}", apps.join(" or ")))
        }
        Browser::Program(program) => match launches.first() {
            Some((_, args)) => detached(program, args).map(|()| format!("opened in {program}")),
            None => Err(format!("could not open {name}")),
        },
        Browser::System => Err(format!("no browser is named; {BROWSER_ENV} names one")),
    }
}

pub fn github_base(remote: &str) -> Option<String> {
    let remote = remote.trim();
    let rest = remote
        .strip_prefix("git@github.com:")
        .or_else(|| remote.strip_prefix("ssh://git@github.com/"))
        .or_else(|| remote.strip_prefix("https://github.com/"))
        .or_else(|| remote.strip_prefix("http://github.com/"))?;
    let rest = rest.trim_end_matches('/');
    let rest = rest.strip_suffix(".git").unwrap_or(rest);
    let (owner, name) = rest.split_once('/')?;
    if owner.is_empty() || name.is_empty() || name.contains('/') {
        return None;
    }
    Some(format!("https://github.com/{owner}/{name}"))
}

fn escape_segment(segment: &str) -> String {
    let mut out = String::new();
    for b in segment.bytes() {
        if b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.' | b'~') {
            out.push(b as char);
        } else {
            out.push_str(&format!("%{b:02X}"));
        }
    }
    out
}

pub fn github_url(
    remote: &str,
    reference: &str,
    rel: &str,
    dir: bool,
    line: Option<u32>,
) -> Option<String> {
    let base = github_base(remote)?;
    let kind = if dir { "tree" } else { "blob" };
    let reference: Vec<String> = reference.split('/').map(escape_segment).collect();
    let path: Vec<String> = rel.split('/').map(escape_segment).collect();
    let anchor = match line {
        Some(n) if !dir => format!("#L{n}"),
        _ => String::new(),
    };
    Some(format!(
        "{base}/{kind}/{}/{}{anchor}",
        reference.join("/"),
        path.join("/")
    ))
}

pub fn github_branch_url(remote: &str, branch: &str) -> Option<String> {
    let base = github_base(remote)?;
    let branch: Vec<String> = branch.split('/').map(escape_segment).collect();
    Some(format!("{base}/tree/{}", branch.join("/")))
}

pub fn github_commit_url(remote: &str, sha: &str) -> Option<String> {
    let base = github_base(remote)?;
    let full = matches!(sha.len(), 40 | 64) && sha.bytes().all(|b| b.is_ascii_hexdigit());
    full.then(|| format!("{base}/commit/{sha}"))
}

pub fn web_page(address: &str) -> Result<String, String> {
    open_with_default(address).map(|()| format!("opened {address}"))
}

pub fn github(repo: &RepoInfo, rel: &str, dir: bool, line: Option<u32>) -> Result<String, String> {
    let remote = crate::git::run(&repo.root, &["remote", "get-url", "origin"])
        .map_err(|_| "this repository has no origin remote".to_string())?;
    let reference = repo
        .branch
        .clone()
        .or_else(|| repo.head.clone())
        .ok_or("this repository has no commits yet")?;
    let url = github_url(&remote, &reference, rel, dir, line)
        .ok_or_else(|| format!("origin is not on GitHub: {}", remote.trim()))?;
    open_with_default(&url).map(|()| format!("opened {url}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn some(value: &str) -> Option<String> {
        Some(value.to_string())
    }

    #[test]
    fn b_picks_the_browser_named_and_leaves_the_rest_to_the_system() {
        let mac_default = Browser::Apps(vec!["Google Chrome".into(), "Safari".into()]);
        assert_eq!(browser_named(true, None, None), mac_default);
        assert_eq!(
            browser_named(true, some("  "), some("firefox")),
            mac_default
        );
        assert_eq!(
            browser_named(true, some("Firefox"), None),
            Browser::Apps(vec!["Firefox".into()])
        );
        assert_eq!(
            browser_named(true, some("xdg-open"), None),
            Browser::Apps(vec!["xdg-open".into()])
        );
        assert_eq!(
            browser_named(false, some("firefox"), some("chromium")),
            Browser::Program("firefox".into())
        );
        assert_eq!(
            browser_named(false, some(" "), some("/usr/bin/chromium")),
            Browser::Program("/usr/bin/chromium".into())
        );
        assert_eq!(browser_named(false, None, None), Browser::System);
        assert_eq!(browser_named(false, some(""), some("")), Browser::System);
        for system in [
            "xdg-open",
            "/usr/bin/xdg-open",
            "gio",
            "kde-open5",
            "wslview",
            " open ",
        ] {
            assert_eq!(
                browser_named(false, some(system), None),
                Browser::System,
                "{system}"
            );
            assert_eq!(
                browser_named(false, None, some(system)),
                Browser::System,
                "{system}"
            );
        }
    }

    #[test]
    fn b_hands_a_browser_the_full_path_as_one_argument() {
        use std::os::unix::ffi::OsStrExt;
        let file = Path::new(OsStr::from_bytes(b"/repo/caf\xe9 -x.html"));
        let apps = Browser::Apps(vec!["Google Chrome".into(), "Safari".into()]);
        let opened = |app: &str| {
            (
                "open".to_string(),
                vec![
                    OsString::from("-a"),
                    OsString::from(app),
                    file.as_os_str().into(),
                ],
            )
        };
        assert_eq!(
            browser_launches(&apps, file),
            vec![opened("Google Chrome"), opened("Safari")]
        );
        assert_eq!(
            browser_launches(&Browser::Program("firefox".into()), file),
            vec![("firefox".to_string(), vec![file.as_os_str().to_os_string()])]
        );
        assert!(browser_launches(&Browser::System, file).is_empty());
    }

    struct Scratch(std::path::PathBuf);

    impl Scratch {
        fn new(name: &str) -> Scratch {
            let dir =
                std::env::temp_dir().join(format!("codemap-open-{name}-{}", std::process::id()));
            let _ = std::fs::remove_dir_all(&dir);
            std::fs::create_dir_all(&dir).unwrap();
            Scratch(dir.canonicalize().unwrap())
        }

        fn recorder(&self) -> (String, std::path::PathBuf) {
            use std::os::unix::fs::PermissionsExt;
            let record = self.0.join("opened.txt");
            let program = self.0.join("browser");
            let script = format!(
                "#!/bin/sh\nprintf '%s\\n' \"$@\" >> '{}'\n",
                record.display()
            );
            std::fs::write(&program, script).unwrap();
            std::fs::set_permissions(&program, std::fs::Permissions::from_mode(0o755)).unwrap();
            (program.display().to_string(), record)
        }
    }

    impl Drop for Scratch {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn b_runs_the_named_program_on_the_file_a_link_leads_to() {
        let scratch = Scratch::new("named");
        let (program, record) = scratch.recorder();
        let page = scratch.0.join("page.html");
        std::fs::write(&page, "<p>hi</p>").unwrap();
        std::os::unix::fs::symlink(&page, scratch.0.join("link.html")).unwrap();
        let with = Browser::Program(program.clone());
        assert_eq!(
            browser(&scratch.0.join("link.html"), &with),
            Ok(format!("opened in {program}"))
        );
        assert_eq!(
            std::fs::read_to_string(&record).unwrap(),
            format!("{}\n", page.display())
        );
    }

    #[test]
    fn b_runs_nothing_for_a_missing_file_or_without_a_browser() {
        let scratch = Scratch::new("nothing");
        let (program, record) = scratch.recorder();
        let gone = scratch.0.join("gone.html");
        assert_eq!(
            browser(&gone, &Browser::Program(program)),
            Err("gone.html no longer exists".into())
        );
        let page = scratch.0.join("page.html");
        std::fs::write(&page, "<p>hi</p>").unwrap();
        assert!(browser(&page, &Browser::System).is_err());
        assert!(!record.exists(), "nothing ran");
    }

    #[test]
    fn editors_take_the_line_in_their_own_form() {
        assert_eq!(
            editor_argv("nvim", "src/app.rs", Some(42)),
            ["nvim", "+42", "src/app.rs"]
        );
        assert_eq!(editor_argv("nvim", "src", None), ["nvim", "src"]);
        assert_eq!(
            editor_argv("/usr/local/bin/code --wait", "a.rs", Some(7)),
            ["/usr/local/bin/code", "--wait", "-g", "a.rs:7"]
        );
        assert_eq!(editor_argv("hx", "a.rs", Some(7)), ["hx", "a.rs:7"]);
        assert_eq!(editor_argv("zed", "a.rs", None), ["zed", "a.rs"]);
    }

    #[test]
    fn github_remotes_in_every_spelling_give_one_base() {
        for remote in [
            "git@github.com:acme/widgets.git",
            "https://github.com/acme/widgets.git\n",
            "https://github.com/acme/widgets/",
            "ssh://git@github.com/acme/widgets",
        ] {
            assert_eq!(
                github_base(remote).as_deref(),
                Some("https://github.com/acme/widgets"),
                "{remote}"
            );
        }
        assert_eq!(github_base("git@gitlab.com:acme/widgets.git"), None);
        assert_eq!(github_base("https://github.com/acme"), None);
    }

    #[test]
    fn a_branch_page_is_the_tree_of_that_branch() {
        assert_eq!(
            github_branch_url("git@github.com:acme/widgets.git", "feat/git branches#2").as_deref(),
            Some("https://github.com/acme/widgets/tree/feat/git%20branches%232")
        );
        assert_eq!(
            github_branch_url("https://github.com/acme/widgets", "main").as_deref(),
            Some("https://github.com/acme/widgets/tree/main")
        );
        assert_eq!(github_branch_url("/srv/git/widgets.git", "main"), None);
    }

    #[test]
    fn a_commit_page_is_named_by_the_full_sha() {
        let sha = "0123456789abcdef0123456789abcdef01234567";
        assert_eq!(
            github_commit_url("git@github.com:acme/widgets.git", sha).as_deref(),
            Some("https://github.com/acme/widgets/commit/0123456789abcdef0123456789abcdef01234567")
        );
        assert_eq!(github_commit_url("/srv/git/widgets.git", sha), None);
        assert_eq!(
            github_commit_url("https://github.com/acme/widgets", "0123456"),
            None
        );
        assert_eq!(
            github_commit_url("https://github.com/acme/widgets", &sha.replace('a', "/")),
            None
        );
    }

    #[test]
    fn github_links_point_at_the_file_line_or_folder() {
        let remote = "git@github.com:acme/widgets.git";
        assert_eq!(
            github_url(remote, "main", "src/app.rs", false, Some(12)).as_deref(),
            Some("https://github.com/acme/widgets/blob/main/src/app.rs#L12")
        );
        assert_eq!(
            github_url(
                remote,
                "feat/files popup",
                "docs/my notes#1.md",
                false,
                None
            )
            .as_deref(),
            Some("https://github.com/acme/widgets/blob/feat/files%20popup/docs/my%20notes%231.md")
        );
        assert_eq!(
            github_url(remote, "main", "src/ui", true, Some(3)).as_deref(),
            Some("https://github.com/acme/widgets/tree/main/src/ui")
        );
    }
}

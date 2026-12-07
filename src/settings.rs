use std::ffi::OsString;
use std::path::{Path, PathBuf};

use crate::app::{Options, View};
use crate::custom::Roots;
use crate::gh::Gh;
use crate::open::{self, Browser};
use crate::store::Store;
use crate::theme::{self, Theme};
use crate::util;

pub type Variables<'a> = &'a dyn Fn(&str) -> Option<OsString>;

pub const PINNED_ENV: &str = "CODEMAP_PINNED";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Platform {
    Mac,
    Other,
}

impl Platform {
    pub fn this_one() -> Platform {
        match cfg!(target_os = "macos") {
            true => Platform::Mac,
            false => Platform::Other,
        }
    }

    pub fn opener(self) -> &'static str {
        match self {
            Platform::Mac => "open",
            Platform::Other => "xdg-open",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Settings {
    pub platform: Platform,
    pub browser: Browser,
    pub opener: String,
    pub editor: String,
    pub home: Option<PathBuf>,
    pub config: PathBuf,
    pub pinned: bool,
}

pub fn of_this_process(name: &str) -> Option<OsString> {
    std::env::var_os(name)
}

impl Settings {
    pub fn from_env() -> Settings {
        Settings::read(Platform::this_one(), &of_this_process)
    }

    pub fn read(platform: Platform, var: Variables) -> Settings {
        let text = |name: &str| var(name).and_then(|value| value.into_string().ok());
        let home = var("HOME")
            .filter(|home| !home.is_empty())
            .map(PathBuf::from);
        let config = var("XDG_CONFIG_HOME")
            .filter(|config| !config.is_empty())
            .map(PathBuf::from)
            .unwrap_or_else(|| home.clone().unwrap_or_default().join(".config"));
        Settings {
            platform,
            browser: open::browser_named(
                platform == Platform::Mac,
                text(open::BROWSER_ENV),
                text("BROWSER"),
            ),
            opener: open::opener_named(platform, text(open::OPENER_ENV)),
            editor: open::editor_named(text("VISUAL").or_else(|| text("EDITOR")), || {
                open::on_path_in(var("PATH"), "nvim")
            }),
            home,
            config,
            pinned: text(PINNED_ENV).is_some_and(|pinned| pinned == "1"),
        }
    }

    pub fn roots(&self, repo: &Path) -> Roots {
        Roots {
            repo: repo.to_path_buf(),
            home: self.home.clone().unwrap_or_default(),
            config: self.config.clone(),
        }
    }

    pub fn tilde(&self, path: &Path) -> String {
        util::tilde(path, self.home.as_deref())
    }
}

pub fn options(path: Option<PathBuf>, view: View, var: Variables) -> Options {
    Options {
        path,
        view,
        context: None,
        client: None,
        store: Store::read(var),
        theme: Theme::load_from(&theme::herdr_config_path_in(var)),
        gh: Gh::read(var),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn given(pairs: &[(&str, &str)]) -> impl Fn(&str) -> Option<OsString> {
        let pairs: Vec<(String, OsString)> = pairs
            .iter()
            .map(|(name, value)| (name.to_string(), OsString::from(value)))
            .collect();
        move |name| {
            pairs
                .iter()
                .find(|(named, _)| named == name)
                .map(|(_, value)| value.clone())
        }
    }

    #[test]
    fn away_from_a_mac_no_browser_named_leaves_b_to_the_question_and_xdg_open() {
        let settings = Settings::read(Platform::Other, &given(&[]));
        assert_eq!(settings.browser, Browser::System);
        assert_eq!(settings.opener, "xdg-open");
        assert_eq!(settings.platform.opener(), "xdg-open");
        let blank = given(&[
            (open::BROWSER_ENV, " "),
            ("BROWSER", ""),
            (open::OPENER_ENV, " "),
        ]);
        let settings = Settings::read(Platform::Other, &blank);
        assert_eq!(settings.browser, Browser::System);
        assert_eq!(settings.opener, "xdg-open");
    }

    #[test]
    fn away_from_a_mac_a_browser_named_is_run_and_an_opener_named_is_used() {
        let named = given(&[
            (open::BROWSER_ENV, "/stubs/browser"),
            ("BROWSER", "firefox"),
            (open::OPENER_ENV, "/stubs/opener"),
        ]);
        let settings = Settings::read(Platform::Other, &named);
        assert_eq!(settings.browser, Browser::Program("/stubs/browser".into()));
        assert_eq!(settings.opener, "/stubs/opener");
        let fallback = Settings::read(Platform::Other, &given(&[("BROWSER", "chromium")]));
        assert_eq!(fallback.browser, Browser::Program("chromium".into()));
        let system = Settings::read(Platform::Other, &given(&[(open::BROWSER_ENV, "xdg-open")]));
        assert_eq!(system.browser, Browser::System);
    }

    #[test]
    fn on_a_mac_b_opens_the_browser_apps_and_open_is_the_opener() {
        let settings = Settings::read(Platform::Mac, &given(&[("BROWSER", "firefox")]));
        assert_eq!(
            settings.browser,
            Browser::Apps(vec!["Google Chrome".into(), "Safari".into()])
        );
        assert_eq!(settings.opener, "open");
        let named = Settings::read(
            Platform::Mac,
            &given(&[(open::BROWSER_ENV, "/stubs/browser")]),
        );
        assert_eq!(named.browser, Browser::Apps(vec!["/stubs/browser".into()]));
    }

    #[test]
    fn the_editor_is_visual_then_editor_then_nvim_on_the_path_then_vi() {
        let both = given(&[("VISUAL", "hx"), ("EDITOR", "nano")]);
        assert_eq!(Settings::read(Platform::Other, &both).editor, "hx");
        let editor = given(&[("EDITOR", "nano"), ("PATH", "/nowhere")]);
        assert_eq!(Settings::read(Platform::Other, &editor).editor, "nano");
        let none = given(&[("PATH", "/codemap-test/nowhere")]);
        assert_eq!(Settings::read(Platform::Other, &none).editor, "vi");
        let blank = given(&[("VISUAL", " "), ("PATH", "/codemap-test/nowhere")]);
        assert_eq!(Settings::read(Platform::Other, &blank).editor, "vi");
    }

    #[test]
    fn home_and_the_config_folder_come_from_the_variables_given() {
        let settings = Settings::read(
            Platform::Other,
            &given(&[("HOME", "/home/someone"), (PINNED_ENV, "1")]),
        );
        assert_eq!(settings.home, Some(PathBuf::from("/home/someone")));
        assert!(settings.pinned);
        let roots = settings.roots(Path::new("/work/repo"));
        assert_eq!(roots.repo, PathBuf::from("/work/repo"));
        assert_eq!(roots.home, PathBuf::from("/home/someone"));
        assert_eq!(roots.config, PathBuf::from("/home/someone/.config"));
        assert_eq!(
            settings.tilde(Path::new("/home/someone/.claude")),
            "~/.claude"
        );
        assert_eq!(settings.tilde(Path::new("/home/someone")), "~");
        assert_eq!(settings.tilde(Path::new("/work/repo")), "/work/repo");

        let elsewhere = given(&[("HOME", "/home/someone"), ("XDG_CONFIG_HOME", "/etc/xdg")]);
        let settings = Settings::read(Platform::Other, &elsewhere);
        assert_eq!(
            settings.roots(Path::new("/r")).config,
            PathBuf::from("/etc/xdg")
        );
        assert!(!settings.pinned);

        let homeless = Settings::read(Platform::Other, &given(&[("HOME", "")]));
        assert_eq!(homeless.home, None);
        assert_eq!(homeless.tilde(Path::new("/home/someone")), "/home/someone");
    }

    #[test]
    fn the_options_read_the_state_folder_the_theme_and_gh_from_the_variables_given() {
        let named = given(&[
            ("CODEMAP_STATE_DIR", "/state/here"),
            (crate::gh::PROGRAM_ENV, "/stubs/gh"),
            ("HERDR_CONFIG_PATH", "/codemap-test/no-such-config.toml"),
        ]);
        let options = options(Some(PathBuf::from("/r")), View::Files, &named);
        assert_eq!(options.store.root, PathBuf::from("/state/here"));
        assert_eq!(options.gh, Gh::at("/stubs/gh"));
        assert_eq!(options.path, Some(PathBuf::from("/r")));
        assert!(options.context.is_none() && options.client.is_none());
        let unnamed = options_gh(&given(&[]));
        assert_eq!(unnamed, Gh::at("gh"));
    }

    fn options_gh(var: Variables) -> Gh {
        options(None, View::Files, var).gh
    }
}

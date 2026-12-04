#![no_main]

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::OnceLock;

use codemap::custom::{self, Roots, Scope};
use libfuzzer_sys::fuzz_target;

const FILES: [&str; 20] = [
    "repo/CLAUDE.md",
    "repo/.claude/settings.json",
    "repo/.claude/settings.local.json",
    "repo/.mcp.json",
    "repo/.claude/skills/review/SKILL.md",
    "repo/.claude/agents/tester.md",
    "repo/.claude/commands/ship/now.md",
    "repo/AGENTS.md",
    "home/.claude.json",
    "home/.claude/settings.json",
    "home/.claude/CLAUDE.md",
    "home/.codex/config.toml",
    "home/.cursor/mcp.json",
    "config/herdr/config.toml",
    "config/herdr/plugins.json",
    "config/yazi/yazi.toml",
    "config/yazi/keymap.toml",
    "config/ghostty/config",
    "config/kitty/kitty.conf",
    "config/nvim/init.lua",
];

fn base() -> &'static Path {
    static BASE: OnceLock<PathBuf> = OnceLock::new();
    BASE.get_or_init(|| {
        let dir = std::env::temp_dir().join(format!("codemap-fuzz-custom-{}", std::process::id()));
        fs::create_dir_all(dir.join("repo")).expect("scratch folder");
        dir
    })
}

fn roots() -> Roots {
    let base = base();
    Roots {
        repo: base.join("repo"),
        home: base.join("home"),
        config: base.join("config"),
    }
}

fn memory_file(roots: &Roots) -> PathBuf {
    roots
        .home
        .join(".claude/projects")
        .join(custom::project_key(&roots.repo))
        .join("memory/note.md")
}

fn place(path: &Path, text: Option<&[u8]>) {
    match text {
        Some(text) => {
            if let Some(parent) = path.parent() {
                fs::create_dir_all(parent).expect("folder");
            }
            fs::write(path, text).expect("file");
        }
        None => {
            let _ = fs::remove_file(path);
        }
    }
}

fuzz_target!(|data: &[u8]| {
    let roots = roots();
    let mut parts = data.split(|b| *b == 0);
    let memory = memory_file(&roots);
    let paths = FILES.iter().map(|rel| base().join(rel)).chain([memory]);
    for path in paths {
        place(&path, parts.next());
    }
    for scope in Scope::ALL {
        for group in custom::scan(scope, &roots) {
            assert!(!group.title.is_empty());
        }
    }
});

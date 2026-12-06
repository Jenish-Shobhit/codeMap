#![no_main]

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::OnceLock;

use codemap::custom::{self, Item, Roots, Scope};
use libfuzzer_sys::fuzz_target;
use serde_json::{json, Map, Value};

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

const SECRET: char = '§';

fn scratch(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("codemap-fuzz-{name}-{}", std::process::id()));
    fs::create_dir_all(dir.join("repo")).expect("scratch folder");
    dir
}

fn base() -> &'static Path {
    static BASE: OnceLock<PathBuf> = OnceLock::new();
    BASE.get_or_init(|| scratch("custom"))
}

fn mcp_base() -> &'static Path {
    static BASE: OnceLock<PathBuf> = OnceLock::new();
    BASE.get_or_init(|| scratch("custom-mcp"))
}

fn roots_at(base: &Path) -> Roots {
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

fn fragment(part: Option<&[u8]>) -> String {
    String::from_utf8_lossy(part.unwrap_or_default())
        .chars()
        .filter(|c| *c != SECRET)
        .collect()
}

fn program(part: Option<&[u8]>) -> String {
    let word: String = fragment(part)
        .chars()
        .filter(|c| !c.is_whitespace())
        .collect();
    if word.is_empty() {
        "server".to_string()
    } else {
        word
    }
}

const SECRET_FORMS: [&str; 9] = [
    "§§§§", "§/§", "§?§", "§#§", "§\\§", "§@§", "§=§", "§ §", "-§§",
];

fn without_spaces(text: &str) -> String {
    text.chars().filter(|c| !c.is_whitespace()).collect()
}

fn command(k: usize, program: &str, secret: &str, words: &str) -> String {
    let word = without_spaces(secret);
    match k % 3 {
        0 => format!("TOKEN={word} {program} {secret} {words}"),
        1 => format!("-{word} {program} {words} --key={secret}"),
        _ => format!("{program} {secret} {words} --key={secret}"),
    }
}

fn servers<'a>(parts: &mut impl Iterator<Item = &'a [u8]>) -> Value {
    let mut servers = Map::new();
    for (k, secret) in SECRET_FORMS.iter().enumerate() {
        let name = format!("{k}{}", fragment(parts.next()));
        let program = program(parts.next());
        let words = fragment(parts.next());
        let host = fragment(parts.next());
        let mut server = json!({
            "command": command(k, &program, secret, &words),
            "args": [secret, words, format!("--token={secret}")],
            "env": { "TOKEN": secret },
            "headers": { "Authorization": secret },
            "url": format!("https://me:{secret}@{host}/{secret}?key={secret}#{secret}"),
        });
        if k % 2 == 0 {
            server["type"] = json!(secret);
        }
        servers.insert(name, server);
    }
    Value::Object(servers)
}

fn shown(item: &Item) -> Vec<&str> {
    let mut out = vec![item.name.as_str(), item.hint.as_str(), item.kind.as_str()];
    out.extend(item.desc.as_deref());
    for (key, value) in &item.facts {
        out.push(key);
        out.push(value);
    }
    out
}

fn the_text_is_clean(scope: Scope, roots: &Roots, item: &Item) {
    let Some(Ok(text)) = custom::text_of(scope, roots, item) else {
        return;
    };
    assert!(text.first <= text.lines.len(), "{item:?}");
    for line in &text.lines {
        assert!(
            !line.chars().any(codemap::util::is_hidden_or_control),
            "{line:?} in {item:?}"
        );
    }
}

fn no_mcp_argument_is_shown<'a>(parts: &mut impl Iterator<Item = &'a [u8]>) {
    let roots = roots_at(mcp_base());
    let servers = servers(parts);
    let repo = roots.repo.to_string_lossy().into_owned();
    let user = json!({
        "mcpServers": servers,
        "projects": { repo: { "mcpServers": servers } },
    });
    let project = json!({ "mcpServers": servers });
    place(
        &roots.repo.join(".mcp.json"),
        Some(project.to_string().as_bytes()),
    );
    place(
        &roots.home.join(".claude.json"),
        Some(user.to_string().as_bytes()),
    );
    for scope in [Scope::Project, Scope::Global] {
        for group in custom::scan(scope, &roots) {
            for item in &group.items {
                for text in shown(item) {
                    assert!(!text.contains(SECRET), "{text:?} in {item:?}");
                }
                if group.title == "MCP servers" {
                    assert!(custom::text_of(scope, &roots, item).is_none(), "{item:?}");
                }
            }
        }
    }
}

fuzz_target!(|data: &[u8]| {
    let roots = roots_at(base());
    let mut parts = data.split(|b| *b == 0);
    let memory = memory_file(&roots);
    let paths = FILES.iter().map(|rel| base().join(rel)).chain([memory]);
    for path in paths {
        place(&path, parts.next());
    }
    for scope in Scope::ALL {
        for group in custom::scan(scope, &roots) {
            assert!(!group.title.is_empty());
            for item in &group.items {
                the_text_is_clean(scope, &roots, item);
            }
        }
    }
    no_mcp_argument_is_shown(&mut parts);
});

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Lang {
    Rust,
    Python,
    JavaScript,
    TypeScript,
    Tsx,
    Go,
    C,
    Cpp,
    Java,
    Kotlin,
    Swift,
    Ruby,
    Shell,
    Lua,
    Sql,
    Html,
    Xml,
    Css,
    Toml,
    Yaml,
    Json,
    Markdown,
    Dockerfile,
    Makefile,
}

const BY_FILE_NAME: &[(Lang, &str)] = &[
    (Lang::Dockerfile, "dockerfile containerfile"),
    (Lang::Makefile, "makefile gnumakefile bsdmakefile"),
    (
        Lang::Shell,
        ".bashrc .bash_profile .bash_login .bash_logout",
    ),
    (
        Lang::Shell,
        ".bash_aliases .profile .zshrc .zshenv .zprofile",
    ),
    (Lang::Shell, ".zlogin .zlogout .kshrc .mkshrc .envrc .env"),
    (
        Lang::Toml,
        "cargo.lock poetry.lock uv.lock pdm.lock pipfile",
    ),
    (Lang::Ruby, "gemfile rakefile podfile vagrantfile brewfile"),
    (Lang::Ruby, "guardfile fastfile appfile"),
    (
        Lang::Json,
        ".prettierrc .eslintrc .babelrc .swcrc composer.lock",
    ),
];

const BY_NAME: &[(Lang, &str)] = &[
    (Lang::Rust, "rust rs"),
    (Lang::Python, "python py python3 py3 pyi pyw gyp"),
    (Lang::JavaScript, "javascript js jsx mjs cjs node"),
    (Lang::TypeScript, "typescript ts mts cts"),
    (Lang::Tsx, "tsx"),
    (Lang::Go, "go golang"),
    (Lang::C, "c h"),
    (Lang::Cpp, "cpp c++ cc cxx hpp hh hxx h++ ipp inl"),
    (Lang::Java, "java"),
    (Lang::Kotlin, "kotlin kt kts"),
    (Lang::Swift, "swift"),
    (Lang::Ruby, "ruby rb rake gemspec ru"),
    (
        Lang::Shell,
        "shell sh bash zsh ksh fish console shellsession",
    ),
    (Lang::Lua, "lua"),
    (Lang::Sql, "sql psql mysql postgresql postgres sqlite plsql"),
    (Lang::Html, "html htm xhtml vue svelte"),
    (
        Lang::Xml,
        "xml svg plist xsd xsl xslt rss atom csproj fsproj",
    ),
    (Lang::Xml, "vbproj props targets xaml storyboard"),
    (Lang::Css, "css scss less"),
    (Lang::Toml, "toml"),
    (Lang::Yaml, "yaml yml"),
    (
        Lang::Json,
        "json jsonc json5 geojson webmanifest ipynb jsonl ndjson",
    ),
    (Lang::Markdown, "markdown md mdx mdown mkd mkdn"),
    (Lang::Dockerfile, "dockerfile docker containerfile"),
    (Lang::Makefile, "makefile make mk mak"),
];

const BY_PROGRAM: &[(Lang, &str)] = &[
    (Lang::Shell, "sh bash zsh ksh dash ash mksh fish"),
    (Lang::Python, "python python2 python3 pypy pypy3"),
    (Lang::JavaScript, "node nodejs deno bun"),
    (Lang::Ruby, "ruby"),
    (Lang::Lua, "lua luajit"),
    (Lang::Makefile, "make"),
];

fn looked_up(table: &[(Lang, &str)], key: &str) -> Option<Lang> {
    table
        .iter()
        .find(|(_, words)| words.split_whitespace().any(|word| word == key))
        .map(|(lang, _)| *lang)
}

impl Lang {
    pub const ALL: [Lang; 24] = [
        Lang::Rust,
        Lang::Python,
        Lang::JavaScript,
        Lang::TypeScript,
        Lang::Tsx,
        Lang::Go,
        Lang::C,
        Lang::Cpp,
        Lang::Java,
        Lang::Kotlin,
        Lang::Swift,
        Lang::Ruby,
        Lang::Shell,
        Lang::Lua,
        Lang::Sql,
        Lang::Html,
        Lang::Xml,
        Lang::Css,
        Lang::Toml,
        Lang::Yaml,
        Lang::Json,
        Lang::Markdown,
        Lang::Dockerfile,
        Lang::Makefile,
    ];

    pub fn name(self) -> &'static str {
        match self {
            Lang::Rust => "Rust",
            Lang::Python => "Python",
            Lang::JavaScript => "JavaScript",
            Lang::TypeScript => "TypeScript",
            Lang::Tsx => "TSX",
            Lang::Go => "Go",
            Lang::C => "C",
            Lang::Cpp => "C++",
            Lang::Java => "Java",
            Lang::Kotlin => "Kotlin",
            Lang::Swift => "Swift",
            Lang::Ruby => "Ruby",
            Lang::Shell => "shell",
            Lang::Lua => "Lua",
            Lang::Sql => "SQL",
            Lang::Html => "HTML",
            Lang::Xml => "XML",
            Lang::Css => "CSS",
            Lang::Toml => "TOML",
            Lang::Yaml => "YAML",
            Lang::Json => "JSON",
            Lang::Markdown => "Markdown",
            Lang::Dockerfile => "Dockerfile",
            Lang::Makefile => "Makefile",
        }
    }

    pub fn from_path(path: &str) -> Option<Lang> {
        let name = path.rsplit('/').next().unwrap_or(path).to_ascii_lowercase();
        if let Some(lang) = looked_up(BY_FILE_NAME, &name) {
            return Some(lang);
        }
        if name.starts_with(".env.") {
            return Some(Lang::Shell);
        }
        if let Some(rest) = name.strip_prefix("dockerfile.") {
            return (!rest.is_empty()).then_some(Lang::Dockerfile);
        }
        let (stem, extension) = name.rsplit_once('.')?;
        if stem.is_empty() {
            return None;
        }
        looked_up(BY_NAME, extension)
    }

    pub fn from_name(name: &str) -> Option<Lang> {
        let first = name
            .split(|c: char| c.is_whitespace() || matches!(c, ',' | '{' | '}' | '='))
            .find(|word| !word.is_empty())?
            .trim_start_matches('.');
        looked_up(BY_NAME, &first.to_ascii_lowercase())
    }

    pub fn from_shebang(first_line: &str) -> Option<Lang> {
        let command = first_line.strip_prefix("#!")?;
        let mut words = command.split_whitespace();
        let program = words.next()?.rsplit('/').next()?;
        let program = match program {
            "env" => words.find(|word| !word.starts_with('-'))?,
            other => other,
        };
        let bare = program.trim_end_matches(|c: char| c.is_ascii_digit() || c == '.');
        looked_up(BY_PROGRAM, program).or_else(|| looked_up(BY_PROGRAM, bare))
    }

    pub fn detect(path: &str, first_line: &str) -> Option<Lang> {
        Lang::from_path(path).or_else(|| Lang::from_shebang(first_line))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn extensions_and_file_names_choose_the_language() {
        let cases = [
            ("src/main.rs", Some(Lang::Rust)),
            ("tool.PY", Some(Lang::Python)),
            ("web/App.tsx", Some(Lang::Tsx)),
            ("web/api.ts", Some(Lang::TypeScript)),
            ("web/app.jsx", Some(Lang::JavaScript)),
            ("include/x.hpp", Some(Lang::Cpp)),
            ("lib/x.h", Some(Lang::C)),
            ("Dockerfile", Some(Lang::Dockerfile)),
            ("docker/Dockerfile.dev", Some(Lang::Dockerfile)),
            ("build.dockerfile", Some(Lang::Dockerfile)),
            ("Makefile", Some(Lang::Makefile)),
            ("rules.mk", Some(Lang::Makefile)),
            ("home/.zshrc", Some(Lang::Shell)),
            (".env.local", Some(Lang::Shell)),
            ("Cargo.lock", Some(Lang::Toml)),
            ("Gemfile.lock", None),
            ("Gemfile", Some(Lang::Ruby)),
            ("README.md", Some(Lang::Markdown)),
            ("ci.YML", Some(Lang::Yaml)),
            ("logo.svg", Some(Lang::Xml)),
            ("notes.txt", None),
            ("LICENSE", None),
            (".gitignore", None),
            (".md", None),
            ("Dockerfile.", None),
            ("trailing.", None),
            ("日本語.json", Some(Lang::Json)),
        ];
        for (path, lang) in cases {
            assert_eq!(Lang::from_path(path), lang, "{path}");
        }
    }

    #[test]
    fn fence_names_choose_the_language() {
        let cases = [
            ("rust", Some(Lang::Rust)),
            ("sh", Some(Lang::Shell)),
            ("Bash", Some(Lang::Shell)),
            ("console", Some(Lang::Shell)),
            ("toml title=\"Cargo.toml\"", Some(Lang::Toml)),
            ("python{.line-numbers}", Some(Lang::Python)),
            ("c++", Some(Lang::Cpp)),
            (".json", Some(Lang::Json)),
            ("text", None),
            ("", None),
            ("   ", None),
        ];
        for (info, lang) in cases {
            assert_eq!(Lang::from_name(info), lang, "{info:?}");
        }
    }

    #[test]
    fn a_shebang_names_the_language_of_a_file_without_an_extension() {
        let cases = [
            ("#!/bin/sh", Some(Lang::Shell)),
            ("#!/usr/bin/env bash", Some(Lang::Shell)),
            ("#!/usr/bin/env -S python3 -u", Some(Lang::Python)),
            ("#!/usr/bin/python3.12", Some(Lang::Python)),
            ("#!/usr/bin/env node", Some(Lang::JavaScript)),
            ("#!/usr/bin/env", None),
            ("#!", None),
            ("# not a shebang", None),
            ("#!/usr/bin/perl", None),
        ];
        for (line, lang) in cases {
            assert_eq!(Lang::from_shebang(line), lang, "{line:?}");
        }
        assert_eq!(Lang::detect("bin/deploy", "#!/bin/bash"), Some(Lang::Shell));
        assert_eq!(Lang::detect("x.rs", "#!/bin/bash"), Some(Lang::Rust));
        assert_eq!(Lang::detect("notes", "plain words"), None);
    }

    #[test]
    fn every_language_has_a_name_and_is_listed_once() {
        for (i, lang) in Lang::ALL.iter().enumerate() {
            assert!(!lang.name().is_empty());
            assert!(!Lang::ALL[i + 1..].contains(lang), "{lang:?}");
        }
    }
}

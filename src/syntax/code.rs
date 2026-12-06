use super::scan::{
    at, byte, close_of, find, is_blank, is_word_byte, is_word_start, listed, number_end,
    skip_blanks, starts_upper, word_end,
};
use super::{Kind, Lang, Out};

mod jsx;

use jsx::Jsx;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Quote {
    None,
    Line,
    Lines,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Triple {
    None,
    Double,
    Both,
}

struct Spec {
    keywords: &'static [&'static str],
    constants: &'static [&'static str],
    first_words: &'static [&'static str],
    line_comments: &'static [&'static str],
    block_comment: Option<(&'static str, &'static str)>,
    nested_comments: bool,
    double: Quote,
    single: Quote,
    single_escapes: bool,
    backtick: Quote,
    backtick_escapes: bool,
    triple: Triple,
    prefixes: &'static [&'static str],
    rust_quotes: bool,
    raw_hashes: bool,
    cpp_raw: bool,
    lua_long: bool,
    macros: bool,
    decorators: bool,
    preprocessor: bool,
    regex: bool,
    heredoc: bool,
    heredoc_spaces: bool,
    comment_at_word_start: bool,
    ignore_case: bool,
    types_by_case: bool,
    symbols: bool,
    begin_end_comments: bool,
    word_suffixes: bool,
    dollar_in_words: bool,
    make_rules: bool,
    shell_words: bool,
    member_keywords: bool,
    jsx: bool,
}

const BASE: Spec = Spec {
    keywords: &[],
    constants: &[],
    first_words: &[],
    line_comments: &[],
    block_comment: None,
    nested_comments: false,
    double: Quote::Line,
    single: Quote::Line,
    single_escapes: true,
    backtick: Quote::None,
    backtick_escapes: true,
    triple: Triple::None,
    prefixes: &[],
    rust_quotes: false,
    raw_hashes: false,
    cpp_raw: false,
    lua_long: false,
    macros: false,
    decorators: false,
    preprocessor: false,
    regex: false,
    heredoc: false,
    heredoc_spaces: false,
    comment_at_word_start: false,
    ignore_case: false,
    types_by_case: true,
    symbols: false,
    begin_end_comments: false,
    word_suffixes: false,
    dollar_in_words: false,
    make_rules: false,
    shell_words: false,
    member_keywords: false,
    jsx: false,
};

const C_COMMENTS: Option<(&str, &str)> = Some(("/*", "*/"));

const RUST: Spec = Spec {
    keywords: &[
        "Self", "as", "async", "await", "break", "const", "continue", "crate", "dyn", "else",
        "enum", "extern", "fn", "for", "if", "impl", "in", "let", "loop", "match", "mod", "move",
        "mut", "pub", "ref", "return", "self", "static", "struct", "super", "trait", "type",
        "union", "unsafe", "use", "where", "while", "yield",
    ],
    constants: &["false", "true"],
    line_comments: &["//"],
    block_comment: C_COMMENTS,
    nested_comments: true,
    double: Quote::Lines,
    single: Quote::None,
    prefixes: &["b", "br", "c", "cr", "r"],
    rust_quotes: true,
    raw_hashes: true,
    macros: true,
    member_keywords: true,
    ..BASE
};

const PYTHON: Spec = Spec {
    keywords: &[
        "and", "as", "assert", "async", "await", "break", "class", "continue", "def", "del",
        "elif", "else", "except", "finally", "for", "from", "global", "if", "import", "in", "is",
        "lambda", "nonlocal", "not", "or", "pass", "raise", "return", "try", "while", "with",
        "yield",
    ],
    constants: &["False", "None", "True"],
    line_comments: &["#"],
    triple: Triple::Both,
    prefixes: &["b", "br", "f", "fr", "r", "rb", "rf", "u"],
    decorators: true,
    ..BASE
};

const JAVASCRIPT: Spec = Spec {
    keywords: &[
        "async",
        "await",
        "break",
        "case",
        "catch",
        "class",
        "const",
        "continue",
        "debugger",
        "default",
        "delete",
        "do",
        "else",
        "export",
        "extends",
        "finally",
        "for",
        "from",
        "function",
        "if",
        "import",
        "in",
        "instanceof",
        "let",
        "new",
        "of",
        "return",
        "static",
        "super",
        "switch",
        "this",
        "throw",
        "try",
        "typeof",
        "var",
        "void",
        "while",
        "with",
        "yield",
    ],
    constants: &["Infinity", "NaN", "false", "null", "true", "undefined"],
    line_comments: &["//"],
    block_comment: C_COMMENTS,
    backtick: Quote::Lines,
    decorators: true,
    regex: true,
    dollar_in_words: true,
    jsx: true,
    ..BASE
};

const TYPESCRIPT: Spec = Spec {
    keywords: &[
        "abstract",
        "as",
        "asserts",
        "async",
        "await",
        "break",
        "case",
        "catch",
        "class",
        "const",
        "continue",
        "debugger",
        "declare",
        "default",
        "delete",
        "do",
        "else",
        "enum",
        "export",
        "extends",
        "finally",
        "for",
        "from",
        "function",
        "if",
        "implements",
        "import",
        "in",
        "infer",
        "instanceof",
        "interface",
        "is",
        "keyof",
        "let",
        "namespace",
        "new",
        "of",
        "private",
        "protected",
        "public",
        "readonly",
        "return",
        "satisfies",
        "static",
        "super",
        "switch",
        "this",
        "throw",
        "try",
        "type",
        "typeof",
        "var",
        "void",
        "while",
        "with",
        "yield",
    ],
    jsx: false,
    ..JAVASCRIPT
};

const TSX: Spec = Spec {
    jsx: true,
    ..TYPESCRIPT
};

const GO: Spec = Spec {
    keywords: &[
        "break",
        "case",
        "chan",
        "const",
        "continue",
        "default",
        "defer",
        "else",
        "fallthrough",
        "for",
        "func",
        "go",
        "goto",
        "if",
        "import",
        "interface",
        "map",
        "package",
        "range",
        "return",
        "select",
        "struct",
        "switch",
        "type",
        "var",
    ],
    constants: &["false", "iota", "nil", "true"],
    line_comments: &["//"],
    block_comment: C_COMMENTS,
    backtick: Quote::Lines,
    backtick_escapes: false,
    ..BASE
};

const C: Spec = Spec {
    keywords: &[
        "_Alignas",
        "_Alignof",
        "_Atomic",
        "_Bool",
        "_Complex",
        "_Generic",
        "_Noreturn",
        "_Static_assert",
        "_Thread_local",
        "auto",
        "break",
        "case",
        "char",
        "const",
        "continue",
        "default",
        "do",
        "double",
        "else",
        "enum",
        "extern",
        "float",
        "for",
        "goto",
        "if",
        "inline",
        "int",
        "long",
        "register",
        "restrict",
        "return",
        "short",
        "signed",
        "sizeof",
        "static",
        "struct",
        "switch",
        "typedef",
        "union",
        "unsigned",
        "void",
        "volatile",
        "while",
    ],
    constants: &["NULL", "false", "true"],
    line_comments: &["//"],
    block_comment: C_COMMENTS,
    prefixes: &["L", "U", "u", "u8"],
    preprocessor: true,
    ..BASE
};

const CPP: Spec = Spec {
    keywords: &[
        "alignas",
        "alignof",
        "and",
        "asm",
        "auto",
        "bool",
        "break",
        "case",
        "catch",
        "char",
        "char16_t",
        "char32_t",
        "char8_t",
        "class",
        "co_await",
        "co_return",
        "co_yield",
        "concept",
        "const",
        "const_cast",
        "consteval",
        "constexpr",
        "constinit",
        "continue",
        "decltype",
        "default",
        "delete",
        "do",
        "double",
        "dynamic_cast",
        "else",
        "enum",
        "explicit",
        "export",
        "extern",
        "final",
        "float",
        "for",
        "friend",
        "goto",
        "if",
        "inline",
        "int",
        "long",
        "mutable",
        "namespace",
        "new",
        "noexcept",
        "not",
        "operator",
        "or",
        "override",
        "private",
        "protected",
        "public",
        "register",
        "reinterpret_cast",
        "requires",
        "return",
        "short",
        "signed",
        "sizeof",
        "static",
        "static_assert",
        "static_cast",
        "struct",
        "switch",
        "template",
        "this",
        "thread_local",
        "throw",
        "try",
        "typedef",
        "typeid",
        "typename",
        "union",
        "unsigned",
        "using",
        "virtual",
        "void",
        "volatile",
        "wchar_t",
        "while",
        "xor",
    ],
    constants: &["NULL", "false", "nullptr", "true"],
    prefixes: &["L", "LR", "R", "U", "UR", "u", "u8", "u8R", "uR"],
    cpp_raw: true,
    ..C
};

const JAVA: Spec = Spec {
    keywords: &[
        "abstract",
        "assert",
        "boolean",
        "break",
        "byte",
        "case",
        "catch",
        "char",
        "class",
        "const",
        "continue",
        "default",
        "do",
        "double",
        "else",
        "enum",
        "extends",
        "final",
        "finally",
        "float",
        "for",
        "goto",
        "if",
        "implements",
        "import",
        "instanceof",
        "int",
        "interface",
        "long",
        "native",
        "new",
        "package",
        "permits",
        "private",
        "protected",
        "public",
        "record",
        "return",
        "sealed",
        "short",
        "static",
        "strictfp",
        "super",
        "switch",
        "synchronized",
        "this",
        "throw",
        "throws",
        "transient",
        "try",
        "var",
        "void",
        "volatile",
        "while",
        "yield",
    ],
    constants: &["false", "null", "true"],
    line_comments: &["//"],
    block_comment: C_COMMENTS,
    triple: Triple::Double,
    decorators: true,
    ..BASE
};

const KOTLIN: Spec = Spec {
    keywords: &[
        "abstract",
        "actual",
        "annotation",
        "as",
        "break",
        "by",
        "catch",
        "class",
        "companion",
        "const",
        "constructor",
        "continue",
        "crossinline",
        "do",
        "else",
        "enum",
        "expect",
        "external",
        "final",
        "finally",
        "for",
        "fun",
        "if",
        "import",
        "in",
        "infix",
        "init",
        "inline",
        "inner",
        "interface",
        "internal",
        "is",
        "lateinit",
        "noinline",
        "object",
        "open",
        "operator",
        "out",
        "override",
        "package",
        "private",
        "protected",
        "public",
        "reified",
        "return",
        "sealed",
        "super",
        "suspend",
        "tailrec",
        "this",
        "throw",
        "try",
        "typealias",
        "typeof",
        "val",
        "var",
        "vararg",
        "when",
        "where",
        "while",
    ],
    constants: &["false", "null", "true"],
    line_comments: &["//"],
    block_comment: C_COMMENTS,
    nested_comments: true,
    triple: Triple::Double,
    decorators: true,
    ..BASE
};

const SWIFT: Spec = Spec {
    keywords: &[
        "Self",
        "any",
        "as",
        "associatedtype",
        "async",
        "await",
        "break",
        "case",
        "catch",
        "class",
        "continue",
        "convenience",
        "default",
        "defer",
        "deinit",
        "do",
        "dynamic",
        "else",
        "enum",
        "extension",
        "fallthrough",
        "fileprivate",
        "final",
        "for",
        "func",
        "guard",
        "if",
        "import",
        "in",
        "indirect",
        "init",
        "inout",
        "internal",
        "is",
        "lazy",
        "let",
        "mutating",
        "nonmutating",
        "open",
        "operator",
        "optional",
        "override",
        "private",
        "protocol",
        "public",
        "repeat",
        "required",
        "rethrows",
        "return",
        "self",
        "some",
        "static",
        "struct",
        "subscript",
        "super",
        "switch",
        "throw",
        "throws",
        "try",
        "typealias",
        "unowned",
        "var",
        "weak",
        "where",
        "while",
    ],
    constants: &["false", "nil", "true"],
    line_comments: &["//"],
    block_comment: C_COMMENTS,
    nested_comments: true,
    single: Quote::None,
    triple: Triple::Double,
    decorators: true,
    preprocessor: true,
    ..BASE
};

const RUBY: Spec = Spec {
    keywords: &[
        "BEGIN",
        "END",
        "__FILE__",
        "__LINE__",
        "__method__",
        "alias",
        "and",
        "attr_accessor",
        "attr_reader",
        "attr_writer",
        "begin",
        "break",
        "case",
        "class",
        "def",
        "defined?",
        "do",
        "else",
        "elsif",
        "end",
        "ensure",
        "extend",
        "for",
        "if",
        "in",
        "include",
        "module",
        "next",
        "not",
        "or",
        "private",
        "protected",
        "public",
        "raise",
        "redo",
        "require",
        "require_relative",
        "rescue",
        "retry",
        "return",
        "self",
        "super",
        "then",
        "undef",
        "unless",
        "until",
        "when",
        "while",
        "yield",
    ],
    constants: &["false", "nil", "true"],
    line_comments: &["#"],
    double: Quote::Lines,
    single: Quote::Lines,
    backtick: Quote::Lines,
    heredoc: true,
    symbols: true,
    begin_end_comments: true,
    word_suffixes: true,
    ..BASE
};

const SHELL: Spec = Spec {
    keywords: &[
        "break", "case", "continue", "coproc", "declare", "do", "done", "elif", "else", "esac",
        "eval", "exec", "exit", "export", "fi", "for", "function", "if", "in", "local", "readonly",
        "return", "select", "shift", "source", "then", "time", "trap", "typeset", "unset", "until",
        "while",
    ],
    constants: &["false", "true"],
    line_comments: &["#"],
    double: Quote::Lines,
    single: Quote::Lines,
    single_escapes: false,
    heredoc: true,
    heredoc_spaces: true,
    comment_at_word_start: true,
    shell_words: true,
    ..BASE
};

const LUA: Spec = Spec {
    keywords: &[
        "and", "break", "do", "else", "elseif", "end", "for", "function", "goto", "if", "in",
        "local", "not", "or", "repeat", "return", "then", "until", "while",
    ],
    constants: &["false", "nil", "true"],
    line_comments: &["--"],
    lua_long: true,
    ..BASE
};

const SQL: Spec = Spec {
    keywords: &[
        "add",
        "all",
        "alter",
        "and",
        "as",
        "asc",
        "begin",
        "between",
        "bigint",
        "bool",
        "boolean",
        "by",
        "case",
        "cast",
        "char",
        "check",
        "column",
        "commit",
        "constraint",
        "create",
        "cross",
        "database",
        "date",
        "decimal",
        "default",
        "delete",
        "desc",
        "distinct",
        "drop",
        "else",
        "end",
        "exists",
        "float",
        "foreign",
        "from",
        "full",
        "function",
        "grant",
        "group",
        "having",
        "if",
        "in",
        "index",
        "inner",
        "insert",
        "int",
        "integer",
        "intersect",
        "into",
        "is",
        "join",
        "key",
        "left",
        "like",
        "limit",
        "not",
        "numeric",
        "offset",
        "on",
        "or",
        "order",
        "outer",
        "primary",
        "real",
        "references",
        "replace",
        "returning",
        "returns",
        "revoke",
        "right",
        "rollback",
        "select",
        "serial",
        "set",
        "smallint",
        "table",
        "text",
        "then",
        "timestamp",
        "transaction",
        "trigger",
        "truncate",
        "union",
        "unique",
        "update",
        "using",
        "values",
        "varchar",
        "view",
        "when",
        "where",
        "with",
    ],
    constants: &["false", "null", "true"],
    line_comments: &["--"],
    block_comment: C_COMMENTS,
    double: Quote::Lines,
    single: Quote::Lines,
    single_escapes: false,
    backtick: Quote::Line,
    ignore_case: true,
    types_by_case: false,
    ..BASE
};

const DOCKERFILE: Spec = Spec {
    first_words: &[
        "add",
        "arg",
        "cmd",
        "copy",
        "entrypoint",
        "env",
        "expose",
        "from",
        "healthcheck",
        "label",
        "maintainer",
        "onbuild",
        "run",
        "shell",
        "stopsignal",
        "user",
        "volume",
        "workdir",
    ],
    ..SHELL
};

const MAKEFILE: Spec = Spec {
    first_words: &[
        "define", "else", "endef", "endif", "export", "ifdef", "ifeq", "ifndef", "ifneq",
        "include", "override", "sinclude", "undefine", "unexport", "vpath",
    ],
    comment_at_word_start: false,
    make_rules: true,
    ..SHELL
};

const NAMES_A_TYPE: &[&str] = &[
    "class",
    "enum",
    "interface",
    "module",
    "object",
    "protocol",
    "record",
    "struct",
    "trait",
    "type",
    "union",
];

const AFTER_WHICH_A_SLASH_IS_A_REGEX: &[&str] = &[
    "await",
    "case",
    "delete",
    "do",
    "else",
    "in",
    "instanceof",
    "new",
    "of",
    "return",
    "throw",
    "typeof",
    "void",
    "yield",
];

fn spec_of(lang: Lang) -> &'static Spec {
    match lang {
        Lang::Rust => &RUST,
        Lang::Python => &PYTHON,
        Lang::JavaScript => &JAVASCRIPT,
        Lang::TypeScript => &TYPESCRIPT,
        Lang::Tsx => &TSX,
        Lang::Go => &GO,
        Lang::C => &C,
        Lang::Cpp => &CPP,
        Lang::Java => &JAVA,
        Lang::Kotlin => &KOTLIN,
        Lang::Swift => &SWIFT,
        Lang::Ruby => &RUBY,
        Lang::Shell => &SHELL,
        Lang::Lua => &LUA,
        Lang::Sql => &SQL,
        Lang::Dockerfile => &DOCKERFILE,
        Lang::Makefile => &MAKEFILE,
        Lang::Html
        | Lang::Xml
        | Lang::Css
        | Lang::Toml
        | Lang::Yaml
        | Lang::Json
        | Lang::Markdown => &BASE,
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Before {
    Nothing,
    Value,
    Operator,
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct Heredoc {
    tag: String,
    indented: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum State {
    Code,
    Comment {
        depth: u32,
    },
    Text {
        close: String,
        escapes: bool,
        kind: Kind,
    },
    Heredoc(Heredoc),
    BeginEndComment,
}

pub(super) struct Code {
    spec: &'static Spec,
    state: State,
    before: Before,
    heredoc: Option<Heredoc>,
    regex_failed: bool,
    type_next: bool,
    jsx: Vec<Jsx>,
}

impl Code {
    pub fn new(lang: Lang) -> Code {
        Code {
            spec: spec_of(lang),
            state: State::Code,
            before: Before::Nothing,
            heredoc: None,
            regex_failed: false,
            type_next: false,
            jsx: Vec::new(),
        }
    }

    pub fn line(&mut self, t: &str, out: &mut Out) {
        let b = t.as_bytes();
        let Some(mut i) = self.resume(t, out) else {
            return;
        };
        let first = skip_blanks(b, 0);
        self.regex_failed = false;
        if self.spec.make_rules && first == 0 && i == 0 {
            i = self.make_rule(t, out);
        }
        if first == 0 && i == 0 && !self.jsx.is_empty() {
            self.leave_jsx_at_top_level(t);
        }
        while i < b.len() {
            i = match self.jsx.last().copied() {
                Some(top) => self.jsx_step(t, i, top, first, out),
                None => self.token(t, i, first, out),
            };
        }
        if let Some(heredoc) = self.heredoc.take() {
            self.state = State::Heredoc(heredoc);
        }
    }

    fn resume(&mut self, t: &str, out: &mut Out) -> Option<usize> {
        let b = t.as_bytes();
        match std::mem::replace(&mut self.state, State::Code) {
            State::Code => Some(0),
            State::Comment { depth } => self.block_comment(b, 0, 0, depth, out),
            State::Text {
                close,
                escapes,
                kind,
            } => match close_of(b, 0, close.as_bytes(), escapes) {
                Some(end) => {
                    out.push(0, end, kind);
                    self.before = Before::Value;
                    Some(end)
                }
                None => {
                    out.push(0, b.len(), kind);
                    self.state = State::Text {
                        close,
                        escapes,
                        kind,
                    };
                    None
                }
            },
            State::Heredoc(heredoc) => {
                let shown = if heredoc.indented {
                    t.trim()
                } else {
                    t.trim_end()
                };
                out.push(0, b.len(), Kind::String);
                if shown != heredoc.tag {
                    self.state = State::Heredoc(heredoc);
                }
                None
            }
            State::BeginEndComment => {
                out.push(0, b.len(), Kind::Comment);
                if !at(b, 0, b"=end") {
                    self.state = State::BeginEndComment;
                }
                None
            }
        }
    }

    fn block_comment(
        &mut self,
        b: &[u8],
        start: usize,
        from: usize,
        depth: u32,
        out: &mut Out,
    ) -> Option<usize> {
        let (open, close) = self.spec.block_comment.unwrap_or(("/*", "*/"));
        let (open, close) = (open.as_bytes(), close.as_bytes());
        let mut depth = depth;
        let mut i = from;
        while i < b.len() {
            if self.spec.nested_comments && at(b, i, open) {
                depth = depth.saturating_add(1);
                i += open.len();
            } else if at(b, i, close) {
                depth = depth.saturating_sub(1);
                i += close.len();
                if depth == 0 {
                    out.push(start, i, Kind::Comment);
                    return Some(i);
                }
            } else {
                i += 1;
            }
        }
        out.push(start, b.len(), Kind::Comment);
        self.state = State::Comment { depth };
        None
    }

    fn token(&mut self, t: &str, i: usize, first: usize, out: &mut Out) -> usize {
        let b = t.as_bytes();
        let c = b[i];
        if is_blank(c) {
            return i + 1;
        }
        if !is_word_start(c) {
            self.type_next = false;
        }
        if self.spec.lua_long && at(b, i, b"--[") {
            if let Some(end) = self.long_bracket(b, i, i + 2, Kind::Comment, out) {
                return end;
            }
        }
        if self.is_line_comment(b, i) {
            out.push(i, b.len(), Kind::Comment);
            return b.len();
        }
        if let Some((open, _)) = self.spec.block_comment {
            if at(b, i, open.as_bytes()) {
                return self
                    .block_comment(b, i, i + open.len(), 1, out)
                    .unwrap_or(b.len());
            }
        }
        if self.spec.begin_end_comments && i == 0 && at(b, 0, b"=begin") {
            out.push(0, b.len(), Kind::Comment);
            self.state = State::BeginEndComment;
            return b.len();
        }
        if let Some(end) = self.string(t, i, i, out) {
            return end;
        }
        if c.is_ascii_digit() {
            let end = number_end(b, i);
            out.push(i, end, Kind::Number);
            self.before = Before::Value;
            return end;
        }
        if is_word_start(c) || (c == b'$' && self.spec.dollar_in_words) {
            return self.word(t, i, first, out);
        }
        let special = match c {
            b'\'' if self.spec.rust_quotes => Some(self.rust_quote(t, i, i, out)),
            b'@' if self.spec.decorators => self.decorator(b, i, out),
            b'#' if self.spec.preprocessor && i == first => Some(self.directive(t, i, out)),
            b'/' if self.spec.regex && self.before != Before::Value && !self.regex_failed => {
                self.regex(b, i, out)
            }
            b'<' if self.spec.heredoc => self.heredoc_start(b, i, out),
            b'<' if self.spec.jsx && self.before != Before::Value => self.jsx_start(b, i, out),
            b':' if self.spec.symbols => self.symbol(b, i, out),
            _ => None,
        };
        if let Some(end) = special {
            return end;
        }
        self.before = match c {
            b')' | b']' | b'}' => Before::Value,
            _ => Before::Operator,
        };
        i + 1
    }

    fn is_line_comment(&self, b: &[u8], i: usize) -> bool {
        let word_start = !self.spec.comment_at_word_start
            || i == 0
            || matches!(b[i - 1], b' ' | b'\t' | b';' | b'(' | b')' | b'|' | b'&');
        word_start
            && self
                .spec
                .line_comments
                .iter()
                .any(|mark| at(b, i, mark.as_bytes()))
    }

    fn string(&mut self, t: &str, start: usize, i: usize, out: &mut Out) -> Option<usize> {
        let b = t.as_bytes();
        let spec = self.spec;
        if spec.triple != Triple::None && at(b, i, b"\"\"\"") {
            return Some(self.text(b, start, i + 3, "\"\"\"", true, Quote::Lines, out));
        }
        if spec.triple == Triple::Both && at(b, i, b"'''") {
            return Some(self.text(b, start, i + 3, "'''", true, Quote::Lines, out));
        }
        match b.get(i)? {
            b'"' if spec.double != Quote::None => {
                Some(self.text(b, start, i + 1, "\"", true, spec.double, out))
            }
            b'\'' if spec.single != Quote::None => {
                Some(self.text(b, start, i + 1, "'", spec.single_escapes, spec.single, out))
            }
            b'`' if spec.backtick != Quote::None => Some(self.text(
                b,
                start,
                i + 1,
                "`",
                spec.backtick_escapes,
                spec.backtick,
                out,
            )),
            b'[' if spec.lua_long => self.long_bracket(b, start, i, Kind::String, out),
            _ => None,
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn text(
        &mut self,
        b: &[u8],
        start: usize,
        from: usize,
        close: &str,
        escapes: bool,
        quote: Quote,
        out: &mut Out,
    ) -> usize {
        self.before = Before::Value;
        match close_of(b, from, close.as_bytes(), escapes) {
            Some(end) => {
                out.push(start, end, Kind::String);
                end
            }
            None => {
                out.push(start, b.len(), Kind::String);
                if quote == Quote::Lines {
                    self.state = State::Text {
                        close: close.to_string(),
                        escapes,
                        kind: Kind::String,
                    };
                }
                b.len()
            }
        }
    }

    fn long_bracket(
        &mut self,
        b: &[u8],
        start: usize,
        i: usize,
        kind: Kind,
        out: &mut Out,
    ) -> Option<usize> {
        let level = super::scan::run_end(b, i + 1, b'=') - (i + 1);
        if byte(b, i + 1 + level) != b'[' {
            return None;
        }
        let close = format!("]{}]", "=".repeat(level));
        let from = i + level + 2;
        match find(b, from, close.as_bytes()) {
            Some(at) => {
                out.push(start, at + close.len(), kind);
                Some(at + close.len())
            }
            None => {
                out.push(start, b.len(), kind);
                self.state = State::Text {
                    close,
                    escapes: false,
                    kind,
                };
                Some(b.len())
            }
        }
    }

    fn word(&mut self, t: &str, i: usize, first: usize, out: &mut Out) -> usize {
        let b = t.as_bytes();
        let spec = self.spec;
        let mut end = i + 1;
        while end < b.len() && (is_word_byte(b[end]) || (spec.dollar_in_words && b[end] == b'$')) {
            end += 1;
        }
        if spec.word_suffixes && matches!(byte(b, end), b'?' | b'!') && byte(b, end + 1) != b'=' {
            end += 1;
        }
        let Some(word) = t.get(i..end) else {
            return end;
        };
        if let Some(string_end) = self.prefixed(t, i, end, word, out) {
            return string_end;
        }
        if spec.raw_hashes && word == "r" && byte(b, end) == b'#' && is_word_start(byte(b, end + 1))
        {
            self.before = Before::Value;
            return word_end(b, end + 1);
        }
        let next = byte(b, end);
        let behind = if i == 0 { b' ' } else { b[i - 1] };
        let may_be_keyword = if spec.shell_words {
            matches!(
                behind,
                b' ' | b'\t' | b';' | b'|' | b'&' | b'(' | b'{' | b'`' | b'!'
            )
        } else {
            spec.member_keywords || behind != b'.'
        };
        let option = spec.shell_words && behind == b'-';
        let first_word = i == first && listed(spec.first_words, word, true);
        let keyword = may_be_keyword && listed(spec.keywords, word, spec.ignore_case);
        let kind = if first_word || keyword {
            Kind::Keyword
        } else if listed(spec.constants, word, spec.ignore_case) {
            Kind::Constant
        } else if spec.macros && next == b'!' && byte(b, end + 1) != b'=' {
            out.push(i, end + 1, Kind::Call);
            self.before = Before::Value;
            self.type_next = false;
            return end + 1;
        } else if self.type_next {
            Kind::Type
        } else if next == b'(' {
            Kind::Call
        } else if spec.types_by_case && !option && starts_upper(word) {
            Kind::Type
        } else {
            Kind::Plain
        };
        self.type_next = match kind {
            Kind::Keyword => self.type_next || listed(NAMES_A_TYPE, word, false),
            _ => false,
        };
        self.before =
            if kind == Kind::Keyword && listed(AFTER_WHICH_A_SLASH_IS_A_REGEX, word, false) {
                Before::Operator
            } else {
                Before::Value
            };
        out.push(i, end, kind);
        end
    }

    fn prefixed(
        &mut self,
        t: &str,
        i: usize,
        end: usize,
        word: &str,
        out: &mut Out,
    ) -> Option<usize> {
        let b = t.as_bytes();
        let spec = self.spec;
        let quote = byte(b, end);
        let opens = matches!(quote, b'"' | b'\'') || (spec.raw_hashes && quote == b'#');
        if !opens || !is_string_prefix(spec.prefixes, word) {
            return None;
        }
        if spec.rust_quotes && quote == b'\'' && word == "b" {
            return Some(self.rust_quote(t, i, end, out));
        }
        if spec.raw_hashes && word.ends_with('r') {
            let hashes = super::scan::run_end(b, end, b'#') - end;
            if byte(b, end + hashes) != b'"' {
                return None;
            }
            let close = format!("\"{}", "#".repeat(hashes));
            return Some(self.text(b, i, end + hashes + 1, &close, false, Quote::Lines, out));
        }
        if spec.cpp_raw && word.ends_with('R') && quote == b'"' {
            if let Some(end) = self.cpp_raw(b, i, end, out) {
                return Some(end);
            }
        }
        if quote == b'"' || quote == b'\'' {
            return self.string(t, i, end, out);
        }
        None
    }

    fn cpp_raw(&mut self, b: &[u8], start: usize, quote: usize, out: &mut Out) -> Option<usize> {
        let delimiter_end = (quote + 1..b.len().min(quote + 18)).find(|&k| b[k] == b'(')?;
        let delimiter = &b[quote + 1..delimiter_end];
        if delimiter
            .iter()
            .any(|c| matches!(c, b' ' | b'\\' | b')' | b'"') || *c >= 0x80)
        {
            return None;
        }
        let close = format!("){}\"", String::from_utf8_lossy(delimiter));
        Some(self.text(
            b,
            start,
            delimiter_end + 1,
            &close,
            false,
            Quote::Lines,
            out,
        ))
    }

    fn rust_quote(&mut self, t: &str, start: usize, i: usize, out: &mut Out) -> usize {
        let b = t.as_bytes();
        self.before = Before::Value;
        if byte(b, i + 1) == b'\\' {
            let limit = b.len().min(i + 14);
            if let Some(close) = (i + 3..limit).find(|&k| b[k] == b'\'') {
                out.push(start, close + 1, Kind::String);
                return close + 1;
            }
            return i + 1;
        }
        if let Some(c) = t.get(i + 1..).and_then(|rest| rest.chars().next()) {
            let after = i + 1 + c.len_utf8();
            if c != '\'' && byte(b, after) == b'\'' {
                out.push(start, after + 1, Kind::String);
                return after + 1;
            }
        }
        if start == i && is_word_start(byte(b, i + 1)) {
            let end = word_end(b, i + 1);
            out.push(i, end, Kind::Keyword);
            return end;
        }
        i + 1
    }

    fn decorator(&mut self, b: &[u8], i: usize, out: &mut Out) -> Option<usize> {
        if !is_word_start(byte(b, i + 1)) {
            return None;
        }
        let mut end = word_end(b, i + 1);
        while byte(b, end) == b'.' && is_word_start(byte(b, end + 1)) {
            end = word_end(b, end + 1);
        }
        out.push(i, end, Kind::Call);
        self.before = Before::Value;
        Some(end)
    }

    fn directive(&mut self, t: &str, i: usize, out: &mut Out) -> usize {
        let b = t.as_bytes();
        let name_start = skip_blanks(b, i + 1);
        let name_end = word_end(b, name_start);
        out.push(i, name_end, Kind::Keyword);
        let name = t.get(name_start..name_end).unwrap_or("");
        if matches!(name, "include" | "import" | "include_next") {
            let target = skip_blanks(b, name_end);
            if byte(b, target) == b'<' {
                let end = find(b, target, b">").map_or(b.len(), |k| k + 1);
                out.push(target, end, Kind::String);
                return end;
            }
        }
        self.before = Before::Operator;
        name_end
    }

    fn regex(&mut self, b: &[u8], i: usize, out: &mut Out) -> Option<usize> {
        let mut k = i + 1;
        let mut in_class = false;
        loop {
            let Some(&c) = b.get(k) else {
                self.regex_failed = true;
                return None;
            };
            match c {
                b'\\' => k += 2,
                b'[' => {
                    in_class = true;
                    k += 1;
                }
                b']' => {
                    in_class = false;
                    k += 1;
                }
                b'/' if !in_class => break,
                _ => k += 1,
            }
        }
        if k == i + 1 {
            return None;
        }
        let mut end = k + 1;
        while byte(b, end).is_ascii_alphabetic() {
            end += 1;
        }
        out.push(i, end, Kind::String);
        self.before = Before::Value;
        Some(end)
    }

    fn heredoc_start(&mut self, b: &[u8], i: usize, out: &mut Out) -> Option<usize> {
        if !at(b, i, b"<<") || at(b, i, b"<<<") {
            return None;
        }
        let mut k = i + 2;
        let indented = matches!(byte(b, k), b'-' | b'~');
        if indented {
            k += 1;
        }
        if self.spec.heredoc_spaces {
            k = skip_blanks(b, k);
        }
        let quote = match byte(b, k) {
            q @ (b'\'' | b'"') => {
                k += 1;
                Some(q)
            }
            b'\\' => {
                k += 1;
                None
            }
            _ => None,
        };
        let tag_start = k;
        let first = byte(b, tag_start);
        let plain_tag = first.is_ascii_uppercase() || first == b'_';
        if !(plain_tag || quote.is_some() && is_word_start(first) && first < 0x80) {
            return None;
        }
        while k < b.len() && (b[k].is_ascii_alphanumeric() || b[k] == b'_') {
            k += 1;
        }
        let tag = String::from_utf8_lossy(&b[tag_start..k]).into_owned();
        if let Some(q) = quote {
            if byte(b, k) != q {
                return None;
            }
            k += 1;
        }
        out.push(i, k, Kind::String);
        self.heredoc = Some(Heredoc { tag, indented });
        self.before = Before::Value;
        Some(k)
    }

    fn symbol(&mut self, b: &[u8], i: usize, out: &mut Out) -> Option<usize> {
        let after_colon = i > 0 && b[i - 1] == b':';
        if after_colon || byte(b, i + 1) == b':' || !is_word_start(byte(b, i + 1)) {
            return None;
        }
        let mut end = word_end(b, i + 1);
        if matches!(byte(b, end), b'?' | b'!' | b'=') && byte(b, end + 1) != b'=' {
            end += 1;
        }
        out.push(i, end, Kind::Constant);
        self.before = Before::Value;
        Some(end)
    }

    fn make_rule(&mut self, t: &str, out: &mut Out) -> usize {
        let b = t.as_bytes();
        let first_word_end = word_end(b, 0);
        if t.get(..first_word_end)
            .is_some_and(|word| listed(self.spec.first_words, word, true))
            || byte(b, 0) == b'#'
            || byte(b, 0) == b'-'
        {
            return 0;
        }
        let mut k = 0;
        while k < b.len() && !matches!(b[k], b':' | b'=' | b'#' | b'"' | b'\'') {
            if matches!(b[k], b'?' | b'+' | b'!') && byte(b, k + 1) == b'=' {
                break;
            }
            k += 1;
        }
        let name_end = b[..k]
            .iter()
            .rposition(|c| !is_blank(*c))
            .map_or(0, |p| p + 1);
        if name_end == 0 {
            return 0;
        }
        let kind = match byte(b, k) {
            b':' if !at(b, k, b":=") && !at(b, k, b"::=") => Kind::Call,
            b'=' | b':' | b'?' | b'+' | b'!' => Kind::Key,
            _ => return 0,
        };
        out.push(0, name_end, kind);
        k
    }
}

fn is_string_prefix(prefixes: &[&str], word: &str) -> bool {
    let lower_case_only = |prefix: &&str| !prefix.bytes().any(|c| c.is_ascii_uppercase());
    prefixes.iter().any(|prefix| {
        *prefix == word || (lower_case_only(prefix) && prefix.eq_ignore_ascii_case(word))
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn every_spec() -> Vec<(&'static str, &'static Spec)> {
        vec![
            ("rust", &RUST),
            ("python", &PYTHON),
            ("javascript", &JAVASCRIPT),
            ("typescript", &TYPESCRIPT),
            ("tsx", &TSX),
            ("go", &GO),
            ("c", &C),
            ("cpp", &CPP),
            ("java", &JAVA),
            ("kotlin", &KOTLIN),
            ("swift", &SWIFT),
            ("ruby", &RUBY),
            ("shell", &SHELL),
            ("lua", &LUA),
            ("sql", &SQL),
            ("dockerfile", &DOCKERFILE),
            ("makefile", &MAKEFILE),
            ("regex", &BASE),
        ]
    }

    fn sorted_and_unique(words: &[&str]) -> bool {
        words.windows(2).all(|pair| pair[0] < pair[1])
    }

    #[test]
    fn word_lists_are_sorted_for_binary_search() {
        for (name, spec) in every_spec() {
            for words in [spec.keywords, spec.constants, spec.first_words] {
                assert!(sorted_and_unique(words), "{name}: {words:?}");
            }
            if spec.ignore_case {
                for word in spec.keywords.iter().chain(spec.constants) {
                    assert_eq!(word.to_ascii_lowercase(), *word, "{name}");
                }
            }
            for word in spec.first_words {
                assert_eq!(word.to_ascii_lowercase(), *word, "{name}");
            }
        }
        assert!(sorted_and_unique(AFTER_WHICH_A_SLASH_IS_A_REGEX));
        assert!(sorted_and_unique(NAMES_A_TYPE));
    }
}

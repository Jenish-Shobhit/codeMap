mod common;

use std::time::{Duration, Instant};

use codemap::files::{self, Body, PREVIEW_BYTES};
use codemap::syntax::{highlight, spans_fit, Highlighter, Kind, Lang, Span};
use codemap::util::sanitize_line;
use common::*;

fn tag(kind: Kind) -> &'static str {
    match kind {
        Kind::Plain => "plain",
        Kind::Keyword => "kw",
        Kind::String => "s",
        Kind::Number => "n",
        Kind::Constant => "c",
        Kind::Comment => "cm",
        Kind::Call => "f",
        Kind::Type => "t",
        Kind::Heading => "h",
        Kind::Key => "k",
        Kind::Link => "l",
        Kind::Bold => "b",
        Kind::Code => "code",
        Kind::Marker => "m",
    }
}

fn checked(lang: Lang, lines: &[&str]) -> Vec<Vec<Span>> {
    let spans = highlight(lang, lines);
    assert_eq!(spans.len(), lines.len(), "{lang:?}");
    for (line, spans) in lines.iter().zip(&spans) {
        assert!(spans_fit(line, spans), "{lang:?} {line:?} {spans:?}");
    }
    spans
}

fn marks(lang: Lang, lines: &[&str]) -> Vec<String> {
    let spans = checked(lang, lines);
    lines
        .iter()
        .zip(&spans)
        .map(|(line, spans)| {
            let mut out = String::new();
            let mut at = 0;
            for span in spans {
                out.push_str(&line[at..span.start]);
                out.push_str(&format!("⟦{}|{}⟧", tag(span.kind), &line[span.range()]));
                at = span.end;
            }
            out.push_str(&line[at..]);
            out
        })
        .collect()
}

fn unmarked(line: &str) -> String {
    let mut out = String::new();
    let mut rest = line;
    while let Some(open) = rest.find('⟦') {
        out.push_str(&rest[..open]);
        let after = &rest[open + '⟦'.len_utf8()..];
        let text = after.split_once('|').map_or(after, |(_, text)| text);
        let (token, tail) = text.split_once('⟧').unwrap_or((text, ""));
        out.push_str(token);
        rest = tail;
    }
    out.push_str(rest);
    out
}

fn expect(lang: Lang, marked: &[&str]) {
    let plain: Vec<String> = marked.iter().map(|line| unmarked(line)).collect();
    let plain: Vec<&str> = plain.iter().map(String::as_str).collect();
    let got = marks(lang, &plain);
    for (n, (got, want)) in got.iter().zip(marked).enumerate() {
        assert_eq!(got, want, "{} line {}", lang.name(), n + 1);
    }
}

#[test]
fn rust_reads_like_the_drawing() {
    expect(
        Lang::Rust,
        &[
            "⟦kw|fn⟧ ⟦f|lane_color⟧(app: &⟦t|App⟧, i: usize) -> ⟦t|Color⟧ {",
            "    ⟦kw|let⟧ t = &app.theme; ⟦cm|// the theme⟧",
            r#"    &⟦f|format!⟧(⟦s|"not a git repository · {}"⟧, util::⟦f|tilde⟧(&app.root))"#,
            "}",
            r#"⟦kw|let⟧ c = ⟦s|'x'⟧; ⟦kw|let⟧ q = ⟦s|'\''⟧; ⟦kw|fn⟧ f<⟦kw|'a⟧>(s: &⟦kw|'a⟧ str) -> &⟦kw|'static⟧ str { s }"#,
            r###"⟦kw|let⟧ raw = ⟦s|r#"a "quoted" # thing"#⟧; ⟦kw|let⟧ b = ⟦s|b'a'⟧; ⟦kw|let⟧ r#type = ⟦n|1⟧;"###,
            "⟦cm|/* outer /* inner */ still */⟧ ⟦kw|let⟧ n = ⟦n|0x1F⟧ + ⟦n|1_000⟧ + ⟦n|2.5e-3⟧ + ⟦n|7u8⟧;",
            r###"⟦kw|let⟧ long = ⟦s|r##"⟧"###,
            r###"⟦s|"# still inside⟧"###,
            r###"⟦s|"##⟧; ⟦kw|if⟧ a != b { ⟦f|vec!⟧[⟦n|1⟧]; }"###,
            "#[⟦f|derive⟧(⟦t|Debug⟧)] ⟦kw|pub⟧ ⟦kw|struct⟧ ⟦t|Foo⟧<⟦t|T⟧> { x: ⟦t|Option⟧<⟦t|T⟧> }",
        ],
    );
}

#[test]
fn python_reads_strings_decorators_and_classes() {
    expect(
        Lang::Python,
        &[
            "⟦f|@dataclass⟧",
            "⟦kw|class⟧ ⟦t|Thing⟧(⟦t|Base⟧):",
            r#"    ⟦s|"""Doc string⟧"#,
            "⟦s|    # not a comment⟧",
            r#"⟦s|    """⟧"#,
            "    ⟦kw|def⟧ ⟦f|greet⟧(self, name: str) -> ⟦c|None⟧:",
            r#"        ⟦kw|return⟧ ⟦s|f"hi {name}"⟧ + ⟦s|'a # b'⟧ + ⟦s|r"\d"⟧  ⟦cm|# comment⟧"#,
            "x = ⟦c|None⟧ ⟦kw|if⟧ y ⟦kw|is⟧ ⟦kw|not⟧ ⟦c|True⟧ ⟦kw|else⟧ ⟦n|3.14⟧",
        ],
    );
}

#[test]
fn javascript_tells_a_regex_from_a_division() {
    expect(
        Lang::JavaScript,
        &[
            r#"⟦kw|const⟧ re = ⟦s|/ab+c\/[/]x/gi⟧; ⟦kw|const⟧ half = a / ⟦n|2⟧ / b;"#,
            "⟦kw|let⟧ s = ⟦s|`template ${x}⟧",
            "⟦s|// still a string`⟧; ⟦cm|// comment⟧",
            "⟦kw|function⟧ ⟦f|f⟧(x) { ⟦kw|return⟧ ⟦s|/re/⟧.⟦f|test⟧(x) ? ⟦c|null⟧ : ⟦c|undefined⟧; }",
            r#"⟦kw|const⟧ url = ⟦s|"https://example.com"⟧; obj.default = ⟦kw|new⟧ ⟦f|Thing⟧();"#,
        ],
    );
}

#[test]
fn jsx_text_is_text_and_its_tags_are_marked() {
    expect(
        Lang::JavaScript,
        &[
            "⟦kw|export⟧ ⟦kw|default⟧ ⟦kw|function⟧ ⟦f|App⟧({ name }) {",
            r#"  ⟦kw|return⟧ ⟦m|<⟧⟦kw|div⟧ ⟦k|className⟧=⟦s|"hello"⟧⟦m|>⟧{name} // text⟦m|</⟧⟦kw|div⟧⟦m|>⟧;"#,
            "}",
            "⟦kw|const⟧ el = ⟦m|<⟧⟦t|Item⟧ ⟦k|key⟧={id} ⟦k|onClick⟧={() => ⟦f|go⟧(⟦n|1⟧ / ⟦n|2⟧)} ⟦m|/>⟧;",
            "⟦kw|const⟧ page = (",
            "  ⟦m|<>⟧",
            "    ⟦m|<⟧⟦kw|p⟧⟦m|>⟧Don't stop: see https://example.com &amp; more⟦m|</⟧⟦kw|p⟧⟦m|>⟧",
            "    ⟦m|<⟧⟦t|List⟧",
            "      ⟦k|items⟧={items.⟦f|filter⟧((x) => x.ok && { a: ⟦n|1⟧ }.a)}",
            "      ⟦k|label⟧=⟦s|'quoted'⟧",
            "    ⟦m|/>⟧",
            "    {⟦cm|/* a comment */⟧}",
            "    {cond ? ⟦m|<⟧⟦kw|b⟧⟦m|>⟧yes⟦m|</⟧⟦kw|b⟧⟦m|>⟧ : ⟦c|null⟧}",
            "  ⟦m|</>⟧",
            ");",
            "⟦kw|const⟧ half = a < b ? ⟦n|1⟧ : ⟦n|2⟧;",
        ],
    );
}

#[test]
fn typescript_generics_are_not_tags_and_tsx_tags_are() {
    expect(
        Lang::TypeScript,
        &[
            "⟦kw|export⟧ ⟦kw|interface⟧ ⟦t|Props⟧ { title: string; count?: number }",
            "⟦kw|export⟧ ⟦kw|type⟧ ⟦t|Id⟧ = string | number;",
            "⟦f|@Component⟧({ selector: ⟦s|'app'⟧ }) ⟦kw|class⟧ ⟦t|AppComponent⟧ ⟦kw|implements⟧ ⟦t|OnInit⟧ {}",
            "⟦kw|const⟧ id = <⟦t|T⟧>(x: ⟦t|T⟧): ⟦t|T⟧ => x;",
            "⟦kw|let⟧ n = <number>value;",
        ],
    );
    expect(
        Lang::Tsx,
        &[
            "⟦kw|const⟧ x = <⟦t|T⟧,>(v: ⟦t|T⟧) => v; ⟦kw|let⟧ y = a < b && c > d;",
            "⟦kw|export⟧ ⟦kw|function⟧ ⟦t|Card⟧<⟦t|T⟧ ⟦kw|extends⟧ object>(props: ⟦t|Props⟧<⟦t|T⟧>) {",
            r#"  ⟦kw|return⟧ ⟦m|<⟧⟦kw|section⟧ ⟦k|aria-label⟧=⟦s|"card"⟧⟦m|>⟧{props.title}⟦m|</⟧⟦kw|section⟧⟦m|>⟧;"#,
            "}",
        ],
    );
}

#[test]
fn an_unclosed_jsx_tag_ends_at_the_next_top_level_statement() {
    expect(
        Lang::JavaScript,
        &[
            "⟦kw|const⟧ a = ⟦m|<⟧⟦kw|div⟧⟦m|>⟧never closed",
            "  still 'text' here",
            "⟦kw|export⟧ ⟦kw|const⟧ b = ⟦s|'code again'⟧;",
        ],
    );
}

#[test]
fn go_c_and_cpp_read_raw_strings_and_directives() {
    expect(
        Lang::Go,
        &[
            "⟦kw|package⟧ main",
            r#"⟦kw|import⟧ ⟦s|"fmt"⟧"#,
            "⟦kw|func⟧ ⟦f|main⟧() { fmt.⟦f|Println⟧(⟦s|`raw⟧",
            "⟦s|string`⟧, ⟦s|'r'⟧, ⟦c|nil⟧) }",
        ],
    );
    expect(
        Lang::C,
        &[
            "⟦kw|#include⟧ ⟦s|<stdio.h>⟧",
            "⟦kw|#define⟧ ⟦t|MAX⟧ ⟦n|10⟧",
            r#"⟦kw|int⟧ ⟦f|main⟧(⟦kw|void⟧) { ⟦kw|char⟧ c = ⟦s|'a'⟧; ⟦f|printf⟧(⟦s|"%d\n"⟧, ⟦t|MAX⟧); ⟦kw|return⟧ ⟦n|0⟧; } ⟦cm|/* done */⟧"#,
            "⟦kw|struct⟧ ⟦t|node⟧ *next;",
        ],
    );
    expect(
        Lang::Cpp,
        &[
            r#"⟦kw|auto⟧ s = ⟦s|R"delim(raw ) " string⟧"#,
            r#"⟦s|still)delim"⟧; std::vector<⟦kw|int⟧> v{⟦c|nullptr⟧};"#,
            "⟦kw|enum⟧ ⟦kw|class⟧ ⟦t|Color⟧ { ⟦t|Red⟧ };",
        ],
    );
}

#[test]
fn java_kotlin_and_swift_read_text_blocks_and_nested_comments() {
    expect(
        Lang::Java,
        &[
            r#"⟦f|@Override⟧ ⟦kw|public⟧ ⟦t|String⟧ ⟦f|name⟧() { ⟦kw|return⟧ ⟦s|"""⟧"#,
            "⟦s|    text block⟧",
            r#"⟦s|    """⟧; }"#,
        ],
    );
    expect(
        Lang::Kotlin,
        &[
            "data ⟦kw|class⟧ ⟦t|User⟧(⟦kw|val⟧ name: ⟦t|String⟧) ⟦cm|/* a /* nested */ b */⟧",
            r#"⟦kw|fun⟧ ⟦f|main⟧() = ⟦f|println⟧(⟦s|"hi ${1}"⟧)"#,
        ],
    );
    expect(
        Lang::Swift,
        &[
            r#"⟦kw|let⟧ s = ⟦s|"""⟧"#,
            "⟦s|multi⟧",
            r#"⟦s|"""⟧"#,
            "⟦kw|#if⟧ ⟦f|os⟧(macOS)",
            "⟦kw|func⟧ ⟦f|f⟧() -> ⟦t|Bool⟧ { ⟦kw|return⟧ ⟦c|true⟧ }",
        ],
    );
}

#[test]
fn ruby_reads_symbols_block_comments_and_heredocs() {
    expect(
        Lang::Ruby,
        &[
            "⟦kw|def⟧ ⟦f|empty?⟧(x) = x.nil?",
            r#"puts ⟦c|:symbol⟧, ⟦s|"str #{x}"⟧, ⟦s|'single'⟧, ⟦t|A⟧::⟦t|B⟧"#,
            "⟦cm|=begin⟧",
            "⟦cm|block comment⟧",
            "⟦cm|=end⟧",
            "sql = ⟦s|<<~SQL⟧",
            "⟦s|  SELECT 1⟧",
            "⟦s|SQL⟧",
        ],
    );
}

#[test]
fn shell_reads_comments_heredocs_and_keywords_only_as_commands() {
    expect(
        Lang::Shell,
        &[
            "⟦cm|#!/bin/sh⟧",
            "⟦f|set_defaults⟧() {",
            "  releases_url=${⟦t|CODEMAP_RELEASES_URL⟧:-https://github.com/$repository/releases}",
            r#"  echo ⟦s|"a # b"⟧ ⟦s|'c # d'⟧ e#f ${#arr[@]} ⟦cm|# real comment⟧"#,
            "  ⟦t|PATH⟧=/usr/local/bin:$⟦t|PATH⟧; set -eu",
            "}",
            "cat ⟦s|<<'EOF'⟧ > out.txt",
            "⟦s|it's $HOME, unexpanded⟧",
            "⟦s|EOF⟧",
            r#"⟦kw|if⟧ [ -n ⟦s|"$x"⟧ ]; ⟦kw|then⟧ ⟦kw|exit⟧ ⟦n|1⟧; ⟦kw|fi⟧"#,
        ],
    );
}

#[test]
fn lua_and_sql_read_long_strings_and_doubled_quotes() {
    expect(
        Lang::Lua,
        &[
            "⟦kw|local⟧ x = ⟦s|[[long⟧",
            "⟦s|string]]⟧ ⟦cm|--[==[ block⟧",
            "⟦cm|comment ]==]⟧ ⟦cm|-- line⟧",
            "⟦kw|function⟧ ⟦f|f⟧() ⟦kw|return⟧ ⟦c|nil⟧ ⟦kw|end⟧",
        ],
    );
    expect(
        Lang::Sql,
        &[
            "⟦kw|SELECT⟧ id, name ⟦kw|FROM⟧ users ⟦kw|WHERE⟧ name = ⟦s|'it''s'⟧ ⟦kw|AND⟧ active = ⟦c|TRUE⟧; ⟦cm|-- comment⟧",
            "⟦cm|/* block */⟧ ⟦kw|insert⟧ ⟦kw|into⟧ t ⟦kw|values⟧ (⟦n|1⟧, ⟦c|null⟧);",
        ],
    );
}

#[test]
fn html_hands_scripts_and_styles_to_their_own_languages() {
    expect(
        Lang::Html,
        &[
            "⟦m|<!⟧⟦kw|DOCTYPE⟧ ⟦k|html⟧⟦m|>⟧",
            r#"⟦m|<⟧⟦kw|div⟧ ⟦k|class⟧=⟦s|"a"⟧ ⟦k|id⟧=⟦s|main⟧⟦m|>⟧Text ⟦c|&amp;⟧ more ⟦cm|<!-- comment -->⟧⟦m|</⟧⟦kw|div⟧⟦m|>⟧"#,
            r#"⟦m|<⟧⟦kw|img⟧ ⟦k|src⟧=⟦s|"x.png"⟧"#,
            r#"     ⟦k|alt⟧=⟦s|"multi⟧"#,
            r#"⟦s|line"⟧⟦m|>⟧"#,
            "⟦m|<⟧⟦kw|script⟧⟦m|>⟧",
            r#"⟦kw|const⟧ x = ⟦s|"</div>"⟧; ⟦cm|// js comment⟧"#,
            "⟦m|</⟧⟦kw|script⟧⟦m|><⟧⟦kw|style⟧⟦m|>⟧body { ⟦k|color⟧: red; }⟦m|</⟧⟦kw|style⟧⟦m|>⟧",
        ],
    );
    expect(
        Lang::Xml,
        &[
            r#"⟦m|<?⟧⟦kw|xml⟧ ⟦k|version⟧=⟦s|"1.0"⟧⟦m|?>⟧"#,
            r#"⟦m|<⟧⟦kw|root⟧⟦m|>⟧⟦s|<![CDATA[ <raw> ]]>⟧⟦m|<⟧⟦kw|item⟧ ⟦k|key⟧=⟦s|"v"⟧⟦m|/></⟧⟦kw|root⟧⟦m|>⟧"#,
        ],
    );
}

#[test]
fn css_reads_selectors_properties_and_values() {
    expect(
        Lang::Css,
        &[
            "⟦kw|@media⟧ (max-width: ⟦n|600px⟧) {",
            "  ⟦t|.card⟧:hover { ⟦k|color⟧: ⟦n|#fff⟧; ⟦k|margin⟧: ⟦n|0⟧ auto ⟦kw|!important⟧; ⟦k|width⟧: ⟦f|calc⟧(⟦n|100%⟧ - ⟦n|2px⟧); }",
            "}",
            "a{⟦k|color⟧:red}b{⟦k|font-size⟧:⟦n|1.5em⟧}",
        ],
    );
}

#[test]
fn toml_reads_like_the_drawing() {
    expect(
        Lang::Toml,
        &[
            "⟦h|[theme]⟧",
            r#"⟦k|name⟧ = ⟦s|"gruvbox"⟧  ⟦cm|# comment⟧"#,
            "⟦h|[[keys.command]]⟧",
            "⟦k|point⟧ = { ⟦k|x⟧ = ⟦n|1⟧, ⟦k|y⟧ = ⟦n|-2.5⟧, ⟦k|ok⟧ = ⟦c|true⟧ }",
            r#"⟦k|"quoted key".bare⟧ = ⟦s|'literal'⟧"#,
            r#"⟦k|text⟧ = ⟦s|"""⟧"#,
            "⟦s|multi⟧",
            r#"⟦s|line"""⟧"#,
            "⟦k|matrix⟧ = [",
            "  [⟦n|1⟧, ⟦n|2⟧],",
            "]",
            "⟦h|[next]⟧",
            "⟦k|when⟧ = ⟦n|1979-05-27T07:32:00Z⟧",
        ],
    );
}

#[test]
fn yaml_reads_keys_block_scalars_and_flow_collections() {
    expect(
        Lang::Yaml,
        &[
            "⟦k|on⟧: [push, pull_request]",
            "⟦k|jobs⟧:",
            "  ⟦k|test⟧:",
            "    ⟦k|steps⟧:",
            "      ⟦m|-⟧ ⟦k|uses⟧: actions/checkout@v4   ⟦cm|# comment⟧",
            "      ⟦m|-⟧ ⟦k|run⟧: ⟦m||⟧",
            "          ⟦s|cargo test # inside the block⟧",
            r#"        ⟦k|name⟧: ⟦s|"quoted: value"⟧"#,
            "    ⟦k|count⟧: ⟦n|3⟧",
            "    ⟦k|enabled⟧: ⟦c|true⟧",
            "    ⟦k|anchor⟧: ⟦t|&a⟧ {⟦k|x⟧: ⟦n|1⟧, ⟦k|y⟧: [⟦n|2⟧, three]}",
            "    ⟦k|url⟧: http://x#y",
        ],
    );
}

#[test]
fn json_reads_keys_apart_from_values() {
    expect(
        Lang::Json,
        &[
            "{",
            r#"  ⟦k|"model"⟧: ⟦s|"opus"⟧,"#,
            r#"  ⟦k|"n"⟧: ⟦n|-1.5e3⟧, ⟦k|"ok"⟧: ⟦c|true⟧, ⟦k|"none"⟧: ⟦c|null⟧,"#,
            r#"  ⟦k|"list"⟧: [⟦s|"a"⟧, ⟦s|"b"⟧] ⟦cm|// comment⟧"#,
            "}",
        ],
    );
}

#[test]
fn markdown_reads_like_the_drawing() {
    expect(
        Lang::Markdown,
        &[
            "⟦m|---⟧",
            "⟦k|name⟧: skill",
            "⟦m|---⟧",
            "⟦h|# codeMap⟧",
            "",
            "⟦b|**Your agents' files, what they changed, and what they run with.**⟧",
            "",
            "⟦l|[![CI](https://github.com/x/ci.yml/badge.svg)](https://github.com/x/actions)⟧",
            "⟦l|[Quick start](#quick-start)⟧ · see ⟦l|https://example.com/a_b⟧. and ⟦l|<https://x.y>⟧",
            "⟦m|-⟧ item with ⟦code|`code`⟧ and ⟦b|**bold**⟧ and snake__case__word",
            "  ⟦m|1.⟧ numbered ⟦l|[ref][r]⟧",
            "⟦m|* [ ]⟧ task",
            "⟦m|>⟧ quote",
            "⟦m||⟧ a ⟦m||⟧ b ⟦m||⟧",
            "⟦m||---|:-:|⟧",
            "Setext",
            "⟦h|===⟧",
            "⟦m|---⟧",
            "⟦m|```rust⟧",
            r#"⟦kw|fn⟧ ⟦f|main⟧() { ⟦kw|let⟧ s = ⟦s|"x"⟧; }"#,
            "⟦m|```⟧",
            "⟦m|~~~⟧",
            "⟦code|plain fenced⟧",
            "⟦m|~~~⟧",
            "⟦cm|<!-- a comment⟧",
            "⟦cm|over lines -->⟧",
            r#"⟦l|[r]: https://example.com⟧ "title""#,
            r#"Text with ⟦code|`` a ` tick ``⟧ and \*escaped\* // not a comment ⟦l|http://a.b/c//d⟧"#,
        ],
    );
}

#[test]
fn dockerfile_and_makefile_read_instructions_rules_and_variables() {
    expect(
        Lang::Dockerfile,
        &[
            "⟦kw|FROM⟧ rust:⟦n|1.90⟧ ⟦t|AS⟧ build",
            r#"⟦kw|RUN⟧ cargo build --release && echo ⟦s|"done"⟧ ⟦cm|# comment⟧"#,
            "⟦kw|ENV⟧ ⟦t|PATH⟧=/usr/local/bin:$⟦t|PATH⟧",
        ],
    );
    expect(
        Lang::Makefile,
        &[
            "⟦f|.PHONY⟧: all test",
            "⟦k|CC⟧ := gcc",
            "⟦f|all⟧: build",
            "\t$(⟦t|CC⟧) -o out main.c ⟦cm|# compile⟧",
            "⟦kw|ifeq⟧ ($(⟦t|OS⟧),⟦t|Linux⟧)",
            "⟦kw|endif⟧",
        ],
    );
}

#[test]
fn an_unclosed_string_or_comment_runs_to_the_end_of_the_file() {
    let cases = [
        (Lang::Rust, "let s = \"never closed", Kind::String),
        (Lang::Rust, "let x = 1; /* never closed", Kind::Comment),
        (Lang::Rust, "let s = r#\"raw", Kind::String),
        (Lang::Rust, "/* a /* b */", Kind::Comment),
        (Lang::Python, "x = '''never", Kind::String),
        (Lang::Python, "x = 'never", Kind::String),
        (Lang::JavaScript, "let s = `never", Kind::String),
        (Lang::JavaScript, "let r = /never", Kind::Plain),
        (Lang::Go, "s := `never", Kind::String),
        (Lang::C, "/* never", Kind::Comment),
        (Lang::Cpp, "auto s = R\"x(never", Kind::String),
        (Lang::Kotlin, "/* a /* b */", Kind::Comment),
        (Lang::Ruby, "=begin", Kind::Comment),
        (Lang::Ruby, "x = <<~EOS", Kind::String),
        (Lang::Shell, "echo \"never", Kind::String),
        (Lang::Lua, "x = [[never", Kind::String),
        (Lang::Lua, "--[[ never", Kind::Comment),
        (Lang::Sql, "select 'never", Kind::String),
        (Lang::Html, "<p>text <!-- never", Kind::Comment),
        (Lang::Html, "<a href=\"never", Kind::String),
        (Lang::Xml, "<![CDATA[ never", Kind::String),
        (Lang::Css, "a { color: red; } /* never", Kind::Comment),
        (Lang::Toml, "a = \"\"\"never", Kind::String),
        (Lang::Yaml, "a: \"never", Kind::String),
        (Lang::Json, "{\"a\": \"never", Kind::String),
        (Lang::Markdown, "<!-- never", Kind::Comment),
        (Lang::Markdown, "```rust\nlet s = \"x", Kind::String),
        (Lang::Markdown, "`never closed", Kind::Plain),
    ];
    for (lang, text, kind) in cases {
        let lines: Vec<&str> = text.split('\n').collect();
        let spans = checked(lang, &lines);
        let last_line = lines.last().unwrap();
        let last = spans.last().unwrap().last();
        match kind {
            Kind::Plain => assert!(
                last.is_none_or(|span| span.kind != Kind::String && span.kind != Kind::Code),
                "{lang:?} {text:?} {last:?}"
            ),
            _ => {
                let last = last.unwrap_or_else(|| panic!("{lang:?} {text:?} has no colour"));
                assert_eq!(
                    (last.kind, last.end),
                    (kind, last_line.len()),
                    "{lang:?} {text:?}"
                );
            }
        }
    }
}

#[test]
fn a_string_closed_by_its_line_end_does_not_reach_the_next_line() {
    expect(Lang::Python, &["x = ⟦s|'never⟧", "y = ⟦n|1⟧"]);
    expect(Lang::C, &[r#"⟦s|"never⟧"#, "⟦kw|int⟧ x;"]);
    expect(Lang::Markdown, &["a `never closed", "⟦h|# heading⟧"]);
}

#[test]
fn a_rust_quote_is_a_lifetime_or_a_character() {
    expect(
        Lang::Rust,
        &[
            "⟦kw|impl⟧<⟦kw|'a⟧> ⟦t|Parser⟧<⟦kw|'a⟧> { ⟦kw|fn⟧ ⟦f|next⟧(&⟦kw|mut⟧ ⟦kw|self⟧) -> ⟦t|Option⟧<&⟦kw|'a⟧ str> { ⟦t|None⟧ } }",
            r#"⟦kw|let⟧ quotes = [⟦s|'\''⟧, ⟦s|'"'⟧, ⟦s|'\u{1F600}'⟧, ⟦s|b'x'⟧, ⟦s|'字'⟧];"#,
            "⟦kw|'outer⟧: ⟦kw|loop⟧ { ⟦kw|break⟧ ⟦kw|'outer⟧; }",
            r#"⟦kw|let⟧ s = ⟦s|"it's"⟧;"#,
            "'",
            "⟦kw|let⟧ a = '",
            "⟦kw|fn⟧ ⟦f|after⟧() {}",
        ],
    );
}

#[test]
fn a_hash_inside_a_string_is_not_a_comment() {
    expect(
        Lang::Python,
        &[
            r##"x = ⟦s|"# no"⟧ + ⟦s|'# no'⟧ ⟦cm|# yes⟧"##,
            r#"⟦s|f"{a} # no"⟧ ⟦cm|# yes⟧"#,
        ],
    );
    expect(
        Lang::Shell,
        &[
            r##"echo ⟦s|"# no"⟧ ⟦s|'# no'⟧ a#b ${#list} ⟦cm|# yes⟧"##,
            "⟦cm|# whole line⟧",
        ],
    );
}

#[test]
fn slashes_inside_a_string_or_a_link_are_not_a_comment() {
    expect(
        Lang::Rust,
        &[r#"⟦kw|let⟧ url = ⟦s|"https://example.com"⟧; ⟦cm|// yes⟧"#],
    );
    expect(
        Lang::JavaScript,
        &["⟦f|fetch⟧(⟦s|'http://a//b'⟧) ⟦cm|// yes⟧"],
    );
    expect(
        Lang::Markdown,
        &[
            "See ⟦l|https://example.com/a//b⟧ and // this is text",
            "⟦l|[docs](https://example.com//x)⟧",
        ],
    );
}

#[test]
fn rust_block_comments_nest_and_c_comments_do_not() {
    expect(
        Lang::Rust,
        &[
            "⟦cm|/* one /* two */ still one */⟧ ⟦kw|let⟧ x = ⟦n|1⟧;",
            "⟦cm|/* open /* nested⟧",
            "",
            "⟦cm|*/ still open⟧",
            "⟦cm|*/⟧ ⟦kw|fn⟧ ⟦f|done⟧() {}",
        ],
    );
    expect(Lang::C, &["⟦cm|/* a /* b */⟧ c */"]);
}

#[test]
fn wide_and_combining_text_keeps_spans_on_character_boundaries() {
    expect(Lang::Rust, &[r#"⟦kw|let⟧ 名前 = ⟦s|"値"⟧; ⟦cm|// 注釈⟧"#]);
    expect(
        Lang::Markdown,
        &[
            "⟦h|# 見出し⟧",
            "漢字かな交じり文",
            "⟦b|**太字**⟧ と ⟦code|`コード`⟧",
        ],
    );
    let odd = [
        "漢字かな交じり",
        "\u{301}\u{302}\u{303}",
        "e\u{301}\"\u{301}'\u{301}`\u{301}",
        "#\u{301} //\u{301} --\u{301} <\u{301}> [\u{301}](\u{301})",
        "\u{1F600}\u{200D}\u{1F4BB} = \u{1F600}",
    ];
    for lang in Lang::ALL {
        let spans = checked(lang, &odd);
        assert!(
            spans[1].is_empty() || spans[1].iter().all(|s| s.kind != Kind::Keyword),
            "{lang:?}"
        );
    }
}

#[test]
fn an_empty_file_and_empty_lines_have_no_colours() {
    for lang in Lang::ALL {
        assert!(highlight(lang, Vec::<&str>::new()).is_empty(), "{lang:?}");
        assert_eq!(highlight(lang, [""]), vec![Vec::<Span>::new()], "{lang:?}");
        checked(lang, &["", "", ""]);
    }
    let repo = repo_with(&[("empty.rs", "")]);
    let preview = files::preview(repo.path(), "empty.rs");
    assert_eq!(preview.body, Body::Empty);
    assert!(preview.colours.is_empty());
    assert!(preview.colours_of_line(0).is_empty());
}

#[test]
fn crlf_line_ends_colour_like_lf_line_ends() {
    expect(
        Lang::Rust,
        &[
            "⟦kw|let⟧ x = ⟦n|1⟧; ⟦cm|// c\r⟧",
            "⟦cm|/* a\r⟧",
            "⟦cm|b */⟧\r",
        ],
    );
    let lf = "fn a() {}\n/* c\nd */\nlet s = \"x\";\n";
    let crlf = lf.replace('\n', "\r\n");
    let repo = repo_with(&[
        ("lf.rs", lf),
        ("crlf.rs", &crlf),
        ("cr.rs", "let s = 1;\r\r\n"),
    ]);
    let lf = files::preview(repo.path(), "lf.rs");
    let crlf = files::preview(repo.path(), "crlf.rs");
    assert!(!lf.colours.is_empty());
    assert_eq!(lf.colours, crlf.colours);
    let cr = files::preview(repo.path(), "cr.rs");
    let Body::Text(lines) = &cr.body else {
        panic!("{:?}", cr.body);
    };
    assert_eq!(lines, &["let s = 1;\r"]);
    assert!(spans_fit(&sanitize_line(&lines[0]), cr.colours_of_line(0)));
}

#[test]
fn the_preview_colours_the_text_as_it_is_drawn() {
    let text = "\tlet s = \"\u{1b}[31m\";\u{7}\n# not rust\n";
    let repo = repo_with(&[("odd.rs", text), ("notes.txt", "fn main() {}\n")]);
    let preview = files::preview(repo.path(), "odd.rs");
    let Body::Text(lines) = &preview.body else {
        panic!("{:?}", preview.body);
    };
    let shown = sanitize_line(&lines[0]);
    assert_eq!(shown, "    let s = \"·[31m\";·");
    let spans = preview.colours_of_line(0);
    assert!(spans_fit(&shown, spans));
    let strings: Vec<&str> = spans
        .iter()
        .filter(|s| s.kind == Kind::String)
        .map(|s| &shown[s.range()])
        .collect();
    assert_eq!(strings, ["\"·[31m\""]);
    for (i, line) in lines.iter().enumerate() {
        assert!(spans_fit(&sanitize_line(line), preview.colours_of_line(i)));
    }
    let plain = files::preview(repo.path(), "notes.txt");
    assert!(
        plain.colours.is_empty(),
        "a file of no known language stays plain"
    );
}

#[test]
fn files_are_known_by_extension_name_and_shebang() {
    let cases = [
        ("Dockerfile", Some(Lang::Dockerfile)),
        ("Makefile", Some(Lang::Makefile)),
        ("home/.zshrc", Some(Lang::Shell)),
        ("Cargo.lock", Some(Lang::Toml)),
        ("web/App.tsx", Some(Lang::Tsx)),
        ("web/App.jsx", Some(Lang::JavaScript)),
        ("docs/usage.md", Some(Lang::Markdown)),
        ("data.bin", None),
    ];
    for (path, lang) in cases {
        assert_eq!(Lang::detect(path, ""), lang, "{path}");
    }
    assert_eq!(
        Lang::detect("bin/tool", "#!/usr/bin/env python3"),
        Some(Lang::Python)
    );
    let repo = repo_with(&[("bin/tool", "#!/bin/sh\necho \"hi\"\n")]);
    let preview = files::preview(repo.path(), "bin/tool");
    assert_eq!(preview.colours_of_line(1).len(), 1);
}

#[test]
fn a_highlighter_fed_line_by_line_matches_a_whole_run() {
    let lines = ["/* a", "b */ let x = \"y", "z\";", "fn f() {}"];
    let whole = highlight(Lang::Rust, lines);
    let mut one = Highlighter::new(Lang::Rust);
    assert_eq!(one.lang(), Lang::Rust);
    let fed: Vec<Vec<Span>> = lines.iter().map(|line| one.line(line)).collect();
    assert_eq!(whole, fed);
    let fresh = highlight(Lang::Rust, &lines[3..]);
    assert_eq!(fresh[0], whole[3], "a run can start from a fresh state");
}

struct Noise(u64);

impl Noise {
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0
    }

    fn pick<'a>(&mut self, from: &[&'a str]) -> &'a str {
        from[(self.next() % from.len() as u64) as usize]
    }
}

const PIECES: &[&str] = &[
    "\"",
    "'",
    "`",
    "\\",
    "/*",
    "*/",
    "//",
    "#",
    "--",
    "--[[",
    "]]",
    "[[",
    "<!--",
    "-->",
    "<",
    ">",
    "</",
    "/>",
    "{",
    "}",
    "(",
    ")",
    "[",
    "]",
    "r#\"",
    "\"#",
    "\"\"\"",
    "'''",
    "<<EOF",
    "<<-'X'",
    "EOF",
    "X",
    "```",
    "~~~",
    "---",
    "***",
    "**",
    "__",
    "_",
    "*",
    "|",
    ":",
    ": ",
    "=",
    " = ",
    "- ",
    "1. ",
    "> ",
    "@",
    "!",
    "$",
    "${",
    "&amp;",
    "&",
    "%",
    "0x",
    "1e",
    "42",
    "3.14",
    "fn",
    "let",
    "class",
    "def",
    "if",
    "return",
    "SELECT",
    "<script>",
    "</script>",
    "<style>",
    "</style>",
    "<![CDATA[",
    "]]>",
    "=begin",
    "=end",
    "\t",
    "\r",
    " ",
    "  ",
    "漢",
    "e\u{301}",
    "\u{301}",
    "\u{1F600}",
    "a",
    "Name",
    "x_y",
    "http://",
    "https://a/b",
    "[x](y)",
    "![",
    "](",
    "'a",
    "b'",
    "R\"(",
    ")\"",
    "|",
    "?",
    ".",
    ",",
    ";",
    "\u{0}",
];

#[test]
fn spans_fit_their_line_for_every_language_and_any_text() {
    let mut noise = Noise(0x9E37_79B9_7F4A_7C15);
    for lang in Lang::ALL {
        let lines: Vec<String> = (0..400)
            .map(|_| {
                let pieces = noise.next() % 24;
                (0..pieces).map(|_| noise.pick(PIECES)).collect()
            })
            .collect();
        let lines: Vec<&str> = lines.iter().map(String::as_str).collect();
        let first = checked(lang, &lines);
        assert_eq!(
            first,
            highlight(lang, &lines),
            "{lang:?} is not deterministic"
        );
        let shown: Vec<String> = lines.iter().map(|line| sanitize_line(line)).collect();
        let shown: Vec<&str> = shown.iter().map(String::as_str).collect();
        checked(lang, &shown);
    }
}

fn line_of(fill: &str, chars: usize) -> String {
    fill.chars().cycle().take(chars).collect()
}

fn generous(release: Duration) -> Duration {
    match cfg!(debug_assertions) {
        true => release * 25,
        false => release,
    }
}

#[test]
fn a_line_of_a_hundred_thousand_characters_is_coloured_quickly() {
    let fills = ["\"", "'a", "**", "`` ", "[a](", "<a ", "/*", "漢"];
    let started = Instant::now();
    for fill in fills {
        let line = line_of(fill, 100_000);
        for lang in Lang::ALL {
            checked(lang, &[line.as_str(), "after"]);
        }
    }
    let took = started.elapsed();
    assert!(took < generous(Duration::from_secs(1)), "took {took:?}");
}

fn sample_of(lang: Lang) -> &'static str {
    match lang {
        Lang::Markdown => "# Title\n\nSome **bold** and `code` with a [link](https://x.y).\n- item\n```rust\nfn main() {}\n```\n",
        Lang::Html | Lang::Xml => "<div class=\"a\">Text &amp; <b>more</b><!-- c --></div>\n<script>let x = 1;</script>\n",
        Lang::Css => ".a { color: #fff; margin: 0 auto; }\n@media (x) { b { width: calc(1px + 2%); } }\n",
        Lang::Toml => "[table]\nkey = \"value\" # c\nn = 1\nlist = [1, 2, { a = true }]\n",
        Lang::Yaml => "key: value\nlist:\n  - a: 1\n    b: \"two\" # c\nblock: |\n  text\n",
        Lang::Json => "{\"key\": \"value\", \"n\": 1.5, \"ok\": true, \"list\": [null, 2]}\n",
        Lang::Tsx | Lang::JavaScript => "const a = <div className=\"x\">{b / 2} text</div>;\nlet re = /x+/g; // c\n",
        _ => "fn main() { let s = \"x\"; } // comment\nclass A(B): return 1 /* c */ 'q' # h\n",
    }
}

#[test]
fn a_file_the_size_of_the_preview_cap_is_coloured_quickly() {
    for lang in Lang::ALL {
        let sample = sample_of(lang);
        let text = sample.repeat(PREVIEW_BYTES as usize / sample.len() + 1);
        let minified = text.replace('\n', " ");
        for (shape, text) in [("lines", &text), ("one line", &minified)] {
            let lines: Vec<&str> = text.lines().collect();
            let started = Instant::now();
            checked(lang, &lines);
            let took = started.elapsed();
            assert!(
                took < generous(Duration::from_millis(100)),
                "{lang:?} as {shape} took {took:?}"
            );
        }
    }
}

#[test]
fn a_carriage_return_inside_a_line_is_marked_and_the_colours_around_it_kept() {
    use codemap::syntax::with_returns_marked;
    let line = codemap::util::file_text_line("let s = \"a\rb\";");
    assert_eq!(line, "let s = \"a␍b\";");
    let spans = highlight(Lang::Rust, [line.as_str()]).remove(0);
    let marked = with_returns_marked(&line, spans);
    let kinds: Vec<(&str, Kind)> = marked
        .iter()
        .map(|span| (&line[span.start..span.end], span.kind))
        .collect();
    assert!(kinds.contains(&("␍", Kind::Marker)), "{kinds:?}");
    assert!(kinds.contains(&("\"a", Kind::String)), "{kinds:?}");
    assert!(kinds.contains(&("b\"", Kind::String)), "{kinds:?}");
    assert!(marked.windows(2).all(|pair| pair[0].end <= pair[1].start));
    let marker = |start: usize| Span {
        start,
        end: start + "␍".len(),
        kind: Kind::Marker,
    };
    assert_eq!(
        with_returns_marked("x␍y␍", Vec::new()),
        [marker(1), marker(5)]
    );
    let none = vec![Span {
        start: 0,
        end: 3,
        kind: Kind::Keyword,
    }];
    assert_eq!(with_returns_marked("let x", none.clone()), none);
}

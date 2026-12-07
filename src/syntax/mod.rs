mod code;
mod css;
mod json;
mod lang;
mod markdown;
mod markup;
mod scan;
mod toml;
mod yaml;

pub use lang::Lang;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Kind {
    Plain,
    Keyword,
    String,
    Number,
    Constant,
    Comment,
    Call,
    Type,
    Heading,
    Key,
    Link,
    Bold,
    Code,
    Marker,
}

impl Kind {
    pub const ALL: [Kind; 14] = [
        Kind::Plain,
        Kind::Keyword,
        Kind::String,
        Kind::Number,
        Kind::Constant,
        Kind::Comment,
        Kind::Call,
        Kind::Type,
        Kind::Heading,
        Kind::Key,
        Kind::Link,
        Kind::Bold,
        Kind::Code,
        Kind::Marker,
    ];
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Span {
    pub start: usize,
    pub end: usize,
    pub kind: Kind,
}

impl Span {
    pub fn range(&self) -> std::ops::Range<usize> {
        self.start..self.end
    }
}

pub struct Highlighter {
    lang: Lang,
    lexer: Lexer,
}

enum Lexer {
    Code(code::Code),
    Markdown(markdown::Markdown),
    Markup(markup::Markup),
    Css(css::Css),
    Toml(toml::Toml),
    Yaml(yaml::Yaml),
    Json(json::Json),
}

impl Highlighter {
    pub fn new(lang: Lang) -> Highlighter {
        let lexer = match lang {
            Lang::Markdown => Lexer::Markdown(markdown::Markdown::new()),
            Lang::Html => Lexer::Markup(markup::Markup::html()),
            Lang::Xml => Lexer::Markup(markup::Markup::xml()),
            Lang::Css => Lexer::Css(css::Css::default()),
            Lang::Toml => Lexer::Toml(toml::Toml::default()),
            Lang::Yaml => Lexer::Yaml(yaml::Yaml::default()),
            Lang::Json => Lexer::Json(json::Json::default()),
            code => Lexer::Code(code::Code::new(code)),
        };
        Highlighter { lang, lexer }
    }

    pub fn lang(&self) -> Lang {
        self.lang
    }

    pub fn line(&mut self, text: &str) -> Vec<Span> {
        let mut out = Out::new(text);
        self.feed(text, &mut out);
        out.spans
    }

    fn feed(&mut self, text: &str, out: &mut Out) {
        match &mut self.lexer {
            Lexer::Code(lexer) => lexer.line(text, out),
            Lexer::Markdown(lexer) => lexer.line(text, out),
            Lexer::Markup(lexer) => lexer.line(text, out),
            Lexer::Css(lexer) => lexer.line(text, out),
            Lexer::Toml(lexer) => lexer.line(text, out),
            Lexer::Yaml(lexer) => lexer.line(text, out),
            Lexer::Json(lexer) => lexer.line(text, out),
        }
    }

    fn feed_part(&mut self, text: &str, from: usize, to: usize, out: &mut Out) {
        let Some(part) = text.get(from..to) else {
            return;
        };
        let base = out.base;
        out.base = base.saturating_add(from);
        self.feed(part, out);
        out.base = base;
    }
}

pub fn with_returns_marked(text: &str, spans: Vec<Span>) -> Vec<Span> {
    let mark = crate::util::CARRIAGE_RETURN;
    let mut marks = text
        .match_indices(mark)
        .map(|(at, _)| Span {
            start: at,
            end: at + mark.len(),
            kind: Kind::Marker,
        })
        .peekable();
    if marks.peek().is_none() {
        return spans;
    }
    let mut out = Vec::with_capacity(spans.len());
    for span in spans {
        let mut start = span.start;
        while let Some(m) = marks.next_if(|m| m.start < span.end) {
            if start < m.start {
                out.push(Span {
                    start,
                    end: m.start,
                    kind: span.kind,
                });
            }
            out.push(m);
            start = start.max(m.end);
        }
        if start < span.end {
            out.push(Span { start, ..span });
        }
    }
    out.extend(marks);
    out
}

pub fn highlight<S: AsRef<str>>(lang: Lang, lines: impl IntoIterator<Item = S>) -> Vec<Vec<Span>> {
    let mut highlighter = Highlighter::new(lang);
    lines
        .into_iter()
        .map(|line| highlighter.line(line.as_ref()))
        .collect()
}

pub fn spans_fit(line: &str, spans: &[Span]) -> bool {
    let mut floor = 0;
    spans.iter().all(|span| {
        let fits = span.kind != Kind::Plain
            && floor <= span.start
            && span.start < span.end
            && span.end <= line.len()
            && line.is_char_boundary(span.start)
            && line.is_char_boundary(span.end);
        floor = span.end;
        fits
    })
}

struct Out<'a> {
    line: &'a str,
    base: usize,
    spans: Vec<Span>,
}

impl<'a> Out<'a> {
    fn new(line: &'a str) -> Out<'a> {
        Out {
            line,
            base: 0,
            spans: Vec::new(),
        }
    }

    fn push(&mut self, start: usize, end: usize, kind: Kind) {
        let floor = self.spans.last().map_or(0, |span| span.end);
        let start = start.saturating_add(self.base).max(floor);
        let end = end.saturating_add(self.base).min(self.line.len());
        if kind == Kind::Plain
            || start >= end
            || !self.line.is_char_boundary(start)
            || !self.line.is_char_boundary(end)
        {
            return;
        }
        match self.spans.last_mut() {
            Some(last) if last.end == start && last.kind == kind => last.end = end,
            _ => self.spans.push(Span { start, end, kind }),
        }
    }
}

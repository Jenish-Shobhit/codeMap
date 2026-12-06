use super::scan::{at, byte, find, find_ignoring_case, is_blank};
use super::{Highlighter, Kind, Lang, Out};

enum State {
    Text,
    Comment,
    Data,
    Tag { quote: Option<u8>, raw: Option<Raw> },
    Raw(Raw),
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Raw {
    Script,
    Style,
}

impl Raw {
    fn end_tag(self) -> &'static [u8] {
        match self {
            Raw::Script => b"</script",
            Raw::Style => b"</style",
        }
    }

    fn lang(self) -> Lang {
        match self {
            Raw::Script => Lang::JavaScript,
            Raw::Style => Lang::Css,
        }
    }
}

pub(super) struct Markup {
    html: bool,
    state: State,
    inner: Option<Box<Highlighter>>,
}

impl Markup {
    pub fn html() -> Markup {
        Markup {
            html: true,
            state: State::Text,
            inner: None,
        }
    }

    pub fn xml() -> Markup {
        Markup {
            html: false,
            state: State::Text,
            inner: None,
        }
    }

    pub fn line(&mut self, t: &str, out: &mut Out) {
        let b = t.as_bytes();
        let mut i = 0;
        while i < b.len() {
            i = match std::mem::replace(&mut self.state, State::Text) {
                State::Text => self.text(b, i, out),
                State::Comment => self.until(b, i, i, b"-->", Kind::Comment, State::Comment, out),
                State::Data => self.until(b, i, i, b"]]>", Kind::String, State::Data, out),
                State::Tag { quote, raw } => self.tag(b, i, quote, raw, out),
                State::Raw(raw) => self.raw(t, i, raw, out),
            };
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn until(
        &mut self,
        b: &[u8],
        start: usize,
        from: usize,
        close: &[u8],
        kind: Kind,
        open: State,
        out: &mut Out,
    ) -> usize {
        match find(b, from, close) {
            Some(k) => {
                out.push(start, k + close.len(), kind);
                k + close.len()
            }
            None => {
                out.push(start, b.len(), kind);
                self.state = open;
                b.len()
            }
        }
    }

    fn text(&mut self, b: &[u8], i: usize, out: &mut Out) -> usize {
        match b[i] {
            b'<' if at(b, i, b"<!--") => {
                self.until(b, i, i + 4, b"-->", Kind::Comment, State::Comment, out)
            }
            b'<' if at(b, i, b"<![CDATA[") => {
                self.until(b, i, i + 9, b"]]>", Kind::String, State::Data, out)
            }
            b'<' => self.open_tag(b, i, out),
            b'&' => entity(b, i, out),
            _ => i + 1,
        }
    }

    fn open_tag(&mut self, b: &[u8], i: usize, out: &mut Out) -> usize {
        let opener = match (byte(b, i + 1), byte(b, i + 2)) {
            (b'/' | b'!' | b'?', c) if c.is_ascii_alphabetic() => 2,
            (c, _) if c.is_ascii_alphabetic() => 1,
            _ => return i + 1,
        };
        let name_start = i + opener;
        let mut name_end = name_start;
        while name_end < b.len()
            && (b[name_end].is_ascii_alphanumeric()
                || matches!(b[name_end], b'-' | b'_' | b':' | b'.'))
        {
            name_end += 1;
        }
        out.push(i, name_start, Kind::Marker);
        out.push(name_start, name_end, Kind::Keyword);
        let closing = byte(b, i + 1) == b'/';
        let raw = if self.html && !closing {
            let name = &b[name_start..name_end];
            if name.eq_ignore_ascii_case(b"script") {
                Some(Raw::Script)
            } else if name.eq_ignore_ascii_case(b"style") {
                Some(Raw::Style)
            } else {
                None
            }
        } else {
            None
        };
        self.state = State::Tag { quote: None, raw };
        name_end
    }

    fn tag(
        &mut self,
        b: &[u8],
        from: usize,
        quote: Option<u8>,
        raw: Option<Raw>,
        out: &mut Out,
    ) -> usize {
        let mut i = from;
        if let Some(q) = quote {
            match find(b, i, &[q]) {
                Some(k) => {
                    out.push(i, k + 1, Kind::String);
                    i = k + 1;
                }
                None => {
                    out.push(i, b.len(), Kind::String);
                    self.state = State::Tag { quote, raw };
                    return b.len();
                }
            }
        }
        while i < b.len() {
            let c = b[i];
            if is_blank(c) {
                i += 1;
                continue;
            }
            if c == b'>' || at(b, i, b"/>") || at(b, i, b"?>") {
                let end = if c == b'>' { i + 1 } else { i + 2 };
                out.push(i, end, Kind::Marker);
                let self_closing = c != b'>';
                self.state = match raw {
                    Some(raw) if !self_closing => {
                        self.inner = Some(Box::new(Highlighter::new(raw.lang())));
                        State::Raw(raw)
                    }
                    _ => State::Text,
                };
                return end;
            }
            if c == b'"' || c == b'\'' {
                match find(b, i + 1, &[c]) {
                    Some(k) => {
                        out.push(i, k + 1, Kind::String);
                        i = k + 1;
                    }
                    None => {
                        out.push(i, b.len(), Kind::String);
                        self.state = State::Tag {
                            quote: Some(c),
                            raw,
                        };
                        return b.len();
                    }
                }
                continue;
            }
            if c == b'=' {
                i += 1;
                continue;
            }
            if c == b'<' {
                self.state = State::Text;
                return i;
            }
            let mut end = i;
            while end < b.len()
                && !is_blank(b[end])
                && !matches!(b[end], b'=' | b'>' | b'"' | b'\'' | b'<')
                && !at(b, end, b"/>")
            {
                end += 1;
            }
            let end = end.max(i + 1);
            let kind = if i > 0 && b[i - 1] == b'=' {
                Kind::String
            } else {
                Kind::Key
            };
            out.push(i, end, kind);
            i = end;
        }
        self.state = State::Tag { quote: None, raw };
        b.len()
    }

    fn raw(&mut self, t: &str, from: usize, raw: Raw, out: &mut Out) -> usize {
        let b = t.as_bytes();
        let end = find_ignoring_case(b, from, raw.end_tag())
            .filter(|&k| !is_name_byte(byte(b, k + raw.end_tag().len())));
        let stop = end.unwrap_or(b.len());
        if let Some(inner) = self.inner.as_mut() {
            inner.feed_part(t, from, stop, out);
        }
        match end {
            Some(k) => {
                self.inner = None;
                self.open_tag(b, k, out)
            }
            None => {
                self.state = State::Raw(raw);
                b.len()
            }
        }
    }
}

fn is_name_byte(c: u8) -> bool {
    c.is_ascii_alphanumeric() || c == b'-' || c == b'_'
}

fn entity(b: &[u8], i: usize, out: &mut Out) -> usize {
    let mut end = i + 1;
    if byte(b, end) == b'#' {
        end += 1;
    }
    let name_start = end;
    while end < b.len() && end - name_start < 32 && b[end].is_ascii_alphanumeric() {
        end += 1;
    }
    if end > name_start && byte(b, end) == b';' {
        out.push(i, end + 1, Kind::Constant);
        return end + 1;
    }
    i + 1
}

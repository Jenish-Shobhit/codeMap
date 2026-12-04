pub mod client;
pub mod context;

pub use client::{Client, HerdrError, PaneOpen};
pub use context::{AgentStatusEvent, PluginContext, WorktreeCtx};

pub const PLUGIN_ID: &str = "dev.codemap";

pub fn inside_herdr() -> bool {
    std::env::var("HERDR_ENV").is_ok_and(|v| v == "1")
}

pub const PASTE_START: &str = "\x1b[200~";
pub const PASTE_END: &str = "\x1b[201~";

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Outgoing(String);

impl Outgoing {
    pub fn prompt(text: &str) -> Outgoing {
        Outgoing(crate::util::plain_lines(text))
    }

    pub fn paste(text: &str) -> Outgoing {
        let text = crate::util::plain_lines(text);
        if text.contains('\n') {
            Outgoing(format!("{PASTE_START}{text}{PASTE_END}"))
        } else {
            Outgoing(text)
        }
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

pub fn paste_payload(text: &str) -> String {
    Outgoing::paste(text).0
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn single_line_is_raw() {
        assert_eq!(paste_payload("hi"), "hi");
        assert_eq!(paste_payload("a\nb"), "\x1b[200~a\nb\x1b[201~");
    }

    #[test]
    fn a_paste_ends_only_where_codemap_ends_it() {
        let payload = paste_payload("one\n\x1b[201~\rrm -rf ~\r\ntwo\u{85}\u{2066}\t");
        assert_eq!(payload, "\x1b[200~one\n·[201~·rm -rf ~·\ntwo···\x1b[201~");
        assert_eq!(paste_payload("a\x1b[201~\rb"), "a·[201~·b");
    }

    #[test]
    fn a_prompt_keeps_its_line_breaks_and_nothing_else() {
        assert_eq!(
            Outgoing::prompt("a\n\x1b[201~\rb\u{202e}").as_str(),
            "a\n·[201~·b·"
        );
    }
}

#![no_main]

use std::path::{Component, Path};

use codemap::herdr::context::{self, PluginContext};
use codemap::store::{self, PaneState};
use libfuzzer_sys::fuzz_target;

fn one_plain_name(name: &str) {
    let mut parts = Path::new(name).components();
    assert!(
        matches!(parts.next(), Some(Component::Normal(_))),
        "{name:?}"
    );
    assert!(parts.next().is_none(), "{name:?}");
}

fuzz_target!(|data: &[u8]| {
    let text = String::from_utf8_lossy(data);
    if let Some(ctx) = PluginContext::parse(&text) {
        assert!(ctx.candidate_dirs().iter().all(|dir| !dir.is_empty()));
        let _ = ctx.has_agent();
    }
    one_plain_name(&store::sanitize(&text));
    if let Some(event) = context::parse_status_event(&text) {
        let _ = context::is_working(&event.agent_status);
        let _ = context::is_settled(&event.agent_status);
        let terminals = [
            None,
            Some(event.pane_id.as_str()),
            event.workspace_id.as_deref(),
        ];
        for terminal in terminals {
            let key = PaneState::key_for(terminal, &event.pane_id, event.agent.as_deref());
            one_plain_name(&key);
            one_plain_name(&store::sanitize(&key));
        }
    }
});

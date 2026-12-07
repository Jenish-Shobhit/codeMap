#![no_main]

use codemap::git::worktree::{Changes, Checkout};
use codemap::git::{self, Worktree};
use codemap::worktrees;
use libfuzzer_sys::fuzz_target;
use serde_json::Value;

fn checkout(found: Worktree) -> Checkout {
    Checkout {
        path: found.path,
        head: found.head,
        branch: found.branch,
        upstream: None,
        locked: found.locked,
        prunable: found.prunable,
        changes: Changes::Missing,
        last: None,
    }
}

fn listed_agents(json: &str) -> Vec<Value> {
    match serde_json::from_str(json) {
        Ok(Value::Array(list)) => list,
        _ => Vec::new(),
    }
}

fn named<'a>(fields: impl Iterator<Item = &'a str>) -> usize {
    fields.filter(|field| field.starts_with("worktree ")).count()
}

fn checkouts_of(porcelain: &str) -> Vec<Checkout> {
    let by_lines = git::parse_worktrees(porcelain);
    assert_eq!(by_lines.len(), named(porcelain.lines()));
    let by_nul = git::parse_worktrees_z(porcelain);
    assert_eq!(by_nul.len(), named(porcelain.split('\0')));
    for listed in &by_nul {
        for said in [&listed.locked, &listed.prunable].into_iter().flatten() {
            assert_eq!(said.trim(), said);
        }
    }
    by_lines.into_iter().chain(by_nul).map(checkout).collect()
}

fuzz_target!(|data: &[u8]| {
    let text = String::from_utf8_lossy(data);
    let (porcelain, agents) = text.split_once('\u{1}').unwrap_or((&text, "[]"));
    let checkouts = checkouts_of(porcelain);
    for each in &checkouts {
        let _ = each.head_label();
        let shown = worktrees::shown_path(&each.path, Some(std::path::Path::new("/home/fuzz")));
        assert!(!shown.chars().any(char::is_control), "{shown:?}");
    }
    let agents = listed_agents(agents);
    let count = checkouts.len();
    let entries = worktrees::with_agents(checkouts, &agents);
    assert_eq!(entries.len(), count);
    let placed: usize = entries.iter().map(|entry| entry.agents.len()).sum();
    assert!(placed <= agents.len());
    for entry in &entries {
        if let Some(agent) = entry.adopted() {
            let _ = agent.context(&entry.checkout.path);
        }
    }
});

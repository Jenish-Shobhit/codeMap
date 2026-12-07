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

fuzz_target!(|data: &[u8]| {
    let text = String::from_utf8_lossy(data);
    let (porcelain, agents) = text.split_once('\0').unwrap_or((&text, "[]"));
    let found = git::parse_worktrees(porcelain);
    let named = porcelain
        .lines()
        .filter(|line| line.starts_with("worktree "))
        .count();
    assert_eq!(found.len(), named);
    let checkouts: Vec<Checkout> = found.into_iter().map(checkout).collect();
    for each in &checkouts {
        let _ = each.head_label();
        let _ = worktrees::shown_path(&each.path, Some(std::path::Path::new("/home/fuzz")));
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

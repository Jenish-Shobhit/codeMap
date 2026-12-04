# codeMap

A herdr plugin and standalone TUI in Rust. It opens three popups over the
focused agent's worktree: Files, Customisations, and Git (Status, Review,
History, Branches, Worktrees). CONTRIBUTING.md has the full setup and test
guide, `docs/` the user documentation, and SECURITY.md the promises the code
must keep.

## No comments in code

Do not write comments in code. In Rust that means no `//`, `/* */`, `///` or
`//!`; in Python, no `#` comments (a shebang is fine) and no docstrings; in
shell scripts (`install.sh`, `.github/scripts/`), nothing but the shebang. Say
it in the code instead: clear names, types, small functions and tests.

`tests/no_comments.rs` enforces this for Rust: `cargo test` and the CI gate
fail on any comment in `src/`, `tests/`, `examples/` or `fuzz/`.
`tests/install.rs` does the same for `install.sh`. Folders named `fixtures`,
`target`, `corpus` and `artifacts` are not our code and are exempt. YAML and
TOML files (the workflows, `herdr-plugin.toml`, `deny.toml`) keep their
comments.

Explanation that matters goes in the commit message, the pull request
description, CONTRIBUTING.md, README.md or `docs/`, or a project skill in
`.claude/skills/`, never in the code.

## How changes land

- `main` takes changes only through pull requests. Never push to `main`.
- Open an issue first; the pull request says `Closes #N`.
- Title the pull request as a Conventional Commit (`fix(files): ...`); it
  becomes the squash commit on `main`.
- A pull request merges when `CI gate` and `PR title` are green and the branch
  is up to date with `main`.
- A security weakness is the exception to "issue first": fix it before it is
  described in public, and write no issue or pull request text that explains
  it until the fix is merged. SECURITY.md says how reports arrive.
- Releases follow CONTRIBUTING.md "Releases": rehearse the release workflow on
  `main`, then tag the commit the rehearsal built. Release tags cannot be
  moved or deleted.

Before pushing:

```sh
cargo fmt --all --check
cargo clippy --all-targets --locked -- -D warnings
cargo test --locked
```

- UI changes: `UPDATE_SNAPSHOTS=1 cargo test --test views`, review the diff,
  and `cargo run --example screenshots`.
- A parser of outside text (git, `gh` or herdr output, config files): add or
  extend a fuzz target in `fuzz/`; see CONTRIBUTING.md "Fuzzing".
- `install.sh` or `.github/scripts/`: `shellcheck` them and run
  `cargo test --test install`.
- A change to what codeMap reads, writes, sends to an agent or shows: keep
  SECURITY.md and `docs/` true.

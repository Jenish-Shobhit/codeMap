<div align="center">

# codeMap

**Your agents' files, what they changed, and what they run with.**

[![CI](https://github.com/Jenish-Shobhit/codeMap/actions/workflows/ci.yml/badge.svg)](https://github.com/Jenish-Shobhit/codeMap/actions/workflows/ci.yml)
[![OpenSSF Scorecard](https://api.scorecard.dev/projects/github.com/Jenish-Shobhit/codeMap/badge)](https://scorecard.dev/viewer/?uri=github.com/Jenish-Shobhit/codeMap)
[![Latest release](https://img.shields.io/github/v/release/Jenish-Shobhit/codeMap?sort=semver&color=bd93f9)](https://github.com/Jenish-Shobhit/codeMap/releases/latest)
[![License: MIT](https://img.shields.io/badge/license-MIT-50fa7b)](LICENSE)
[![herdr ≥ 0.9.0](https://img.shields.io/badge/herdr-%E2%89%A5%200.9.0-ff79c6)](https://herdr.dev)
[![Rust 1.90+](https://img.shields.io/badge/rust-1.90%2B-ffb86c?logo=rust)](https://www.rust-lang.org)

[Quick start](#quick-start) · [Keys](docs/keys.md) · [Usage](docs/usage.md) · [Troubleshooting](docs/troubleshooting.md) · [Docs](docs/README.md) · [Changelog](CHANGELOG.md)

</div>

<p align="center">
  <img src="docs/assets/herdr.svg" width="100%" alt="codeMap's Git popup on its review tab over an agent's pane in herdr: the three files the last turn changed, the diff of open_selector.py, and herdr's sidebar with the workspace and the agent.">
  <br>
  <sub>codeMap over an agent's pane, captured from a real herdr client.</sub>
</p>

codeMap is a plugin for [herdr](https://herdr.dev), a terminal workspace for
coding agents. Press a key over an agent and a popup shows its files, what its
last turn changed and what it runs with. It is for people who let agents write
code and want to check the work without leaving the terminal.

## Quick start

You need herdr 0.9.0 or newer on macOS or Linux, `git`, and optionally
[`gh`](https://cli.github.com) for pull requests in the Branches tab.

**1. Install** the prebuilt codeMap. The script picks the build for your
machine, checks its SHA-256 and links it into herdr; `--keys` also adds the
bindings of step 2.

```sh
curl -fsSL https://github.com/Jenish-Shobhit/codeMap/releases/latest/download/install.sh | sh -s -- --keys
```

It prints `codeMap v… is installed in … and linked into herdr.` and one
`added` line per key. A `skipped` line means that key is already bound in
herdr's config: bind that action to another key, as [Keys](docs/keys.md#the-default-bindings)
shows. The installer ships with releases from v0.2.0 on.
[Install](docs/install.md) covers building from source and archives.

**2. Load the keys** into the running herdr:

```sh
herdr server reload-config
```

| Key on a Mac | In herdr's config | Opens |
| --- | --- | --- |
| ⌃⌥M (Control+Option+M) | `ctrl+alt+m` | Git popup, review of the last turn |
| ⌃⌥E (Control+Option+E) | `ctrl+alt+e` | Files |
| ⌃⌥K (Control+Option+K) | `ctrl+alt+k` | Customisations |
| ⌃⌥G (Control+Option+G) | `ctrl+alt+g` | Git popup, status |

On Linux and other keyboards, press Ctrl+Alt with the letter.

**3. Press ⌃⌥M.** The popup opens on the pane that has focus and shows that
pane's worktree: over an agent, what its last turn changed. Turns and sending
comments need an agent in the pane. Until codeMap has recorded a turn it shows
the changes since `HEAD`, and a clean worktree says `no changes since HEAD`,
which is not an error. If nothing opens, your terminal cannot send ⌃⌥M (it
needs the [Kitty keyboard protocol](docs/keys.md#m-and-the-kitty-keyboard-protocol)):
press ⌃⌥G and then `2` for the same view, or bind another key. `?` lists the
keys of the page you are on and `q` closes it.

## Three popups

<img src="docs/assets/files.svg" width="100%" alt="The Files popup: the worktree as a tree with open_selector.py selected and marked M, two folders marked with a dot, and the file's contents in colour on the right, with a plus and a tinted band on every line the turn added.">

**Files** shows the worktree as a tree, with the selected file beside it, in
colour for code, configuration and Markdown
([23 languages](docs/usage.md#files)). Files the last turn touched carry `M`,
`A` or `R`, and each line the turn added has a `+` and a tinted band. `/`
finds a file by name. Long lines scroll sideways or wrap, a picture or a PDF
says what it is, and `o` opens a file in its own application.

<img src="docs/assets/customisations.svg" width="100%" alt="The Customisations popup on its project scope: instructions, settings, skills, an agent, a command, a hook and an MCP server with counts, and the selected skill's description and text with line numbers.">

**Customisations** lists what the agent runs with: instructions, settings,
skills, agents, commands, hooks, MCP servers and memory, for this repository,
`~/.claude`, your tools and other agents. Names show in full, an instruction,
skill or memory file shows its text with line numbers and colours, `tab`
steps in to read all of it and `/` finds an entry by name. It never shows the
values of environment variables or the arguments of MCP servers.

<img src="docs/assets/status.svg" width="100%" alt="The Status tab: at the top the branch main, its last commit and a bar of what changed, then two staged files and two not staged, one of them untracked, each with its counts and a bar, and on the right the staged diff of selector.py with old and new line numbers, the code in colour, and added lines on a green band and removed lines on a red band.">

**Git** has five tabs. Stage a file or a hunk and commit; walk through the
last turn hunk by hunk and send comments to the agent, in diffs with old and
new line numbers, code in colour and the changed words lit; read the history, one
row per commit with its tree, branches and tags, find a commit with `/` and
open one to walk through its files; switch, create, merge and delete branches,
each with its pull request, its age and what it has that main does not; look
at every worktree, its agents and its last commit.

## Keys inside a popup

| Key | Where | What it does |
| --- | --- | --- |
| `?` | everywhere | list the keys of this page; `j` `k` scroll them |
| `q` or Escape | everywhere | close; Escape first steps back out of a diff, a blame or a file's history |
| `j` `k` | everywhere | move |
| `tab` | Files, Customisations, Status, Review, a commit | switch between the list and the body |
| `/` | Files, Customisations, History | find a file, an entry, a commit |
| `e` | on a file | open it in your editor, beside the agent |
| `o` | on a file, folder or worktree | open it in its own application; asks first for anything the system might run |
| `h` `l` `w` | wherever there is code or a diff | scroll sideways, wrap long lines |
| `1` to `5` | Git | status, review, history, branches, worktrees |
| `1` to `4` | Customisations | project, global, tools, other agents |
| `space` / `c` | Status | stage or unstage / commit what is staged |
| `v` `c` `P` | Review | select lines, comment, type the comments into the agent's prompt |

[Keys](docs/keys.md#inside-a-popup) has every key, page by page, as the `?`
list shows them.

## What it writes

Looking writes nothing: opening, reading, reviewing and recording turns leave
your repository as it was, and turn checkpoints live in codeMap's own state
directory. Only seven actions write: in the Status tab, staging (`space`),
committing (`c`, then Return) and discarding (`x`); in the Branches tab,
switching (Return), creating (`n`, then Return), merging (`m`) and deleting
(`D`). Discarding, merging and deleting always ask first, and switching asks
when the agent in that worktree is working. Nothing pushes, pulls, fetches,
stashes, amends, rebases or resets. codeMap opens no network connection of its
own; the Branches tab runs your `gh` to read pull requests.
[How it works](docs/how-it-works.md#privacy-and-safety) has the detail.

## Documentation

[docs/README.md](docs/README.md) lists the pages: [Install](docs/install.md),
[Keys](docs/keys.md), [Usage](docs/usage.md), [How it works](docs/how-it-works.md),
[Troubleshooting](docs/troubleshooting.md) and [Roadmap](docs/roadmap.md).

## Contributing, security and license

Bug reports and fixes are welcome: see [CONTRIBUTING.md](CONTRIBUTING.md) and
the [Code of Conduct](CODE_OF_CONDUCT.md). Report vulnerabilities privately,
as [SECURITY.md](SECURITY.md) explains. codeMap is released under the
[MIT License](LICENSE), Copyright (c) 2026 Jenish Shobhit; [NOTICE](NOTICE)
lists third-party material.

---

Sibling project: [paneMorph](https://github.com/Jenish-Shobhit/paneMorph)
moves live herdr panes between tabs without restarting their processes.

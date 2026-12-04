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
key bindings of step 2.

```sh
curl -fsSL https://github.com/Jenish-Shobhit/codeMap/releases/latest/download/install.sh | sh -s -- --keys
```

The installer ships with releases from v0.2.0 on. To build from source with
`herdr plugin install`, or to install an archive by hand, see
[Install](docs/install.md).

**2. Bind the keys.** `--keys` adds these and skips any key you already use:

| On a Mac | herdr chord | Opens |
| --- | --- | --- |
| ⌃⌥M (Control+Option+M) | `ctrl+alt+m` | Git popup, review of the last turn |
| ⌃⌥E (Control+Option+E) | `ctrl+alt+e` | Files |
| ⌃⌥K (Control+Option+K) | `ctrl+alt+k` | Customisations |
| ⌃⌥G (Control+Option+G) | `ctrl+alt+g` | Git popup, status |

On Linux and other keyboards, press Ctrl+Alt with the letter. To bind them by
hand, copy the block in [Keys](docs/keys.md#the-default-keys) into
`~/.config/herdr/config.toml` and run `herdr config check`. Either way, run
`herdr server reload-config` to load them into the running herdr. ⌃⌥M needs a
terminal with the [Kitty keyboard protocol](docs/keys.md#ctrlaltm-and-the-kitty-keyboard-protocol),
such as Ghostty or kitty.

**3. Press the key over an agent.** Focus an agent's pane and press ⌃⌥M. The
popup shows what the agent's last turn changed; until codeMap has recorded a
turn, it shows the changes since `HEAD`. `?` lists the keys of the popup and
`q` closes it.

## Three popups

<img src="docs/assets/files.svg" width="100%" alt="The Files popup: the worktree as a tree with open_selector.py selected and marked M, two folders marked with a dot, and the file's contents on the right with a plus beside every line the turn added.">

**Files** shows the worktree as a tree, with the selected file beside it.
Files the last turn touched carry `M`, `A` or `R`, and each line the turn
added has a `+`. `/` finds a file by name.

<img src="docs/assets/customisations.svg" width="100%" alt="The Customisations popup on its project scope: instructions, settings, skills, an agent, a command, a hook and an MCP server with counts, and the selected skill's description and first lines.">

**Customisations** lists what the agent runs with: instructions, settings,
skills, agents, commands, hooks, MCP servers and memory, for this repository,
`~/.claude`, your tools and other agents. It never shows the values of
environment variables or the arguments of MCP servers.

<img src="docs/assets/status.svg" width="100%" alt="The Status tab: two staged files, two not staged, one of them untracked, and the staged diff of selector.py with added lines on green and removed lines on red.">

**Git** has five tabs. Stage a file or a hunk and commit; walk through the
last turn hunk by hunk and send comments to the agent; read the commit graph;
switch, create, merge and delete branches; look at every worktree.

## Keys inside a popup

| Key | Where | What it does |
| --- | --- | --- |
| `?` | everywhere | list the keys of this popup |
| `q` or `⎋` | everywhere | close; `⎋` first steps back out of a diff or a page |
| `j` `k` | everywhere | move |
| `tab` | Files, Status, Review | switch between the list and the body |
| `e` | on a file | open it in your editor, beside the agent |
| `1` to `5` | Git | status, review, history, branches, worktrees |
| `space` / `c` | Status | stage or unstage / commit what is staged |
| `v` `c` `P` | Review | select lines, comment, type the comments into the agent's prompt |

[Keys](docs/keys.md#inside-a-popup) has every key.

## What it writes

Looking writes nothing: opening, reading, reviewing and recording turns leave
your repository as it was, and turn checkpoints live in codeMap's own state
directory. Only seven keys write: `space`, `c` and `x` in the Status tab, and
`⏎`, `n`, `m` and `D` in the Branches tab; `x`, `m` and `D` ask first.
Nothing pushes, pulls, fetches, stashes, amends, rebases or resets. codeMap
opens no network connection of its own; the Branches tab runs your `gh` to
read pull requests. [How it works](docs/how-it-works.md#privacy-and-safety)
has the detail.

## Documentation

[Install](docs/install.md) · [Keys](docs/keys.md) · [Usage](docs/usage.md) ·
[How it works](docs/how-it-works.md) · [Troubleshooting](docs/troubleshooting.md) ·
[Roadmap](docs/roadmap.md). [docs/README.md](docs/README.md) says what each
page covers.

## Contributing, security and license

Bug reports and fixes are welcome: see [CONTRIBUTING.md](CONTRIBUTING.md) and
the [Code of Conduct](CODE_OF_CONDUCT.md). Report vulnerabilities privately,
as [SECURITY.md](SECURITY.md) explains. codeMap is released under the
[MIT License](LICENSE), Copyright (c) 2026 Jenish Shobhit; [NOTICE](NOTICE)
lists third-party material.

---

Sibling project: [paneMorph](https://github.com/Jenish-Shobhit/paneMorph)
moves live herdr panes between tabs without restarting their processes.

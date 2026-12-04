<div align="center">

# codeMap

**Your agents' files, what they changed, and what they run with.**

[![CI](https://github.com/Jenish-Shobhit/codeMap/actions/workflows/ci.yml/badge.svg)](https://github.com/Jenish-Shobhit/codeMap/actions/workflows/ci.yml)
[![OpenSSF Scorecard](https://api.scorecard.dev/projects/github.com/Jenish-Shobhit/codeMap/badge)](https://scorecard.dev/viewer/?uri=github.com/Jenish-Shobhit/codeMap)
[![Latest release](https://img.shields.io/github/v/release/Jenish-Shobhit/codeMap?sort=semver&color=bd93f9)](https://github.com/Jenish-Shobhit/codeMap/releases/latest)
[![License: MIT](https://img.shields.io/badge/license-MIT-50fa7b)](LICENSE)
[![herdr ≥ 0.9.0](https://img.shields.io/badge/herdr-%E2%89%A5%200.9.0-ff79c6)](https://herdr.dev)
[![Rust 1.90+](https://img.shields.io/badge/rust-1.90%2B-ffb86c?logo=rust)](https://www.rust-lang.org)

[Install](#install) · [Keybindings](#keybindings) · [Usage](docs/usage.md) · [How it works](docs/how-it-works.md) · [FAQ](docs/troubleshooting.md) · [Docs](#documentation) · [Contributing](CONTRIBUTING.md) · [Changelog](CHANGELOG.md)

</div>

<p align="center">
  <img src="docs/assets/herdr.svg" width="100%" alt="codeMap's Git popup on its review tab over an agent's pane in herdr: the three files the last turn changed, the diff of open_selector.py, and herdr's sidebar with the workspace and the agent.">
  <br>
  <sub>codeMap over an agent's pane, captured from a real herdr client.</sub>
</p>

Coding agents change more code in a turn than anyone reads line by line.
codeMap is a [herdr](https://herdr.dev) plugin that opens over the agent you
are watching and shows its files, what its last turn changed and what it runs
with, so you can answer what just changed without leaving the terminal.
`codemap [path]` opens the same popups in any terminal.

## Three popups

<img src="docs/assets/files.svg" width="100%" alt="The Files popup: the worktree as a tree with open_selector.py selected and marked M, two folders marked with a dot, and the file's contents on the right with a plus beside every line the turn added.">

**Files** shows the worktree as a tree, with the selected file's contents
beside it. Files the last turn touched carry `M`, `A` or `R`, their folders a
`●`, and the preview puts a `+` beside each line the turn added. Names are
coloured by kind from your herdr theme. `/` finds a file by name.

<img src="docs/assets/customisations.svg" width="100%" alt="The Customisations popup on its project scope: instructions, settings, two skills, an agent, a command, a hook and an MCP server listed with counts, and the selected skill's description, size and first lines on the right.">

**Customisations** shows what the agent runs with: instructions, settings,
skills, agents, commands, hooks, MCP servers and memory, in four scopes: this
repository, `~/.claude`, your tools' configuration and other agents' files. It
shows names, descriptions and counts, never the values of environment
variables, the arguments of MCP servers or a line of a shell or tool config.

<img src="docs/assets/status.svg" width="100%" alt="The Status tab: two files under staged and two under not staged, one of them untracked and marked with a question mark, and the staged diff of selector.py on the right with added lines on a green band and removed lines on a red band.">

**Git** has five tabs. *status* stages or unstages a file or a single hunk,
commits what is staged and discards after asking. *review* walks through the
last turn hunk by hunk, with reviewed marks and comments you send to the
agent's prompt. *history* draws the commit graph. *branches* lists the local
branches with their upstream, pull request and checks, and switches, creates,
merges and deletes them. *worktrees* lists every worktree with the agents in
it and points the popup at another. On a file, `L` shows its history and `A`
blames it. [Usage](docs/usage.md) walks through every popup and tab.

## Install

You need [herdr](https://herdr.dev) 0.9.0 or newer, on macOS or Linux, and
`git` (2.23 or newer for the Branches tab). Optional:
[`gh`](https://cli.github.com), signed in, for pull requests and checks in the
Branches tab.

```sh
curl -fsSL https://github.com/Jenish-Shobhit/codeMap/releases/latest/download/install.sh | sh
```

The installer ships with releases from v0.2.0 on; until the latest release
has it, that URL gives a 404, so build from source as below. The script
downloads the prebuilt codeMap for your machine, checks its SHA-256, keeps it
in `~/.local/share/codemap` by default and links it into herdr. Then it
prints the key bindings to add; `| sh -s -- --keys` adds them for you,
leaving any key you already use alone. Run it again to update, or with
`| sh -s -- --uninstall` to remove it.

Or build from source, which needs Rust 1.90 or newer and its linker (Xcode's
command line tools, or `gcc` or `clang`):

```sh
herdr plugin install Jenish-Shobhit/codeMap
```

herdr shows the manifest and its build command before it runs anything.
[Install](docs/install.md) covers every option of the script, how to read it
before you run it, a local checkout, the archives by hand, updating and
removing.

## Keybindings

Bind the actions you want in `~/.config/herdr/config.toml`, then run
`herdr config check` and `herdr server reload-config`:

```toml
[[keys.command]]
key = "ctrl+alt+m"
type = "plugin_action"
command = "dev.codemap.open"
description = "codeMap: what the focused agent changed"

[[keys.command]]
key = "ctrl+alt+f"
type = "plugin_action"
command = "dev.codemap.files"
description = "codeMap: the focused agent's files"

[[keys.command]]
key = "ctrl+alt+k"
type = "plugin_action"
command = "dev.codemap.customisations"
description = "codeMap: what the focused agent runs with"

[[keys.command]]
key = "ctrl+alt+g"
type = "plugin_action"
command = "dev.codemap.git"
description = "codeMap: git status of the focused agent's worktree"
```

`dev.codemap.open` opens the Git popup on the review of the last turn.
codeMap declares six actions; `dev.codemap.changes` and `dev.codemap.history`,
which open the Git popup on Review and on History, are described in
[Keybindings](docs/keys.md). ⌃⌥M needs the Kitty keyboard protocol; the
[FAQ](docs/troubleshooting.md#m-does-nothing-or-arrives-as-) has a chord any
terminal can send. Inside a popup, `?` lists every key of that popup, and
[Keybindings](docs/keys.md) has the full table:

| Keys | Where | Action |
| --- | --- | --- |
| `?` | everywhere | every key of this popup |
| `q` or `⎋` | everywhere | close; `⎋` first steps back out of a diff or a page |
| `j` `k` | everywhere | move |
| `tab` | Files, Status, Review | move between the list and the body |
| `e` / `E` | Files, Customisations, Status, Review | open the file in the editor beside the agent / in VS Code |
| `b` / `B` | Files, Customisations, Status, Review | open the file in the browser / on GitHub |
| `/` | Files | find a file by name |
| `s` | Files, Review | what counts as changed: last turn, session, since `HEAD` |
| `1` to `5` | Git | Status, Review, History, Branches, Worktrees |
| `space` / `c` | Status | stage or unstage the file or hunk / commit what is staged |
| `space` | Review | mark the hunk reviewed |
| `v`, `c`, `P` | Review | select lines, comment on them, type the comments into the agent's prompt |
| `L` / `A` | Files, Customisations, Status, Review | the history of the file / its blame |

## What it writes

Looking writes nothing: opening, reading, reviewing and recording turns leave
your repository as it was, and turn checkpoints live in codeMap's own state
directory. Only seven keys write: `space`, `c` and `x` in the Status tab, and
`⏎`, `n`, `m` and `D` in the Branches tab; `x`, `m` and `D` ask first. Nothing
pushes, pulls, fetches, stashes, amends, rebases or resets. codeMap opens no
network connection; the Branches tab runs your own `gh` to read pull requests.
The detail is in [Privacy and safety](docs/how-it-works.md#privacy-and-safety)
and [SECURITY.md](SECURITY.md).

## Documentation

- [Install](docs/install.md): requirements, GitHub, a local checkout, prebuilt binaries, updating and removing.
- [Keybindings](docs/keys.md): the herdr actions and every key of every popup.
- [Usage](docs/usage.md): each popup and tab, codeMap outside herdr, configuration and theme.
- [How it works](docs/how-it-works.md): reading the repository, recording turns, timings, and what codeMap writes.
- [Troubleshooting and FAQ](docs/troubleshooting.md): keys that do not arrive, slow first launch, where to look.
- [Roadmap](docs/roadmap.md): ideas under consideration.

## Contributing

Bug reports and fixes are welcome. [CONTRIBUTING.md](CONTRIBUTING.md) covers
the setup, the checks CI runs, the snapshot tests and how to run the live
tests against a throwaway herdr server. `main` changes only through pull
requests that pass CI. Everyone taking part follows the [Code of Conduct](CODE_OF_CONDUCT.md).

## Security

Please report vulnerabilities privately through
[GitHub's private vulnerability reporting](https://github.com/Jenish-Shobhit/codeMap/security/advisories/new);
see [SECURITY.md](SECURITY.md).

## License

codeMap is released under the [MIT License](LICENSE). Copyright (c) 2026
Jenish Shobhit.

[NOTICE](NOTICE) lists third-party material: the colour palettes ported from
herdr (Apache-2.0) and the Rust crates the binaries include.

---

Sibling project: [paneMorph](https://github.com/Jenish-Shobhit/paneMorph)
moves live herdr panes between tabs without restarting their processes.

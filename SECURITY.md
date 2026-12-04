# Security policy

codeMap reads your repositories and your agents' configuration, and seven
keys write to the index, the working tree and branches. This file says what
could go wrong, what stops it, how to check a download and how to report a
problem. Each promise names the code or test behind it.

## Reporting a vulnerability

Do not open a public issue. Report privately through GitHub's
[private vulnerability reporting](https://github.com/Jenish-Shobhit/codeMap/security/advisories/new).
Include the codeMap and herdr versions (`codemap --version`,
`herdr --version`), your operating system, what an attacker can do, and the
steps, best as a script that builds a repository that shows it. Leave out
private code, real paths, secrets and output you would not want published.

You get a first answer within a week. codeMap has one maintainer, so a fix
may take longer; you will hear how it is going. The fix ships in a release,
then the advisory is published on GitHub with credit to you unless you
prefer otherwise. Please keep the details private until then.

## Supported versions

Fixes land on `main` and ship in the next release of the latest line.

| Version | Supported |
| --- | --- |
| 0.2.x | Yes |
| 0.1.x | No |

## What codeMap trusts and what it does not

Trusted: you at the keyboard, your configuration and environment, herdr, and
the programs codeMap runs from your `PATH` (`git`, `gh`, your editor, `code`,
`open` or `xdg-open`, a clipboard program).

Hostile: anything a repository or an agent controls. That is file names and
contents, commit messages, author, branch and tag names, diffs, blame output,
what `gh` prints, herdr's event and context JSON, and the files
Customisations reads. With it, someone might try to make codeMap run a
command or a git option ([untrusted text](#untrusted-text-is-never-an-option-or-a-command)),
write more than you chose ([seven keys](#seven-keys-write)), show a secret or
a file outside the repository ([Customisations](#customisations-shows-names-not-secrets),
[known limits](#known-limits)), drive your terminal
([control characters](#control-characters-never-reach-the-terminal)), crash
the popup ([fuzzing](#how-the-project-protects-itself)) or send text to an
agent ([`P` and `S`](#text-reaches-an-agent-only-on-p-or-s)).

## What codeMap promises

### Looking writes nothing

Opening, browsing, reading diffs, blame and history, and recording turns
write nothing into the repository. Reads run git with `GIT_OPTIONAL_LOCKS=0`;
Status, the diff since `HEAD`, blame and Worktrees read a private copy of the
index (`git_cmd`, `IndexCopy` in [src/git/mod.rs](src/git/mod.rs)); turn
snapshots go to a separate git directory with its own objects, index and refs
(`Shadow` in [src/store.rs](src/store.rs)). Tests fingerprint the repository
before and after, such as `walking_the_status_tab_writes_nothing` in
[tests/views.rs](tests/views.rs). Outside the repository codeMap writes only
in its [state directory](#turn-checkpoints-and-other-state).

### Seven keys write

Only these change a repository, and only the worktree the popup shows:

- Status `space`: stages or unstages the selected file or hunk; a hunk that
  changed since it was read is refused.
- Status `c`: opens the commit box; `⏎` on its subject runs `git commit`.
- Status `x`: asks, then restores the file or hunk from the index, or deletes
  the untracked file: one file, never a folder, and a link, not its target.
- Branches `⏎`: `git switch --no-guess`; asks only while the agent works.
- Branches `n`: `git switch -c` with the name you typed, once
  `git check-ref-format --branch` accepts it unchanged.
- Branches `m`: asks, then `git merge --no-edit`.
- Branches `D`: asks, counting the commits that would become unreachable,
  then `git branch -D`. Refused for the current branch, one checked out
  elsewhere, and one that moved since the question.

Only a plain `y` answers yes; any other key or a paste is no, and in these
tabs pasted text is never read as keys ([src/keys.rs](src/keys.rs);
`only_y_discards`, `pasted_text_is_never_a_command_in_the_status_tab`).
codeMap never pushes, pulls, fetches, stashes, amends, rebases, resets,
reverts, cherry-picks, cleans or runs `git checkout`, and of remotes only
reads `git remote` and `git remote get-url origin`. This prints nothing:

    grep -rnE '"(push|pull|fetch|stash|rebase|reset|cherry-pick|revert|clean|checkout|--amend)"[],]' src

### Untrusted text is never an option or a command

- No shell runs: every program starts from `Command::new` with an argument
  list; `grep -rn '"sh"' src` finds nothing.
- File names go after `--` with `--literal-pathspecs`, so `-x` or `*.rs` is
  that one file (`awkward_names_are_passed_to_git_literally`).
- A commit id from git output is kept only if it is 40 or 64 hex digits
  (`is_object_id` in [src/git/graph.rs](src/git/graph.rs)) and goes after
  `--end-of-options` (`nothing_in_blame_output_becomes_an_option_of_a_later_git_call`).
- A branch name starting with `-` is refused before git runs
  (`a_name_that_starts_with_a_dash_is_never_passed_to_git` in
  [src/git/branch.rs](src/git/branch.rs)); others go after `--`.
- Diffs run with `--no-ext-diff --no-textconv`, blame with `--no-textconv`.

### No network connection of its own

codeMap links no networking library (see `cargo tree`) and talks only to
herdr's local socket. The first time the Branches tab is shown, if the
repository has a remote, it runs your `gh pr list` once, with no input and
prompts off, stops it after five seconds, reads at most 8 MiB and parses it
as JSON ([src/gh.rs](src/gh.rs), [tests/gh.rs](tests/gh.rs)). `CODEMAP_GH`
names another program, or a missing one to turn this off. The `B` keys open
only `https://github.com/` addresses built from `origin`, or a pull request
address from `gh` that starts with `https://` and holds no space or control
character ([src/open.rs](src/open.rs)).

### Customisations shows names, not secrets

It shows names of environment variables, never values; of an MCP server, its
transport, the program's file name, the number of arguments and the URL's
host, not the arguments or the rest of the URL; of shell start-up files, tmux
and git config, the name and size only; of other tool configs, a few settings
such as theme, font and plugin names (tests in
[src/custom.rs](src/custom.rs)). It does show hook commands (up to 320
characters), the first line of a Neovim config, and the start of
instruction, skill, agent, command and memory files. Files shows any file.

### Text reaches an agent only on `P` or `S`

Only `P` (paste) and `S` (submit) in the Review tab send your draft comments
to an agent (`send_draft` in [src/app.rs](src/app.rs), the only caller of
herdr's `pane.send_text` and `agent.prompt`).

### Control characters never reach the terminal

Everything codeMap draws goes through ratatui, which drops every character
in Unicode category Cc (C0 controls with `ESC`, `DEL`, C1 controls). File
contents, diffs, blame and lists also show them as `·` (`sanitize_line` in
[src/util.rs](src/util.rs)). Other Unicode is shown as it is, so look-alike
characters look alike. The only sequence codeMap writes itself is the
clipboard escape (OSC 52), with base64 text, when no clipboard program runs.

### Turn checkpoints and other state

State lives in `CODEMAP_STATE_DIR`, else `HERDR_PLUGIN_STATE_DIR`, else
`herdr/plugins/dev.codemap` under `$XDG_STATE_HOME` or `~/.local/state`.
There, `repos/*/shadow.git` holds snapshots of the worktree at the start and
end of each agent turn: every file git does not ignore, untracked ones too.
The last 50 turns per agent keep a ref; the data stays until you delete it.
Beside it are reviewed marks and unsent comments. File names there use only
letters, digits, `.`, `-` and `_`, so a name from herdr cannot point
elsewhere ([src/store.rs](src/store.rs)). Delete the folder to forget it all.

## Verifying a release

From v0.2.0 each release has, per platform, `codemap-<tag>-<target>.tar.gz`
and its `.sha256`, plus `install.sh`, `install.sh.sha256` and
`codemap-<tag>.intoto.jsonl`. v0.1.0 has archives and checksums only.

Checksum, in the folder holding both files (`sha256sum -c` on Linux):

    shasum -a 256 -c codemap-v0.2.0-aarch64-apple-darwin.tar.gz.sha256

This catches a broken or altered download, not a replaced release: the sum
comes from the same place.

Build provenance: each archive and `install.sh` has a GitHub artifact
attestation, signed with Sigstore and logged publicly, that this repository's
[release workflow](.github/workflows/release.yml) built that exact file on
GitHub Actions from the release's tag:

    gh attestation verify codemap-v0.2.0-aarch64-apple-darwin.tar.gz -R Jenish-Shobhit/codeMap

To pin the tag and the workflow, add (`--source-ref` needs GitHub CLI 2.68+):

    --source-ref refs/tags/v0.2.0 --signer-workflow github.com/Jenish-Shobhit/codeMap/.github/workflows/release.yml

Add `--bundle codemap-v0.2.0.intoto.jsonl`, from the release, to check
without fetching the attestation from GitHub's API. Provenance proves where,
how and from which commit a file was built; it does not prove the code is
free of bugs.

`install.sh` verifies the same way. To read it before it runs:

    curl -fsSLO https://github.com/Jenish-Shobhit/codeMap/releases/latest/download/install.sh
    less install.sh && sh install.sh

By default it downloads over HTTPS only. It checks the SHA-256 before
unpacking, refuses an archive that is not one top folder of plain files and
folders, checks that the manifest is `dev.codemap`'s, and will not replace a
`dev.codemap` it did not install without `--force`
([tests/install.rs](tests/install.rs)). It does not check the attestation.

## How the project protects itself

- `main` changes only through pull requests that pass `CI gate` and
  `PR title` and are up to date; force-pushes and deletion are blocked.
  Release tags (`v*`) cannot be moved or deleted. Neither ruleset has a
  bypass.
- [CI](.github/workflows/ci.yml) runs the tests on macOS, Linux and Rust
  1.90 (the minimum), clippy with warnings as errors, `cargo deny`
  (advisories, licences, sources: [deny.toml](deny.toml)), `actionlint` and
  `zizmor` on the workflows and `shellcheck` on the scripts.
- 15 [fuzz targets](fuzz/) cover the parsers of outside text (git's diff,
  log, blame, branch and worktree output, `gh`'s and herdr's JSON, the
  Customisations files, the theme): ten seconds each on every pull request,
  three minutes each weekly.
- CodeQL scans the workflows. Actions are pinned to commit SHAs, jobs hold
  only the token permissions they use, and secret scanning with push
  protection is on.
- Dependabot proposes crate and action updates after a seven-day cooldown.
- [OpenSSF Scorecard](https://scorecard.dev/viewer/?uri=github.com/Jenish-Shobhit/codeMap)
  runs weekly and on each push; the result is public.

Limits: one maintainer, so no second person reviews changes, and no
independent audit. The owner can change the rulesets and replace release
files; the attestation would show a replaced file.

## Known limits

- codeMap runs with your full permissions and has no sandbox.
- Commit, merge, switch and new branch run your git hooks and signing
  program. Hooks kept in the repository (`core.hooksPath`, as husky sets)
  are the repository's code.
- Reads run git in the repository, so its `.git/config` applies, as when you
  type git (`core.fsmonitor` runs a program). A clone never copies it; an
  unpacked archive can. git refuses repositories you do not own.
- `e`, `E` and `b` hand the file to your editor, VS Code or browser; an HTML
  file runs its scripts there. `gh` uses your GitHub login.
- A hostile `git`, `gh`, editor or herdr is beyond what codeMap can defend.
- The popups show file contents, secrets included. The Files preview, the
  contents of untracked files in Status and Review, and Customisations follow
  symbolic links, so a link shows the file it points to. Blame does not.
- Snapshots copy untracked files git does not ignore, such as a `.env`
  missing from `.gitignore`, into the state directory.

## Scope

In scope, for example: a write without one of the seven keys or beyond the
selection; a branch deleted when the question said nothing would be lost; a
command or git option taken from repository text, `gh` output or a herdr
event; `gh` running before the Branches tab is shown; reading or writing
outside the repository and the state directory beyond what this file lists;
a hidden value shown; control characters reaching the terminal; text
reaching an agent without `P` or `S`, or different from the draft; a crash,
hang or runaway memory caused by repository content; a hole in `install.sh`
or the release provenance.

Out of scope: the known limits above; attacks that need a hostile program on
your `PATH`, a hostile herdr, or write access to your configuration or state
directory; bugs in git, `gh` or a dependency that codeMap does not make worse.
Vulnerabilities in herdr itself go to
[herdr's security process](https://github.com/herdrdev/herdr/security).

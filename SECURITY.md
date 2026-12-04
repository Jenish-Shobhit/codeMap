# Security policy

codeMap reads your repositories and agent configuration, and seven keys
write to them. Here is what could go wrong, what stops it, how to check a
download and how to report a problem.

## Reporting a vulnerability

Do not open a public issue. Report privately through GitHub's
[private vulnerability reporting](https://github.com/Jenish-Shobhit/codeMap/security/advisories/new),
with the codeMap and herdr versions, your operating system, what an attacker
can do and the steps, best as a script that builds a repository showing it.

You get a first answer within a week; if not, reply in the same private
advisory. codeMap has one maintainer, so a fix may take longer, and you will
hear how it is going. The fix ships in a release, then the advisory is
published on GitHub with credit to you unless you prefer otherwise. Please
keep the details private until a fix is released or for 90 days from your
report, whichever comes first.

## Supported versions

codeMap runs on macOS and Linux. Fixes ship in the next release of the
latest line, 0.2.x; 0.1.x gets none.

## What codeMap trusts and what it does not

Trusted: you at the keyboard, your configuration and environment, and the
programs codeMap runs from your `PATH` (`git`, `gh`, your editor, `code`,
`open` or `xdg-open`, a clipboard program). herdr is trusted; what it relays
from agents (working directories, agent names) is not.

Hostile: anything a repository or an agent controls: file names and
contents, commit messages, author, branch and tag names, diffs, blame output,
what `gh` prints, herdr's event and context JSON, and the files
Customisations reads. With it someone might try to run a command or git
option, write more than you chose, show a secret or an outside file, drive
your terminal, crash the popup or send text to an agent; the promises below
answer each.

## What codeMap promises

### Looking writes nothing

Opening, browsing, reading diffs, blame and history, and recording turns
write nothing into the repository: codeMap writes no file there and runs no
git command that writes. Reads that compare with the index use a private copy
of it; turn snapshots go to a separate git directory with its own objects,
index and refs. Tests fingerprint the repository before and after, such as
`walking_the_status_tab_writes_nothing` in `tests/views.rs`. The one
exception is git's fsmonitor daemon, if your config turns it on
([known limits](#known-limits)). Outside the repository codeMap writes only
in its [state directory](#turn-checkpoints-and-other-state), and appends to
the file `CODEMAP_TRACE_FILE` names if you set it.

### Seven keys write

Only these change a repository, and only the one the popup shows; files and
the index change only in its worktree, while commits, merges and deleted
branches are refs all its worktrees share.

- Status: `space` stages or unstages the selected file or hunk (a hunk that
  changed since it was read is refused); `c` opens the commit box, where `⏎`
  on the subject runs `git commit`; `x` asks, then restores the file or hunk
  from the index, or deletes the untracked file: one file, never a folder,
  and a link, not its target.
- Branches: `⏎` runs `git switch --no-guess`, asking only while the agent
  works; `n` runs `git switch -c` with the name you typed; `m` asks, then
  runs `git merge --no-edit`; `D` asks, counting the commits that would
  become unreachable, then runs `git branch -D`, and is refused for the
  current branch, one checked out elsewhere, or one that moved since.

Only a plain `y` answers yes; any other key or a paste is no
(`only_y_discards` in `tests/views.rs`). In these two tabs, in a terminal
with bracketed paste, pasted text is never read as keys.

These are all the git commands codeMap runs, and nothing else. Reads in the
repository: `rev-parse`, `symbolic-ref`, `ls-files`, `diff`, `show`,
`ls-tree`, `blame`, `log`, `rev-list`, `for-each-ref`, `show-ref`, `remote`,
`remote get-url origin`, `check-ref-format`, `worktree list`. Writes in the
repository, each from one of the seven keys: `add -A`, `restore --staged`,
`restore --worktree`, `rm --cached`, `apply` (`--cached`, `--reverse` or
both), `commit -m`, `switch --no-guess`, `switch -c`, `merge --no-edit`,
`branch -D`. In the state directory only: `init --bare`, `config`, `add -A`,
`write-tree`, `commit-tree`, `update-ref`, `hash-object`, and reads with
`diff`, `show` and `for-each-ref`.

### Untrusted text is never an option or a command

- No shell runs: every program starts from `Command::new` with an argument
  list; `grep -rn '"sh"' src` finds nothing.
- File names go after `--` with `--literal-pathspecs`, so `-x` or `*.rs` is
  that one file (`awkward_names_are_passed_to_git_literally` in
  `tests/git_history.rs`).
- A commit id from git output is kept only if it is 40 or 64 hex digits
  (`is_object_id` in `src/git/graph.rs`) and goes after `--end-of-options`.
- A branch name is refused when it starts with `-`
  (`a_name_that_starts_with_a_dash_is_never_passed_to_git` in
  `src/git/branch.rs`), and a new one when `git check-ref-format --branch`
  rejects it; otherwise it goes after `--` or inside a longer argument.
- Diffs run with `--no-ext-diff --no-textconv`, blame with `--no-textconv`.

### No network connection of its own

codeMap links no networking library (see `cargo tree`) and talks only to
herdr's local socket. The first time a popup shows the Branches tab, if the
repository has a remote, it runs your `gh pr list` once, with no input and
prompts off, stops it after five seconds, reads at most 8 MiB and parses it
as JSON (`src/gh.rs`, `tests/gh.rs`). `CODEMAP_GH` names another program, or
a missing one to turn this off. The `B` keys open only `https://github.com/`
addresses built from `origin`, or a pull request address from `gh` that
starts with `https://` and holds no space or control character.

### Customisations shows names, not secrets

<!-- placeholder (b), (c), (d): final wording to come with the fix -->
Shown (`src/custom.rs`):

- names of environment variables; of an MCP server, its transport, the
  program's own file name and nothing after it, the number of arguments, and
  the host, parsed from the URL's authority only;
- frontmatter `name`, `description`, `model`, `tools`, `argument-hint`,
  `allowed-tools`; the first headings and lines of instruction, skill, agent,
  command and memory files;
- settings `model`, `permissions.defaultMode` and rule counts; hook event,
  `matcher` and command text (up to 320 characters);
- Codex `model`, `approval_policy`, `sandbox_mode`; herdr theme, accent,
  prefix key, binding count and plugin names; yazi opener and plugin names;
  Ghostty theme and font; kitty font; plugin and marketplace ids;
- for shell start-up files, tmux, git and Neovim configs: name and size only.

Never shown: values of environment variables, MCP arguments and headers,
anything of a URL but its host, lines of shell, tmux, git or Neovim
configuration. A hook's command is shown as written, so a secret typed into
it is on screen. The scan does not descend into linked folders and stops at
a fixed limit. The Files popup shows any file.

### Text reaches an agent only on `P` or `S`

Only `P` (paste) and `S` (submit) in the Review tab send your draft comments
to an agent (`send_draft` in `src/app.rs`, the only caller of herdr's
`pane.send_text` and `agent.prompt`).
<!-- placeholder (a): final wording to come with the fix -->
What they send, and what `y` copies, is cleaned of control characters, in
file names as well as in your text.

### Control characters never reach the terminal

Nothing codeMap draws can carry a control character (`ESC` and the other C0
and C1 controls, `DEL`): ratatui drops them, and most views first show them
as `·` (`sanitize_line` in `src/util.rs`). Other Unicode is shown as it is,
so look-alikes look alike. codeMap writes one sequence itself: the clipboard
escape (OSC 52) with base64 text, when no clipboard program runs. A panic
message is printed after the screen is restored and can quote text as is.

### Turn checkpoints and other state

On each agent turn's start and end, herdr runs codeMap's hook, which
snapshots the repository the agent's working directory is in, whatever its
size. State lives in `CODEMAP_STATE_DIR`, else `HERDR_PLUGIN_STATE_DIR`,
else `herdr/plugins/dev.codemap` under `$XDG_STATE_HOME` or `~/.local/state`,
else under the system temporary directory when `HOME` is unset. It holds
`repos/<name>-<hash>/shadow.git` (the snapshots: every file git does not
ignore, untracked ones too) with short-lived index copies beside it,
`panes/*.json` (a turn log per pane and agent, with repository paths and
agent names), and `reviews/` and `drafts/` (reviewed marks, unsent comments).

Each pane and agent keeps refs for its last 50 turns; pruning deletes refs
only in the current repository's store, and the data stays until you delete
it. File names there use only letters, digits, `.`, `-` and `_`, so a name
from herdr cannot point elsewhere (`src/store.rs`). The folder takes your
umask, so it is as private as your home folder. To forget one repository,
delete `repos/<name>-<hash>` and that name's files in `reviews/` and
`drafts/`; to forget everything, delete the folder.

## Verifying a release

From v0.2.0 each release has, per platform, `codemap-<tag>-<target>.tar.gz`
and its `.sha256`, plus `install.sh`, `install.sh.sha256` and
`codemap-<tag>.intoto.jsonl`; v0.1.0 has archives and checksums only. The
checksum catches a broken download, not a replaced release (`sha256sum -c`
on Linux):

    shasum -a 256 -c codemap-v0.2.0-aarch64-apple-darwin.tar.gz.sha256

Each archive and `install.sh` also has a GitHub artifact attestation, signed
with Sigstore and logged publicly. Check it with GitHub CLI 2.68 or newer,
pinning the tag and the release workflow:

    gh attestation verify codemap-v0.2.0-aarch64-apple-darwin.tar.gz \
      -R Jenish-Shobhit/codeMap --source-ref refs/tags/v0.2.0 \
      --signer-workflow github.com/Jenish-Shobhit/codeMap/.github/workflows/release.yml

Without the last two flags it proves only that some workflow of this
repository built the file on GitHub Actions; a rehearsal on `main` also
makes attestations, for files never published. Adding
`--bundle codemap-v0.2.0.intoto.jsonl` checks without GitHub's API. Tags
cannot be moved or deleted, but the owner could replace release files
(immutable releases are off); a replaced file would fail this check. Provenance proves where, how
and from which commit a file was built, not that the code has no bugs.

`install.sh` verifies the same way; download it from the release, read it,
then run `sh install.sh`. By default it downloads over HTTPS only. It
checks the SHA-256 before unpacking, refuses an archive that is not one top
folder of plain files and folders, checks that the manifest is
`dev.codemap`'s, and will not replace a `dev.codemap` it did not install
without `--force` (`tests/install.rs`). It does not check the attestation.

## How the project protects itself

- `main` changes only through pull requests that pass `CI gate` and
  `PR title` and are up to date; force-pushes and deletion are blocked.
  Release tags (`v*`) cannot be moved or deleted. Neither ruleset has a bypass.
- CI runs tests on macOS, Linux and Rust 1.90, clippy, `cargo deny`,
  `actionlint`, `zizmor`, `shellcheck`, and 15 fuzz targets over the parsers
  of outside text (`.github/workflows/ci.yml`, `fuzz/`).
- CodeQL scans the workflows. Actions are pinned to commit SHAs, jobs hold
  only the token permissions they use, and secret scanning with push
  protection is on. Dependabot proposes updates after a seven-day cooldown.
  [OpenSSF Scorecard](https://scorecard.dev/viewer/?uri=github.com/Jenish-Shobhit/codeMap)
  runs on pushes to `main` and weekly.
- Limits: one maintainer, so no second person reviews changes; no
  independent audit; the owner can change the rulesets.

## Known limits

- codeMap runs with your full permissions and has no sandbox.
- The keys that write run your hooks and signing program as git would:
  `commit`, `merge`, `switch`, and `reference-transaction` on every ref
  change, `D` included. A global `core.hooksPath` also applies to each
  turn's snapshot `update-ref`. Hooks kept in the repository (as husky sets
  `core.hooksPath`) are the repository's code. Reads, snapshots and writes
  run the clean and smudge filters `.gitattributes` names, when your config
  defines them (git-lfs, for example).
- Reads run git in the repository, so its `.git/config` applies, as when you
  type git. A clone never copies it; an unpacked archive can. git refuses
  repositories you do not own. With `core.fsmonitor=true` in your config, a
  read starts git's fsmonitor daemon, which creates `.git/fsmonitor--daemon/`
  and an `.ipc` entry in the repository.
- `e`, `E` and `b` hand the file to your editor, VS Code or browser; an HTML
  file runs its scripts there. `gh` uses your GitHub login. A hostile `git`,
  `gh`, editor or herdr is beyond what codeMap can defend.
- The popups show file contents, secrets included.
  <!-- placeholder (e): final wording to come with the fix -->
  Reads for display take only regular files, following a link to one, up to
  a fixed size; FIFOs, devices and larger files are refused. So a link in the
  repository to a regular file outside it is still shown, in the Files
  preview, untracked contents in Status and Review, and Customisations.
  Blame does not follow links.
- Outside Status and Branches, or without bracketed paste, a paste arrives as
  key presses; in Review a pasted `P` sends the draft.
- Snapshots copy untracked files git does not ignore, such as a `.env`
  missing from `.gitignore`, into the state directory.

## Scope

In scope: a break of any promise above, plus a crash, hang or runaway memory
from repository content, or a hole in `install.sh` or the release
provenance. Out of scope: the known limits above; attacks that need a
hostile program on your `PATH`, a hostile herdr, or write access to your
configuration or state directory; bugs in git, `gh` or a dependency that
codeMap does not make worse. Vulnerabilities in herdr itself go to
[herdr's security process](https://github.com/herdrdev/herdr/security).

# Contributing to codeMap

Thanks for helping. Bug reports, fixes and documentation are all welcome. For a larger change, open an issue first so we can agree on
the approach before you write it.

By contributing you agree that your work is licensed under the
[MIT License](LICENSE), and to follow the [Code of Conduct](CODE_OF_CONDUCT.md).

## Development setup

You need:

- **Rust**: `rust-toolchain.toml` selects stable with rustfmt and clippy, and
  rustup installs it on first use. The minimum supported version is 1.90
  (`rust-version` in `Cargo.toml`).
- **A C compiler**, for the tests only: `tests/no_comments.rs` finds comments
  with tree-sitter, whose grammars are C. Xcode's command line tools on macOS;
  `gcc` or `clang` on Linux.
- **git** on `PATH`: codeMap and its tests run it.
- **herdr 0.9.0 or newer**, only to try the plugin inside herdr.

```sh
git clone https://github.com/Jenish-Shobhit/codeMap
cd codeMap
cargo build
cargo run -- .          # codeMap on its own source, outside herdr
```

`cargo run -- --help` lists the subcommands. `codemap doctor` prints where
codeMap looks for herdr's socket, config, theme and state.

## Checks

CI runs these on Linux and macOS. Run them before you open a pull request:

```sh
cargo fmt --all --check
cargo clippy --all-targets --locked -- -D warnings
cargo test --locked
RUSTDOCFLAGS="-D warnings" cargo doc --no-deps --locked
```

CI also runs the test suite on Rust 1.90, `cargo deny check` (deny.toml),
actionlint and zizmor on the workflows, `shellcheck install.sh`, the fuzz
targets (see [Fuzzing](#fuzzing)), and checks that the screenshots in
`docs/assets/` are current. If you change `install.sh`, run
`shellcheck install.sh` and `cargo test --test install`. A last job,
`CI gate`, passes only when every other job passed; it is the check `main`
requires.

## Tests

| File | What it covers |
| --- | --- |
| `tests/views.rs` | golden frames of every view and their states, colours and keys; on every page and pane, every key its `?` box lists does something and every other plain key does nothing, and a key held with `alt` or `ctrl` does nothing unless the box lists it (the keys are read from the tables the box is drawn from, `src/ui/help.rs`) |
| `tests/git_store.rs`, `tests/hook.rs` | turn diffs from checkpoints, the side store writing nothing into the repository, the graph, worktrees, the hook |
| `tests/git_status.rs` | what Status reads as staged, not staged and untracked, that reading it leaves `.git` untouched, and that many reads at once each see the same index |
| `tests/git_worktree.rs` | the worktrees of a repository with their branch, upstream, locked and missing states and uncommitted changes, the agents herdr lists placed in them, and that reading them writes into none |
| `tests/git_write.rs` | staging, unstaging and discarding files and single hunks, commits and the ways they fail, each on a temporary repository |
| `tests/git_history.rs` | the history of one file across a rename, names with spaces, glob characters, a leading dash and accents passed literally, the per-file diff of each commit, files with no commits, which commits a branch on `origin` holds, whole commit messages, the kinds of refs, and all branches against only the current one |
| `tests/git_graph.rs` | the commit tree: thousands of random histories (merges, octopus merges, forks, roots, cut lists, duplicate and backward parents) drawn at every width with each line meeting the next row and each lane leading to the commit's parents, fixed shapes drawn as text, and a real repository with an octopus, an orphan branch and a side branch |
| `tests/git_blame.rs` | blame read from real repositories: several commits and authors, each line's number in the commit that last changed it, lines not committed yet, renames, tabs, CRLF, wide characters, control characters in authors and subjects, awkward file names, the files with nothing to blame, that nothing in the output reaches git as an option, and that reading writes nothing |
| `tests/git_branch.rs` | listing branches against a local bare `origin`, the default branch, switching, creating, merging and deleting, and the count of commits a deletion would lose |
| `tests/gh.rs` | reading pull requests: fixture JSON, and a fake `gh` that prints it, fails, prints something else or outlives the timeout |
| `tests/manifest.rs` | `herdr-plugin.toml` against herdr 0.9.0's link rules |
| `tests/pty.rs` | the real binary on a pseudo-terminal: keys, Esc, first-paint time, staging and committing a file, a long commit message scrolled, edited at its caret and committed byte for byte, creating and deleting a branch, jumping to another worktree and back, scrolling the Files preview sideways and wrapping it, `o` on a script answered no, `b` with no browser named (it asks and then runs the opener away from a Mac, and hands the file to Chrome on a Mac), reading a file in Customisations, scrolling it and finding an entry by name, and a blame scrolled sideways, wrapped and opened on its line's commit; every key the `?` box lists, pressed on every page and pane of the real binary; keys held with `alt` or `ctrl` sent to every page in the forms terminals use, and `esc` sent alone or in one write with a key; and `ctrl c` typed while an outside editor runs, which reaches the editor and not codeMap |
| `tests/install.rs` | `install.sh` run with `sh` (and `dash` when installed) against a fake release built in a temporary directory, a fake `herdr` and a fake `uname` first on `PATH` (the real `herdr` is never reachable), and temporary `HOME` and XDG directories: install, update, foreign and unreadable plugin listings, checksums, unsafe archives, install folders, interrupts during the relink, `--keys`, `--uninstall`, a script cut at every byte of its last line, and that the script has no comments |
| `tests/syntax.rs` | the colours of the Files preview: a real-looking sample of every language, strings and comments left open at the end of a file, Rust lifetimes and nested comments, `#` and `//` inside strings and links, JSX, wide and combining characters, CRLF, empty files, spans that fit their line for any text, and lines of 100,000 characters and files of 512 KB coloured in time |
| `tests/no_comments.rs` | no comments anywhere in our Rust or Python code, the fuzz targets included |

No test runs the real `gh` or touches the network. The Branches tab takes the
program to run from `Options::gh`, which `settings::options` fills from
`CODEMAP_GH`. Tests pass a path that does not exist (`no_gh()`), or a shell script they
write into a temporary directory (`fake_gh`, `gh_printing` in
`tests/common/mod.rs`); the pseudo-terminal helper sets `CODEMAP_GH` the same
way for the binary it starts. No test starts a real application either: view
tests only look at the action a key returns, the pseudo-terminal helper sets
`CODEMAP_OPENER`, `CODEMAP_BROWSER` and `EDITOR` to programs that do not
exist, and the tests of `o`, of the editor and of every key in the box point
them at scripts that record their arguments, with `code`, `open`,
`xdg-open`, `pbcopy`, `wl-copy` and `xclip` put first on `PATH` the same
way, so no key opens an editor, a browser, GitHub or the file manager, or
touches your clipboard.

The test of every key in the box rehearses each pane in-process first
(`tests/common/keys_box.rs`): it presses the listed keys in a fixed order of
their own, never the order the box lists them in, so moving a line in the box
changes no key it presses. It tries the ones that did nothing again after keys
that did something, opens the pane again when a key leaves it, and keeps the
screen before and after each key. For any key still left, it walks the
pane's own keys and, at every screen the walk changes, tries each key still
left there, so the walk needs only to reach a screen where a key acts, not to
pick that key at that moment. The pseudo-terminal test then puts the repository back as it was
before the rehearsal, at the same paths, and sends the same keys in the same
order to the real binary. It sends a key only once the real screen is the
screen the rehearsal pressed it on, and then waits for the screen the
rehearsal saw next, for the popup to come back from the editor, for the stub
a key runs, or for the popup to close; a popup that shows anything else for a
minute fails with both screens. Everything codeMap takes from its
environment (the browser, the opener, the editor, `HOME` and the config
folder, the state folder, `gh`, the theme and the platform's rules) comes
through `Settings::read` and `settings::options` in `src/settings.rs`: the
binary passes them its own environment, and the rehearsal passes them the
very variables the popup is started with (`as_the_popup_reads_it` in
`tests/common/pty.rs`), so on Linux and on a Mac both take the same path
for `b`, `o` and every other key, and both write a path under the popup's
home as `~/`. A question that only one platform asks is answered with `esc`
in the rehearsal, and so in the popup too. The popup runs with `TZ=UTC` and
the rehearsal's clock is set to the real time, so dates and ages match.
Nothing waits on a timer, so a slow machine only makes the test slower:
`CODEMAP_TEST_SLOW_GIT_MS=400 cargo test --test pty` puts a `git` that sleeps
400 ms before each command first on the popup's `PATH`. `esc` is sent as
`CSI 27 u`, which cannot run into the next key as a lone escape byte can.

### Snapshot tests

`tests/views.rs` renders each view through ratatui's `TestBackend` and compares
the frame with a golden file in `tests/snapshots/`. When a change to the UI is
intended:

```sh
UPDATE_SNAPSHOTS=1 cargo test --test views
git diff tests/snapshots/
```

Read the diff before you commit it: it is the review of what users will see.
A failing comparison writes `<name>.txt.new` next to the golden file (ignored
by git).

### Screenshots

The images in `docs/assets/` are rendered from the same code:

```sh
cargo run --example screenshots             # rewrites docs/assets/*.svg
cargo run --example screenshots -- --text   # also prints each frame
```

If your change alters a view, regenerate them and commit the result; CI fails
when they are stale.

The README's hero image, `docs/assets/herdr.svg`, is a capture of a real herdr
client, so it needs herdr installed and CI does not check it:

```sh
cargo build --release
cargo run --example screenshots -- --herdr
```

It runs a throwaway herdr session whose `HOME` and XDG directories live in
`/tmp/cmtest-shot-<pid>`, registers codeMap only there, and removes it all
afterwards. It refuses to write an image that shows your user or host name.

### Ignored tests

Some tests are `#[ignore]` because they need a release build, time, or a herdr
server:

```sh
cargo test --release --test perf -- --ignored --nocapture        # history of 2,000 commits, 512 KB previews in colour, a diff of 20,000 lines
CODEMAP_BIN=target/release/codemap \
  cargo test --test pty smoke -- --ignored --nocapture           # codeMap on its own repository
```

`drive` in `tests/pty.rs` is a tool for looking at real screens: it starts the
binary on a pseudo-terminal, presses the keys you name and prints the screen
as text. Try a change on a repository of your own making with it:

```sh
DRIVE_ARGS="--view status /tmp/some-repo" DRIVE_SIZE=120x30 DRIVE_QUIET=1 DRIVE_LAST=1 \
  DRIVE_KEYS='j|<tab>|l|<show>|w|<show>' cargo test --test pty drive -- --ignored --nocapture
```

`DRIVE_ARGS` are the arguments to `codemap`. `DRIVE_KEYS` are keys between `|`:
a named key (`<esc>` `<enter>` `<tab>` `<bs>` `<space>` `<up>` `<down>`
`<left>` `<right>` `<home>` `<end>` `<pgup>` `<pgdn>`, `<C-d>` for any control
key, `<bar>` for `|`), `<show>` to print the screen there, or text to type.
`DRIVE_SIZE` is the terminal (`164x34` by default), `DRIVE_PAUSE` how long
the screen must stay still, at the start and after each key, before it is
read, in milliseconds (450). `DRIVE_QUIET` prints only at `<show>`
and after the last key, `DRIVE_LAST` the screen once the popup has ended, and
the line `===== ended: clean (exit 0)` tells a clean end from an error. A
variable `DRIVE_ENV_<NAME>` sets `NAME` for the binary. The editor,
`CODEMAP_OPENER`, `CODEMAP_BROWSER`, `code` and `open` are programs that do
nothing unless you name others that way, so no key opens anything real. Keys
that write (`space`, `c`, `x`, `n`, `m`, `D`, `enter` on a branch or a
worktree) write to the repository you name.

### Fuzzing

`fuzz/` holds [cargo-fuzz](https://github.com/rust-fuzz/cargo-fuzz) targets
for every parser of text codeMap does not control: the output of `git diff`,
`git log`, `git blame`, `git for-each-ref` and `git worktree list`, `gh`'s
JSON and error messages, herdr's config and events, the files the
Customisations popup reads, file names in the Files tree, the width helpers,
the colouring of any file in the Files preview (`syntax`, which checks
that every colour fits its line in every language), the kind and picture size
of a file that is not text (`picture`), how the preview cuts and wraps a
long line and where a caret stands in a wrapped line (`layout`), the words a diff marks as changed between a removed and
an added line (`words`), the branch, upstream and last commit read for
the Status tab (`tip`), and which of the names git lists a write key may act
on (`names`). It is a crate of its own,
outside the root package, and needs a
nightly compiler. CI pins the same nightly and cargo-fuzz version (the
`fuzz` job in `.github/workflows/ci.yml`):

```sh
rustup toolchain install nightly-2026-08-21 --profile minimal
cargo install cargo-fuzz --version 0.13.2 --locked
cargo +nightly-2026-08-21 fuzz list
cargo +nightly-2026-08-21 fuzz run diff fuzz/corpus/diff fuzz/seeds/diff -- -max_total_time=120
```

`fuzz/seeds/<target>/` is the small committed seed corpus; what the fuzzer
learns goes into `fuzz/corpus/` and a crash into `fuzz/artifacts/`, both
ignored by git. CI runs each target for ten seconds on every pull request and
for three minutes in the weekly run, and uploads the failing inputs. When a
target finds a crash, fix it with a unit test in the normal suite that uses
the failing input, so `cargo test` guards it without the fuzzer; replay one
input with `cargo +nightly-2026-08-21 fuzz run <target> <file>`. Keep the
seeds free of private code, paths and names.

### Live tests against herdr

`tests/live_herdr.rs` drives a real herdr server. Run it only against a
throwaway server with its own config and state directories, never your own
session. The test refuses any socket outside a `cmtest-*` directory.

```sh
B=$(mktemp -d /tmp/cmtest-XXXX); mkdir -p "$B/cfg" "$B/state"
env -u HERDR_SOCKET_PATH -u HERDR_ENV \
  XDG_CONFIG_HOME="$B/cfg" XDG_STATE_HOME="$B/state" SHELL=/bin/sh \
  herdr --session cmtest-live server &
CODEMAP_LIVE_SOCKET="$B/cfg/herdr/sessions/cmtest-live/herdr.sock" \
  cargo test --test live_herdr -- --ignored --nocapture
```

Stop the throwaway server when you are done (`kill %1`) and delete `$B`.

## Trying the plugin in herdr

Build first: `herdr plugin link` does not run the manifest's build step.

```sh
cargo build --release
herdr plugin link "$PWD"
```

To keep it out of your everyday setup, link it inside a throwaway herdr whose
`XDG_CONFIG_HOME` and `XDG_STATE_HOME` point at a temporary directory, as in
the live tests above.

`herdr plugin log list --plugin dev.codemap` shows each action and hook run
with its output.

## Commits and pull requests

`main` changes only through pull requests, for everyone, maintainers
included. A pull request can merge when:

- the `CI gate` and `PR title` checks are green on its latest commit;
- the branch is up to date with `main` (use **Update branch**, or
  `gh pr update-branch`);
- every review conversation is resolved.

Pull requests are squash-merged, so `main` has one commit per pull request,
signed by GitHub, and the pull request title becomes its message. **Enable
auto-merge** (`gh pr merge --auto --squash`) to merge as soon as the checks
pass. Force pushes and deletion of `main` are blocked, and release tags
(`v*`) cannot be moved or deleted.

- Title the pull request as a
  [Conventional Commit](https://www.conventionalcommits.org/): `feat:`,
  `fix:`, `docs:`, `test:`, `refactor:`, `perf:`, `build:`, `ci:`, `chore:`,
  with an optional scope, as in `fix(changes): keep the gutter visible`. The
  `PR title` check enforces it.
- Write commits the same way, and keep each to one logical change that builds
  and passes the tests.
- No comments in code: no `//`, `/* */`, `///` or `//!` in Rust, no `#`
  comments or docstrings in Python. Let names, types and tests carry the
  meaning; put explanation in the commit message, the pull request, the docs
  or a project skill. `tests/no_comments.rs` fails the build on any comment in
  `src/`, `tests/`, `examples/`, `scripts/` or `fuzz/` (`tests/fixtures/` is
  exempt).
- Add a line under `## [Unreleased]` in [CHANGELOG.md](CHANGELOG.md) for
  anything a user would notice.
- Behaviour changes come with a test. UI changes come with updated snapshots
  and screenshots.
- Keep the documentation true to the code. README.md is a short landing page;
  the reference lives in `docs/`: install, keys, usage of each popup and tab,
  how it works with what codeMap writes, and the FAQ. Update the page that
  describes what you changed.
- Keep examples, fixtures and screenshots free of private code, paths and
  names.
- Do not change action ids, pane ids, event hooks or command paths in
  `herdr-plugin.toml` without discussing it first: people's key bindings refer
  to them.

## Releases

A pushed `vX.Y.Z` tag runs `.github/workflows/release.yml`, which publishes
the GitHub release. Release tags cannot be moved or deleted, so a tag that
goes wrong uses up its version number. Rehearse the release on `main`
before you push one.

To try a change to the release workflow itself, dry-run it on its branch
before you merge it: `gh workflow run release.yml --ref <branch>`. A dry run
does everything a release does except publish and sign: it checks that
`Cargo.toml`, `herdr-plugin.toml` and `Cargo.lock` agree, builds the four
archives, installs each with `install.sh` on its own platform against a fake
herdr and runs the binary, and renders the notes into the run's summary. It
creates no tag, release or attestation, and the archives, `install.sh` and
the notes are attached to the run as artifacts. (`gh workflow run` needs the
workflow on `main` with its `workflow_dispatch` trigger.)

1. **Release pull request.** On a branch, set `version` to `X.Y.Z` in
   `Cargo.toml` and `herdr-plugin.toml`, run `cargo update -p codemap` (it
   changes only codeMap's own line in `Cargo.lock`) and
   `cargo update -p codemap --manifest-path fuzz/Cargo.toml` (the same line
   in `fuzz/Cargo.lock`), and move the notes under
   `## [Unreleased]` into a new `## [X.Y.Z] - YYYY-MM-DD` section of
   `CHANGELOG.md`, leaving `## [Unreleased]` empty above it. Update the
   compare links at the bottom of the changelog. Title the pull request
   `chore(release): vX.Y.Z` and merge it.
2. **Rehearsal.** Once the pull request has merged, run the workflow on
   `main` with the attestation turned on:

   ```sh
   gh workflow run release.yml --ref main -f attest=true
   gh run watch
   ```

   This is a dry run that also signs build provenance for the archives and
   `install.sh` and checks it exactly as the tag run will. `prepare`, the
   four `build` jobs, the four `smoke-test` jobs and `attest` must be green;
   only `release` is skipped. In the summary, read the notes (they say if
   `vX.Y.Z` already exists, or if they came from `[Unreleased]` because the
   dated section is missing) and note the commit the run built; download
   the artifacts to look at the archives. A rehearsal leaves a public,
   permanent attestation that this workflow on `main` built those files. It
   publishes nothing else, and the attestation can be removed from the
   repository's list under Actions → Attestations. `attest=true` does
   nothing on any other branch.
3. **Tag the commit the rehearsal built**, not whatever `main` is by then.
   If `main` has moved since, rehearse again on the new commit first.

   ```sh
   git fetch origin
   git tag -a vX.Y.Z <sha> -m "codeMap vX.Y.Z"
   git push origin vX.Y.Z
   ```

4. **What the workflow does.** `prepare` checks that the tag equals the
   version in the three files and that `CHANGELOG.md` has its section, and
   renders the notes; `build` makes the four archives and their `.sha256`
   files; `smoke-test` installs each one with `install.sh` as above;
   `attest` signs build provenance for the archives and `install.sh` and
   checks that the bundle verifies; only then does `release` publish the
   release with the archives, the checksums, `install.sh`,
   `install.sh.sha256` and the bundle `codemap-vX.Y.Z.intoto.jsonl`.
5. **Check the result.** On the release page, the eleven files are there and
   the notes read right. Then, in an empty folder:

   ```sh
   gh release download vX.Y.Z -R Jenish-Shobhit/codeMap
   shasum -a 256 -c ./*.sha256
   for f in ./*.tar.gz install.sh; do gh attestation verify "$f" -R Jenish-Shobhit/codeMap; done
   ```

   and install it on your own machine with the one-command install.
6. **If a job fails.** Before `release` runs nothing is published: fix the
   cause, and if it was transient (a runner, the network, Sigstore), use
   **Re-run failed jobs** on the same run. A re-run uses the workflow file
   and the code at the tag, so a mistake in either cannot be fixed under
   that tag: merge the fix, bump to the next patch version and release that
   instead; the unused tag stays. If `release` itself fails, re-run it: it
   finds a release that is already there, replaces its files and notes, and
   publishes it if it was left a draft.

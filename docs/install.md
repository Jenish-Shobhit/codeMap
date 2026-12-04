# Install

[README](../README.md) · [Docs](README.md) · **Install** · [Keys](keys.md) · [Usage](usage.md) · [How it works](how-it-works.md) · [Troubleshooting](troubleshooting.md) · [Roadmap](roadmap.md)

## Quick path

```sh
curl -fsSL https://github.com/Jenish-Shobhit/codeMap/releases/latest/download/install.sh | sh -s -- --keys
herdr server reload-config
```

The first line installs the prebuilt codeMap and adds the
[default bindings](keys.md#the-default-bindings) to herdr's config; the
second loads them into the running herdr. Then focus an agent's pane and
press ⌃⌥M (Control+Option+M on a Mac, Ctrl+Alt+M elsewhere). The rest of this
page explains what the script does and the other ways to install.

## Requirements

- [herdr](https://herdr.dev) 0.9.0 or newer, on macOS or Linux.
- `git` on your `PATH`; the Branches tab needs git 2.23 or newer.
- Optional: [`gh`](https://cli.github.com), signed in, for the pull requests
  and CI marks in the Branches tab. Without it the tab shows everything else.
- To install from GitHub, herdr builds codeMap with `cargo`, which needs Rust
  1.90 or newer ([rustup](https://rustup.rs)) and the linker it uses: Xcode's
  command line tools on macOS, `gcc` or `clang` on Linux. The
  [one-command install](#one-command-install) and the
  [prebuilt binaries](#prebuilt-binaries) need neither.
- For the ⌃⌥M key, a terminal that sends it; see
  [⌃⌥M and the Kitty keyboard protocol](keys.md#m-and-the-kitty-keyboard-protocol).

## One-command install

The installer ships with codeMap's releases from v0.2.0 on.

```sh
curl -fsSL https://github.com/Jenish-Shobhit/codeMap/releases/latest/download/install.sh | sh
```

This installs a prebuilt codeMap on macOS (Apple silicon or Intel) or Linux
(x86_64 or arm64), with no Rust and no compiler. The script:

1. Picks the archive for your machine from `uname -s` and `uname -m`. On any
   other system it stops and points you at the [GitHub install](#from-github).
2. Checks that `herdr` and `curl` are on your `PATH`, and asks
   `herdr plugin list` whether `dev.codemap` is installed already (see below).
3. Finds the latest release by following the `releases/latest` redirect: no
   GitHub API, no token.
4. Downloads the archive and its `.sha256` file with `curl` into a temporary
   directory and checks the SHA-256 with `sha256sum` or `shasum`. If the sum
   is wrong or missing, or neither tool is there, it stops and installs
   nothing.
5. Refuses the archive unless it holds exactly one folder,
   `codemap-<tag>-<target>/`, of plain files and folders, with a
   `herdr-plugin.toml` for `dev.codemap` and an executable
   `target/release/codemap` inside.
6. Checks `herdr --version` against the manifest's `min_herdr_version`.
7. Moves the folder to `~/.local/share/codemap/versions/<tag>` (under
   `$XDG_DATA_HOME` when that is set), next to a `.codemap-install` marker
   file, and links it with `herdr plugin link`. Only then does it delete
   older versions in `versions/`.
8. Prints the default [key bindings](keys.md) for the actions that version
   declares, where your config is, the commands that check and load it, and
   the Mac names of the keys. A release without one of the four actions gets
   no key for it, and the script says so. With `--keys` it adds the bindings
   instead (see below).

It needs no `sudo`. It writes in its install folder, creating it and any
missing parent folders, and in a temporary directory that is removed when it
exits. With `--keys` it also changes herdr's config and writes a backup of it
next to it. If an install fails, the script removes what it put in the
install folder.

Pass options after `sh -s --`, as in
`curl -fsSL .../install.sh | sh -s -- --keys`:

| Option | Environment | What it does |
| --- | --- | --- |
| `--version v0.2.0` | `CODEMAP_VERSION` | install that release instead of the latest |
| `--dir DIR` | `CODEMAP_INSTALL_DIR` | install into `DIR` instead of `~/.local/share/codemap`: an absolute path, not `/` or your home directory, to a new or empty folder or one this script made |
| `--keys` | | also add the default key bindings to herdr's config |
| `--force` | | replace a `dev.codemap` that this script did not install |
| `--uninstall` | | unlink codeMap from herdr and remove what this script installed; only `--dir` goes with it |
| `--help` | | print the options |
| | `CODEMAP_RELEASES_URL` | download from another release URL, anything `curl` reads, such as a `file://` URL (the tests use one) |

**An existing codeMap.** If `herdr plugin list` shows a `dev.codemap` that
this script linked from its own `versions/` folder, the script replaces it:
that is an update. If `dev.codemap` came from `herdr plugin install` or is
linked from somewhere else, such as a clone you build yourself, the script
stops, says where it comes from and prints the command that removes it
(`herdr plugin uninstall dev.codemap` or `herdr plugin unlink dev.codemap`).
With `--force` it replaces it: a linked `dev.codemap` is relinked to the new
folder, which leaves the other folder's files where they are, and a GitHub
install is first removed with `herdr plugin uninstall dev.codemap`. If the
script cannot read what `herdr plugin list` prints, it stops and installs
nothing, even with `--force`.

**`--keys`.** The script finds herdr's config the way herdr does
(`$HERDR_CONFIG_PATH`, else `$XDG_CONFIG_HOME/herdr/config.toml`, else
`~/.config/herdr/config.toml`) and adds the
[default bindings](keys.md#the-default-bindings) for those actions the
installed version declares. It skips an action that already appears anywhere
in the config, and a key that the config already binds, saying which line
binds it. It sees only what is written in that file. It prints `added`,
`kept` or `skipped` for each action, and for a skipped one the hint to pick a
free key. If there is nothing to add, it writes nothing. Otherwise it stops
without a change if the config is not writable or `herdr config check`
already reports problems, copies the config to
`config.toml.codemap-backup-<date>-<time>`, appends the new bindings and runs
`herdr config check` again; if that fails it puts the backup back. Run
`herdr server reload-config` afterwards.

**Updating.** Run the same command again. The download, the checks and the
unpacking happen before herdr is touched. Then one `herdr plugin link`
points `dev.codemap` at the new version; herdr replaces the old link in
place, so there is no moment with nothing linked, and the script ignores
Ctrl-C while it runs. If herdr refuses the new version, the script removes it
and the old one stays linked. Older versions are deleted only after the new
one is linked.

**Uninstalling.** `--uninstall` unlinks `dev.codemap` if this script
installed it (a `dev.codemap` from anywhere else stays), then removes
`versions/` and the `.codemap-install` marker from the install folder, and
deletes the folder if nothing else is left in it. Add `--dir DIR` if you
installed with one. If `herdr plugin unlink` fails, the script removes
nothing and shows herdr's message. It leaves your herdr config and codeMap's
state directory; [Removing everything](#removing-everything) covers those.

**Reading the script first.** Download it, read it, then run it:

```sh
curl -fsSLO https://github.com/Jenish-Shobhit/codeMap/releases/latest/download/install.sh
less install.sh
sh install.sh            # or: sh install.sh --keys
```

Each release that ships `install.sh` also carries `install.sh.sha256`. The
script is plain POSIX `sh`. Everything in it is a function until its last
line, `{ main "$@"; }`, which the shell reads whole before it runs any of it,
so a download cut short anywhere does nothing.

## From GitHub

```sh
herdr plugin install Jenish-Shobhit/codeMap
```

herdr previews the manifest and its build command (`cargo build --release`)
before it runs anything. Add `--ref v0.2.0` to pin a release, or `--yes` to
skip the prompt. herdr refuses to install over a linked `dev.codemap`;
unlink it first. Then [bind the keys](keys.md#the-default-bindings) and
check the plugin:

```sh
herdr plugin list                               # dev.codemap, enabled
herdr plugin action list --plugin dev.codemap   # one line of JSON with the six actions
```

To update, run `herdr plugin update dev.codemap`, or the install command
again.

## From a local checkout

```sh
git clone https://github.com/Jenish-Shobhit/codeMap
cd codeMap
cargo build --release        # `herdr plugin link` does not run build steps
herdr plugin link "$PWD"
```

The manifest runs `target/release/codemap` from the plugin directory, so
rebuild after you pull.

## Prebuilt binaries

Every [release](https://github.com/Jenish-Shobhit/codeMap/releases/latest) has
archives for macOS (`aarch64-apple-darwin`, `x86_64-apple-darwin`) and static
Linux binaries (`aarch64-unknown-linux-musl`, `x86_64-unknown-linux-musl`).
Each archive is a ready-to-link plugin directory. Extract it somewhere
permanent, since herdr runs the binary from there:

```sh
v=v0.2.0 t=aarch64-apple-darwin      # or x86_64-apple-darwin, *-unknown-linux-musl
u=https://github.com/Jenish-Shobhit/codeMap/releases/download/$v
curl -LO "$u/codemap-$v-$t.tar.gz" -LO "$u/codemap-$v-$t.tar.gz.sha256"
shasum -a 256 -c "codemap-$v-$t.tar.gz.sha256"   # sha256sum -c on Linux
tar -xzf "codemap-$v-$t.tar.gz"
herdr plugin link "$PWD/codemap-$v-$t"
```

An archive downloaded with a browser carries macOS's quarantine flag; see
[Troubleshooting](troubleshooting.md#macos-will-not-open-a-downloaded-codemap).

## Removing everything

1. Remove the plugin. If the installer put it there:

   ```sh
   curl -fsSL https://github.com/Jenish-Shobhit/codeMap/releases/latest/download/install.sh | sh -s -- --uninstall
   ```

   For a GitHub install run `herdr plugin uninstall dev.codemap`. For a
   linked folder run `herdr plugin unlink dev.codemap`, which leaves the
   files, and delete the folder yourself.
2. Delete the `[[keys.command]]` blocks for `dev.codemap.*` from herdr's
   config, and any `config.toml.codemap-backup-*` files beside it, then run
   `herdr server reload-config`.
3. Delete codeMap's state directory, which holds the turn checkpoints,
   reviewed marks and unsent comments. It is
   `~/.local/state/herdr/plugins/dev.codemap` by default;
   [`codemap doctor`](troubleshooting.md#where-to-look-first) prints it as
   `state dir`.
4. herdr keeps a config folder for each plugin after the plugin is removed,
   here `~/.config/herdr/plugins/config/dev.codemap`. codeMap writes nothing
   in it; delete it if you like.

# Troubleshooting and FAQ

[README](../README.md) · [Docs](README.md) · [Install](install.md) · [Keybindings](keys.md) · [Usage](usage.md) · [How it works](how-it-works.md) · **Troubleshooting** · [Roadmap](roadmap.md)

## Where to look first

Three commands show most problems:

```sh
herdr plugin list                                     # is dev.codemap there, and enabled?
herdr plugin log list --plugin dev.codemap --limit 5  # what herdr ran, with its output
codemap doctor                                        # what codeMap sees
```

`herdr plugin list` shows each plugin with `enabled` or `disabled`, where it
comes from (`[local:/path]` for a linked folder) and any manifest warnings.
The log lists each action and hook run as JSON, with its exit code, `stdout`
and `stderr`. `codemap doctor` prints codeMap's version, whether it runs
inside herdr, the herdr socket and server version, herdr's config file, the
theme, the editor, the state directory, and how many agents have turns in the
current repository. `codemap` is `target/release/codemap` in the plugin
folder that `herdr plugin list` shows; after the installer, that is
`~/.local/share/codemap/versions/<tag>/target/release/codemap`.

## The key does nothing

Go through these in order.

**codeMap is not installed, or is disabled.** `herdr plugin list` must show
`dev.codemap (codeMap) enabled`. If it is missing, [install it](install.md).
If it says `disabled`, run `herdr plugin enable dev.codemap`.

**The key is not bound.** herdr only runs codeMap for keys in its config.
Check with `grep -n dev.codemap ~/.config/herdr/config.toml` (`codemap doctor`
prints the config path if yours is elsewhere). If nothing is there, run the
installer again with `--keys`, or copy the block in
[Keybindings](keys.md#the-default-keys).

**herdr has not loaded the key.** After any change to the config, run
`herdr config check`, then `herdr server reload-config`. The installer's
`--keys` does not reload for you.

**The key never reaches herdr.** Run the action without the key:

```sh
herdr plugin action invoke dev.codemap.open
```

If that opens the popup, codeMap works and the key is the problem. herdr's
[Keyboard](https://herdr.dev/tui/docs/keyboard/) page says a chord that does
nothing was taken by the terminal or the desktop before herdr saw it; free it
there, or bind another chord. Also search your config for the chord, for
example `grep -n 'ctrl+alt+k' ~/.config/herdr/config.toml`: herdr's own
example of prefix-free keys uses `ctrl+alt+k` to move between panes.

**Only ⌃⌥M does nothing.** Without the Kitty keyboard protocol, ⌃⌥M reaches
herdr as ⌥⏎. See [ctrl+alt+m and the Kitty keyboard
protocol](keys.md#ctrlaltm-and-the-kitty-keyboard-protocol) for the
terminals that send it, and bind `prefix+m` in the others.

## ⌥ types a special character instead

macOS turns Option and a letter into a character such as `å` unless the
terminal sends Option as Alt. [Option as Alt](keys.md#option-as-alt) gives the
setting for Ghostty, iTerm2, Terminal.app, kitty, WezTerm and Alacritty.

## herdr runs the action but no popup opens

If the log shows the action and it did not succeed, read its `stderr`.

**A linked clone that was never built.** herdr runs
`target/release/codemap` inside the plugin folder, and `herdr plugin link`
does not build. Find the folder in `herdr plugin list` (`[local:/path]`) and
check:

```sh
ls -l /path/target/release/codemap
```

If it is not there, run `cargo build --release` in that folder. Rebuild after
every `git pull`.

**A binary for the wrong machine.** Compare `file
/path/target/release/codemap` with `uname -m`. On a Mac with Apple silicon,
`sysctl -n sysctl.proc_translated` prints `1` when the shell runs under
Rosetta; `uname -m` then says `x86_64`. The installer checks this and picks
the Apple silicon build. If you picked an archive by hand, take the one for
your machine, or use the installer.

## macOS will not open a downloaded codeMap

The release binaries are not notarised. A file that `curl` downloads, as the
installer does, carries no quarantine flag, so macOS runs it. A browser marks
its downloads with `com.apple.quarantine`. Check and clear it on the folder
you extracted:

```sh
xattr -l codemap-v0.2.0-aarch64-apple-darwin/target/release/codemap
xattr -dr com.apple.quarantine codemap-v0.2.0-aarch64-apple-darwin
```

## The installer stops with an error

Each message starts with `codemap install: error:`. It installs nothing when
it stops before linking.

- **`curl: (22)` or `(56)` `The requested URL returned error: 404`**, and
  nothing else happens: the latest release is older than v0.2.0 and has no
  `install.sh`. Use `herdr plugin install Jenish-Shobhit/codeMap` instead
  ([Install](install.md#from-github)).
- **`the SHA-256 of ... is ..., but ... .sha256 says ...`**: the download is
  not the file the release published. Run the command again; if it fails
  again, do not work around it, and open an issue.
- **`dev.codemap is already linked from /path`** or **`installed from GitHub
  by herdr`**: another codeMap is installed. Remove it with the command the
  script prints (`herdr plugin unlink dev.codemap` or
  `herdr plugin uninstall dev.codemap`), or run the script with `--force` to
  replace it.
- **`herdr 0.8.x is too old: codeMap v0.2.0 needs herdr 0.9.0 or newer`**:
  update herdr (`herdr update`) and run the script again.
- **`herdr is not on your PATH`**: install [herdr](https://herdr.dev) first.
- **`there is no prebuilt codeMap for ...`**: there is no archive for your
  system; build from source with `herdr plugin install`.
- **`... already holds files this script did not put there`**: the install
  folder is in use. Choose another with `--dir`.
- **`herdr config check already reports problems in ...`** (with `--keys`):
  fix what `herdr config check` reports, then run the script again with
  `--keys`. The config was not changed.
- **`herdr plugin unlink dev.codemap failed, so nothing was removed`** (with
  `--uninstall`): the message after it is herdr's. Fix that and run
  `--uninstall` again.

## Review shows "since HEAD", not the last turn

The foot of the file list says `no turn checkpoint yet · showing since HEAD`.
codeMap has no turn recorded for this agent in this repository. herdr runs
`codemap hook` each time an agent's status changes: a change to `working`
starts a turn and a change back to `idle`, `done` or `blocked` ends it. So the
first turn is recorded once the agent works after codeMap is installed.

Check that the hook runs: `herdr plugin log list --plugin dev.codemap
--limit 10` shows entries with `"event":"pane.agent_status_changed"` and
`stdout` such as `start <pane> turn 3 <commit>` or `end ...`. The hook
records nothing when the agent's folder is not in a git repository. Outside
herdr, Review always starts at "since `HEAD`". `s` switches between last
turn, session and since `HEAD`.

## Files shows no `M` or `A` marks

The marks follow the same scope as Review. The last turn may not have changed
a file, or the scope is "since `HEAD`" and the worktree is clean. Ignored
files are not in the tree at all. The foot of the tree names the scope after
`marks`; `s` changes it.

## Branches shows no pull requests

One line under the list says why. The usual reasons:

| Message | Check | Fix |
| --- | --- | --- |
| `gh is not installed` | `command -v gh` | install [gh](https://cli.github.com) |
| `gh is not signed in to GitHub` | `gh auth status` | `gh auth login` |
| `gh did not answer within 5 seconds` | `gh pr list` in the repository | close and open the popup again |
| `gh could not reach GitHub` | your network | close and open the popup again |
| `this repository is not on GitHub` | `git remote -v` | none; the tab works without it |

codeMap asks `gh` once each time the popup opens, the first time you show the
tab. It runs the `gh` on the `PATH` herdr gave it; `CODEMAP_GH` names another
program.

## The colours look wrong

codeMap takes its colours from `[theme]` in herdr's config. `codemap doctor`
prints the theme it uses. It shows `catppuccin` when:

- `name` is not one of herdr's 18 built-in themes;
- the config does not parse as TOML (`herdr config check` shows where);
- `auto_switch` is on and `dark_name` is not set. With `auto_switch`, codeMap
  always uses the dark theme, since it cannot see the system appearance.

## The editor does not open, or the wrong one opens

`e` runs `$VISUAL`, else `$EDITOR`, else `nvim` when it is on the `PATH`,
else `vi`. `codemap doctor` prints the one it would pick in your shell. The
popup gets its environment from herdr, so set `VISUAL` or `EDITOR` where herdr
starts (your shell profile) and start herdr again. Inside herdr the editor
opens in a split beside the agent; outside herdr, or when codeMap is pinned,
it takes over the terminal.

## `b` opens the wrong browser

On macOS `b` tries Google Chrome, then Safari. Set `CODEMAP_BROWSER` to an
application name, such as `CODEMAP_BROWSER=Firefox`. On Linux it uses
`CODEMAP_BROWSER`, else `$BROWSER`, else `xdg-open`. `B` and the other GitHub
links always use the system's default browser.

## The install fails at `cargo build`

`herdr plugin install` builds from source and needs `cargo` 1.90 or newer and
its linker on the `PATH` that herdr sees. Install them, or use the
[installer](install.md#one-command-install), which links a prebuilt binary.

## Removing everything

1. Remove the plugin. If the installer put it there:

   ```sh
   curl -fsSL https://github.com/Jenish-Shobhit/codeMap/releases/latest/download/install.sh | sh -s -- --uninstall
   ```

   Otherwise run `herdr plugin uninstall dev.codemap` for a GitHub install or
   `herdr plugin unlink dev.codemap` for a linked folder, and delete the
   folder yourself.
2. Delete the `[[keys.command]]` blocks for `dev.codemap.*` from herdr's
   config, and any `config.toml.codemap-backup-*` files beside it, then run
   `herdr server reload-config`.
3. Delete codeMap's state directory, which holds the turn checkpoints,
   reviewed marks and unsent comments. It is
   `~/.local/state/herdr/plugins/dev.codemap` by default; `codemap doctor`
   prints it as `state dir`.
4. herdr keeps a config folder for each plugin, here
   `~/.config/herdr/plugins/config/dev.codemap`, after the plugin is removed.
   codeMap writes nothing in it; delete it if you like.

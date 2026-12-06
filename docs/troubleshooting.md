# Troubleshooting and FAQ

[README](../README.md) · [Docs](README.md) · [Install](install.md) · [Keys](keys.md) · [Usage](usage.md) · [How it works](how-it-works.md) · **Troubleshooting** · [Roadmap](roadmap.md)

## Where to look first

Three commands show most problems:

```sh
herdr plugin list                                     # is dev.codemap there, and enabled?
herdr plugin log list --plugin dev.codemap --limit 5  # what herdr ran, with its output
```

`herdr plugin list` shows each plugin with `enabled` or `disabled`, where it
comes from (`[local:/path]` for a linked folder) and any manifest warnings.
The log lists each action and hook run as JSON, with its exit code, `stdout`
and `stderr`.

The third is `codemap doctor`. `codemap` is not on your `PATH`; it is
`target/release/codemap` in the plugin folder. After the installer, run:

```sh
~/.local/share/codemap/versions/*/target/release/codemap doctor
```

For any kind of install, ask herdr for the folder:

```sh
root=$(herdr plugin list --plugin dev.codemap --json | sed -n 's/.*"plugin_root":"\([^"]*\)".*/\1/p')
"$root/target/release/codemap" doctor
```

It prints codeMap's version, whether it runs inside herdr, the herdr socket
and server version, herdr's config file, the theme, the editor, the state
directory, and how many agents have turns in the current repository. The
pages below call it `codemap doctor`.

## The key does nothing

Go through these in order.

**codeMap is not installed, or is disabled.** `herdr plugin list` must show
`dev.codemap (codeMap) enabled`. If it is missing, [install it](install.md).
If it says `disabled`, run `herdr plugin enable dev.codemap`.

**The key is not bound.** herdr only runs codeMap for keys in its config.
Check with `grep -n dev.codemap ~/.config/herdr/config.toml` (`codemap doctor`
prints the config path if yours is elsewhere). If nothing is there, run the
installer again with `--keys`, or copy the block in
[Keys](keys.md#the-default-bindings).

**herdr has not loaded the key.** After any change to the config, run
`herdr config check`, then `herdr server reload-config`. The installer's
`--keys` does not reload for you.

**The key never reaches herdr.** Run the action without the key:

```sh
herdr plugin action invoke dev.codemap.open
```

If that opens the popup, codeMap works and the key is the problem. herdr's
[Keyboard](https://herdr.dev/tui/docs/keyboard/) page says a key that does
nothing was taken by the terminal or the desktop before herdr saw it; free it
there, or bind another key. Also search your config for a second binding of
the same key, for example `grep -n 'ctrl+alt+k' ~/.config/herdr/config.toml`:
herdr's own example of prefix-free bindings uses ⌃⌥K to move between panes.

**Only ⌃⌥M does nothing.** Your terminal cannot send it; see
[⌃⌥M and the Kitty keyboard protocol](keys.md#m-and-the-kitty-keyboard-protocol).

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

The header says `since HEAD · no turn checkpoint yet`, and the foot of the
Review file list says `no turn checkpoint yet · showing since HEAD`.
codeMap has no turn recorded for this agent in this repository. herdr runs
`codemap hook` each time an agent's status changes: a change to `working`
starts a turn and a change back to `idle`, `done` or `blocked` ends it. So the
first turn is recorded once the agent works after codeMap is installed.

Check, in order:

- **herdr reports no status for the agent.** The hook runs only when herdr
  sees the agent's status change. `herdr agent list` lists the agents herdr
  knows, each with its `agent_status`; if the pane is not there, herdr does
  not see an agent in it, and `herdr agent explain` says why.
- **The hook does not run, or fails.** `herdr plugin log list --plugin
  dev.codemap --limit 10` shows entries with
  `"event":"pane.agent_status_changed"` and `stdout` such as
  `start <key> turn 3 <commit>` or `end <key> turn 3 <commit>`.
- **The agent works outside a git repository.** The hook records nothing
  there.

Outside herdr, Review always starts at "since `HEAD`". `s` switches between
last turn, session and since `HEAD`.

## Files shows no `M` or `A` marks

The marks follow the same scope as Review. The last turn may not have changed
a file, or the scope is "since `HEAD`" and the worktree is clean. Ignored
files are not in the tree at all. The header names the scope, such as
`turn 3 · 2m` or `since HEAD · 1a2b3c4`; `s` changes it, and `?` says what
each mark means.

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
- `auto_switch` is on and `dark_name` is not set. herdr then uses the dark
  sibling of `name`, but codeMap does not. Set `dark_name` in `[theme]`.

With `auto_switch`, codeMap always uses `dark_name`, since it cannot see the
system's light or dark appearance.

## The editor does not open, or the wrong one opens

[Keys](keys.md#the-editor-the-browser-and-copying) gives the order in which
codeMap looks for an editor. `codemap doctor` prints the one it picks in the
environment you run it in.

Outside herdr, or when codeMap is pinned, the editor takes over the terminal
and the popup comes back when it closes. If the editor cannot start, the line
at the foot of the popup says so, such as `could not start the editor nvim: No
such file or directory (os error 2)`; if it ends with an error, the line says
`the editor nvim exited with exit status: 1`. While the editor runs, `ctrl c`
typed in the terminal goes to the editor alone: codeMap ignores it, as git
does, so an editor that leaves the keyboard to the terminal (`code -w`) can be
stopped without closing codeMap.

Inside herdr, the popup and the editor split take their environment from the
herdr server, not from your shell: herdr's
[CLI reference](https://herdr.dev/tui/docs/cli-reference/) says new panes keep
the server's environment rather than the attaching client's. So a `VISUAL` or
`EDITOR` you set after the server started does not reach codeMap, and running
`herdr` again only attaches to the same server. It takes effect once the
server starts again with it set. Stopping the server (`herdr server stop`)
ends every pane and agent in it; herdr restores the layout afterwards, not
the running programs. codeMap has no setting of its own for the editor.

## `b` opens the wrong browser

Set `CODEMAP_BROWSER`: on macOS to an application name, such as `Firefox`, and
on Linux to a program. [Keys](keys.md#the-editor-the-browser-and-copying)
gives the order codeMap tries without it. `B` and the other GitHub links
always use the system's default browser. Like `VISUAL`, the variable comes
from the herdr server's environment (see above).

## The install fails at `cargo build`

`herdr plugin install` builds from source and needs `cargo` 1.90 or newer and
its linker on the `PATH` that herdr sees. Install them, or use the
[installer](install.md#one-command-install), which links a prebuilt binary.

## Removing everything

[Install](install.md#removing-everything) lists every step, including where
the state directory is.

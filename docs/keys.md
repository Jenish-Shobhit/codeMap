# Keybindings

[README](../README.md) · [Docs](README.md) · [Install](install.md) · **Keybindings** · [Usage](usage.md) · [How it works](how-it-works.md) · [Troubleshooting](troubleshooting.md) · [Roadmap](roadmap.md)

## The default keys

codeMap declares six herdr actions. These are the bindings `install.sh`
prints, and adds with `--keys`. To add them by hand, put them in
`~/.config/herdr/config.toml`:

```toml
[[keys.command]]
key = "ctrl+alt+m"
type = "plugin_action"
command = "dev.codemap.open"
description = "codeMap: what the focused agent changed"

[[keys.command]]
key = "ctrl+alt+e"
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

Then check the config and load it into the running herdr:

```sh
herdr config check
herdr server reload-config
```

| On a Mac | herdr chord | Action | Opens |
| --- | --- | --- | --- |
| ⌃⌥M | `ctrl+alt+m` | `dev.codemap.open` | Git popup, Review |
| ⌃⌥E | `ctrl+alt+e` | `dev.codemap.files` | Files |
| ⌃⌥K | `ctrl+alt+k` | `dev.codemap.customisations` | Customisations |
| ⌃⌥G | `ctrl+alt+g` | `dev.codemap.git` | Git popup, Status |

Two more actions have no default key: `dev.codemap.changes` opens the Git
popup on Review, as `dev.codemap.open` does, and `dev.codemap.history` on
History. Inside the Git popup, `4` shows the branches and `5` the worktrees.

Any free chord works. herdr's own example of prefix-free keys uses
`ctrl+alt+k` for `focus_pane_up`; if you use that, give Customisations
another key.

## On a Mac

herdr's config and this page name the keys like this:

| Mac key | Symbol | In herdr's config | On this page |
| --- | --- | --- | --- |
| Control | ⌃ | `ctrl` | `⌃` |
| Option | ⌥ | `alt` | `⌥` |
| Shift | ⇧ | `shift` | an uppercase letter: `A` is ⇧A |
| Command | ⌘ | `cmd` or `super` | not used |
| Return | ⏎ | `enter` | `⏎` |
| Escape | ⎋ | `esc` | `⎋` |
| Delete | ⌫ | | `⌫` |
| Tab | ⇥ | `tab` | `tab` |

So `ctrl+alt+m` is Control+Option+M, written ⌃⌥M.

### Option as Alt

herdr's [Keyboard](https://herdr.dev/tui/docs/keyboard/) page says `ctrl+alt`
chords are not affected by the way macOS turns Option and a letter into a
special character, which blocks plain `alt` chords. If a ⌃⌥ chord still types
a character or does nothing, or you bind plain `alt` chords, set your terminal
to send Option as Alt:

- **Ghostty:** `macos-option-as-alt = true` in the config file, or `left` or
  `right` for one Option key. The default depends on the keyboard layout:
  `true` for U.S. Standard and U.S. International, `false` for the others.
  Ghostty treats an Option chord that gives no printable character, such as
  `alt+ctrl+a`, as Alt whatever this setting says.
- **iTerm2:** in the profile's Keys settings, set Left Option Key (and Right
  Option Key, if you want) to "+Esc". The documentation does not give the
  default.
- **Terminal.app:** Terminal > Settings > Profiles, choose the profile, then
  Keyboard, and select "Use Option as Meta key".
- **kitty:** `macos_option_as_alt both` in `kitty.conf`, or `left` or
  `right`. The default is `no`. Restart kitty; reloading the config does not
  change this setting.
- **WezTerm:** by default the left Option key is Alt and the right one types
  special characters. For both as Alt, set
  `config.send_composed_key_when_right_alt_is_pressed = false`
  (`config.send_composed_key_when_left_alt_is_pressed` is `false` already).
- **Alacritty:** `option_as_alt = "Both"` under `[window]`, or `"OnlyLeft"` or
  `"OnlyRight"`. The default is `"None"`.

### ctrl+alt+m and the Kitty keyboard protocol

In the old terminal encoding, ⌃M is the same byte as Return, and ⌥ puts an
Escape in front of the key. So without the Kitty keyboard protocol, ⌃⌥M
reaches herdr as ⌥⏎ and does not open codeMap. ⌃⌥E, ⌃⌥K and ⌃⌥G do not have
this problem.

The [protocol's page](https://sw.kovidgoyal.net/kitty/keyboard-protocol/)
lists the terminals that support it, among them Ghostty, kitty, iTerm2,
WezTerm and Alacritty. ⌃⌥M is known to work in Ghostty. WezTerm needs
`enable_kitty_keyboard = true`, which is `false` by default. In iTerm2,
programs can change how keys are reported only while "Apps can change how
keys are reported" is on. Terminal.app is not on the list.

In a terminal without the protocol, bind `dev.codemap.open` to a chord any
terminal can send, such as `prefix+m`:

```toml
[[keys.command]]
key = "prefix+m"
type = "plugin_action"
command = "dev.codemap.open"
description = "codeMap: what the focused agent changed"
```

## Inside a popup

The popup takes every key while it is open: nothing reaches herdr or the agent
until it closes. `?` lists the keys of the popup that is open.

| Keys | Where | Action |
| --- | --- | --- |
| `?` | everywhere | show the keys of this popup; `j` `k` scroll them, `?`, `q`, `⎋` or `⏎` hide them |
| `q` | everywhere | close |
| `⎋` | everywhere | step back: out of a commit diff, a blame or a file's history, a line selection in Review, or the body of Files or Status; otherwise close |
| `⌃C` | everywhere | close, even while you type |
| `tab` | Files, Status, Review | move between the list and the body |
| `g` `G`, `⌃D` `⌃U` | lists, Review | to the first or the last row, down or up 15 rows (10 in Customisations) |
| `e` / `E` | Files, Customisations, Status, Review | open the file at the line in the editor, in a split beside the agent / in VS Code |
| `b` / `B` | Files, Customisations, Status, Review | open the file in the browser / on GitHub |
| `y` | Files, Customisations, Status, Review | copy `path:line`, or the path when there is no line |
| `L` | Files, Customisations, Status, Review | the history of the selected file, following renames; `⎋` comes back. In Customisations, only for a file inside the repository |
| `A` | Files, Customisations, Status, Review, history of a file | blame the selected file as it is in the working tree, on the line `e` would open; `⎋` comes back. In Customisations, only for a file inside the repository |
| `s` / `a` | Files, Review | what counts as changed: last turn, the agent's session, since `HEAD` / the next agent with turns in this repository |
| `p` / `T` | inside herdr | pin codeMap as a split that follows the focused pane / open it in its own tab |
| `j` `k` | Files | move through the tree |
| `l` / `h` | Files | open a folder, or step into the preview of a file / close a folder, or go to its parent |
| `⏎` | Files | open or close a folder, or open a file in the editor |
| `j` `k`, `space`, `h` or `⌫` | Files, in the preview | scroll, page down, back to the tree |
| `/` | Files | find a file by name; `↑` `↓` pick, `⏎` go, `⎋` cancel |
| `1` `2` `3` `4` | Customisations | project, global, tools, other agents |
| `j` `k`, `h` `l`, `⏎` | Customisations | move through the list, change scope, open the file in the editor |
| `1` `2` `3` `4` `5` | Status, Review, History, Branches, Worktrees | Status, Review, History, Branches, Worktrees |
| `j` `k`, `tab`, `⎋` | Status | move through the staged and not staged files, read the selected file's diff, go back to the files |
| `]` `[` | Status, in the diff | next or previous hunk |
| `space` | Status | stage the selected file, or unstage it; in the diff, the hunk under the cursor |
| `c` | Status | open the commit box for what is staged |
| `x` | Status | discard the selected file's changes or the hunk under the cursor, or delete an untracked file, after a question only `y` confirms |
| `⏎`, `tab`, `⌃U`, `⎋` | commit box | commit (in the subject; in the body it starts a new line), switch between subject and body, clear the field, close and keep the draft |
| `j` `k`, `]` `[`, `}` `{` | Review | next or previous line, hunk, file |
| `j` `k`, `⏎` | Review, in the file list | move between files, go to the diff |
| `space` | Review | mark the hunk reviewed (kept until the hunk changes) |
| `v`, `c`, `x` | Review | select lines (`v` again or `⎋` drops the selection), comment on them, delete the comment under the cursor |
| `P` / `S` | Review | type the comments into the agent's prompt / submit them through herdr's `agent.prompt`; then the popup closes, and a pinned codeMap stays |
| `⏎` / `⎋`, `⌃U` | comment, branch name, find | save / cancel, clear the text |
| `j` `k`, `⏎` or `→` | History | move between commits, show the selected commit's diff |
| `j` `k`, `space`, `⏎` `⌫` `←` or `⎋` | History, in a diff | scroll, page down, back to the commits |
| `B` / `y` | History | open the selected commit on GitHub, once a branch on `origin` has it / copy its full sha |
| `⎋`, `e` / `E`, `b` | History of a file | go back to where `L` was pressed, open the file in the editor / in VS Code, in the browser |
| `j` `k`, `g` `G` | Blame | move by line, to the first or the last |
| `⏎`, `⌫` | Blame | show what the selected line's commit did to the file, go back to the same line |
| `B` / `y` | Blame | open the line's commit on GitHub, once a branch on `origin` has it / copy its full sha |
| `e` / `E`, `b`, `L`, `⎋` | Blame | open the file at the selected line in the editor / in VS Code, in the browser, show the file's history, go back (`⎋` closes a commit diff first) |
| `j` `k` | Branches | move between the local branches |
| `⏎` | Branches | switch to the selected branch; asks first when the agent is working in this worktree |
| `n` | Branches | name a new branch: `⏎` creates it from `HEAD` and switches to it, `⎋` cancels |
| `m` | Branches | merge the selected branch into the current one, after a question only `y` confirms |
| `D` | Branches | delete the selected branch, after a question that says what would be lost and only `y` confirms |
| `B` / `y` | Branches | open the branch's pull request, or else its page on GitHub / copy the branch name |
| `j` `k` | Worktrees | move between the worktrees |
| `⏎` | Worktrees | show the selected worktree in every tab, and follow the agent working in it |
| `r` | Worktrees | read the worktrees again |
| `e` / `E`, `y` | Worktrees | open the worktree's folder in the editor / in VS Code, copy its path |

A question goes ahead only on a plain `y`; any other key, and any pasted text,
answers no.

**The editor** is `$VISUAL`, else `$EDITOR`, else `nvim` when it is on your
`PATH`, else `vi`. Inside herdr it opens in a split beside the agent's pane
and the popup closes. Outside herdr, or when codeMap is pinned, it takes over
the terminal until you quit it. `code`, `cursor`, `zed`, `subl`, `hx` and
`helix` get the line as `path:line`; other editors get `+line path`.

**The browser** for `b` is, on macOS, the application `CODEMAP_BROWSER` names,
else Google Chrome, else Safari. On Linux it is the program `CODEMAP_BROWSER`
names, else `$BROWSER`, else `xdg-open`. `B` and the other GitHub pages open
with `open` on macOS and `xdg-open` on Linux, so they use your default browser.

**Copying** uses `pbcopy`, `wl-copy` or `xclip`, the first that works, and
otherwise asks the terminal to copy (OSC 52).

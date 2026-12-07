# Keys

[README](../README.md) · [Docs](README.md) · [Install](install.md) · **Keys** · [Usage](usage.md) · [How it works](how-it-works.md) · [Troubleshooting](troubleshooting.md) · [Roadmap](roadmap.md)

On this page a key is what you press, and a binding is the entry in herdr's
config that ties a key to one of codeMap's actions.

## Key names

| Key | Symbol | In herdr's config | Mac key |
| --- | --- | --- | --- |
| Control | ⌃ | `ctrl` | Control |
| Alt | ⌥ | `alt` | Option |
| Shift | ⇧ | `shift` | Shift |
| Command | ⌘ | `cmd` or `super` | Command |
| Return | ⏎ | `enter` | Return |
| Escape | ⎋ | `esc` | Escape |
| Backspace | ⌫ | | Delete |
| Tab | ⇥ | `tab` | Tab |

herdr's config writes a key as `ctrl+alt+m`; this page writes the same key as
⌃⌥M. The tables below write Tab as `tab`, and an uppercase letter means
Shift with that letter: `A` is ⇧A. On Linux and other keyboards, ⌥ is the Alt
key.

## The default bindings

codeMap declares six herdr actions. `install.sh` prints the following
bindings for four of them, and adds them with `--keys`. To add them by hand, put them in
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

| Key | Action | Opens |
| --- | --- | --- |
| ⌃⌥M | `dev.codemap.open` | Git popup, Review |
| ⌃⌥E | `dev.codemap.files` | Files |
| ⌃⌥K | `dev.codemap.customisations` | Customisations |
| ⌃⌥G | `dev.codemap.git` | Git popup, Status |

Two more actions have no binding: `dev.codemap.changes` opens the Git popup on
Review, as `dev.codemap.open` does, and `dev.codemap.history` on History. The
tab called Review is `changes` in the code: `dev.codemap.changes` and
`codemap --view changes` both open it.

Any free key works. herdr's own example of prefix-free bindings uses ⌃⌥K for
`focus_pane_up`; if you use that, bind Customisations to another key.

## On a Mac

### Option as Alt

herdr's [Keyboard](https://herdr.dev/tui/docs/keyboard/) page says ⌃⌥ keys
are not affected by the way macOS turns Option and a letter into a special
character, which blocks plain ⌥ keys. If a ⌃⌥ key still types a character or
does nothing, or you bind plain ⌥ keys, set your terminal to send Option as
Alt:

- **Ghostty:** `macos-option-as-alt = true` in the config file, or `left` or
  `right` for one Option key. The default depends on the keyboard layout:
  `true` for U.S. Standard and U.S. International, `false` for the others.
  Ghostty treats an Option key that gives no printable character, such as
  `alt+ctrl+a`, as Alt whatever this setting says.
- **iTerm2:** in the profile's Keys settings, set Left Option Key (and Right
  Option Key, if you want) to "+Esc".
- **Terminal.app:** Terminal > Settings > Profiles, choose the profile, then
  Keyboard, and select "Use Option as Meta key".
- **kitty:** `macos_option_as_alt both` in `kitty.conf`, or `left` or
  `right`. The default is `no`. Restart kitty; reloading the config does not
  change this setting.
- **WezTerm:** by default the left Option key is Alt and the right one types
  special characters. For both as Alt, set
  `config.send_composed_key_when_right_alt_is_pressed = false`.
- **Alacritty:** `option_as_alt = "Both"` under `[window]`, or `"OnlyLeft"` or
  `"OnlyRight"`. The default is `"None"`.

## ⌃⌥M and the Kitty keyboard protocol

In the old terminal encoding, ⌃M is the same byte as Return, and ⌥ puts an
Escape in front of the key. So without the Kitty keyboard protocol, ⌃⌥M
reaches herdr as ⌥⏎. No herdr binding uses ⌥⏎ by default, so herdr passes it
on to the pane, and codeMap does not open. ⌃⌥E, ⌃⌥K and ⌃⌥G do not have this
problem.

The [protocol's page](https://sw.kovidgoyal.net/kitty/keyboard-protocol/)
lists the terminals that implement it, among them Ghostty, kitty, iTerm2,
WezTerm and Alacritty. Two of these need a setting: WezTerm uses the protocol
only with `enable_kitty_keyboard = true` (the default is `false`), and iTerm2
lets programs change how keys are reported only while "Apps can change how
keys are reported" is on. Terminal.app is not on the list.

In a terminal that cannot send ⌃⌥M, press ⌃⌥G and then `2` for the same
Review, or bind `dev.codemap.open` to a key every terminal can send, such as
`prefix+m`:

```toml
[[keys.command]]
key = "prefix+m"
type = "plugin_action"
command = "dev.codemap.open"
description = "codeMap: what the focused agent changed"
```

`prefix` is herdr's prefix key, ⌃B unless you changed it: press it, let go,
then press `m`. Run `herdr config check` and `herdr server reload-config`
after the change. The ⌃⌥M binding can stay for the terminals that send it.

## Inside a popup

The popup takes every key while it is open: nothing reaches herdr or the agent
until it closes. Inside a popup keys are named in words, as the `?` list and
the boxes name them: `enter`, `esc`, `backspace`, `ctrl u`. No line of keys sits at the foot of a popup: `?` lists the
keys of the page that is open, and says what `tab` does there and what the
Files marks mean. A line you type, such as a `/` search, a review comment or a
new branch name, appears on the last row with its own keys while you type.

### Every popup

| Key | Action |
| --- | --- |
| `?` | show the keys of this page; `j` `k` scroll them, `?` `q` `esc` `enter` hide them |
| `q` | close |
| `esc` | step back, see below; with nothing to step back from, close |
| `ctrl c` | close, even while you type |
| `tab` or `shift tab` | in Files, Status, Review and an opened commit: switch between the list and the body |
| `p` | inside herdr: pin codeMap as a split that follows the focused pane |
| `T` | inside herdr: open codeMap in its own tab |

`esc` steps back, in this order: out of an opened commit or a commit diff, out
of a blame or a file's history, out of a line selection in Review, out of the
preview in Files or the diff in Status.

### Moving

| Key | Action |
| --- | --- |
| `j` or `↓` | down one row |
| `k` or `↑` | up one row |
| `ctrl d` / `ctrl u` | down / up 15 rows; 10 in the Customisations list |
| `PgDn` / `PgUp` | down / up 30 rows |
| `g` or `Home` | to the first row |
| `G` or `End` | to the last row |
| `space` | in the Files preview, a file read in Customisations and a commit diff in History, a file's history or blame: down 30 rows |

In the Files preview and a file read in Customisations a long line that wraps
takes several rows, and these keys move by rows, not by lines. In blame they
move the selected line, however many rows it takes.

These work in every list and diff, with three exceptions: the Customisations
list has no `PgDn` `PgUp`; the file list in Review has only `j` `k` `↑` `↓`,
`enter`, `l` and `→`; a
commit diff in a file's history has no `g` `G` `Home` `End`.

### On a file

These work on the selected file in Files, Customisations, Status and Review.
`e`, `E`, `b` and `o` also work in a file's history and in blame. In an
opened commit, `e`, `E`, `b`, `o`, `L` and `A` work on the chosen file.

| Key | Action |
| --- | --- |
| `e` | open the file at the line in your editor; inside herdr in a split beside the agent, and the popup closes |
| `E` | open it in VS Code with `code -g path:line`; needs `code` on your `PATH` |
| `b` | open it in the browser |
| `B` | open it on GitHub; only a file inside the repository |
| `o` | open the file, or the folder, in its own application; see below |
| `y` | copy `path:line`, or the path when there is no line |
| `L` | the file's history, following renames; only a file inside the repository |
| `A` | blame the file as it is in the working tree, on the line `e` would open; only a file inside the repository |

### Files

| Key | Action |
| --- | --- |
| `l` or `→` | open a folder; on a file, step into the preview |
| `h` or `←` | close an open folder; otherwise go to the parent folder |
| `enter` | open or close a folder; on a file, open it in the editor |
| `/` | find a file by name: `↑` `↓` pick, `enter` go, `esc` cancel, `ctrl u` clear |
| `s` | what counts as changed: last turn, the agent's session, since `HEAD` |
| `a` | the next agent with turns in this repository |

In the preview (`tab`, or `l` on a file):

| Key | Action |
| --- | --- |
| `l` or `→` | scroll right |
| `h` or `←` | scroll left; at the left edge, back to the tree |
| `0` / `$` | to the first column / to the end of the longest line on screen |
| `w` | wrap long lines, or stop wrapping them |
| `backspace` | back to the tree |
| `enter` | open the file in the editor at the highlighted line |

The top line of the preview says where you are on its right:
`lines 106–136 of 439`, `columns 17–114 · lines 176–206 of 318`, or
`wrapped · lines 1–18 of 143`. A muted `…` at either end of a line means it
goes on that way. Markdown and plain text start wrapped; code and
configuration do not. `w` switches the kind of file you are looking at, and
codeMap keeps that choice for every file of the same kind until it closes.
A wrapped line keeps its number on its first row only. While lines wrap,
`l`, `h`, `0` and `$` do not scroll sideways.

### Customisations

| Key | Action |
| --- | --- |
| `1` `2` `3` `4` | project, global, tools, other agents |
| `h` `l` or `←` `→` | previous, next scope |
| `enter` | open the file in the editor |
| `tab` | step into the selected file to read all of it; `tab` again comes back |
| `/` | find an entry by name: `↑` `↓` pick, `enter` go, `esc` cancel, `ctrl u` clear |

In the file (`tab`):

| Key | Action |
| --- | --- |
| `j` `k` or `↓` `↑` | scroll one row |
| `ctrl d` / `ctrl u` | down / up 15 rows |
| `space` or `PgDn` / `PgUp` | down / up 30 rows |
| `g` or `Home` / `G` or `End` | to the first line / to the last line |
| `w` | wrap long lines, or stop wrapping them |
| `l` or `→` | scroll right while lines do not wrap |
| `h` or `←` | scroll left; at the left edge, back to the list |
| `0` / `$` | to the first column / to the end of the longest line on screen |
| `enter` | open the file in the editor at the highlighted line |
| `esc` or `backspace` | back to the list |

The top line says where you are on its right: `lines 9–33 of 62`, or
`columns 17–110 · lines 9–33 of 62` once you scroll right. Only instruction,
skill, agent, command and memory files show their text; `tab` on any other
entry says so.

### Git popup

| Key | Action |
| --- | --- |
| `1` | Status |
| `2` | Review |
| `3` | History |
| `4` | Branches |
| `5` | Worktrees |

### Status

| Key | Action |
| --- | --- |
| `space` | stage the selected file, or unstage it; in the diff, the hunk under the cursor |
| `l` or `→` | in the list: step into the diff |
| `]` / `[` | in the diff: next / previous hunk |
| `c` | open the commit box for what is staged |
| `x` | discard: see below |

`x` discards what is not staged: the selected file's changes, the hunk under
the cursor, or an untracked file, which it deletes. It asks first, and only
`y` goes ahead. On a staged row it refuses and says to unstage with `space`
first; on a file that is new to the index it refuses, since there is nothing
to restore it from.

In the commit box:

| Key | Action |
| --- | --- |
| `enter` | in the subject: commit; in the body: a new line |
| `tab` or `shift tab` | switch between subject and body |
| `backspace` | delete a character |
| `ctrl u` | clear the field |
| `esc` | close the box and keep the draft |

### Review

| Key | Action |
| --- | --- |
| `]` / `[` | next / previous hunk |
| `}` / `{` | next / previous file |
| `space` | mark the hunk reviewed and go to the next hunk; on a reviewed hunk, remove the mark |
| `v` | start a line selection; `v` again or `esc` drops it |
| `c` | comment on the selected lines, or on the line under the cursor: `enter` saves, `esc` cancels, `ctrl u` clears |
| `x` | delete the comment under the cursor |
| `P` | type the comments into the agent's prompt, for you to send |
| `S` | submit the comments through herdr's `agent.prompt` |
| `s` | what counts as changed: last turn, the agent's session, since `HEAD` |
| `a` | the next agent with turns in this repository |

After `P` or `S` the popup closes; a pinned codeMap stays. In the file list
(`tab`), `j` `k` pick a file and `enter`, `l` or `→` goes to its diff.

### Long lines in a diff

These work in every diff of the Git popup: Status, Review, an opened commit,
a file's history and blame.

| Key | Action |
| --- | --- |
| `l` or `→` | scroll right, 16 columns |
| `h` or `←` | scroll left; at the left edge, go back: to the file list in Status and Review, else to the page the diff was opened from |
| `0` / `$` | to the first column / to the end of the longest line on screen |
| `w` | wrap long lines, or stop wrapping them, in every diff until codeMap closes |

The top line of a diff says `columns 17–112` once you scroll sideways, and
`wrapped` while lines wrap. The line numbers stay where they are, and a muted
`…` at either end of a line means it goes on that way. While lines wrap, `l`,
`0` and `$` do nothing and `h` goes back at once.

### History and a file's history

| Key | Action |
| --- | --- |
| `enter` or `→` | open the selected commit: its files on the left, the chosen file's diff on the right; in a file's history, show what the commit did to the file |
| `/` | in History: find a commit by the words of its message, its author or the start of its sha; `↑` `↓` pick, `enter` goes there, `esc` goes back to where you were |
| `a` | in History: all branches, or only the current one; the selected commit stays selected when it is still listed |
| `B` | open the commit on GitHub, once a branch on `origin` has it |
| `y` | copy the commit's full sha |
| `A` | in a file's history: blame the file |
| `esc` | in a file's history: back to where `L` was pressed |

In an opened commit:

| Key | Action |
| --- | --- |
| `j` `k` | choose a file; once in the diff, scroll it |
| `tab`, `enter`, `→` or `l` | into the diff; `tab` again goes back to the files |
| `]` / `[` | next / previous hunk |
| `space` | down 30 rows of the diff |
| `backspace` or `esc`, or `h` `←` at the left edge of the diff | back to the history, on the same commit |
| `e` `E` `b` `o` | open the chosen file |
| `L` `A` | the chosen file's history, its blame |

In a file's history, `enter`, `backspace` or `esc` in the diff, or `h` `←` at
its left edge, go back to the commits.

### Blame

| Key | Action |
| --- | --- |
| `enter` or `→` | show what the selected line's commit did to the file, with the line marked |
| `enter` or `backspace`, or `h` `←` at the left edge | in that diff: back to the same line |
| `l` / `h` | scroll the lines right / left, 16 columns |
| `0` / `$` | to the first column / to the end of the longest line on screen |
| `w` | wrap long lines in blame, or stop wrapping them, until codeMap closes |
| `B` | open the line's commit on GitHub, once a branch on `origin` has it |
| `y` | copy the commit's full sha |
| `L` | the file's history |
| `esc` | close the commit diff, or else go back to where `A` was pressed |

On the lines of a blame `→` opens the commit, so only the letters `l` and `h`
scroll sideways, and `←` does nothing. `w` there wraps the blame alone, and
while its lines wrap `l`, `h`, `0` and `$` do nothing. In the commit's diff
the keys of [long lines in a diff](#long-lines-in-a-diff) work as in every
diff, the arrows too.

### Branches

| Key | Action |
| --- | --- |
| `enter` | switch to the selected branch; asks first when the agent in this worktree is working |
| `n` | name a new branch: `enter` creates it from `HEAD` and switches to it, `esc` cancels, `ctrl u` clears |
| `m` | merge the selected branch into the current one, after a question |
| `D` | delete the selected branch, after a question that says what would be lost |
| `B` | open the branch's pull request, or else its page on GitHub |
| `y` | copy the branch name |

### Worktrees

| Key | Action |
| --- | --- |
| `enter` | show the selected worktree in every tab, and follow the agent working in it |
| `r` | read the worktrees again |
| `e` / `E` | open the worktree's folder in the editor / in VS Code |
| `o` | open the worktree's folder in its own application |
| `y` | copy its path |

A question goes ahead only on a plain `y`; any other key, and any pasted text,
answers no.

## The editor, the browser and copying

**The editor** is `$VISUAL`, else `$EDITOR`, else `nvim` when it is on your
`PATH`, else `vi`. Inside herdr it opens in a split beside the agent's pane
and the popup closes. Outside herdr, or when codeMap is pinned, it takes over
the terminal until you quit it. `code`, `cursor`, `zed`, `subl`, `hx` and
`helix` get the line as `path:line`; other editors get `+line path`.

**The browser** for `b` is, on macOS, the application `CODEMAP_BROWSER` names,
else Google Chrome, else Safari, started with `open -a`. On Linux it is the
program `CODEMAP_BROWSER` names, else `$BROWSER`. `b` follows links and gives
the browser the file they lead to, inside the repository or not, without a
question: a browser shows a file rather than running it. On Linux, when
neither names a browser, or the one named is `xdg-open` or another program
that leaves the choice of application to the system, `b` works as `o` does:
it opens at once only what `o` would, and asks first about the rest. `B` and
the other GitHub pages open with `open` on macOS and `xdg-open` on Linux, so
they use your default browser.

On a link that points at nothing, a pipe, a socket or a device, `e`, `E`,
`o`, `b` and `enter` hand nothing on and say why, as in `fifo is a pipe ·
nothing to open`.

**Its own application** for `o` is the one `open` picks on macOS, or
`xdg-open` on Linux; `CODEMAP_OPENER` names another program. codeMap follows
links first and judges the file they lead to. Pictures, PDFs, audio, video,
plain text and Markdown open at once, as long as the file is not executable
and, on macOS, does not name an application of its own to open it. Folders
open at once, except one whose name has an extension or that holds a
`Contents` folder, as a Mac app does. Everything else, such as a script, an app, a web page, an SVG, a spreadsheet, a
configuration file or a file with no extension, opens only after a question:

```text
open install.sh in its own application?
the system may run this file instead of showing it
y opens · any other key keeps
```

Only a plain `y` opens it. [SECURITY.md](../SECURITY.md#o-and-b-hand-a-file-on-by-one-rule)
has the full list.

**Copying** uses `pbcopy`, `wl-copy` or `xclip`, the first that works, and
otherwise asks the terminal to copy (OSC 52).

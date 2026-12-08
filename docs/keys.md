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
until it closes. Inside a popup keys are named in words, as the `?` box and
the questions name them: `enter`, `esc`, `backspace`, `ctrl u`. No line of
keys sits at the foot of a popup: `?` opens a box with the keys of the page
that is open, and only those. A line you type, such as a `/` search, a review
comment or a new branch name, appears on the last row with its own keys while
you type; `backspace` or `delete` there takes back the last character, a
letter with its accents or an emoji whole.

The sections below follow the box. Each page lists its own section first, then
the sections it shares with other pages: [every page](#every-page),
[git tabs](#git-tabs), [on the selected file](#on-the-selected-file),
[long lines](#long-lines) and [moving](#moving). A key the box lists works on
that page, and a plain key it does not list does nothing there; a test
presses every key of every box to keep it so.

A key held with `ctrl`, `alt` or another modifier does only what a box lists
for it: `ctrl c`, `ctrl d` and `ctrl u`. Any other, such as `alt e` or
`ctrl j`, does nothing, on a page and in a line you type. `shift` with a
letter gives the capital letter; `shift tab` works as `tab`. Many terminals
send `alt e` as `esc` and `e` in one go: codeMap reads that as `alt e`, and an
`esc` pressed on its own as `esc`.

### Every page

| Key | Action |
| --- | --- |
| `?` | show the keys of this page; `j` `k`, `ctrl d` `ctrl u`, `PgDn` `PgUp` and `g` `G` scroll the box when it is taller than the popup, `?` `q` `esc` `enter` close it |
| `q` | close |
| `esc` | step back, see below; with nothing to step back from, close |
| `ctrl c` | close, even while you type |
| `tab` | in Files, Status, Review and an opened commit: switch between the list and the body; `shift tab` does the same. In Branches and Worktrees, when the details are longer than the pane: into the details and back. In a popup narrower than 76 columns, where one pane shows at a time, it also shows the details in History, Branches and Worktrees, the diff in a file's history, and the file or its details in Customisations, and back |
| `p` | inside herdr: pin codeMap as a split that follows the focused pane |
| `T` | inside herdr: open codeMap in its own tab |

`esc` steps back, in this order: out of an opened commit or a commit diff, out
of a blame or a file's history, out of a line selection in Review, out of the
preview in Files, the diff in Status, the details in Branches and Worktrees or
a file read in Customisations. In a popup narrower than 76 columns it first
goes from the details or the diff back to the list.

`delete` does what `backspace` does wherever `backspace` is listed, and in a
line you type. In the commit box, which has a caret, it deletes the character
after the caret.

### Git tabs

| Key | Action |
| --- | --- |
| `1` | Status |
| `2` | Review |
| `3` | History |
| `4` | Branches |
| `5` | Worktrees |

These work on every page of the Git popup, a blame and a file's history
included. The Files popup has one page and no number keys; in the
Customisations popup `1` to `4` pick the scope.

`r` reads the page again on every Git tab and in a file's history, for when
git changed under it. The selected row, the scroll and an open commit stay
where they were while they are still there, and the last row says what was
read. While the page is still reading, `r` waits for that read.

### Moving

| Key | Action |
| --- | --- |
| `j` or `↓` | down one row |
| `k` or `↑` | up one row |
| `ctrl d` / `ctrl u` | down / up 15 rows |
| `PgDn` / `PgUp` | down / up 30 rows |
| `g` or `Home` | to the first row |
| `G` or `End` | to the last row |

They work in every list and every diff. In the Files preview, a file read in
Customisations, every diff and a commit's message a long line that wraps takes
several rows, and these keys move by rows, not by lines. In the diffs of
Status and Review, `j` first shows the rest of a line taller than the pane,
then moves to the next line. In blame they move the selected line, however
many rows it takes. The Customisations list moves 10 rows for `ctrl d` and `ctrl u`
and 20 for `PgDn` and `PgUp`.

While a list is still being read (`reading history…`), these keys are kept
and act in order once it has been read. Other keys are not kept: a key that
opens, copies, writes or switches does nothing until the list is shown, so it
never acts on a row you have not seen.

The same holds while `r` reads Status, Review or Branches again. The keys
above, typed before the page is back, act in order on the page as it was read
again; `?`, `q`, `esc` and `ctrl c` do what they always do; any other key, and
any pasted text, does nothing. The last row says so once, for example
`x typed before the page was read again · nothing done`.

### On the selected file

These work on the selected file in Files, Customisations, Status and Review,
and on the file of a blame or a file's history. In an opened commit they work
on the chosen file.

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

### Long lines

These work on every page that shows code or a diff: the Files preview, a file
read in Customisations, the diffs of Status, Review, an opened commit and a
file's history, a blame and the commit of a blamed line.

| Key | Action |
| --- | --- |
| `l` or `→` | scroll right, 16 columns |
| `h` or `←` | scroll left; at the left edge, go back: to the tree in Files, to the list in Customisations, to the file list in Status and Review, else to the page the diff was opened from |
| `0` / `$` | to the first column / to the end of the longest line on screen |
| `w` | wrap long lines, or stop wrapping them |

The top line says `columns 17–112` once you scroll sideways, and `wrapped`
while lines wrap. Line numbers stay where they are, and a muted `…` at either
end of a line means it goes on that way. While lines wrap, `l`, `0` and `$` do
nothing and `h` goes back at once.

`w` in a diff wraps every diff until codeMap closes. In the Files preview it
switches the kind of file you are looking at: Markdown and plain text start
wrapped, code and configuration do not, and codeMap keeps your choice for
every file of the same kind until it closes. A wrapped line keeps its number
on its first row only.

On the lines of a blame `→` opens the line's commit, so only `l` and `h`
scroll sideways and `←` does nothing; `w` there wraps the blame alone. In the
commit's diff the arrows scroll as in every diff.

### Files

| Key | Action |
| --- | --- |
| `l` or `→` | open a folder; on a file, step into the preview |
| `h` or `←` | close an open folder; otherwise go to the parent folder |
| `enter` | open or close a folder; on a file, open it in the editor |
| `/` | find a file by name: `↑` `↓` pick, `enter` go, `esc` cancel, `ctrl u` clear |
| `s` | what counts as changed: last turn, the agent's session, since `HEAD` |
| `a` | the next agent with turns in this repository |

### Preview

The preview opens with `tab`, or `l` on a file.

| Key | Action |
| --- | --- |
| `space` | down 30 rows |
| `backspace` | back to the tree |
| `enter` | open the file in the editor at the highlighted line |

The top line of the preview says where you are on its right:
`lines 106–136 of 439`, `columns 17–114 · lines 176–206 of 318`, or
`wrapped · lines 1–18 of 143`.

### Marks

| Mark | Meaning |
| --- | --- |
| `M` `A` `D` | modified, added, deleted |
| `R` `C` `?` | renamed, copied, not tracked yet |
| `U` | in conflict, as Status marks it |
| `●` | a folder with changes inside |
| `+` | in the preview, a line that was added |

They count what the header names; `s` switches it.

### Customisations

| Key | Action |
| --- | --- |
| `1` `2` `3` `4` | project, global, tools, other agents |
| `h` `l` or `←` `→` | previous, next scope |
| `j` `k` or `↓` `↑` | move through the list |
| `ctrl d` / `ctrl u` | down / up 10 rows |
| `PgDn` / `PgUp` | down / up 20 rows |
| `g` or `Home` / `G` or `End` | to the first row / to the last row |
| `enter` | open the file in the editor |
| `tab` | step into the selected file to read all of it; `tab` again comes back |
| `/` | find an entry by name: `↑` `↓` pick, `enter` go, `esc` cancel, `ctrl u` clear |

### Reading a file

After `tab` on an entry in Customisations:

| Key | Action |
| --- | --- |
| `j` `k` or `↓` `↑` | scroll one row |
| `ctrl d` / `ctrl u` | down / up 15 rows |
| `space` or `PgDn` / `PgUp` | down / up 30 rows |
| `g` or `Home` / `G` or `End` | to the first line / to the last line |
| `enter` | open the file in the editor at the highlighted line |
| `esc` or `backspace` | back to the list |

The top line says where you are on its right: `lines 9–33 of 62`, or
`columns 17–110 · lines 9–33 of 62` once you scroll right. Only instruction,
skill, agent, command and memory files show their text; `tab` on any other
entry says so.

### Status

| Key | Action |
| --- | --- |
| `space` | stage the selected file, or unstage it; in the diff, the hunk under the cursor |
| `]` / `[` | in the diff: next / previous hunk |
| `c` | open the commit box for what is staged |
| `x` | discard: see below |
| `r` | read the status again |
| `l` or `→` | in the list: step into the diff |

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
| `backspace` | delete the character before the caret |
| `delete` | delete the character after the caret |
| `←` / `→` | move the caret a character; in the body, on to the line before or after at its ends |
| `Home` / `End` | to the start / end of the line |
| `↑` / `↓` | in the body: up / down a row |
| `PgUp` / `PgDn` | in the body: up / down a page, as many rows as the body shows |
| `ctrl u` | clear the field |
| `esc` | close the box and keep the draft |

What you type goes in at the caret. A letter with its accents, a flag or an
emoji made of several is one character to `←` `→` `backspace` and `delete`
alike. A body taller than the box scrolls so the row with the caret stays in
view, and its first and last rows end with `↑ more` or `↓ more` when there
is more above or below.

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
| `r` | read the changes again |
| `enter` or `l` `→` | in the file list: go to the file's diff |

The keys from `]` to `S` work in the diff. In the file list (`tab`) the moving
keys pick a file. After `P` or `S` the popup closes; a pinned codeMap stays.

### History

| Key | Action |
| --- | --- |
| `enter` or `→` | open the selected commit: its files on the left, the chosen file's diff on the right |
| `B` | open the commit on GitHub, once a branch on `origin` has it |
| `y` | copy the commit's full sha |
| `/` | find a commit by the words of its message, its author or the start of its sha; `↑` `↓` pick, `enter` goes there, `esc` goes back to where you were |
| `a` | all branches, or only the current one; the selected commit stays selected when it is still listed |
| `r` | read the history again |

### In a commit

| Key | Action |
| --- | --- |
| `j` `k` | choose the message or a file; once in the diff, scroll it |
| `enter` or `l` `→` | in the files: into the diff (`tab` goes back and forth) |
| `]` / `[` | next / previous hunk |
| `space` | down 30 rows of the diff |
| `backspace` | back to the history, on the same commit |
| `h` or `←` | in the files: back to the history; in the diff, at its left edge |
| `B` | open the commit on GitHub |
| `y` | copy the commit's full sha |
| `e` `E` `b` `o` | open the chosen file |
| `L` `A` | the chosen file's history, its blame |
| `r` | read the history again; the commit stays open |

On the message row, `enter` goes into the message and `space` scrolls it;
the message always wraps, so `]` `[` and the long-lines keys do nothing there,
and the `?` box leaves them out. `e` `E` `b` `o` `L` `A` say that no file is
selected.

### History of a file

`L` on a file opens the commits that changed it.

| Key | Action |
| --- | --- |
| `enter` or `→` | show what the selected commit did to the file |
| `enter` or `backspace` | in that diff: back to the commits; `h` `←` at its left edge too |
| `space` | in the diff: down 30 rows |
| `esc` | back to where `L` was pressed; in the diff, back to the commits |
| `B` | open the commit on GitHub, once a branch on `origin` has it |
| `y` | copy the commit's full sha |
| `e` `E` `b` `o` | open the file |
| `A` | blame the file |
| `r` | read the file's history again |

### Blame

| Key | Action |
| --- | --- |
| `enter` or `→` | show what the selected line's commit did to the file, with the line marked |
| `B` | open the line's commit on GitHub, once a branch on `origin` has it |
| `y` | copy the commit's full sha |
| `L` | the file's history |
| `e` `E` `b` | open the file at the selected line |
| `o` | open the file in its own application |
| `esc` | back to where `A` was pressed |

### In the commit of a line

| Key | Action |
| --- | --- |
| `backspace` or `enter` | back to the same line of the blame; `h` `←` at the left edge too |
| `space` | down 30 rows |
| `B` | open the commit on GitHub |
| `y` | copy the commit's full sha |
| `L` | the file's history |
| `e` `E` `b` | open the file at the selected line |
| `o` | open the file in its own application |
| `esc` | close the diff |

### Branches

| Key | Action |
| --- | --- |
| `enter` | switch to the selected branch; asks first when the agent in this worktree is working |
| `n` | name a new branch: `enter` creates it from `HEAD` and switches to it, `esc` cancels, `ctrl u` clears |
| `m` | merge the selected branch into the current one, after a question |
| `D` | delete the selected branch, after a question that says what would be lost |
| `B` | open the branch's pull request, or else its page on GitHub |
| `y` | copy the branch name |
| `r` | read the branches again |
| `h` or `←` | in the details: back to the list |

When the details of a branch are longer than the pane, `tab` steps into them
and the [moving keys](#moving) scroll them; `tab`, `esc`, `h` and `←` go back
to the list. The other keys of the page work there too. Below 76 columns,
where the details fill the popup, the moving keys scroll them whenever they
are longer than the popup. `↑ more` and `↓ more` mark rows hidden above and
below, in the details and in the list.

### Worktrees

| Key | Action |
| --- | --- |
| `enter` | show the selected worktree in every tab, and follow the agent working in it |
| `r` | read the worktrees again |
| `e` / `E` | open the worktree's folder in the editor / in VS Code |
| `o` | open the worktree's folder in the file manager, by the rule `o` follows everywhere |
| `y` | copy its path |
| `h` or `←` | in the details: back to the list |

Long details scroll as they do in Branches.

A worktree whose folder is missing has nothing to open: `e`, `E` and `o` say so
on the last row.

A question goes ahead only on a plain `y`; any other key, and any pasted text,
answers no. In a small popup the answer line may read `y deletes · other keys
keep`, or take two rows; it means the same.

Only a key typed after the question is on screen answers it. Keys typed
before it was shown, such as a `y` typed right after `x`, are dropped and the
question waits; the last row says `y typed before the question was shown ·
nothing done`. In the commit box and when you name a branch or write a review
comment, what you typed before the box was shown goes into it, but an `enter`
typed before then, and every key after that `enter`, is dropped: nothing is
committed, created or saved until you press `enter` in the box, and the last
row says `enter typed before the box was shown · nothing done`.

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

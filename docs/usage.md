# Usage

[README](../README.md) · [Docs](README.md) · [Install](install.md) · [Keys](keys.md) · **Usage** · [How it works](how-it-works.md) · [Troubleshooting](troubleshooting.md) · [Roadmap](roadmap.md)

## First five minutes

This uses the [default bindings](keys.md#the-default-bindings).

1. When an agent finishes a turn, focus its pane and press ⌃⌥M. The Git popup
   opens on Review: what the turn changed, file by file. `j` `k` move by line,
   `]` `[` by hunk and `}` `{` by file.
2. `space` marks the hunk under the cursor as reviewed and moves to the next
   hunk.
3. To ask for a change, press `v` on a line, move with `j` or `k` to select
   more, then press `c`, type the comment and press `enter`. `P` types every
   comment into the agent's prompt and closes the popup; you send it.
4. Press `q` to close, then ⌃⌥E for Files. Changed files carry a mark such
   as `M`, `A` or `R`. `j` `k` move, `l` opens a folder and `tab` steps into
   the preview. `e` opens the file in your editor beside the agent and closes
   the popup.
5. Press ⌃⌥G for Status. `j` `k` pick a file, `space` stages it, `c` opens the
   commit box: type the subject and press `enter` to commit.

`?` lists the keys of the page you are on, and only those: every key it
lists works there. `j` `k` and the other moving keys scroll the list when it
is taller than the popup.
No line of keys sits at the foot of a popup, so the list and the diff reach
the last row. [Keys](keys.md#inside-a-popup) has the same lists, page by
page.

## Opening a popup

Press ⌃⌥M over an agent's pane. codeMap opens a popup at 94% × 92% on that
pane's working directory: its foreground cwd, so it follows an agent that
changed directory, and otherwise its herdr worktree. The header names the
workspace, tab, branch and turn, as in `○ paneMorph · selector-fix  main  turn 3 · 2m`.
In Files and Review it ends with what counts as changed, which `s` switches:
`turn 3 · 2m` for the last turn, `session · turns 2–4 · 2m` for the agent's
session, `since HEAD · 1a2b3c4` for everything since the last commit, and
`since HEAD · no turn checkpoint yet` until codeMap has recorded a turn.

A popup narrower than 76 columns shows one pane at a time, the list first and
across the whole width. `tab`, or the key that steps into the diff, preview or
details (`l`, `enter`), shows the other pane; `tab` again, `esc` or `h` at the
left edge come back to the list. Review opens on its file list there. Tabs
that do not fit are cut, the others before the one you are on, and a long
folder in the header keeps its last names, as in `…/work/repo`.

Wherever a file's name does not fit, a path is cut at a folder, as in
`…/guides/setup.md`, and a name with no folder is cut in its middle, as in
`a-rather-lon…CHANGELOG.md`, so its start and its extension both show. Text
you type, such as a filter or a commit subject, keeps showing its end.

A Git tab shows what git said when it was read. When the agent edits, stages
or commits while you look, `r` reads the page again: Status, Review, History,
a file's history, Branches or Worktrees. The page stays on screen while it is
read; the selected row, the scroll and an open commit stay where they were
while they are still there, and the last row says what was read, as in
`read 6 files again`. A second `r` before the first read is back does nothing.

The screenshots show [paneMorph](https://github.com/Jenish-Shobhit/paneMorph)'s
code with one recorded agent turn. They are rendered from the real UI by
`cargo run --example screenshots`, and CI checks that they are current. The
image at the top of the [README](../README.md) is a capture of a real herdr client in a throwaway session
(`-- --herdr`).

## Files

<img src="assets/files.svg" width="100%" alt="The Files popup: the worktree as a tree with open_selector.py selected and marked M, two folders marked with a dot, and the file's contents in colour on the right, with a plus and a tinted band on every line the turn added.">

The worktree as a tree, with the selected file's contents beside it. Files the
last turn touched carry `M`, `A` or `R`, their folders a `●`, and the preview
puts a `+` and a tinted band on each line the turn added. As in Status, a file
git does not track yet carries `?`, a repository of its own too, and a file in
conflict carries `U`. The popup opens on
the first changed file, unless you have already moved by the time the changes
are read. `/` finds a file by name, and a folder shows what changed inside it.
Ignored files stay out of the tree. Names are coloured by kind from your
herdr theme: folders, documents, configuration and media each have a colour,
hidden files are muted, and source code keeps the text colour. A tab, a line
break, a zero-width or other hidden character in a name shows as `·`, and so
does a space at the start or end of a name (`·lead.txt`, `end·`) and any
space that is not the plain one, such as a no-break space. Every
question and message writes a name, a branch or a folder the same way.

Links, submodules, pipes and sockets are in the tree too, each with a muted
mark after its name: `→ target` for a link, `→ nothing` in the warning colour
for a link that points at nothing, and `submodule`, `repository`, `pipe`,
`socket` or `device`. A submodule is a folder git tracks as a commit; a
repository is a folder with its own repository that this one does not track
(Status shows it as `? nested/`), and its preview says `a repository of its
own · not tracked here`. A folder codeMap cannot read is listed where its
name sorts, marked `cannot be read (no permission)` in the warning colour, and
says so in the preview and on `enter`, `l`, `e` and `o`; the counts leave it
out, and a folder that holds one says `1 folder cannot be read` after its
count. A link to a folder is one row that does not open. The preview shows
the file a link leads to when that file is inside the worktree; otherwise it
says what the link is and where it points (`link to a file outside this
folder · /etc/hosts`, `link to a folder · lib`, `this link points at nothing
· old.txt`) and reads nothing. A submodule says the commit it is at
(`submodule · at 1a2b3c4`), and a pipe, socket or device says what it is.
`e`, `o` and `b` on a link to nothing, a pipe, a socket, a device or a
folder that cannot be read say why they do nothing. In a deep tree the indent stops growing, so every name keeps
at least 12 columns. When the tree is longer than the rail, `↑ more` and
`↓ more` mark rows hidden above and below, and when the top row's folders
are scrolled out of view, a row under the title names them, as in
`deep/a/b/c/`, cut from its start at a folder when it is long.

The preview shows code, configuration and Markdown in colours from the same
theme. In code, keywords are red, strings green, numbers pink, comments muted,
calls and macros aqua, and names that start with a capital yellow. In
Markdown, headings are orange and bold, `**bold**` is bold, `code` is aqua,
links are blue-green and list marks muted. In TOML, YAML and JSON, keys are
blue-green, `[tables]` orange, and numbers, `true` and `false` pink. A colour
that would be hard to read on the theme's background, as the yellow of some
light themes is, is moved toward the text colour until it reads.
The languages are Rust, Python, JavaScript and TypeScript (with JSX and TSX),
Go, C, C++, Java, Kotlin, Swift, Ruby, shell, Lua, SQL, HTML, XML, CSS, TOML,
YAML, JSON, Markdown, Dockerfiles and Makefiles, chosen by the file's
extension or name (`Dockerfile`, `Makefile`, `.zshrc`, `Cargo.lock`), or by
its `#!` line when it has no extension. Any other file stays plain. The
colouring reads the code line by line rather than parsing it, so an unusual
construct can come out in the wrong colour; the text itself is always shown
as it is.

The right end of the preview's top line says where you are:
`lines 106–136 of 439`, and `columns 17–114` once you scroll sideways. When
the window is narrow, the size and line count give way first, then the
status, then the start of the path. Step into the preview with `tab` or `l`.
`l` and `h` scroll a long line sideways, `0` and `$` jump to its start and to
the end of the longest line on screen, and `h` at the left edge goes back to
the tree. The line numbers and the `+` marks stay where they are, and a muted
`…` shows the side that has more. `w` wraps long lines instead: a wrapped line
breaks at spaces, inside a word only when the word is longer than the row,
and keeps its number on its first row. Markdown and plain text start wrapped,
code and configuration do not, and codeMap keeps your choice for each kind
until it closes. Scrolling moves by rows, and `enter` opens the editor at the
line of the highlighted row. A file of one very long line, such as minified
JavaScript, shows its first 512 KB and says so. The line count of a file
longer than that first reads `9039+ lines`, then the count of the whole file,
up to its first 64 MB, once it is done. Sizes round to the nearest, with one
decimal below 10: `999 B`, `4.9 KB`, `12 KB`, `1.0 MB`.

A file that is not text says what it is (`PNG image`, `PDF document`, `ZIP
archive`), its size in pixels for a PNG, JPEG, GIF, WebP or BMP picture, its
size, and when it last changed. `o` opens the selected file or folder in its
own application, in Files and also in Customisations, Status, Review, an
opened commit in History, the history of a file, blame and Worktrees.
Pictures, PDFs, audio, video, plain text and Markdown open at once; anything
the system might run instead of showing, such as a script or an app, opens
only after a question that a plain `y` answers. [Keys](keys.md#the-editor-the-browser-and-copying) has the rule.

## Customisations

<img src="assets/customisations.svg" width="100%" alt="The Customisations popup on its project scope: instructions, settings, two skills, an agent, a command, a hook and an MCP server listed with counts, and the selected skill's description, size and text with line numbers on the right.">

What the agent in front of you runs with, read from the files that define it.
Four scopes, on `1` to `4`:

| Scope | Shows |
| --- | --- |
| project | `CLAUDE.md`, settings, skills, agents, commands, hooks, MCP servers and memory of this repository |
| global | the same from `~/.claude`, with plugins |
| tools | the configuration of herdr, yazi, neovim, ghostty, kitty, tmux, your shell and git |
| other agents | `AGENTS.md`, Cursor rules and Copilot instructions in the repository, and Codex, Cursor and Gemini in your home folder |

A kind with nothing in it still shows, with a `0`, so you see what is not set
up. The popup opens on the project when the repository has a `.claude` folder
or a `CLAUDE.md`, and on global otherwise. Backup copies such as
`config.toml.bak` are counted, not listed.

Names are written in full. The list grows to fit its longest row, up to about
two fifths of the popup; when a row still does not fit, its muted hint gives
way before its name is cut in its middle. A fact on the right that does not
fit, such as the sections of an instruction file, keeps its first whole parts
or words and ends with `…` to say there is more.

Under the facts of an instruction file, skill, agent, command or memory file
comes its text, with line numbers and in colours from your herdr theme:
Markdown headings, `**bold**`, code and list marks. Long lines wrap, and the
text starts at the first line after the front matter. `tab` steps into the
file to read all of it from the top: `j` `k` scroll, `g` `G` go to the first
or last line, `w` stops wrapping long lines or wraps them again, and while
they do not wrap `l` `h` scroll sideways and `0` `$` jump to the first column
or the end of the longest line. The top line says where you are, as
`lines 9–33 of 62`, or `columns 17–110 · lines 9–33 of 62` once you scroll
right. `enter` opens the file in your editor at the highlighted line, and `esc`,
`backspace`, `tab` or `h` at the left edge go back to the list. The choice of `w`
holds for every file until codeMap closes.

`/` finds an entry by name in the scope you are on, as in Files: what you type
shows on the last row, the list keeps only the entries that match with their
counts, `↑` `↓` pick, `enter` keeps the one you found and `esc` goes back to where
you were.

It shows names, descriptions and counts, and the text of instruction, skill,
agent, command and memory files, which the agent reads as well. It never
shows the text of settings, hooks, MCP servers, plugins or tool
configuration, the values of environment variables, or the arguments or
addresses of MCP servers beyond the host; `tab` on one of those says its text
is not shown. From tool configuration it shows each file's name and size and
a few chosen values: herdr's theme, prefix key, number of key bindings and
plugin names; yazi's opener names and counts of rules and keys; the theme and
font of Ghostty and the font of kitty. Of neovim, shell, tmux and git
configuration it shows only the name and size.

## Status

<img src="assets/status.svg" width="100%" alt="The Status tab: at the top the branch main, its last commit and a bar of what changed, then two staged files and two not staged, one of them untracked, each with its counts and a bar, and on the right the staged diff of selector.py with old and new line numbers, the code in colour, and added lines on a green band and removed lines on a red band.">

The first tab of the Git popup: what `git status` reports, as two lists.
Above them, the branch, how far it is from its upstream (`↑2 ↓0
origin/feat/graph`, `no upstream`, or `gone` once the upstream branch was
deleted) and its last commit with its age; a detached `HEAD` and a repository
with no commits yet say so. When the list is narrow the upstream's name goes
first, then how far it is, and a branch name too long for the row is cut in
its middle, as Branches cuts it. Then one bar splits what changed into files in
conflict (orange), staged (green), not staged (yellow) and new files
(blue-green), and a line counts them: `3 staged · 3 not staged · 1 of them
new`. When the list is narrow the line shortens and keeps every count with
its words: `3 staged · 3 not staged · 1 new`, and files in conflict read
`2 conflicts`; then the counts of nothing go, all of them at once,
`2 in conflict · 1 not staged` (`2 conflicts · 1 not staged` where that does
not fit), then the others from the right. The files in conflict go last, down
to `2 conflicts`, and each count keeps its own colour. A clean tree has no bar. A bare repository has no working folder, and
Status, Review, Worktrees and Files say so; History and Branches still work.

**staged** is the index against `HEAD`, and **not staged** is the working tree
against the index, with untracked files marked `?` and a file that became a
link, a link that became a file, or either that became a submodule marked `T`
as git marks it: one row, counted once. Each title carries the
lines its files add and remove, and each file its own counts and a bar sized
against the largest change in the lists. A file that is partly staged is in
both lists, each time with its own diff. `j` and `k` move through both lists,
`tab` or `l` steps into the selected file's diff and `esc` comes back. `2` to
`5` switch to Review, History, Branches and Worktrees.

When the lists are taller than the pane, they follow the selected file and
keep a row of room above and below it. The first rows always name the group
and the folder of the top file, as in `not staged · 3` and `src/`; `↑ more`
at their right says there are rows above, and `↓ more` on the last row that
there are rows below. A long folder keeps its end, `…/d38/d39/`. In a very
short pane the blank row above the lists goes first, then the folder, then the
group's title, and the selected file always stays. A file row without its
folder above names the file with its folder, `deep/a/b/c/au.txt` or
`…/c/au.txt`; without its group's title it says `staged` or `not staged` at
its right (a file in conflict already says what happened to it); and where no
`↑ more` or `↓ more` row has room, `↑`, `↓` or `↑↓` at its right end say that
rows are hidden.

`space` stages the selected file, or unstages it when it is in the staged
list. In the diff, `]` and `[` move between hunks, the heading of the hunk
under the cursor is bold, and `space` stages or unstages that hunk alone.
Where one hunk means nothing on its own (an untracked, added, deleted, renamed
or binary file, or a `T` row), `space` takes the whole file, and the top line
counts no hunks.

`space` acts on the one path its row names, as `x` does, and never on the
files of a folder at that path. Where a deleted file's place is now taken by
a folder, it stages the deletion alone and leaves the folder's files
untracked. Any other row whose path is now a folder is refused before git
runs: `f is a folder now · codeMap will not stage a folder`. When another
entry of the index stands in the way, a file where a folder would go or the
files of a folder where a file would go, it says which to do first: `f is a
folder in the index · unstage the files in it first`. Under a folder that
became a link, git itself refuses, and its words show.

### Reading a diff

Every diff in the Git popup looks the same: in Status, Review, an opened
commit, the history of a file and blame. The top line names the file and the
lines it adds and removes; in Status a chip says `staged`, `not staged`,
`untracked` or `in conflict · both changed`, and the right end says `hunk 2 of 4` (in Review, `✓ 1 of 4
reviewed`). When the pane is narrow, the file's name and its counts stay:
`✓ 1 of 4 reviewed` becomes `✓ 1/4`, the chip loses its words and then goes,
long words about what changed are cut, then `hunk 2 of 4` or `✓ 1/4` goes,
then the place in a long line, and only then is the name cut, at a folder or
in its middle. Each hunk starts with a heading in blue-green: the function git
names for it and the lines it covers, as in `@@ fn render · 120–148`, or
`@@ lines 1–12` when git names none. Each line has two muted numbers, its line
in the old file and in the new one, then `−` or `+`, then the code in the
colours of the Files preview. Removed lines sit on a red band and added lines
on a green one. Where a removed line and the added line that replaces it share
most of their text, the words that differ are lit more strongly, so a change
of one word stands out in a long line. The cursor row has its own band.

A change that is not in the text is said in words beside the counts:
`now runs as a program (100644 → 100755)` or `no longer runs as a program`
for a change of mode (`mode 100664 → 100755`, and `now a link`, `now a file`
or `now a submodule` when the path changed kind), `line endings changed · LF →
CRLF` when only the line
endings changed, and `link → target` for a link. A change of mode with no
text says the same in place of the diff. Where a removed and an added line
differ only by a carriage return at the end, a muted `␍` marks the side that
has it. A carriage return inside a line is a muted `␍` too, one column wide,
in a diff, the Files preview, blame and a commit's message: `alpha␍beta`. A new link, not yet tracked, shows as git will add it: one line, the
path it points at; codeMap never reads the file it leads to. A repository
inside the worktree is listed as git lists it, `nested/`, and says it is a
repository of its own.

A changed submodule is one `M` row, listed when `git status` would list it,
and says in place of the diff what changed inside it: `submodule · new
commits`, `submodule · changed files` or `submodule · has files not tracked`.
Status stages only the commit a submodule is on, and only when that commit
changed; its files are staged or discarded inside the submodule itself.

`l` and `h` scroll long lines sideways, `0` and `$` jump to the first column
and to the end of the longest line on screen, and the top line says
`columns 17–112`. The numbers stay where they are, and a muted `…` shows the
side that has more. `h` at the left edge goes back: to the file list in Status
and Review, and to the page the diff was opened from elsewhere. `w` wraps long
lines instead (`wrapped` on the top line) and `w` again stops; the choice holds
for every diff until codeMap closes. Only the rows on screen are built, so a
diff of 20,000 lines moves as quickly as a short one. While lines wrap, the
moving keys go by rows, not lines, so a line taller than the pane is read row
by row to its end; in Status and Review `j` first shows the rest of such a
line, then moves to the next. `]` and `[` put a hunk's heading at the top. A
diff stops scrolling when its last row reaches the bottom of the pane, wrapped
or not, and a diff shorter than the pane does not scroll.

<img src="assets/commit.svg" width="100%" alt="The commit box over the Status tab: its title says commit to main, with a one-line subject, a two-line body, a line saying how many files are staged and the lines they add and remove, and the keys that commit, change field, clear and close, named in words.">

`c` opens the commit box for what is staged, with the number of files and the
lines they add and remove. Type the subject, press `tab` for the body and
`enter` in the subject to commit; in the body `enter` starts a new line, and
`ctrl u` clears the field. Your hooks and signing settings apply as with any
commit. If git refuses, the box shows what git or a hook printed and keeps
your text. When that is too long for the box, it shows the last lines, where
the reason usually is, as many as it has rows for, and counts the lines it
leaves out above them. A hook that refuses without printing anything reads
`a hook refused the commit and said nothing`. In a small popup the box gives
up its empty rows and the body's other rows first; the keys and the row you
type on stay. `tab` leaves the box where it is, at the same width. `esc`
closes the box and keeps the draft until a commit succeeds.
Pasted text keeps its line breaks in the body and is one line in the subject;
a pasted tab becomes one space, and other hidden characters are left out.

What you type and paste goes in at the caret. `←` `→` move it a character,
`backspace` and `delete` remove the character before and after it, `Home`
`End` move it to the start and end of the line, and in the body `↑` `↓` move
it a row and `PgUp` `PgDn` a page. A letter with its accents, a flag or an
emoji made of several is one character to all four of `←` `→` `backspace`
and `delete`. The body shows up to six rows and wraps
long lines between words; when it is taller than that, it scrolls so the row
with the caret stays in view, and its first and last rows end with `↑ more`
or `↓ more` while there is more above or below. A subject too long for its
row shows the part around the caret, cut with `…`.

`x` discards. It restores the selected file from the index, in the diff it
takes back the hunk under the cursor, and on an untracked file it deletes the
file. It always asks first, names what will be lost, and goes ahead only on
`y`. It reads the file's row again when it asks, so the question counts what
is there at that moment, and again on `y`, and looks at the file once more
just before it restores or deletes it: a file that changed in between is
left as it is, `a.py changed since the question was asked · nothing
discarded`. An untracked file is deleted as one file, never a folder, and a link
rather than the file it leads to (the question says `delete the untracked
link`); every folder above it must still be a real
folder, both when `x` asks and when `y` answers, or nothing is deleted: `d is a
link now · codeMap will not delete through it`. Where two paths in the index
reach one file on this disk, as `README` and `readme` do on a disk that does
not tell case apart, `x` and `space` leave both alone and say so. A file
whose name holds bytes that are not text shows `�` in their place, and
`space` and `x` leave it alone, with any file whose name reads the same:
`n�.txt is not the exact name (it holds bytes that are not text) · use
git for it`. It leaves
staged changes alone: unstage them first. On a `T` row it puts
back what the index holds and says what the folder holds now: `l2f is a file
now. Discard it and bring the link back? Its text will be lost.`, then `l2f is
a link again`. A link is put back as a link; the file it points at is never
read or changed.

Status never pushes, pulls, fetches, stashes or amends, and never touches a
branch other than by the commit you make.

### While a merge or rebase is stopped

When a merge, rebase, cherry-pick or revert stops on conflicts, or a bisect
is under way, a row under the branch says so in orange: `merging other · 2
files in conflict`, `rebasing feat/graph onto main · 2 of 5`,
`cherry-picking 1a2b3c4`, `reverting 1a2b3c4` or `bisecting`. codeMap reads
this from the worktree's own git folder, so each worktree of a repository
shows its own. During a rebase the branch row names the branch being rebased.
When the row is narrow, a rebase gives up `onto main` first, then the
branch name is cut in its middle and then left out, and only then do the
words beside the count of files shorten, to `2 in conflict`; then the step
reads `2/5`, and the count reads `2 conflicts` (or `1 conflict`) where
`2 in conflict` does not fit. After that the step goes
(`rebasing · 2 in conflict`, then `rebasing · 2 conflicts`), then `rebasing`
itself, and last only the count stays (`2 in conflict`, down to
`2 conflicts`): the files in conflict are the last thing a row gives up, and a
row that says what is under way always names them. With no file in conflict,
`rebasing` is the last to go. No number is ever cut. Worktrees and Branches
shorten what is under way in the same steps, from the same list, so the same
room shows the same words.

Files in conflict get their own list, **in conflict**, above **staged**. Each
is marked `U` and says what happened to it: both changed, both added, both
deleted, added by us, added by them, deleted by us or deleted by them. Where
the row has no room for both, the name stays whole and the words go. The
count line starts with them, `2 in conflict · 1 staged · 0 not staged`, and
`j` and `k` move through all three lists. The diff shows the working folder
against our side, with git's conflict marks (`<<<<<<<`, `|||||||`,
`=======`, `>>>>>>>`) in orange. For a file that is not in the working
folder, it says which side deleted it and which changed it.

`space` marks the selected file as resolved: it stages the file as it is in
the working folder, kept if it is there, deleted if it is not. A file that is
now a folder is not marked resolved: `f is a folder now · codeMap will not
mark a folder as resolved`. If the file
still has conflict marks, codeMap asks first, and only `y` goes ahead. One
hunk of a file in conflict cannot be staged alone, and `x` discards nothing
in it: resolve the file, or stop the merge in a terminal.

`c` does not open while a file is in conflict, and names those files. When
none is left after a merge, cherry-pick or revert, it opens the box to commit
it (`commit the merge to main`), with git's proposed subject filled in if
your draft is empty; a merge commit gets both parents. A rebase goes on in a
terminal with `git rebase --continue`, and `c` says so. codeMap never
aborts, continues or skips for you.

Review lists the same files with `U` and their state, also a file that does
not differ from `HEAD`, counts them under its bar as Status does, and does not
mark them reviewed until they are resolved.

## Review

<img src="assets/changes.svg" width="100%" alt="The Review tab on open_selector.py: the agent and what it changed, reviewed 1 of 8 hunks with a bar that is green for the part reviewed, each file with how many of its hunks are reviewed, and on the right the diff with old and new line numbers, the first hunk marked reviewed, and a comment in yellow under lines 43 to 45.">

The agent's last turn, file by file and hunk by hunk, on the `review` tab.
The list starts with the agents in this worktree and what each changed. Under
them, `this turn · 3 files` says what counts, `reviewed 2 of 8 hunks` how far
you are, and a bar fills with green as you go. What counts and the number of
files stay whole; in a narrow popup the hunks reviewed give way first, to
`2 of 8 hunks`, `2 of 8`, `2/8`, then nothing. Each file ends with how many of
its hunks you reviewed, `✓ 3/3` in green once all are. The files are listed
folder by folder, as in Status, and every key that moves between files goes
down and up the list in that order. When there are more files than rows, the
list follows the selected file: its top row names the folder, `↑ more` says
there are files above and `↓ more` that there are files below. A long folder
keeps its end, `…/d38/d39/`. In a narrow
popup names of up to 24 letters keep their room: the reviewed hunks give way
first, then the counts. A longer name takes no more than that, so at full size
every file keeps its counts and reviewed hunks; a name too long for the room
it gets is cut at a folder, or in its middle when it has none, so its start
and its extension stay. The diff is drawn as
[in Status](#reading-a-diff), with `✓ 2 of 3 reviewed` for the file at the
right of its top line; `l` in the list steps into it, and `h` at its left edge
comes back.

`s` widens the scope to
the agent's whole session, then to everything since `HEAD`. `space` marks a
hunk reviewed and moves to the next one; the mark stays until the hunk
changes, and `space` on a reviewed hunk removes it. Select lines with `v`,
press `c`, and write a comment. It shows in yellow under the line it is
about, as `▎ your comment on line 45` and then its text. `P` types the draft
into the agent's prompt as one message for you to send:

```text
Review comments from codeMap:

panemorph/actions/open_selector.py:43-45 — this loop has no timeout; stop after a few seconds
```

`S` submits it straight away through herdr's `agent.prompt`. If the agent is
waiting on a question, codeMap says so and keeps the draft.

## History

<img src="assets/history.svg" width="100%" alt="The History view: one row per commit with the tree drawn on it, two merged branches, chips for the branches and a tag, the author and age of each commit, a header that counts the commits, branches and worktrees, and on the right the selected commit's message, files and first diff.">

One row per commit, with the commit tree drawn on that row: each branch keeps
its own lane and colour, `◉` is the commit `HEAD` points at, a lane that
starts at a merge turns down with `╮`, and a lane that ends at the commit it
branched from turns in with `╯`. Every line that leaves the bottom of a row
meets a line at the top of the next, and every lane leads to the commit's
parents and nowhere else. When there are more lanes than room, the lanes
narrow first, and then the ones past the edge fold into a last column marked
`…`. Each row has the short sha, the subject with its Conventional Commit kind
in colour (`feat`, `fix`, `docs`, `test`), chips for local branches, remote
branches and tags, the author and how long ago. When the names do not all fit,
the subject keeps at least half the room it needs and the chips come in this
order: `HEAD`'s branch, other local branches, tags, remote branches, and last
a remote branch that repeats a local one beside it, such as `origin/main`
beside `main`. A chip that does not fit is cut with `…`, and the ones left
over are counted in a muted chip such as `+2`. The list's title says how many
commits it holds, all branches or only the current one, and when the 2,000
most recent are only part of the history. All branches means the local
branches, the remote branches, the tags and `HEAD`; stashes and notes are not
listed. The header counts every local branch, listed or not. In a shallow
clone the oldest commit git has says `shallow · history ends here`, since the
commits before it were not copied. A commit that `git replace` put in place of
another says `replaced with git replace`; any other mark git puts on a commit
that is not a branch or a tag is shown the same quiet way, never as a chip.

On the right, the selected commit: its whole subject and message, the short
sha, author, date and age, all its chips over as many rows as they need, the
files it changed with their lines added and removed and a bar for each, and
the first file's diff. `enter` opens the commit: its files on the left, with
`↑ more` and `↓ more` when some are out of view and a long path cut from its
start at a folder, and the chosen file's diff on the right, drawn [as in
Status](#reading-a-diff). `j`
`k` choose a file, `tab` or `l` steps into the diff and `tab` back, `]` `[`
jump between hunks, `l` `h` scroll long lines sideways, and `backspace`,
`esc`, or `h` at the left edge go back to the history on the same commit.
`e`, `E`, `b` and `o` open the chosen file, `L` shows its history and `A` its
blame. A merge commit says under its sha what it merged, and that its files
and diff are against the first parent: `merge of feature · diff against the
first parent`. The names come from the subject when it is in git's own words
and names every parent it merged (`Merge branches 'b2' and 'b3' into
develop` reads `merge of b2 and b3 into develop`); otherwise each merged
parent is named by a branch that points at it, or by its short sha. It says
`into` only when the subject does.

When the commit's message is longer than its subject, the left side shows the
first lines of the message under the subject, as many as leave room for six
files, and `… 12 lines more` when it is cut. Above the files a row says
`message · 14 lines`; `k` from the first file chooses it, and the right side
shows the whole message as plain text: the subject, a blank line and the rest,
wrapped to the pane. The moving keys scroll it after `tab` by rows, as they
scroll a wrapped diff, so a line taller than the pane is read to its end, and
only the rows on screen are built, so a message of thousands of lines moves as
quickly as a short one. With the message chosen there is no
file to open: `e`, `E`, `b`, `o`, `L` and `A` say "no file is selected".

<img src="assets/history-commit.svg" width="100%" alt="A commit opened in History: on the left its short sha, subject, author, date and age, and its one file with the lines it added and a bar; on the right that file's diff.">

`/` finds a commit: type words from its message, part of its author's name,
or the start of its sha, and the list narrows to the commits that match every
word. Find looks only through the commits the list holds; when that is the
2,000 most recent of a longer history, its title says so, as in `matches · 3 ·
searched the latest 2000 of 20000`. `↑` `↓` pick one, `enter` goes there, `esc` goes back to where you were. `a`
shows only the commits of the current branch, and `a` again all branches.

`B` opens the selected commit on GitHub and `y` copies its full sha. Before it
opens a page, codeMap checks in the local repository that a branch on
`origin` already holds the commit, and says "this commit is not on origin
yet" instead of opening a page that does not exist; it does not fetch.

<img src="assets/file-history.svg" width="100%" alt="The history of README.md over the Files popup: a header that says history of README.md and 2 commits, the two commits that touched it listed without a graph, and on the right the selected commit with README.md changed by one line.">

`L` on a file in Files, Status or Review, or on a file inside the repository
in Customisations, shows the history of that file alone: the commits that
touched it, following renames, as a plain list of the same rows as History,
since a path-limited history leaves out the commits in between and a graph of
it would draw branches that are not there. The header names the file. On the
right, the selected commit with what it did to this file. `enter` shows what
the selected commit did to that file only, under the name it had in that
commit; `enter` or `backspace`, or `h` at the left edge, goes back to the
commits. `esc` goes back to the tab and the selection `L` was pressed on; in the Git popup the number keys
still switch tabs, so `3` always shows the full history. Over Files and
Customisations, which have no History tab, the file's history is a page over
the popup. `e`, `E`, `b` and `o` open the file. A file with no commits yet,
new or untracked, says so.

<img src="assets/blame.svg" width="100%" alt="The blame of open_selector.py over the Review tab: each line with a coloured strip at its left, and the short commit id, author and date of the commit that last changed it written once per run of lines from the same commit; lines the turn added have a green strip and say not committed yet; the code is in colours, the selected line is marked, and above the lines the selected line's commit, subject, author, date and age.">

`A` on a file, in the same places as `L` and from the history of a file,
blames the file as it is in the working tree, so the line numbers are the
editor's. The lines are grouped into blocks of lines one commit last changed,
and each block names its commit once, on its first line: its short id, author
and date. When a block starts above the screen, the first row on screen names
it too. A strip at the left says how recent each block is, in five steps from
grey for the oldest commit in the file to the accent colour for the newest;
lines that are not committed yet have a green strip and say
`not committed yet`. The code is in the colours of the Files preview. The page
opens on the line `e` would open, in Review the line under the cursor, and the
top line names the selected line's commit: its short id, subject, author, date
and time and age, giving way from the right when there is no room. It follows
the selection.

`l` and `h` scroll long lines sideways, `0` and `$` jump to the first column
and to the end of the longest line, and `w` wraps them; the top line says
`columns 17–98` or `wrapped` at its right. A wrapped line keeps its strip down
all its rows, and its commit and number on the first. In a narrow popup the
author gives way first, then the date, then the short id; the line number and
the code always stay.

`enter` shows what the selected line's commit did to the file, under the name
the file had in that commit, with the blamed line marked and on screen. In
that diff `l` `→` `h` `←` `0` `$` `w` work as in every diff; `backspace` or
`enter`, or `h` `←` at the left edge, come back to the same line. `B` opens the
commit on GitHub with the same checks as History, `y` copies its sha, `e`, `E`
and `b` open the file at the line, `o` opens it in its own application, and
`L` shows the file's history. A new or untracked file, a deleted one, a binary
one, an empty one and one over 1 MB say why there is nothing to blame. Blame
runs `git blame --porcelain` in the background, through a private copy of the
index, and colours the code there once; only the rows on screen are built.

## Branches

<img src="assets/branches.svg" width="100%" alt="The Branches tab: four local branches, the current one marked with a dot, one of them two commits ahead of and one behind its upstream, each with its pull request as a coloured chip with a mark for passed, failed or running checks, and how long ago its last commit was. Under them the remote's three branches by name. On the right the selected branch's upstream, a green bar for the three commits it is ahead of main, its open pull request with three of four checks passed, its last commit, the three commits it has that main does not with their author and age, and the one file that differs from main with a bar.">

The fourth tab of the Git popup (`4`, or `--view branches`): the local
branches, with a `●` on the current one. Each row has the name, how far the
branch is from its upstream (`↑2 ↓1`, `in step`, or `no upstream`), its pull
request as a chip coloured by its checks (green `✓` passed, red `✗` failed,
yellow `…` still running, plain with no checks, in the branch colour once
merged and grey once closed), and how long ago its last commit was made. The
columns line up; when the list is narrow the age goes first, then the upstream
column, then the chip, and only then is the name cut, in its middle, so that
its start and its end stay. When the list is longer than the rail, `↑ more`
beside its title and `↓ more` under its last row say branches are hidden
there. Under the list each
remote's branches are named, the one `origin/HEAD` points to first, as many as
fit, and the rest counted; they cannot be selected.

The right side tells the selected branch in words: whether it is the current
branch or checked out in another worktree, its upstream, how far it is ahead
of and behind the default branch (`↑3`, a green bar, `│`, a red bar, `↓2`, both
bars on one scale), its pull request with its state, base branch and how many
checks passed, and its last commit with its author and age. Below come the
commits it has that the default branch does not, newest first, drawn as in
History, and the files that differ from the default branch since the two
parted, biggest first, each with its counts and a bar. Each list shows up to
eight and ends with `and N more` for the rest. Words too long for the pane wrap
between their parts. When the details are longer than the pane, `tab` steps
into them and the moving keys scroll them, with `↑ more` and `↓ more` on rows
of their own for what is hidden; `tab`, `esc`, `h` and `←` go back to the
list. Below 76 columns, where the details fill the popup, the moving keys
scroll them whenever they are longer than it. These are read in the background when you
select the branch, once until the list is read again. The default branch is
where `origin/HEAD` points, else `main`, else `master`; selected, it says so.

While a merge, rebase, cherry-pick, revert, `git am` or bisect is under way,
the current branch, or the branch being rebased, says so in orange in the
words Status uses, `merging other · 2 files in conflict`, on a row of its
own under its name on the right, wrapped when it is long, and in its row. In
the row the age, the upstream column and the chip give way to it, then the
name is cut, and only then does it shorten (`merging · 2 in conflict`,
`merging · 2 conflicts`, and last `2 in conflict` alone; with no file in
conflict, down to `merging`). The row of the branch being rebased does not name it again:
`rebasing onto main · 2 of 5`. Where git would refuse a key at such a time, codeMap says so at once
and runs nothing: `enter` and `n` say `a merge is in progress: finish it in
Status, or stop it in a terminal` (a rebase or `git am` is finished in a
terminal), `m` says so too while a merge or cherry-pick is under way or any
file is in conflict, and `D` on the branch being rebased says it is being
rebased. During a bisect git switches and creates branches as usual, and so
does codeMap.

`enter` switches to the selected branch with `git switch`. When the agent in this
worktree is working, codeMap asks first, because switching moves the files
under it. If git refuses because local changes would be overwritten, codeMap
names the files: `cannot switch: f.txt has changes that feature would
overwrite. Commit or discard them first.` For any other refusal, such as
another worktree having the branch, it shows what git said, one row for each
line git printed, wrapped when a line is longer than the row, and without
git's `error:`, `fatal:` and `hint:`. When that is more than six rows, the
hints go first, then the middle: the first lines stay, and so does the last
line that says what to do, such as `remove the file manually to continue.`,
with `… 3 lines more` between them counting the lines left out. Nothing
changes. In a bare repository, which has no working
folder, `enter`, `n` and `m` are refused.

`n` asks for a name on the bottom line, then creates the branch from the
current `HEAD` and switches to it. A name git would not accept, or one that is
taken, creates nothing and says why.

`m` merges the selected branch into the current one with `git merge
--no-edit`, after a question that names both and says so when the agent is
working. If the merge would overwrite local changes, codeMap names the files,
as for a switch, and nothing changes. If the merge stops on conflicts, or a
hook refuses the merge commit, codeMap leaves it exactly as git left it and
says so; the Status tab lists the files in conflict or staged (see
[While a merge or rebase is stopped](#while-a-merge-or-rebase-is-stopped)).
It never aborts, rebases or squashes.

`D` deletes the selected branch with `git branch -D`, after a question. When
the branch's last commit is also on another local branch or on a
remote-tracking branch, as it is for a merged or squashed pull request whose
remote-tracking branch is still there, the question is plain. When it is not,
the question counts the commits that are on no other local or remote-tracking
branch and says they would become unreachable. The current branch, and a
branch checked out in another worktree, are never deleted.

Every question goes ahead only on a plain `y`. Any other key, and any pasted
text, keeps things as they are. Only a key typed after the question is on
screen answers it; a `y` typed before it was shown is dropped and the question
waits.

Pull requests come from your own [`gh`](https://cli.github.com): the first
time the tab is shown codeMap runs `gh pr list` in the repository, in the
background, and gives it five seconds. Without `gh`, without a login, offline
or outside GitHub the tab works the same, and one line says why there is no
pull request information. `B` opens the selected branch's pull request, or
else the branch's page on GitHub; `y` copies the branch name.

Branches never pushes, pulls or fetches, never creates, changes or deletes
anything on a remote, and never stashes, rebases or resets.

## Worktrees

<img src="assets/worktrees.svg" width="100%" alt="The Worktrees tab: two worktrees, the one the popup shows marked with a dot, each with its branch as a coloured chip, the agent working in it and a count of its uncommitted files and lines. On the right the selected worktree's branch, its upstream one commit ahead, the agent codex marked as working, its last commit, one staged file and two that are not staged, each with a bar.">

The fifth tab of the Git popup (`5`, or `--view worktrees`): every worktree of
the repository, the main one first. Each takes two lines: its path, with a `●`
on the worktree the popup is showing, then its branch as a chip, the herdr
agents working in it (`●` working, `○` idle, or `no agent`) and what is
uncommitted there, as in `3 files +62 −26`, or `clean`, with `locked` after it
when git keeps the worktree locked. A worktree stopped in a merge, rebase,
cherry-pick, revert, `git am` or bisect says so first, in orange, with its
files in conflict, as in `merging other · 1 file in conflict · 2 files +3 −1`,
in shorter words when the row is narrow (`merging · 1 in conflict`,
`merging · 1 conflict`, and last `1 in conflict` alone; with no file in
conflict, down to `merging`). On a narrow row the counts give way first, then
the files, `locked` and the agents, then the chip is cut in its middle, and
what is under way goes last, its files in conflict after everything else. `clean` means nothing at all is uncommitted, in conflict or
under way. `↑ more` and `↓ more` mark worktrees hidden above and below. Each worktree's state is read from its own git folder. The chip is in the branch colour on the
worktree the popup is showing, in a steady colour of its own for every other
branch, and muted with the short hash when `HEAD` is detached. The right side
tells the selected worktree in words: what is under way there, first and in
full under its path, its branch, its upstream and how far apart they are, each
agent and its state, its last commit (short hash, subject and age), and its
changed files under **in conflict**, **staged** and **not staged** as the
Status tab lists them, each with a bar for its size, except an untracked file,
which keeps its `?`, and a binary one. Each group lists up to eight, more when
there is room, and ends with `and N more` for the rest; long details scroll as
they do in Branches. A locked
worktree says so with the reason git recorded, and one whose folder is gone
says that `git worktree prune` forgets it. Outside herdr the tab shows no
agents.

`enter` points the whole popup at the selected worktree: Status, Review, History
and Branches then show that worktree, the header names it, and the tab stays
on Worktrees, so the worktree you came from is one `enter` away. When herdr
reports an agent whose working directory is inside that worktree, the popup
follows that agent, the first one that is working when there are several:
Review shows its turns, `P` and `S` send comments to it, and `e` opens the
editor beside it. With no agent there, Review starts at "since `HEAD`", as it
does outside herdr. A worktree whose folder is missing cannot be shown.

`y` copies the selected worktree's path, `e` and `E` open its folder in the
editor and in VS Code, and `o` in the file manager, by the same rule as `o`
on a folder in Files. On a worktree whose folder is missing they say so on
the last row.

Worktrees only reads. It never adds, removes, locks or prunes a worktree, and
it reads each one's status through a private copy of that worktree's index, so
looking at six worktrees writes into none of them. The list is read every
time you enter the tab, on `r`, and after you stage, commit, discard or act on
a branch from another tab. It stays on screen while it is read again, and `r`
says how many worktrees it read.

## Standalone

The binary runs without herdr:

```sh
codemap                          # the current directory
codemap path/to/repo --view files
codemap doctor                   # where codeMap looks for herdr, its theme and state
codemap --help
```

It is `target/release/codemap` in the plugin directory, which is
`~/.local/share/codemap/versions/<tag>/` after the installer; link it onto
your `PATH` to use it anywhere. Outside herdr there is no focused agent, so Review
starts at "since `HEAD`"; turns the hook recorded in that repository are still
one `s` away. Pinning (`p`, `T`) and sending comments need herdr.

## Configuration and theme

codeMap has no settings file of its own; it follows herdr.

- **Keys:** the `[[keys.command]]` entries in [Keys](keys.md).
- **Theme:** codeMap reads `[theme]` from herdr's `config.toml` (`name`,
  `auto_switch` with `dark_name`, `[theme.custom]` and `[theme.custom.dark]`)
  and uses the same 18 built-in palettes as herdr. With `auto_switch`, codeMap
  cannot see the host's appearance and always uses `dark_name`, or
  `catppuccin` when it is not set, where herdr would use the dark sibling of
  `name`. A name codeMap does not know also gives `catppuccin`. The screenshots use `name = "dracula"`
  with `sidebar_bg = "#21222c"`.
- **Paths:** herdr's config comes from `HERDR_CONFIG_PATH`, else
  `$XDG_CONFIG_HOME/herdr/config.toml`, else `~/.config/herdr/config.toml`.
  Turn checkpoints go to the plugin state directory herdr assigns
  (`~/.local/state/herdr/plugins/dev.codemap/` by default);
  `CODEMAP_STATE_DIR` overrides it.
- **Pull requests:** the Branches tab runs `gh` from your `PATH`.
  `CODEMAP_GH` names another program to run in its place.

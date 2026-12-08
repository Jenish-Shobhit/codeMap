# Changelog

All notable changes to codeMap are documented in this file.

The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.1.0/),
and this project adheres to [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

## [Unreleased]

### Added

- `r` reads the page again on Status, Review, History, a file's history and
  Branches, as it already did on Worktrees. The page stays on screen while it
  is read, the selected row, the scroll and an open commit stay where they
  were, and the last row says what was read, as in `read 6 files again`. A
  second `r` before the first read is back does nothing (#123).
- The commit box scrolls, so a long message stays workable. Its body wraps
  long lines between words and follows the caret, its first and last rows
  end with `↑ more` or `↓ more` when there is more above or below, and what
  you type and paste goes in at the caret. `←` `→` move the caret a
  character, `Home` `End` to the ends of the line, and in the body `↑` `↓` a
  row and `PgUp` `PgDn` a page. A long subject shows the part around the
  caret (#124).

### Fixed

- The commit box hands its message to git on standard input. Before, a body
  longer than 128 KiB could not be committed on Linux, and on macOS git
  changed a letter typed with a separate accent into the one character that
  looks the same.
- `y` no longer refuses a file the agent wrote while `x` was reading it,
  when the question already counted the new text: `x` now reads the file's
  row before it looks at the file, both when it asks and when `y` answers.
- Every question, and the message after it, names a file, branch or folder
  as the list writes it: a zero-width, bidi or other hidden character shows
  as `·`, and so does a space at the start or end of a name (`·lead.txt`)
  and, anywhere in a name, a space that is not the plain one, such as a
  no-break space.
  Before, the question dropped such a character or space, so it could read
  as the name of another file. The list now shows U+200C, U+200D and U+FE0F
  in a name as `·` too, and the top line shows a line break in a worktree's
  folder name as `·`.
- The `x` question calls an untracked link a link.
- `delete` did nothing in the commit box and in a line you type. In the
  commit box it now deletes the character after the caret; in a find, a
  filter, a new branch name or a review comment it does what `backspace`
  does (#135).
- `backspace` in the commit box and in a line you type took away part of a
  character, leaving half a flag or a hanging joiner to be committed. It now
  takes what `←` and `→` step over, a letter with its accents or an emoji
  made of several whole, and so does `delete` (#135).
- The commit box changed its width and place when `tab` moved between the
  subject and the body, so the text wrapped again on every `tab`. It now
  keeps one frame whichever field has the caret (#135).
- In a repository whose index holds out-of-date file times, as after the
  folder is copied or restored from a backup, every read of Status, Review,
  blame and Worktrees made git read every file again, for as long as the
  popup was open. The popup now keeps the copy of the index git brought up
  to date and uses it until the repository's own index changes, so only the
  first read is slow (#133).
- A name or a word on a narrow page is shown whole or gives way whole (#136):
  - History's side cut a file name with no folder at its start (`…GELOG.md`).
    The name now takes the room of the bar, then of the counts, and only a
    name that still does not fit is cut, at a folder or in its middle.
  - Status's count line dropped the words of its counts at 80 columns
    (`17 conflict · 0 · 1 not`). Each count now keeps its words, a count of
    nothing goes first, then the others from the right
    (`17 in conflict · 1 not staged`). What is under way says `1 in conflict`
    in Status, Branches and Worktrees, never `1 conflict`.
  - A file in conflict in Status no longer has its name cut to make room for
    what happened to it: the words go first.
  - Status's branch row cut the upstream's name (`origin/ma…`). The name now
    goes whole, then how far the branch is, and a long branch name is cut in
    its middle, as Branches cuts it.
  - Customisations cut a row's hint inside a word (`feedb…`, `fable · au…`).
    A hint now shows whole, keeps its first parts, or keeps whole words of a
    description, or goes.
- Files marked a file git does not track yet, and a repository of its own,
  `A`, though its `?` list says `?` means not tracked yet; it now marks them
  `?`, as Status does. A file in conflict was marked `M`, `A` or nothing; it
  is now `U` in the conflict colour, as in Status and Review, and the `?` list
  says so (#136).
- `space` on a file in conflict in Review's list said nothing. It now says
  what it says in the diff: `f.txt is in conflict: resolve it first, then
  review it` (#136).
- `r` held on Status, Review or Branches read the page once for every press,
  one read after another, and the popup answered nothing until all had run.
  Now an `r` typed before the read is back does nothing there too, as on the
  other pages, and the moving keys typed meanwhile act once it is back
  (#134).
- `r` after the repository's folder was removed said
  `git: git: No such file or directory`, as if git were missing, and History
  kept its old commits under a title that counted them. Every page now says
  `codeMap could not run git: the folder is gone` and names the folder.
  History and a file's history drop the commits they can no longer read.
  Only what git itself said starts with `git:` (#134).
- No list cuts a name at its start any more (#142). Status, Review, the
  Worktrees and Branches pages, Files, Customisations and the questions that
  name a file cut a long path at a folder (`…/guides/setup.md`) and a name
  with no folder in its middle (`a-rather-lon…CHANGELOG.md`), so its start and
  its extension both show. Before, they showed only its end
  (`M …GELOG.md`). A fact in a Customisations entry, such as its sections,
  now gives way a whole part or a whole word at a time, and ends with `…`
  to say there is more.
- Closing the popup while a read still ran, with `q` or ctrl c, left its
  copies of the index (`index.kept.*`, `index.source.*`) in the state folder
  until the next popup read there. Closing now removes every copy the popup
  made, also those a read still uses (#145).
- A `sharedindex.*` file left in the git folder after split index was turned
  off made every read copy the index again. codeMap now asks git whether the
  index is split and keeps one copy, as for any other index (#145).
- How it works now says that git checks a kept copy of the index with every
  stat field, stricter than plain git with `core.trustctime=false` or
  `core.checkStat=minimal` (#145).
- Every read through a copy of the index keeps a sparse index sparse, and any
  object git writes during it goes to a private folder in the state folder,
  removed when the popup closes, never to the repository. The Files tree, too,
  lists a sparse index without unfolding it.
- A key acts only on a page or a question that is on screen. While `r` reads
  Status, Review or Branches again, the moving keys typed meanwhile act in
  order, `?`, `q`, `esc` and `ctrl c` act as always, and any other key or
  paste does nothing; the last row says so once, as in
  `x typed before the page was read again · nothing done`. A question is
  answered only by a key typed after it is shown, and an `enter` typed before
  the commit box or a name box is shown commits, creates or saves nothing.
- A popup acts only on the repository it opened on. git looks for it in the
  popup's folder and never above, and when the folder is no longer that
  repository, as when its `.git` is removed or points at another repository,
  every Git page says `codeMap could not run git: the folder is no longer the
  repository that was opened` and names the folder, shows none of the rows it
  read, and no key writes until `r` finds the same repository there again.
- At 80 columns a merge or a rebase keeps its files in conflict on every row
  again. A count of files in conflict reads `17 conflicts` (`1 conflict`)
  where `17 in conflict` does not fit, before any other fact goes; a row that
  says what is under way always names the files in conflict, and they are the
  last thing it gives up. A merge with 17 files in conflict and one more
  changed file reads `17 conflicts · 1 not staged` on the Status count line
  and `merging · 17 conflicts` on Branches, not `17 in conflict` alone and
  `merging`; the Worktrees row says `17 in conflict`, not `merging · 1 file
  +1`. A rebase stopped at 25 of 50 reads `rebasing 25/50 · 1 conflict` on
  Status and `rebasing · 1 conflict` on Branches. Counts of nothing on the
  count line go together, so `1 in conflict · 0 staged` no longer keeps one
  of them (#146).
- A file whose name ends in a space is no longer shown as renamed from
  itself (`end  ← end`). Only git's own rename and copy lines say where a
  file came from (#146).
- Every git command codeMap runs to look, in Files, History, Branches,
  Worktrees and blame as in Status and Review, keeps any object it writes in
  the private folder of the state folder, runs no hook, and in a partial clone
  downloads nothing: a page that needs a file the clone left on its remote
  says `codeMap could not read it: this partial clone may lack it, and codeMap
  downloads nothing`. The keys that write run git as before.
- Every git command codeMap runs drops `GIT_DIR`, `GIT_INDEX_FILE`,
  `GIT_OBJECT_DIRECTORY` and the other variables that point git at another
  repository, so a popup reads the repository it shows whatever its
  environment holds. Turn diffs read a repository whose path holds a `:`.
- After the repository's folder was removed with the popup open, `n` on
  Branches said the new name was not a valid branch name, a switch, a commit
  and the other writes put `git:` before codeMap's own words, Status said it
  twice, Worktrees showed `unreadable` and git's `fatal:` line, and History
  stayed on `reading files…`. Each now says
  `codeMap could not run git: the folder is gone` and names the folder, once.
  A commit whose files cannot be read, as in a partial clone that left them on
  its remote, says why where its files would be, also in the open commit,
  with no `reading files…` above it, and the last row no longer says it
  again. When the folder is still there but no longer the repository, the
  Worktrees page says so as the other pages do, and a branch write says it
  once (#147).

## [0.3.0] - 2026-12-08

The Git popup is redrawn to be read at a glance: Status opens on the branch
and what is under way, files in conflict have a group of their own, History
draws the commit tree, every diff marks the words that changed, and Blame is
a page. The Files preview colours code and says what a file that is not text
is. The keys that write (`space`, `x`, `c` and the branch keys) act on exactly
the row they name, and say why when they will not. Four rounds of tests on
the real popup found the faults fixed below; several were security weaknesses
in 0.2.0, listed under Security, so update.

### Added

- The Files preview shows code, configuration and Markdown in colours from
  your herdr theme, for 23 languages, and a line the last turn added gets a
  tinted band as well as its `+`.
- The Files preview says where you are on the right of its top line, such as
  `lines 106–136 of 439`. In the preview `l` and `h` scroll long lines
  sideways, `0` and `$` jump to the first column and to the end of the longest
  line, and a muted `…` marks the side that has more. `w` wraps long lines;
  Markdown and plain text start wrapped, code and configuration do not, and
  each kind keeps your choice until codeMap closes (#48).
- A file that is not text says what it is, its size in pixels for a PNG,
  JPEG, GIF, WebP or BMP picture, its size and when it changed (#48).
- `o` opens the selected file or folder in its own application, in Files,
  Customisations, Status, Review, an opened commit, a file's history, blame
  and Worktrees.
  Pictures, PDFs, audio, video, plain text and Markdown open at once; a
  script, an app or any other file the system might run opens only after a
  question (#48).
- Customisations shows the text of the selected instruction, skill, agent,
  command or memory file under its facts, with line numbers, colours and long
  lines wrapped. `tab` steps into the file to read all of it: `j` `k` `g` `G`
  scroll, `w` wraps or unwraps long lines, `l` `h` `0` `$` scroll sideways,
  `enter` opens it in the editor at the highlighted line, and `esc` or `backspace` go back.
  The top line says where you are, such as `lines 9–33 of 62`. `/` finds an
  entry by name, as in Files (#60).
- Status opens on the branch, how far it is from its upstream, and its last
  commit with its age. One bar splits what changed into staged, not staged
  and new files, each group title carries its totals, and each file its
  counts and a bar (#59).
- Every diff in the Git popup (Status, Review, an opened commit, a file's
  history and blame) has a column of old and of new line numbers, colours the
  code as the Files preview does, and lights the words that changed between a
  removed line and the added line that replaces it. `l` and `h` scroll long
  lines sideways, `0` and `$` jump to the first column and to the end of the
  longest line, and `w` wraps them. Only the rows on screen are built (#59).
- Review's file list shows each agent with what it changed, how many hunks
  you reviewed with a bar that fills with green, and `✓ 3/3` on a file once
  all its hunks are reviewed. A comment shows in yellow under its line (#59).
- The commit box shows how many lines the staged files add and remove, and a
  folder in Files totals what changed inside it and gives each changed file a
  bar (#59).
- Blame writes each commit once at the top of its block of lines, and again
  on the first row on screen. A strip at the left steps from grey for the
  oldest commits to the accent colour for the newest, green for lines not
  committed yet. The top line names the selected line's commit with its
  subject, author, date and age. The code is in colours, `l` and `h` scroll
  long lines sideways, `0` and `$` jump to the first column and to the end of
  the longest line, and `w` wraps them. In a narrow popup the author gives way
  first, then the date, then the sha. `enter` marks the blamed line in its
  commit's diff and opens the diff on it, and `G` and `End` now work there
  too (#65).

### Changed

- Pasted text now arrives as one paste in every tab, not only in Status and
  Branches, so a paste never acts as keys; it goes into a search or a comment
  being typed, and answers no to a question.
- The commit box names its keys in words (`enter`, `tab`, `ctrl u`, `esc`), as
  the `?` list and the questions do, and an opened commit, a file's history
  and blame no longer end their top line with `⌫ back` (#53).
- The commit box and the questions (discard, switch, merge, delete, open)
  leave two columns between their frame and their text, and a question is as
  wide as the commit box.
- The `?` list of every page lists each key that works there and only those,
  in sections titled in the accent colour, and pages with code or a diff have
  a `long lines` section. It scrolls with `j` `k` and says `↓ more · j k
  scroll` when it is taller than the popup, down to a 40 by 8 terminal (#66).
- `r` in Worktrees says how many worktrees it read, and `e`, `E` and `o` on a
  worktree whose folder is missing say so on the last row instead of doing
  nothing (#66).
- `j` `k`, `ctrl d` `ctrl u`, `PgDn` `PgUp`, `g` `G`, `Home` and `End` move
  through Review's file list while it has the focus; `PgDn` `PgUp` move 20
  rows in the Customisations list; `g` `G` `Home` `End` jump to the top and
  the end of a diff in a file's history; and `Delete` steps back wherever
  `backspace` does (#66).
- The number keys do nothing in the Files popup, which has one page, and
  `tab` does nothing where there is only one pane, such as Branches and
  Worktrees while their details fit (#66).
- The foot of Review's file list no longer repeats the scope the header
  names. It stays when it says something the header does not, such as how
  long ago the turn ended or that there are no commits yet (#53).
- The hunk under the cursor is marked by its bold heading on the cursor's
  band, and the cursor row by its band, instead of a bar and a `›`. `h` at the
  left edge of a diff goes back, and `l` in the lists of Status and Review
  steps into the diff (#59).

- `codemap --help` opens with what codeMap is today: your agents' files, what
  they changed, and what they run with.
- No popup has a line of keys at its foot any more, and the Files tree has no
  `marks` line: the tree, the lists and the diffs get those rows. `?` lists the
  keys of the page you are on, scrolls with `j` `k`, says what `tab` does and
  what the Files marks mean. A search, a comment or a new branch name is typed
  on the last row with its own keys, and a message shows there until the next
  key. The header names the scope in every case, including
  `since HEAD · no turn checkpoint yet`.
- History draws the commit tree on the commit's own row, with no rows between
  commits, a lane and a colour for each branch, `◉` on `HEAD`'s commit, and
  lanes that narrow and then fold into `…` when there is no room. Each row
  shows the sha, the subject with its kind in colour, chips for branches and
  tags, the author and the age. The side shows the whole message and each
  file with a bar. `enter` opens a commit as a page of its own: its files on the
  left, the chosen file's diff on the right, `tab` between them and `]` `[`
  between hunks. `/` finds a commit by words, author or sha, and `a` shows
  only the current branch. A file's history uses the same rows.
- Branches lines up each branch's upstream, its pull request as a chip
  coloured by its checks, and how long ago its last commit was, and names the
  remote branches under the list. The side adds a bar for how far the branch
  is ahead of and behind main, its last commit, the commits not on main with
  their author and age, and the files that differ from main with a bar each.
  Worktrees shows each branch as a chip, says `no agent` where none works,
  and adds the last commit and a bar beside each changed file (#57).
- Customisations writes names in full, and its list grows to fit them, up to
  about two fifths of the popup; a row's hint sits at its right edge and gives
  way before the name. Kinds are titled in the accent colour with their count;
  an empty kind keeps its title and `0`, muted (#60).

### Fixed

- A folder in Files with no changes says `nothing changed here since HEAD`
  instead of `nothing changed here in since HEAD`, and reads right in every
  scope (#52).
- A file of one line longer than 512 KB, such as minified JavaScript, shows
  the part that was read and says only that part is shown, instead of an
  empty preview (#55).
- Review no longer says `session · turns 3–3` for a session of one turn (#53).
- The empty Review page names the commit `HEAD` points at, instead of the
  newest commit of any branch (#62).
- A commit that several branches point at keeps its subject in History, a
  file's history and the Branches side, where the branch names used to take
  the whole row. The subject keeps at least half the room it needs; the names
  follow, `HEAD`'s branch first, then other branches, tags and remote
  branches, with one that repeats a branch beside it last. A name that does
  not fit is cut with `…`, and the ones left over are counted in a muted
  chip such as `+2`. The side and an opened commit list every name in full,
  over as many rows as they need (#63).
- Outside herdr, or when codeMap is pinned, the popup comes back when the
  editor closes, instead of sometimes ending with `The cursor position could
  not be read within a normal duration`. codeMap no longer asks the terminal
  where the cursor is: it clears the screen and draws all of it again. An
  editor that cannot start, or that exits with an error, is named on the line
  at the foot of the popup (#70).
- Outside herdr, or when codeMap is pinned, `ctrl c` typed in the terminal
  while an editor that leaves the keyboard alone runs (such as
  `EDITOR="code -w"`) no longer closes codeMap as well. codeMap ignores the
  interrupt and quit signals from just before the editor starts until it
  ends, and the editor still gets them, as with git (#73).
- A test of blame on a long file no longer fails on a slow machine: it counts
  the rows each frame builds instead of timing them (#58).
- Review's file list moves in the order it is drawn: folder by folder, the
  files at the top of the repository first, as in Status. Review opens on the
  first file of the list, and `j` `k`, `}` `{`, `]` `[` and `space` go down
  and up it, where they used to follow the plain order of the paths and could
  jump up the list. Changing the scope with `s`, or a new read of the
  changes, keeps the selected file selected while it is still there (#75).
- Review's file list follows the selected file when there are more files than
  rows, as Status does, where it used to stay on its first rows. Its top row
  always names the folder of the files under it, `↑ more` at its right says
  there are rows above, and `↓ more` on its last row that there are rows
  below (#76).
- Review writes the file names in full in a narrow popup, where it used to cut
  every name to four letters to keep room for the counts. The counts and the
  reviewed hunks take only the width they need and give way to names of up
  to 24 letters: first the gaps shrink, then the reviewed hunks go, then the
  counts. A longer name asks for no more room than that, so at full size every
  file keeps its counts and reviewed hunks whatever the names; a name too long
  for its room keeps its end, `…_profile_card.tsx`. At full size the counts
  and the reviewed hunks now end at the right edge of the list, as in the
  approved drawing (#77).
- The Files tree lists links, submodules, pipes and sockets, which it used to
  leave out, each with a muted mark: `→ target`, `→ nothing` in the warning
  colour, `submodule`, `pipe`, `socket` or `device`. The preview shows the
  file a link leads to inside the worktree and says what any other entry is
  without reading it; `e`, `o` and `b` say why they do nothing on a link to
  nothing or a pipe. A tree 40 folders deep keeps every name readable, a tab,
  a line break or another hidden character in a file name shows as `·` on
  every page, the line count covers the whole file (`9039+ lines` until it is
  done) and sizes round to the nearest, `4.9 KB` for 5,000 bytes (#85).
- The diff in a file's history and the diff of a blamed line's commit no
  longer go blank when `G`, `End`, `space` or `PgDn` moves past their end:
  the same frame shows their last row.
- A diff says what changed when it is not the text. A change of mode reads
  `now runs as a program (100644 → 100755)` beside the counts and in place of
  "no text changes"; a change of line endings alone reads `line endings
  changed · LF → CRLF`, and a removed and an added line that differ only by
  a carriage return show a muted `␍` on the side that has it; a link says
  `link → target`. A link not tracked yet shows as git will add it, one line
  with the path it points at, and the file it leads to is no longer read. A
  repository inside the worktree is listed as `nested/`, as git lists it.
  The same in Status, Review, an opened commit and a file's history (#84).
- History's "all branches" lists the local branches, the remote branches, the
  tags and `HEAD`, and no longer the commits of a stash or of notes; the title
  counts the same commits (#79).
- An opened commit with a message longer than its subject shows the first
  lines of the message on the left and a `message · N lines` row above the
  files. `k` from the first file chooses the row, and the right side shows
  the whole message, wrapped and scrolled like a diff; `e`, `L` and the other
  keys that open a file say "no file is selected" there (#80).
- Every diff of an opened commit, of a file's history and of a blamed line's
  commit stops scrolling when its last line reaches the bottom of the pane,
  wrapped or not, and a diff shorter than the pane does not scroll (#81).
- History's header counts every local branch, not only those among the
  loaded commits. When the list holds only the latest 2,000 commits, find
  says so: `matches · 0 · searched the latest 2000 of 20000`. In a shallow
  clone the oldest commit says `shallow · history ends here` instead of
  showing a `grafted` branch chip (#82).
- Status says when a merge, rebase, cherry-pick, revert or bisect is under
  way, and lists files in conflict on their own, each with git's state in
  words; `space` marks one resolved, asking first while it still has
  conflict marks, `x` says why it does nothing, and `c` names the files
  still in conflict, sends a rebase to the terminal, or commits a finished
  merge with both parents. A rebase names the branch being rebased, and
  Review marks the same files (#78).
- What git prints keeps its lines apart and takes the rows it needs on
  every page. A refused switch or merge names the files it would overwrite;
  the commit box shows the end of what a hook said and counts the lines
  before. A tracked file that became a pipe no longer empties Status and
  Review, and a bare repository says it has no working folder instead of
  "not a git repository" (#86).
- A popup narrower than 70 columns shows one pane at a time, the list first
  and across the whole width; `tab`, or the key that steps into the other
  pane, shows the diff, preview or details, and `tab`, `esc` or `h` at the
  left edge come back. Review opens on its file list there. Tabs that do not
  fit are cut with `…`, the others before the one you are on; a long folder
  in the header keeps its last names (`…/work/repo`); and a window too small
  for codeMap says so in words that fit, never cut mid-word (#83).
- A count of one says so: `1 line, 1 key` for a settings file, and `1 plugin`,
  `1 server`, `read 1 worktree again` and `0 of 1 check passed` (#87).
- Customisations lists a skill, agent or command that is a link to nothing,
  and a skill folder without `SKILL.md`, in its section and its count, marked
  in the warning colour; the right side says `this link points at nothing ·
  <target>` or `this skill folder has no SKILL.md`. Before, they were left
  out without a word (#87).
- Worktrees shows a lock reason as written, `on a USB stick ·[31mred`,
  instead of git's quoted `"on a USB stick \033[31mred"`: the list is read
  with NUL between fields, so a line break in a reason or a folder name no
  longer splits it, and shows as `·` (#87).
- A long file name in Status and on a folder's page in Files is cut one cell
  short, so it never runs into its count, as in `name with spaces.t… +1` (#87).
- Status lists a submodule with only files not tracked in it, as `git status`
  does. Every changed submodule is one `M` row whose right side says
  `submodule · new commits`, `submodule · changed files` or
  `submodule · has files not tracked`, in place of `Subproject commit` lines.
  `space` stages a submodule only when it is on a new commit; otherwise, and
  for `x`, the message line says the changes are inside the submodule (#87).
- A tab pasted into the commit box becomes one space, in the subject and in
  the body, where `tab` moves between the two; before, `a<tab>b` was committed
  as `ab`. The same goes for the find lines and the new-branch line (#87).
- A file that became a link, a link that became a file, or either that became
  a submodule is one `T` row, counted once, and says `now a link`, `now a file`
  or `now a submodule` beside its counts, in Status, Review, an opened commit,
  the history of a file, blame's commit and the files that differ in Branches.
  Before, it was a `D` and an `A` row of the same name, counted twice. `space`
  stages and unstages the path as a whole. `x` asks `l2f is a file now.
  Discard it and bring the link back? Its text will be lost.` and then says
  `l2f is a link again`; before, it asked only about "the deletion", or said
  the path was new to the index (#94).
- Files lists a folder it cannot read, marked `cannot be read (no
  permission)`, and `enter`, `l`, `e` and `o` on it say so; before, it was
  left out of the tree. The counts leave it out. A folder with a repository of
  its own that is not tracked is marked `repository` and says `a repository of
  its own · not tracked here`, as Status does; before, it was called a
  submodule, `not added yet` (#101).
- A carriage return inside a line of a file shows as a muted `␍`, one column
  wide, in a diff, the Files preview, blame and a commit's message; before,
  `alpha\rbeta` read `alphabeta` (#102).
- A commit that `git replace` put in place of another says `replaced with git
  replace` as a quiet note; before, `replaced` was drawn as a local branch.
  Any other mark git puts on a commit that is not a branch or a tag is a note
  too (#102).
- A box drawn over wide text, such as Chinese or Japanese, keeps its left
  border; before, a character the edge cut was drawn over it. This holds for
  the keys box, every question and the commit box (#102).
- A merge commit's page says what it merged into what and that its diff is
  against the first parent: `merge of feature into 1a2b3c4 · diff against the
  first parent` (#102).
- Worktrees counts the files in conflict in each worktree, first and in the
  conflict colour, and says what is under way there, `merging other · 1 file
  in conflict`; a worktree is `clean` only when nothing at all is going on
  (#95).
- Branches says what is under way beside the current branch, or beside the
  branch being rebased, in the words Status uses. While a merge, rebase,
  cherry-pick, revert or `git am` is under way, `enter`, `n` and `m` say at
  once why git would refuse them, and `D` does the same for the branch being
  rebased. The commit box says it commits a merge only when git will make one
  (#95).
- A refusal on Branches keeps git's lines apart, as Status does, instead of
  joining them with `·`. A message too long for its rows keeps its first
  lines and the last line that says what to do, and `… 3 lines more` counts
  lines, not rows. The commit box shows the last line a hook printed and
  counts the lines before it, those past the 2,000 it keeps included, the
  same at every width (#96).
- Status's list keeps the group title (`in conflict · 17`, `staged · 1`,
  `not staged · 3`) and the folder of the top file on its first rows while it
  scrolls, as Review does, with `↑ more` and `↓ more` where rows are hidden.
  The selected file stays in view with a row of room above and below, after
  `j` `k`, `g` `G`, the page keys and a new read after `space`, `x` or a
  commit. In a short pane the folder goes first, then the title, never the
  file (#97).
- A long folder above a group of files keeps its end, `…/d38/d39/`, in Status
  and Review, where it used to keep its start (#97).
- Review lists every file in conflict, also one that does not differ from
  `HEAD`, with its `U` and git's state in words, and counts the same files in
  conflict as Status. Marking such a file reviewed is refused until it is
  resolved (#97).
- Status's count line and its progress row shorten in steps that keep every
  number whole: `17 in conflict · 1 staged · 1 not staged` becomes
  `17 conflict · 1 staged · 1 not`, then `17 · 1 · 1` in the same colours. A
  rebase gives up `onto main` first, then cuts the branch name in its middle,
  and keeps `25 of 50` and the count of files in conflict. Worktrees and
  Branches shorten what is under way in the same steps (#97).
- Review's list title keeps what it compares and the number of files whole,
  `since HEAD · 1000 files`, from 70 columns up; the reviewed hunks beside it
  shorten first, from `reviewed 3 of 30 hunks` to `3 of 30 hunks`, `3 of 30`
  and `3/30`, then go. The top row of the diff in Status and Review keeps the
  file's name and its counts: `✓ 1 of 4 reviewed` becomes `✓ 1/4`, the chip
  loses its words and then goes, long words about what changed are cut, then
  the hunk number or `✓ 1/4` goes, then the place in a long line (#100).
- A key held with `alt`, `ctrl` or another modifier does only what the `?` box
  lists for it, `ctrl c`, `ctrl d` and `ctrl u`; any other does nothing, on a
  page and in a line you type. Before, `alt e` started the editor, `alt y`
  copied the path and `ctrl j` moved down, as the plain keys do (#99).
- On the message row of an opened commit the `?` box lists only what works
  there: `]` `[` and the long-lines keys are gone, since the message always
  wraps, and `tab` says it goes into the message (#99).
- While long lines wrap, every diff (Status, Review, an opened commit, a
  file's history and the commit of a blamed line) and a commit's message
  scroll by rows, so a line taller than the pane reads to its end. Before, the
  pane stopped at the top of that line and `j`, `PgDn` and `ctrl d` did
  nothing. `G` ends with the last row at the bottom, and `]` `[` put the hunk's
  heading at the top (#98).
- `G` in the Files preview and in a file read in Customisations ends with the
  last row at the bottom of the pane; before, it ended on the last line alone
  at the top of an almost empty pane (#98).
- `space` stages, unstages or marks resolved only the one path its row names.
  Where a folder took the place of a deleted file, it stages that deletion
  alone; a row whose path is now a folder, or whose entry would push another
  out of the index, is refused before git runs in the words `x` uses, such as
  `f is a folder now · codeMap will not stage a folder` or `f is a folder in
  the index · unstage the files in it first`. Before, it also staged or
  unstaged every file in that folder, and marked a file in conflict resolved
  with the folder's files in it (#109).
- `x` on an untracked file or link that stands where a tracked folder was
  deletes it after the question, as it does any untracked file; before, it
  said the file was tracked. Its refusals read like the others, with `·`
  (#109).
- A row in Branches and Worktrees keeps what is under way to the last. Its
  other columns give way first, then the name is cut in its middle, then the
  words shorten step by step, `rebasing · 25 of 50 · 1 file in conflict` down
  to `rebasing 25/50` and `rebasing`. Before, a narrow row said only `1 in
  conflict`, or was cut in the middle of a word or after a lone `·` (#110).
- The details in Branches and Worktrees say what is under way in full words
  on rows of their own, first under the name, and wrap long text between its
  parts. Each list of files shows some of its files before it says `and 9
  more`; before, `and 18 more` could stand with no file above it (#110).
- Long details in Branches and Worktrees scroll as Status does: `tab` steps
  in, `j` `k`, the page keys and `g` `G` scroll, and `tab`, `esc`, `h` or `←`
  go back to the list. `↑ more` and `↓ more` mark rows hidden above and below
  in the details and in both lists. Details that fit work as before (#110).
- Branch names and a worktree's branch are cut in their middle, keeping
  their start and end, so two long names that differ only at the end still
  read apart at 80 columns (#110).
- A worktree whose folder name holds a line break is read like any other.
  Before, it showed as `folder missing` and its branch as checked out
  nowhere (#110).
- A question box in a small popup keeps its answer line whole at every size
  codeMap draws: it gives up its margins, padding and empty rows first, then
  the answer line takes a shorter form such as `y deletes · other keys keep`
  or two rows, and a warning such as `this cannot be undone` takes a shorter
  form before it goes. The question is cut last, around the file's name, and a
  long path loses its start, never the name. Before, at 40x8 the answer line
  was gone and at 40x10 it read `any other key kee…` (#111).
- The commit box keeps its keys and the end of what you type at every size;
  before, the key line was gone below about 76x12 (#111).
- After a refused commit the box shows as many of the last lines as it has
  rows for, wraps a long line while there is room, and counts the lines it
  leaves out. A hook that refuses without a word reads `a hook refused the
  commit and said nothing`. Before, five or more lines showed only the last,
  a long line was cut without `…`, and a silent hook showed `git commit exited
  with exit status: 1` (#111).
- The `?` box wraps what a key does under its own column in a narrow popup,
  and scrolls with every moving key: `j` `k`, `ctrl d` `ctrl u`, `PgDn` `PgUp`,
  `g` `G`. Before, below 74 columns it cut the words off (#111).
- Status and Review read a repository whose `.git` cannot be written, with
  its branch and its lists. Before, they showed only `git: Permission denied
  (os error 13)`. An index codeMap cannot read is said with what it was doing,
  `codeMap could not read the index: …` (#112).
- In a Status popup of 8 or 9 rows the selected file still says its folder,
  `deep/a/b/c/au.txt`, its group, `staged` or `not staged`, and `↑↓` when rows
  are hidden; the blank row above the lists gives way first. Before, the list
  was one bare file name (#112).
- The Status count line keeps its words wherever they fit, `17 conflict · 0 ·
  1 not` at 80 columns; before, it fell to `17 · 0 · 1` there (#112).
- Two panes show side by side from 76 columns; from 70 to 75 one pane reads
  better, with History's subjects and the details of a worktree whole (#112).
- A merge commit's header says `into` only when its subject does, and takes
  the names from a subject in git's own words. Before, an octopus merge read
  `merge of b2, b3 and b4 into b1` though it was made on another branch
  (#113).
- A change of kind, a hunk's range and a count are shown whole or not at all:
  Review gives up `(100644 → 120000)` before `now a link`, a hunk's header
  drops its range before cutting a number, and a path is cut at a folder,
  `…/tests/pty.rs`. A file's history says the kind words too, `now a link`
  (#113).
- Customisations sums up a file by its first paragraph, not its first line,
  so the summary no longer stops mid-sentence, and a folder in `skills/`
  whose name starts with a dot, such as `.trash`, is not listed as a skill
  (#113).
- Moving keys pressed while a list is still being read act in order once it
  has been read, on History, a file's history, blame, an opened commit's
  files, Status, Review, Files, Customisations, Branches and Worktrees.
  Before, `j` pressed ten times on a large history was lost. A key that acts
  is still not kept, and History no longer says `0 commits` while it reads
  (#113).
- The Files tree and an opened commit's files mark rows hidden above and
  below with `↑ more` and `↓ more`. When the tree opens deep inside a folder,
  a row under its title names the folders above the top row, `deep/a/b/c/`
  (#113).
- A folder's changed files in Files, the folder a branch is checked out in,
  and a commit's author in History are cut at a folder or wrapped between
  words, never inside a name, and a folder with more changed files than rows
  says `and 3 more` (#113).
- `space`, `x`, and on Branches `enter`, `m` and `D`, leave alone a file or a
  branch whose name holds bytes that are not text, and any whose name reads
  the same, and say to use git for it.
- `x` on a file reads its row again before it asks, so the question counts the
  lines that are there at that moment, and says
  `a.py changed since the list was read · nothing asked` when the row is no
  longer in the list.

### Security

- The history of one file reads git's output with NUL between fields, so a commit message cannot be taken for a field.
- `b` on Linux with no browser named opens a file the way `o` does, after the same check and question.
- `x` refuses to discard a change when a folder now stands where the file was, or when a folder above it has become a link or a file, and says why. Before, putting the file back removed that folder with everything in it.
- `x` deletes an untracked file only while every folder above it is still a real folder, checked when it asks and again as it deletes. Before, if a folder above the file had become a link, the file the link led to was deleted, which could be a file outside the repository.
- `x` and `space` leave alone two paths in the index that are one file on the disk, as `README` and `readme` are where the disk does not tell case apart, and say so. Before, discarding the changes to one overwrote the other's uncommitted text.
- A file or a branch whose name holds bytes that are not text is shown with
  `�` in their place, so two different names could read the same on the
  screen, and `space`, `x`, `enter`, `m` or `D` on one row could act on the
  other name. These keys now leave such a name alone, with any name that
  reads the same, and say to use git for it.
- `x` asked about a file as the list had read it, and `y` then restored or
  deleted the file as it was by then, so a file that changed in between lost
  more than the question counted. `x` now reads the row again when it asks and
  when `y` answers, and leaves a file that changed as it is.

## [0.2.0] - 2026-12-04

codeMap becomes three popups over the focused agent's worktree: Files,
Customisations, and a Git popup with five tabs, Status, Review, History,
Branches and Worktrees. The Map and Flow views of 0.1.0 are gone. Releases
now ship a one-command installer that needs no Rust, and every archive and
the installer carry signed build provenance.

### Upgrading from 0.1.0

- A binding to `dev.codemap.flow` no longer works: the action went with the
  Map and Flow views, as did `--view map` and `--view flow`. Bind
  `dev.codemap.open` or `dev.codemap.changes` in its place.
- `dev.codemap.open` opens Review, the Git popup's tab for what the last turn
  changed, where it opened the Map.
- Three actions are new: `dev.codemap.files` opens Files,
  `dev.codemap.customisations` opens Customisations and `dev.codemap.git`
  opens the Git popup on Status. `install.sh` prints the default bindings and
  adds them with `--keys`; it will not replace a `dev.codemap` it did not
  install, such as one from `herdr plugin install`, without `--force`.
- `1` to `4` no longer switch between Map, Flow, Changes and History: in the
  Git popup `1` to `5` switch between Status, Review, History, Branches and
  Worktrees.
- codeMap now writes into the repository, from seven keys: `space`, `c` and
  `x` in the Status tab, and `⏎`, `n`, `m` and `D` in the Branches tab.
  Opening, reading and reviewing still write nothing.
- The Branches tab runs `gh pr list` when it is first shown and `gh` is
  installed, and `gh` contacts GitHub with your login. codeMap itself still
  opens no network connection.

### Added

- **Files**: a popup with the worktree as a tree and the selected file's
  contents beside it, opened with `dev.codemap.files` or `--view files`.
  Files the turn touched are marked, and added lines carry a `+`. `/` finds
  a file by name. The popup lands on the first changed file; when the marks
  arrive after you have moved the selection, opened or closed a folder,
  started a search or moved to the preview, they are still filled in and the
  folders that hold changed files still open, but the selected file and the
  row at the top of the tree stay where they were.
- **Files**: the tree colours each name by its kind, from the herdr theme:
  folders blue, documents teal, configuration and data peach, media and other
  binaries mauve, and hidden files and folders muted. Source code keeps the
  normal text colour.
- **Customisations**: a popup that lists what the agent runs with, opened
  with `dev.codemap.customisations` or `--view customisations`. Four scopes:
  the project's `CLAUDE.md`, settings, skills, agents, commands, hooks, MCP
  servers and memory; the same from `~/.claude`, with plugins; the
  configuration of herdr, yazi, neovim and other tools; and other agents'
  files. Secrets in those files are never shown.
- **Status**: the first tab of the Git popup, opened with `dev.codemap.git`
  or `--view status`. It lists the staged and the not staged files, untracked
  ones with a `?`, and shows the selected file's diff: the index against
  `HEAD` for a staged file, the working tree against the index for the
  others.
- **Staging, committing and discarding** from Status. `space` stages or
  unstages the selected file, or in the diff the hunk under the cursor, which
  `]` and `[` move and a bar marks. `c` opens a commit box with a subject and
  a body; a commit git refuses keeps the box and the text. `x` restores a
  file or a hunk from the index, or deletes an untracked file, after a
  question that only `y` confirms.
- **Branches**: the fourth tab of the Git popup, on `4` or `--view branches`.
  It lists the local branches with how far each is ahead of and behind its
  upstream, and one line per remote. The selected branch shows its upstream,
  the worktree it is checked out in, and the commits it has that the default
  branch does not.
- **Switching, creating, merging and deleting branches** from Branches. `⏎`
  runs `git switch`, and asks first when the agent in the worktree is
  working. `n` takes a name and runs `git switch -c`. `m` runs `git merge
  --no-edit` after a question, and leaves a merge that stops on conflicts for
  the Status tab. `D` runs `git branch -D` after a question that counts the
  commits no other branch has; the current branch and one checked out in
  another worktree are refused.
- **Pull requests and CI** in Branches, read with your own `gh`: each
  branch's pull request number with `✓`, `✗` or `…` for its checks, and its
  title, state and base branch. `B` opens the pull request, or the branch on
  GitHub. Without `gh` the tab says why and shows the rest. `CODEMAP_GH`
  names another program.
- **Worktrees**: the fifth tab of the Git popup, on `5` or `--view
  worktrees`. It lists every worktree of the repository with its branch, the
  herdr agents working in it and a summary of its uncommitted changes, and
  marks the one the popup is showing. The selected worktree shows its
  upstream, each agent and its state, and its staged and not staged files; a
  locked worktree and one whose folder is missing say so. The tab only reads,
  through a private copy of each worktree's index.
- **Jumping between worktrees**: `⏎` in Worktrees points the whole popup at
  the selected worktree, so Status, Review, History and Branches show it, and
  follows the agent herdr reports working there. `y` copies the worktree's
  path, and `e` and `E` open its folder in the editor and in VS Code.
- **History of one file**: `L` on a file in Files, Status, Review, or on a
  file inside the repository in Customisations, lists only the commits that
  touched it, following renames, as a plain list without the graph. `⏎`
  shows what the selected commit did to that file alone, under the name it
  had then. `⎋` goes back to where `L` was pressed; in the Git popup `3`
  still shows the full history. `e`, `E` and `b` open the file.
- **Commits on GitHub**: `B` in History opens the selected commit on GitHub
  when a branch on `origin` already holds it, and otherwise says why not;
  `y` copies its full sha. Both read only the local repository.
- **Blame**: `A` on a file in Files, Status, Review, the history of a file,
  or on a file inside the repository in Customisations, shows who last
  changed each line of the file as it is in the working tree: short commit
  id, author and date once per run of lines, with lines not committed yet
  marked as such. It opens on the line `e` would open. `⏎` shows what the
  line's commit did to the file, `B` opens that commit on GitHub, `y` copies
  its sha, `e`, `E` and `b` open the file at the line and `L` shows its
  history. New, untracked, deleted, binary, empty files, files over 1 MB
  and files that are not regular files say why there is nothing to blame.
- `E` opens the file in VS Code, `b` in the browser and `B` on GitHub, from
  Files, Customisations, Status and Review.
- **One-command install**: `install.sh`, published with every release from
  this one on, puts a prebuilt codeMap in `~/.local/share/codemap` and links
  it into herdr, with no Rust needed:
  `curl -fsSL https://github.com/Jenish-Shobhit/codeMap/releases/latest/download/install.sh | sh`.
  It checks the SHA-256, refuses an unexpected archive, updates its own
  install but will not replace a `dev.codemap` it did not install without
  `--force`, prints the key bindings for the actions the release has, adds
  them with `--keys`, and removes what it installed with `--uninstall`.
- **Signed build provenance**: from this release on, every archive and
  `install.sh` carries a GitHub artifact attestation, signed with Sigstore,
  that this repository's release workflow built it. Check a download with
  `gh attestation verify <file> -R Jenish-Shobhit/codeMap`; the attestation
  is also attached to the release as `codemap-<tag>.intoto.jsonl` for
  `--bundle`. The release notes show both checks.

### Changed

- `dev.codemap.open` opens Review, where it opened the Map.
- Each popup shows only its own views. The Git popup's tabs are `status`,
  `review`, `history`, `branches` and `worktrees`, which `1` to `5` switch
  between; Files and Customisations stand alone. The Changes view is the
  `review` tab: `--view changes` and the `dev.codemap.changes` action open it
  as before, and so does `--view review`.
- `?` lists the keys of the popup that is open, no longer every view's, and
  `j` `k` scroll the list when it is taller than the window.
- `e` opens the editor in a herdr split beside the agent's pane and closes
  the popup. Outside herdr it still takes over the terminal. With `$VISUAL`
  and `$EDITOR` unset the editor is `nvim` when installed, where it was `vi`.
- codeMap now writes into the repository, from three keys in the Status tab
  and four in the Branches tab, and nowhere else: `space` the index, `c` a
  commit, `x` the working tree, `⏎` and `n` the checked-out branch, `m` a
  merge and `D` a local branch. Opening, reading and reviewing still write
  nothing.
- codeMap now runs a program that uses the network: the Branches tab runs
  `gh pr list` once, when it is first shown and `gh` is installed, and `gh`
  contacts GitHub with your login. codeMap itself still opens no network
  connection.
- History no longer lists the worktrees under the graph, now that they have a
  tab of their own. Its header still counts them.
- Hunks in Review are named by the function line git prints in the hunk
  header, no longer by a parsed symbol.
- A renamed file in a diff says the name it was renamed from.
- Building from source no longer compiles C: the binary has no tree-sitter
  runtime or grammars.
- Upgraded `toml` from 0.8 to 1.2. herdr's `[theme]` settings resolve as
  before; `config.toml` files that use TOML 1.1 syntax, such as multi-line
  inline tables, are now read instead of falling back to the default theme.

### Removed

- The Map and Flow views, and with them symbol search (`/` in the Map), the
  `dev.codemap.flow` action, `--view map` and `--view flow`, and the `1` key
  in History that opened the Map on a commit. Bind `dev.codemap.open` or
  `dev.codemap.changes` in place of `dev.codemap.flow`.

### Fixed

- The hint line at the bottom of a popup keeps `? keys` when it is too narrow
  for every hint. It drops whole hints before it, where it used to cut the
  line in the middle of `? keys`.
- Two reads of one worktree's index at the same moment, from two popups or
  from two tabs of one, no longer disturb each other. Each read now copies
  the index under a name of its own; they shared one file, and a read could
  find it missing and show every file as deleted or untracked. Copies left by
  a popup that was closed in the middle of a read are removed by the next
  one.
- A commit message can no longer make History run git with an option of its
  own. A message holding a control character could list a commit that does
  not exist, and selecting it ran `git show` with the text after the
  character as an option, which could overwrite a file. History now lists
  only real commit ids and tells git where its options end.
- A diff of a file renamed to or from a name with accents or other non-ASCII
  letters, such as `日本`, no longer closes the popup. When git printed both
  names without quotes, codeMap could cut the header in the middle of a
  character and crash.
- A commit subject, branch or file name with an emoji such as `⚠️`, or with a
  control character, no longer pushes the rest of its row out of line. The
  shortened text and its padding counted such a character narrower than the
  terminal draws it, so a column could come out one or more cells too wide.
- A colour in herdr's `config.toml` written with an accented or other
  non-ASCII letter among its hex digits, such as `"#1é234"`, no longer stops
  codeMap from starting. It is ignored like any other colour codeMap cannot
  read.

### Security

- **Review**: a file name or a comment holding terminal control characters
  could end the paste that `P` and `S` send to the agent early, so that the
  rest arrived as keystrokes, and `y` copied such names unchanged. Text sent
  to an agent or copied is now plain: control characters, bidi controls and
  every other invisible character are shown as `·`, except the joiners that
  emoji and some scripts need. A few invisible characters that are part of
  some symbols (the text-style emoji selector, the England, Scotland and
  Wales flags, ideographic variation selectors) are also sent as `·`.
- **Customisations**: folder links that lead back to their own folder under
  `.claude/agents`, `.claude/commands` or `.cursor/rules` kept the popup
  reading forever, using ever more CPU and memory. Each folder is now read
  at most once per walk, so such loops end at once, and each walk stops at
  a fixed depth and number of entries. Linked subfolders, such as commands
  kept in a dotfiles folder, are still listed. The Files tree outside git
  also stops at a fixed depth and number of folders.
- **Customisations**: a file or folder in a repository that links to a
  place outside it, such as your shell configuration, was read and quoted
  when the popup opened. Customisations now lists such a file with "links
  outside the repository" and reads nothing from it, and does not follow
  such a folder. Links in your own `~/.claude` and `~/.config` are followed
  as before.
- **Customisations**: the tools scope quoted the first line of your Neovim
  `init.lua` or `init.vim`, which could hold a token or a private path.
  Like shell start-up files, Neovim's configuration now shows only its name
  and size.
- **Customisations**: an MCP server whose `command` held the whole command
  line showed its arguments or an environment assignment, which can include
  an API key; some server URLs showed part of their credentials, path or
  query as the host; and an unrecognised `type` was shown as written. The
  popup now shows only a program name that looks like a file name, with a
  count of everything else; a URL's host and port only when they are a plain
  host name or address, and `hidden` otherwise; and the transport only when
  it is `stdio`, `http` or `sse`, and `unknown` otherwise. Every other value
  it shows from a file is now cleaned of control characters and cut to a
  fixed length.
- **Customisations**: a folder of many large Markdown files, or one very
  large `~/.claude.json`, could make the popup use hundreds of megabytes of
  memory, and a `~/.claude.json` too large to read made the MCP servers
  vanish without a word. Markdown files (instructions, skills, agents,
  commands, memory, rules) over 1 MB are now listed as "too large to show"
  and not read, and JSON and TOML settings are read up to 16 MB. The
  Markdown files found by walking the commands, agents, skills, rules and
  memory folders share 32 MB per scope, counted separately for the
  repository's files and your own, and any further one is listed by name
  and size only. Settings, MCP and instruction files are always read, so a
  repository cannot crowd out its own hooks, and a settings or MCP file
  that cannot be read leaves a "not read" entry, with the reason, in each
  list built from it.
- **Status, Review, Files and Customisations**: a link in a repository to a
  device such as `/dev/zero` made codeMap read without end, using ever more
  memory, and a link to a named pipe froze it. codeMap now opens only
  regular files, reads at most a fixed number of bytes from each, and says
  `not a regular file` or `too large to show` where it shows nothing. In
  Status and Review a new or untracked file shows at most its first 20,000
  lines, and of a file over 4 MB only the lines within its first 4 MB, or
  the start of its first line if it has no line break there; a note such
  as "the first 20000 lines are shown" says when the rest is left out.
- `rustix` is updated to 1.1.6, past RUSTSEC-2026-0486. codeMap never
  reached the affected extended-attribute functions.

## [0.1.0] - 2026-09-27

First public release. codeMap was developed under the working names Loupe
and codeMorph.

### Added

- One herdr popup (94% × 92%) over the focused agent's worktree, opened
  with a key bound to `dev.codemap.open`, with four views switched by
  `1`–`4`. The same views run outside herdr as `codemap [path]`.
- **Map**: folders, files, classes and functions as boxes, calls and imports
  as lines, in a layered (Sugiyama) layout drawn with box characters. Zoom
  with `⏎` and `⌫`, search with `/`, move with the arrow keys. Functions the
  agent's last turn changed are marked `M`, added ones `A`.
- **Flow**: flowcharts of Python, Rust, TypeScript/JavaScript and Go
  functions (decisions, loops, try/except, match, returns), with changed
  lines marked. `⏎` opens a call, `⌫` goes back.
- **Changes**: hunks since the last turn, the agent's session or `HEAD`.
  Reviewed marks persist until a hunk changes; line comments go to the
  agent's prompt with `P` (paste) or `S` (herdr's `agent.prompt`).
- **History**: the commit graph with branches, tags and `HEAD`, the
  worktrees with the agents working in them, and commit diffs.
- Turn checkpoints from the `pane.agent_status_changed` hook, stored in a
  shadow git directory in the plugin's state directory. Nothing is written
  into the repository.
- herdr's theme: all 18 built-in palettes and `[theme.custom]` overrides.
- States for loading, not a repository, an empty repository, huge
  repositories (lazy parsing, paged folders) and unsupported languages.
- `codemap doctor`, which prints where codeMap looks for herdr, its theme
  and its state.
- Prebuilt binaries for macOS and Linux on x86_64 and aarch64.

[Unreleased]: https://github.com/Jenish-Shobhit/codeMap/compare/v0.3.0...HEAD
[0.3.0]: https://github.com/Jenish-Shobhit/codeMap/compare/v0.2.0...v0.3.0
[0.2.0]: https://github.com/Jenish-Shobhit/codeMap/compare/v0.1.0...v0.2.0
[0.1.0]: https://github.com/Jenish-Shobhit/codeMap/releases/tag/v0.1.0

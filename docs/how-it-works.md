# How it works

[README](../README.md) · [Docs](README.md) · [Install](install.md) · [Keys](keys.md) · [Usage](usage.md) · **How it works** · [Troubleshooting](troubleshooting.md) · [Roadmap](roadmap.md)

```mermaid
flowchart LR
    subgraph read["When the popup opens"]
        git["git<br/>files, status, log, worktrees"] --> diff["Tree, diffs and commit graph"]
    end
    subgraph record["On every agent status change"]
        event["herdr event<br/>pane.agent_status_changed"] --> hook["codemap hook"]
        hook --> checkpoint["Turn checkpoint<br/>shadow git store"]
    end
    diff --> render["Renderer<br/>ratatui popup"]
    checkpoint -- "diff of the last turn" --> render
```

**Reading the repository.** The popup paints its frame first, then worker
threads ask git for the files it tracks or does not ignore, the diff in scope,
what is staged and what is not, the commit log, the worktrees and the
branches. With the status comes one more read for the top of the Status tab:
on a branch, `git for-each-ref` for that branch's last commit and how far it
is from its upstream; on a detached `HEAD`, `git log -1` for its commit. Both
only read, and both run with the status, never while you move. The commit
graph is laid out in lanes and drawn with box characters. A file's preview
reads at most its first 512 KB and is coloured once, as it loads, by a small
lexer per language in `src/syntax/`: it reads one line at a time and carries
open strings, block comments, heredocs and Markdown fences to the next line,
but builds no syntax tree. It colours the cleaned text that is drawn (tabs
expanded, control characters shown as `·`), so colour never changes which
characters reach the screen. Hunks are named by the function line git prints
in each hunk header.

**Drawing a diff.** Only the rows on screen are built. Each hunk is coloured
the first time it is drawn, in two runs: the removed side as the old file read
it and the added side as the new file reads it, each with the unchanged lines
around it, so a string or comment that a change opens or closes is coloured
right on both sides. The colours are kept for the hunks of the diffs shown and
forgotten whenever the diffs are read again. Within each run of removed and
added lines, the first removed line pairs with the first added line, the
second with the second, and so on. For each pair codeMap splits both lines
into words, runs of spaces and single signs, keeps what the two lines start
and end with in common, and in the middle looks for the longest run of
shared words that holds at least three pieces and a word; the parts around it
are compared the same way, a few levels deep. What is left on each side is
lit as changed. A pair that keeps less than half of its text is not marked,
since then the whole line changed.

**Recording turns.** herdr runs `codemap hook` on every
`pane.agent_status_changed` event. A change to `working` starts a turn; a
change from `working` to `idle`, `done` or `blocked` ends it, and answering a
question (`blocked` to `working`) continues the same turn. Each boundary
snapshots the worktree into a shadow git directory, and the diff between the
two snapshots is the turn. The hook takes about a tenth of a second, and the
last 50 turns per agent are kept.

| Measured on an Apple silicon Mac, release build | Time |
| --- | --- |
| Process start to first paint | 0.6 ms in process, full frame 5 ms after spawn |
| History of 2,000 commits | about 20 ms |
| A diff of 20,000 changed lines (40,000 rows), first frame and at its end | about 11 ms and 8 ms; 1 ms after that |
| Hook, per turn boundary, as herdr's plugin log times it | about 100 ms |

## Privacy and safety

**Looking never writes into your repository.** Opening a popup, moving
through it, reading diffs, reviewing and recording turns add no refs, no
stash, no index changes and no objects.

- Snapshots go to a shadow git directory in the plugin's state directory
  (`…/dev.codemap/repos/<repo>/shadow.git`), with its own objects, index and
  refs, and your worktree as its work tree.
- Commands that write objects never see your object store, so git cannot
  "freshen" (touch) objects in it. Read-only diffs borrow it for one process
  through `GIT_ALTERNATE_OBJECT_DIRECTORIES`.
- The "since `HEAD`" diff, the Status tab, the Worktrees tab and blame read
  private copies of the index, in `index-copies/` in the repository's folder
  of the state directory. The popup keeps one copy for each repository and
  worktree while it is open, so when the index holds out-of-date file times
  git checks every file once, not on every read. Before each read it
  compares the index byte for byte with the one the copy was made from, and
  makes the copy again when they differ; while an earlier read still uses
  the old copy, it makes one for this read alone. Git checks the files
  against the kept copy with every stat field, even where
  `core.trustctime=false` or `core.checkStat=minimal` would have it check
  fewer, so a read there is stricter than plain git, never looser. A split
  index is copied again for every read; when the git folder holds a
  `sharedindex.*` file, codeMap asks git whether the index is split.
- Reads through a copy keep a sparse index sparse. Any object git writes
  while it reads goes to `index-copies/objects.<process>`, a folder only you
  can open; your own objects are borrowed through
  `GIT_ALTERNATE_OBJECT_DIRECTORIES`. When git must unfold a sparse index all
  the same (a file present outside the sparse-checkout cone, or an older git),
  it can still touch the time of objects your repository already holds, as
  plain `git status` does there. Every read keeps its objects there, Files
  and History included.
- Reads and snapshots run no hook: each git command they run starts with
  `-c core.hooksPath=/dev/null`, and turns off the two events a read or a
  snapshot can reach, `post-index-change` and `reference-transaction`, for
  the hooks git 2.55 and later lets you set in config. Every git command codeMap runs drops the
  variables that would point git at another repository, index or object
  folder, such as `GIT_DIR`, `GIT_INDEX_FILE` and `GIT_OBJECT_DIRECTORY`, so
  it reads the repository the popup shows whatever its environment holds.
- In a partial clone, reads download nothing: they run with
  `GIT_NO_LAZY_FETCH=1`, and a page that needs a file the clone left on its
  remote says `codeMap could not read it: this partial clone may lack it, and
  codeMap downloads nothing`. git before 2.44 does not know that variable and
  downloads it.
- When the popup closes, with `q`, ctrl c or after an error, it removes its
  copies and that folder, also those a read still uses. The next codeMap to
  read there removes those of a popup that ended without closing.
- The test suite fingerprints every file under `.git` before and after each
  read, after a walk through the Status tab that opens and cancels the commit
  box and the discard question, after a walk through the Branches tab that
  opens and cancels every question and the name prompt, and after a walk
  through the Worktrees tab that jumps to every worktree and through every
  tab there, after reading the history of a file and its diffs, and after
  reading a blame and the diff of a blamed line, and fails on any change in
  any worktree.
- codeMap itself opens no network connection. It talks to the local herdr
  socket, the git commands it runs to look stay on this machine, and it sends
  text to an agent only when you press `P` or `S`. In a partial clone the
  keys that write run git as you would, so git may download what they need.
- One program it runs does use the network: your own `gh`. The first time the
  Branches tab is shown, and only if `gh` is installed, codeMap runs `gh pr
  list` once to read this repository's pull requests, and `gh` contacts GitHub
  with your `gh` login. That command only reads; nothing is created or changed
  on GitHub. To avoid it, do not open the Branches tab, or have no `gh` on
  your `PATH`; `CODEMAP_GH` names another program to run in its place, and
  one that does not exist turns the lookup off.

**codeMap changes your repository only through seven actions**: three in
the Status tab, which act on the selected file or hunk, and four in the
Branches tab, which act on the selected branch. `c` and `n` only open a box;
the write happens on `enter` there. They act in the worktree
the popup is showing: the agent's, or the one you chose with `enter` in the
Worktrees tab, which itself writes nothing.

| Key | Tab | What it writes |
| --- | --- | --- |
| `space` | Status | the index, and the objects git stores for what is staged: it stages or unstages the selected file or hunk. On a file in conflict it marks the file resolved with `git add -A`, which stages it as the working folder has it, or stages its deletion when it is gone; while the file still has conflict marks, a question that only `y` confirms comes first |
| `c`, then `enter` | Status | a commit of what is staged, on the current branch or a detached `HEAD`, with the message you typed. git runs your hooks and signing program as for any commit. After a merge, cherry-pick or revert with no file left in conflict, the same `git commit` finishes it, and a merge commit gets both parents |
| `x` | Status | the working tree, after a question that only `y` confirms: it restores the selected file or hunk from the index, or deletes the selected untracked file. What is staged stays as it is, though git rewrites its index file when it restores a whole file. This cannot be undone |
| `enter` | Branches | `HEAD`, the index and the working tree: `git switch` checks out the selected branch. When the agent in this worktree is working, a question that only `y` confirms comes first. When git refuses, nothing changes |
| `n`, then `enter` | Branches | a new local branch at the current `HEAD`, and `HEAD`, which moves to it: `git switch -c` with the name you typed, once `git check-ref-format` accepts the name and no branch has it |
| `m` | Branches | after a question that only `y` confirms, the current branch, the index and the working tree: `git merge --no-edit` of the selected branch, as a fast-forward or a merge commit, with your hooks and signing program. A merge that stops part-way, on conflicts or on a hook that refuses the merge commit, stays as git left it, for you to finish or abort. A merge git refuses before it starts moves no branch and changes no file, though git may still record where `HEAD` was in its own `ORIG_HEAD` |
| `D` | Branches | after a question that only `y` confirms, the selected local branch, with its reflog and upstream setting: `git branch -D`. The question counts the commits that are on no other local or remote-tracking branch and says they would become unreachable. The current branch and a branch checked out in another worktree are refused |

No other key writes, and nothing pushes, pulls, fetches, stashes, amends,
rebases or resets, or creates, changes or deletes anything on a remote. Each
key runs the git command you would type yourself (`git add`, `git restore`,
`git apply`, `git commit`, `git switch`, `git merge`, `git branch -D`), so
hooks you have set for those commands run as well, and in a partial clone git
may download what they need. In every tab codeMap asks
the terminal to mark pasted text; marked text goes into the commit box, the
branch name, the search or the comment being typed, answers no to a
question, or goes nowhere, and is never read as key presses.

Every key acts on what is on screen. A question is answered only by a key
typed after it was shown, an `enter` typed before the commit box or a name
box was shown commits or creates nothing, and while `r` reads Status, Review
or Branches again only the keys that move, `?`, `q`, `esc` and `ctrl c` act
on what was typed meanwhile. A popup reads and writes only the repository it
opened on: git looks for it in the popup's folder and never above, and if the
folder stops being that repository every Git page says so, shows none of its
rows and no key writes.

Reviewed marks and unsent comments are stored next to the checkpoints. Delete
the state directory to forget them.

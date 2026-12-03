# Keybindings

[README](../README.md) · [Install](install.md) · **Keybindings** · [Usage](usage.md) · [How it works](how-it-works.md) · [Troubleshooting](troubleshooting.md) · [Roadmap](roadmap.md)

codeMap declares six herdr actions. Bind the ones you want in
`~/.config/herdr/config.toml`:

```toml
[[keys.command]]
key = "ctrl+alt+m"
type = "plugin_action"
command = "dev.codemap.open"
description = "codeMap: what the focused agent changed"

[[keys.command]]
key = "ctrl+alt+f"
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

Then run `herdr config check` and `herdr server reload-config`.
`dev.codemap.open` and `dev.codemap.changes` open the Git popup on the review
of the last turn, `dev.codemap.git` on the working tree's status and
`dev.codemap.history` on the commit graph; `4` inside it shows the branches
and `5` the worktrees.
`dev.codemap.files` opens the file tree, and `dev.codemap.customisations` the
agent's setup.

Inside the popup:

| Keys | Where | Action |
| --- | --- | --- |
| `e` / `E` | Files, Customisations, Status, Review | open the file at the line in the editor, in a split beside the agent / in VS Code |
| `b` / `B` | Files, Customisations, Status, Review | open the file in the browser / on GitHub |
| `y` | Files, Customisations, Status, Review | copy `path:line` |
| `L` | Files, Customisations, Status, Review | the history of the selected file, following renames; `⎋` comes back. In Customisations, only for a file inside the repository |
| `A` | Files, Customisations, Status, Review, history of a file | blame the selected file as it is in the working tree, on the line `e` would open; `⎋` comes back. In Customisations, only for a file inside the repository |
| `s` / `a` | Files, Review | what counts as changed: last turn, the agent's session, since `HEAD` / next agent |
| `tab` | Files, Status, Review | move between the list and the body |
| `p` / `T` | inside herdr | pin codeMap as a split that follows the focused pane / open it in its own tab |
| `?` | everywhere | show the keys of this popup; `j` `k` scroll them when they do not fit |
| `q` or `⎋` | everywhere | close |
| `j` `k`, `l` `h` | Files | move through the tree, open or close a folder |
| `⏎` | Files | open a folder, or a file in the editor |
| `/` | Files | find a file by name; `↑` `↓` pick, `⏎` go |
| `1` `2` `3` `4` | Customisations | project, global, tools, other agents |
| `j` `k`, `h` `l`, `⏎` | Customisations | move through the list, change scope, open the file in the editor |
| `1` `2` `3` `4` `5` | Status, Review, History, Branches, Worktrees | Status, Review, History, Branches, Worktrees |
| `j` `k`, `tab`, `⎋` | Status | move through the staged and not staged files, read the selected file's diff, go back to the files |
| `]` `[` | Status | next or previous hunk of the diff |
| `space` | Status | stage the selected file, or unstage it; in the diff, the hunk under the cursor |
| `c` | Status | commit what is staged: type a subject, `tab` to the body, `⏎` commits, `⎋` keeps the draft |
| `x` | Status | discard the selected file's changes or the hunk under the cursor, or delete an untracked file, after a question only `y` confirms |
| `j` `k`, `]` `[`, `}` `{` | Review | next or previous line, hunk, file |
| `space` | Review | mark the hunk reviewed (kept until the hunk changes) |
| `v`, `c`, `x` | Review | select lines, comment on them, delete a comment |
| `P` / `S` | Review | type the draft into the agent's prompt and close / submit it through herdr's `agent.prompt` |
| `j` `k`, `⏎`, `⌫` | History | move between commits, show the diff, go back |
| `B` / `y` | History | open the selected commit on GitHub, once `origin` has it / copy its full sha |
| `⎋`, `e` / `E`, `b` | History of a file | go back to where `L` was pressed, open the file in the editor / in VS Code, in the browser |
| `j` `k`, `g` `G` | Blame | move by line, to the first or the last |
| `⏎`, `⌫` | Blame | show what the selected line's commit did to the file, go back to the same line |
| `B` / `y` | Blame | open the line's commit on GitHub, once `origin` has it / copy its full sha |
| `e` / `E`, `b`, `L`, `⎋` | Blame | open the file at the selected line in the editor / in VS Code, in the browser, show the file's history, go back to where `A` was pressed |
| `j` `k`, `g` `G` | Branches | move between the local branches |
| `⏎` | Branches | switch to the selected branch; asks first when the agent is working in this worktree |
| `n` | Branches | name a new branch: `⏎` creates it from `HEAD` and switches to it, `⎋` cancels |
| `m` | Branches | merge the selected branch into the current one, after a question only `y` confirms |
| `D` | Branches | delete the selected branch, after a question that says what would be lost and only `y` confirms |
| `B` / `y` | Branches | open the branch's pull request, or else its page on GitHub / copy the branch name |
| `j` `k`, `g` `G` | Worktrees | move between the worktrees |
| `⏎` | Worktrees | show the selected worktree in every tab, and follow the agent working in it |
| `r` | Worktrees | read the worktrees again |
| `e` / `E`, `y` | Worktrees | open the worktree's folder in the editor / in VS Code, copy its path |

The editor is `$VISUAL`, then `$EDITOR`, then `nvim` when it is installed.
Inside herdr it opens in a split beside the agent's pane and the popup closes;
outside herdr it takes over the terminal until you quit it. The browser is
Chrome, then Safari, on macOS, and your default browser on Linux;
`CODEMAP_BROWSER` names another.

The popup takes every key while it is open: nothing reaches herdr or the agent
until it closes.

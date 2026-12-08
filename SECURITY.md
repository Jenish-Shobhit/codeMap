# Security policy

codeMap reads your repositories and agent configuration, and seven keys
write to them. Here is what could go wrong, what stops it, how to check a
download and how to report a problem.

## Reporting a vulnerability

Do not open a public issue. Report privately through GitHub's
[private vulnerability reporting](https://github.com/Jenish-Shobhit/codeMap/security/advisories/new),
with the codeMap and herdr versions, your operating system, what an attacker
can do and the steps, best as a script that builds a repository showing it.

You get a first answer within a week; if not, reply in the same advisory.
With one maintainer a fix may take longer; you will hear how it goes. The
fix ships in a release, then the advisory is published on GitHub with credit
to you unless you prefer otherwise. Please keep details private until a fix
is released or for 90 days, whichever comes first.

## Supported versions

codeMap runs on macOS and Linux. Fixes go to the latest release line, 0.2.x;
0.1.x gets none.

## What codeMap trusts and what it does not

Trusted: you at the keyboard, your configuration and environment, and the
programs codeMap runs from your `PATH` (`git`, `gh`, your editor, `code`,
`open` or `xdg-open`, a clipboard program). herdr is trusted; what it relays
from agents (working directories, agent names) is not.

Hostile: anything a repository or an agent controls: file names and
contents, commit messages, author, branch and tag names, diffs, blame output,
what `gh` prints, herdr's event and context JSON, and the files
Customisations reads.

## What codeMap promises

### Looking writes nothing

Reading, `r` that reads a Git tab again included, and recording turns write
no file and run no writing git command in the repository: reads that compare with the index use a private copy, any
object git writes while it reads goes to a private folder of the
[state directory](#turn-checkpoints-and-other-state), and
snapshots go to a separate git directory. Reads and snapshots run no hook:
each git command they run starts with `-c core.hooksPath=/dev/null`, and
with `-c hook.post-index-change.enabled=false` and
`-c hook.reference-transaction.enabled=false` for the hooks git 2.55 and
later lets you set in config, those two being the events a read or a snapshot
can reach
(`no_read_runs_a_hook_of_the_repository_and_each_reads_as_git_does`). Every
git command codeMap runs drops the variables that would point git at another
repository, index or object folder (`GIT_DIR`, `GIT_WORK_TREE`,
`GIT_INDEX_FILE`, `GIT_OBJECT_DIRECTORY`, `GIT_ALTERNATE_OBJECT_DIRECTORIES`,
`GIT_COMMON_DIR` and the like), so a popup reads the repository it shows
whatever its environment holds
(`the_real_popups_read_their_own_repository_whatever_git_variables_they_inherit_and_run_no_hook`).
Tests fingerprint the repository
before and after (`walking_the_status_tab_writes_nothing`). The exception is
git's fsmonitor daemon, if your config turns it on ([known limits](#known-limits)).
Elsewhere codeMap writes only its [state directory](#turn-checkpoints-and-other-state)
and the file `CODEMAP_TRACE_FILE` names, if set.

### Seven keys write

Only these change the repository the popup shows: files and index only in
its worktree; commits, merges and deleted branches in refs all worktrees share.

- Status: `space` stages or unstages the selected file or hunk (a hunk that
  changed since it was read is refused): the one path its row names, and a
  renamed file's old name, never the files of a folder at that path nor
  another entry of the index; a path that is now a folder is refused, but
  the deletion of a file whose place a folder took is staged alone
  (`unstaging_a_deletion_never_takes_the_files_of_a_folder_along`). On a file in conflict it runs the
  same `add -A`, asking first while the file still has conflict marks, and a
  hunk of such a file or a file that is now a folder is refused; `c` opens the commit box, where `enter`
  on the subject runs `git commit`, which also finishes a stopped merge,
  cherry-pick or revert once no file is in conflict; `x` asks, then restores
  the file or hunk from the index, or deletes the untracked file: one file,
  read again when `x` asks, so the question counts what is there then, and
  again when `y` answers. The last thing before the write is a look at the
  file itself (which entry it is, its kind, size and times), taken after its
  row is read again: just before `git restore` starts, or, for a delete, on
  the folder codeMap already holds open, right before it removes the name. A
  file that changed since the question is left as it is
  (`a_file_that_changed_since_the_question_is_not_discarded`,
  `x_and_y_on_a_tracked_file_the_agent_keeps_writing`, and see
  [known limits](#known-limits));
  never a folder, and a link, not its target; every folder above it must
  still be a real folder, checked when `x` asks and again as it deletes,
  where each folder is opened without following a link and only that one
  name is removed in the last
  (`deleting_an_untracked_file_never_follows_a_link_above_it`); a path that became a link or a
  file gets back what the index holds, a link as a link. `x` and `space`
  refuse a path that another path in the index reaches on this disk, as
  `README` and `readme` do on a disk that does not tell case apart. A name
  that holds bytes that are not text is shown with `�` in their place;
  `space` and `x` act on no such file, nor on a file whose name reads the
  same, and say to use git
  (`no_write_acts_on_a_row_whose_name_reads_the_same_as_another`). `x` is refused on a file in
  conflict. On a submodule `space` stages only the commit it is on now, and
  only when that commit changed; `x` is refused.
- Branches: `enter` runs `git switch --no-guess`, asking only while the agent
  works; `n` runs `git switch -c` with the name you typed; `m` asks, then
  runs `git merge --no-edit`; `D` asks, counting the commits that would
  become unreachable, then runs `git branch -D`, and is refused for the
  current branch, one checked out elsewhere, or one that moved since.
  `enter`, `m` and `D` act on no branch whose name holds bytes that are not
  text, nor on one whose name reads the same
  (`a_branch_whose_name_reads_the_same_as_another_is_not_switched_merged_or_deleted`).

Only a plain `y` answers yes; any other key or a paste is no
(`only_y_discards`). Only a key typed after the question is on screen answers
it: what was typed before it was shown is dropped and the question waits
(`the_real_questions_answer_only_to_a_key_sent_after_they_are_shown`). In the
commit box and the boxes that name a branch or take a review comment, an
`enter` typed before the box was shown, and every key after it, is dropped,
so `enter` commits, creates or saves only once you have seen the box
(`an_enter_sent_with_the_key_that_opens_the_real_commit_or_name_box_waits_for_the_box`).
While `r` reads Status, Review or Branches again, the keys typed meanwhile
that move act in order, `?`, `q`, `esc` and `ctrl c` act as always, and every
other key and any paste does nothing, so no key acts on a row read after it
was typed (`keys_typed_while_the_real_status_reads_again_move_and_nothing_else_acts`).

A popup acts only on the repository it opened on. Every git command codeMap
runs in it looks for a repository in the popup's folder and never above it
(`GIT_CEILING_DIRECTORIES`), so a git command there never reaches a
repository that holds the folder
(`git_run_in_a_folder_whose_own_repository_is_gone_never_reaches_the_one_around_it`).
When `r`, or a read after a write, finds the folder is no longer that
repository (its `.git` gone, or pointing at another repository, the `.git`
file of a linked worktree or submodule included), every Git page says
`codeMap could not run git: the folder is no longer the repository that was
opened`, shows none of the rows it read, and no key writes until `r` finds the
same repository there again
(`the_real_popup_reads_and_writes_only_the_repository_it_opened_on`). The
same repository means the same folder, git directory and common directory: a
switch, a rebase, an amend or `git init` run again keeps it. A key held with `ctrl`, `alt` or another modifier does
only what the `?` box lists for it (`ctrl c`, `ctrl d`, `ctrl u`); held with
any other key it does nothing, so it writes, opens and copies nothing
(`keys_held_with_alt_or_ctrl_change_nothing_on_any_real_page`). codeMap asks the terminal for bracketed paste in every
tab, so a paste is never read as keys. The only git commands that write to
the repository are, from these keys: `add -A`, `restore --staged`,
`restore --worktree`, `rm --cached`, `apply` (`--cached`, `--reverse` or
both), `commit --file=-` (the message on standard input), `switch --no-guess`, `switch -c`, `merge --no-edit`,
`branch -D`. Every other git command only reads, or writes only the state
directory. Nothing pushes, pulls, fetches, stashes, rebases or resets; in a
partial clone git may download what one of these commands needs from the
remote, as when you type it.

### Untrusted text is never an option or a command

- No shell runs: every program starts from `Command::new` with an argument
  list; `grep -rn '"sh"' src` finds nothing.
- File names go after `--`, taken literally (`--literal-pathspecs`, or
  `:(literal)` on each name), so `-x` or `*.rs` is that one file
  (`awkward_names_are_passed_to_git_literally`). Diffs run with
  `--no-ext-diff --no-textconv`, blame with `--no-textconv`.
- A commit id from git output is kept only if it is 40 or 64 hex digits
  (`is_object_id`) and goes after `--end-of-options`.
- History and the history of one file read git's log with NUL between
  fields, and a record of one file's history starts only at a NUL that begins
  a line, so a commit message cannot be taken for a field or for another
  commit (`a_file_log_record_starts_only_at_a_nul_that_begins_a_line`,
  `a_message_with_a_nul_byte_stays_one_commit`).
- The worktree list is read with NUL between fields (`git worktree list
  --porcelain -z`, git 2.36 or newer; older git falls back to lines), so a
  folder name or a lock reason with a line break stays one field, and the
  reason shows as git keeps it with hidden characters as `·`
  (`a_lock_reason_and_a_folder_name_come_as_git_keeps_them_not_quoted`,
  fuzz target `worktrees`).
- A branch name is refused when it starts with `-`
  (`a_name_that_starts_with_a_dash_is_never_passed_to_git`), and a new one
  when `git check-ref-format --branch` rejects it; otherwise it goes after
  `--` or inside a longer argument.

### `o` and `b` hand a file on by one rule

`o` hands the selected file or folder to the system's opener: `open` on
macOS, `xdg-open` on Linux, or the program `CODEMAP_OPENER` names. It passes
one absolute path as one argument, with no shell (`src/open.rs`,
`own_application`). Before that, `src/own_app.rs` follows every link and
judges the file it reaches, wherever that is, inside the repository or not:

- It opens at once only a regular file that is not executable by anyone,
  whose name ends in one of these extensions, in any case: `png` `jpg` `jpeg`
  `gif` `webp` `bmp` `tif` `tiff` `heic` `heif` `avif` `ico`, `pdf`, `mp3`
  `m4a` `aac` `wav` `aif` `aiff` `flac` `ogg` `oga` `opus`, `mp4` `m4v` `mov`
  `webm` `mkv` `avi` `mpg` `mpeg`, `md` `markdown` `txt` `text` `log` `rst`
  `adoc` `org` (`SHOWN_AT_ONCE`). On macOS the file must also not carry the
  `com.apple.LaunchServices.OpenWith` attribute, which names an application
  to open it.
- The extension is what follows the last dot of a name that has something
  before that dot: `report.pdf.command` is a `command` file, `report.pdf.`,
  `report.pdf ` and `...` have none we list, and `.pdf` is a hidden file with
  no extension.
- A folder opens at once unless its name has an extension or it holds a
  `Contents` folder, as a Mac app or bundle does.
- Anything else, a script, an app, a web page, an SVG, a configuration file,
  a file with no extension or one the system may run, opens only after the
  question `open install.sh in its own application?` with the warning `the
  system may run this file instead of showing it`. When a link was
  followed, the question names both: `report.pdf → install.sh`. Only a plain
  `y` opens; any other key or a paste is no.
- A missing file, a broken link, a pipe, a socket or a device opens nothing
  and says why (`fifo is a pipe · nothing to open`). `e`, `E`, `b` and
  `enter` in Files refuse a broken link, a pipe, a socket, a device or a
  folder that cannot be read the same way.

Tests: `names_and_kinds_decide_whether_o_asks`,
`a_link_is_followed_and_the_rule_judges_the_file_it_points_to`,
`o_asks_before_it_opens_a_file_the_system_might_run`, and the pseudo-terminal
test `files_preview_scrolls_sideways_wraps_and_asks_before_it_opens_a_script`.
No test starts a real application: they set `CODEMAP_OPENER` to a script
that records its arguments, or to a program that does not exist.

`b` gives the file a link leads to, as one absolute path, to a named browser:
on macOS the application `CODEMAP_BROWSER` names, else Google Chrome, else
Safari, with `open -a`; on Linux the program `CODEMAP_BROWSER` or `$BROWSER`
names. A browser shows a file rather than running it (an HTML file runs its
scripts inside the browser, which is what `b` is for), so `b` asks nothing
there, whether the file is inside the repository or outside it, as the files
Customisations lists are. On Linux, when neither variable names a browser, or the one named is
`xdg-open`, `gio`, `kde-open`, `exo-open`, `wslview` or another program that
leaves the choice of application to the system, `b` follows the rule above,
question included, and opens through `xdg-open`, or `CODEMAP_OPENER`, as `o`
does. Tests: `b_picks_the_browser_named_and_leaves_the_rest_to_the_system`,
`b_hands_a_browser_the_full_path_as_one_argument`,
`b_runs_the_named_program_on_the_file_a_link_leads_to`,
`b_with_no_browser_named_follows_the_rule_of_o`.

### No network connection of its own

codeMap links no networking library (see `cargo tree`) and talks only to
herdr's local socket. The first time a popup shows the Branches tab, if the
repository has a remote, it runs your `gh pr list` once, with no input and
prompts off, stops it after five seconds, reads at most 8 MiB and parses it
as JSON (`src/gh.rs`). `CODEMAP_GH` names another program, or a missing one
to turn this off. The `B` keys open only `https://github.com/` addresses
built from `origin`, or a pull request address from `gh` that starts with
`https://` and holds no space or control character.

In a partial clone, what the clone left on its remote stays there while
codeMap looks: every git command a read runs has `GIT_NO_LAZY_FETCH=1`, and a
page that needs such a file says `codeMap could not read it: this partial
clone may lack it, and codeMap downloads nothing`, above git's own words
(`a_partial_clone_is_read_without_fetching_and_says_what_it_could_not_read`).
The keys that write run git as you would, so git may download what they need
([known limits](#known-limits)).

### Reads take only regular files

codeMap reads a file for display only if the path, links followed, is a
regular file; it opens it without blocking, checks it again once open, and
never reads a pipe, device, socket or folder (`src/contents.rs`). The Files
tree lists links, submodules, repositories of their own, pipes, sockets and
devices by name, from git's index and one listing of each folder, and opens
none of them. A folder that cannot be read is listed from git's warning that
it could not open it, or from the failed listing when the folder is not a
repository; codeMap checks that it is a folder it cannot list and reads
nothing in it. The Files
preview reads through a link only to a regular file inside the folder it
shows; for a link to a file outside it, to a folder or to nothing it names
the target and reads nothing. It shows at most 512 KiB of a file and counts
the lines of its first 64 MiB in the background. Status and Review show a new
file's first 20,000 lines within its first 4 MiB, noting when the rest is
left out, and a new link as git would add it: the path it points at, with
nothing read through it
(`an_untracked_link_is_the_path_it_points_at_and_its_target_is_never_read`);
blame refuses files over 1 MiB. The Files popup reads the same status as
Status, by the same rules, for its `?` and `U` marks. Customisations reads Markdown and text up to 1 MiB, JSON or
TOML up to 16 MiB; walked Markdown also counts against 32 MiB per scope
(repository and other files apart), then is listed by name and size. The text
it shows of the selected file is read again when it is selected, by the same
rules and up to the same 1 MiB, and only that one file's text is kept; a file
with a NUL byte in its first 8,000 bytes is not shown. An
unreadable source shows "not read" and why; `.git/info/exclude` is capped too.
The kind of a file that is not text and the size of a picture come from the
same 512 KiB, read by codeMap's own parser, which looks at no byte past the
end (fuzz target `picture`).

Status also reads, by the same rules, what is in progress from the
worktree's own git folder: `MERGE_HEAD`, `CHERRY_PICK_HEAD`, `REVERT_HEAD`
and the `rebase-merge/` or `rebase-apply/` files (`head-name`, `onto` and
the step counts), at most 8 KiB each, and the first line of `MERGE_MSG`
within its first 64 KiB; `BISECT_LOG` is only looked for. It keeps only
commit names, a branch name with hidden characters dropped and numbers, and
shows a commit as a branch name or a short commit name (fuzz target
`conflicts`). Worktrees reads the same files from each worktree's own git
folder, and Branches reads them again when a key could start a switch, merge
or delete. When the commit box opens during a merge, `MERGE_MODE` is read by
the same rules and the commit names in `MERGE_HEAD`, only if every line is
one, go to `git merge-base --independent` to tell whether git will make a
merge commit. A file in conflict is checked for conflict marks in its first
4 MiB.

What changed in a submodule comes from git alone: the submodule paths from
`.gitmodules` as the index keeps it (`git config --blob :.gitmodules`, which
follows no includes), then `git status --porcelain=v2 -z` on those paths. Of
each record codeMap keeps the path and whether the submodule has new commits,
changed files or files not tracked, and reads no file inside it (fuzz target
`conflicts`).

### Customisations shows names, not secrets

Every value is cleaned of control and invisible characters and cut to 80 to
320 characters (`src/custom.rs`). Shown:

- instruction, skill, agent, command and memory files: first paragraph of
  text, first four `## ` headings, size, frontmatter `name`, `description`,
  `model`, `tools`, `argument-hint`, `allowed-tools`, and the whole text,
  each line cleaned the same way with tabs expanded and not cut;
- settings: `model`, `permissions.defaultMode`, counts of rules, hooks and
  plugins, environment variable names; each hook's event, `matcher` and
  command or prompt (320 characters, as written: a secret in it shows);
- MCP servers: name, transport (`stdio`, `http`, `sse` or "unknown"), the
  program's file name if it is a plain name of up to 64 characters (other
  words and `args` are only counted), the URL's host and port if they are a
  plain host name or IPv6 literal (else "hidden"), environment variable names;
- plugin ids; herdr theme, prefix key and plugin names; yazi openers; Ghostty
  theme and font; kitty font; Codex `model`, `approval_policy`,
  `sandbox_mode`; MCP server counts; for Neovim, tmux, shell, git and other
  configs, name and size only.

Never shown: an argument, an environment or header value, a URL beyond host
and port. The `customisations` fuzz target plants a marker in each of these,
in `type` and in a leading assignment or option word, and fails if one shows.
In the Project and Other agents scopes, a file or folder in the repository
whose resolved path leaves it is listed as "links outside the repository"
and not read; Global and Tools follow links. A skill, agent or command that
is a link to nothing is listed with the path the link names, and a skill
folder without `SKILL.md` by its name; nothing is read from either. A folder
whose name starts with a dot is not a skill and is not listed. Walks enter each folder at most
once and stop at 8 levels and 4,000 entries. The Files popup shows any file.

### Text reaches an agent only on `P` or `S`

Only `P` (paste) and `S` (submit) in Review send your draft comments to an
agent (`send_draft`, the only caller of `pane.send_text` and `agent.prompt`).
What they send, and what `y` copies, has every Unicode control (Cc) and
format (Cf) character, default-ignorable code point and line or paragraph
separator, but U+200C, U+200D and U+FE0F, replaced by `·`, in file names as
in your text (`plain_line` in `src/util.rs`). Left are only the line feeds
codeMap puts between lines and, for `P`, the bracketed-paste markers at the
ends; herdr's client takes only text built this way (`herdr::Outgoing`).
Tests: `p_and_s_send_a_file_name_as_plain_text`, fuzz target `outgoing`.

### Control characters never reach the terminal

Nothing codeMap draws carries a control character (`ESC` and the other C0
and C1 controls, `DEL`): ratatui drops them, and most views first show them
as `·`. Every file name and link target on every page shows a tab, a line
break, bidi, zero-width and other format characters, U+200C, U+200D and
U+FE0F included, as `·` too, and a space at the start or end of a name or of
a folder in it, and any space other than the plain one, as `·` (`shown_name`
in `src/util.rs`). Every question box and
message names a file, branch or worktree folder by the same function, as do
the Branches list, the worktree paths and the top line. Customisations,
History's commit subjects, messages, authors, branch and tag names, in
Worktrees the branch names, in Branches and Worktrees the remote names, pull
request titles, commit subjects, authors and agent names, and in Blame the
authors and commit subjects show controls, bidi and other format characters
as `·` but keep U+200C, U+200D and U+FE0F, which join letters and emoji in
text; elsewhere they are drawn as they are. The
text of a file (a diff, the Files preview, Blame) and a commit's message show
a carriage return inside a line as `␍`. The
Files preview and Blame colour a file after this cleaning and change only the
colour of what they draw, never the characters. codeMap writes one
sequence
itself: the clipboard escape (OSC 52) with base64 of the cleaned text, when
no clipboard program runs. A panic message is printed after the screen is
restored and can quote text as is.

### Turn checkpoints and other state

At each agent turn's start and end, codeMap's hook snapshots the repository
the agent's working directory is in, whatever its size. State lives in
`CODEMAP_STATE_DIR`, else `HERDR_PLUGIN_STATE_DIR`, else
`herdr/plugins/dev.codemap` under `$XDG_STATE_HOME`, `~/.local/state`, or
the system temporary directory if `HOME` is unset. It holds
`repos/<name>-<hash>/shadow.git` (every file git does not ignore, untracked
ones too), `repos/<name>-<hash>/index-copies/` (copies of the index, in a
folder only you can open, made there even when the repository's own `.git`
cannot be written), `panes/*.json` (turn logs with
repository paths and agent names), `reviews/` and `drafts/`. An open popup
keeps two files in `index-copies/` for each repository and worktree it
reads: a copy of the index and the index it was made from. It makes them
again when the repository's index changes. A split index, and a read that
finds the index changed while an earlier read still uses the kept copy, get
a copy for that read alone, removed when it ends. Any object git writes
while it reads goes to `index-copies/objects.<process>`, a
folder only you can open, not to your repository. When the popup closes it
removes all its copies and that folder, also those a read still uses; the
next codeMap to read there removes those of a popup that ended without
closing. Refs are kept
for the last 50 turns of each pane and agent; data stays until you delete
it. Names there use only letters, digits, `.`, `-` and `_`, so a name from
herdr cannot point elsewhere. The folder is as private as your umask makes
it. To forget a repository, delete its folder under `repos/` and its files
in `reviews/` and `drafts/`.

## Verifying a release

From v0.2.0 each release has, per platform, `codemap-<tag>-<target>.tar.gz`
and its `.sha256`, plus `install.sh`, `install.sh.sha256` and
`codemap-<tag>.intoto.jsonl`; v0.1.0 has archives and checksums only.
`shasum -a 256 -c <file>.sha256` (`sha256sum -c` on Linux) catches a broken
download, not a replaced release. Each archive and `install.sh` also has a
GitHub artifact attestation, signed with Sigstore and logged publicly. Check
it with GitHub CLI 2.68 or newer, pinning the tag and the release workflow:

    gh attestation verify codemap-v0.2.0-aarch64-apple-darwin.tar.gz \
      -R Jenish-Shobhit/codeMap --source-ref refs/tags/v0.2.0 \
      --signer-workflow github.com/Jenish-Shobhit/codeMap/.github/workflows/release.yml

Without the last two flags it proves only that some workflow of this
repository built the file (a rehearsal on `main` also makes attestations).
`--bundle codemap-v0.2.0.intoto.jsonl` checks without GitHub's API. Tags
cannot be moved or deleted, but the owner could replace release files
(immutable releases are off); a replaced file fails this check. Provenance
proves where and from which commit a file was built, not that it has no bugs.

`install.sh` verifies the same way; download it, read it, then run it. It
uses HTTPS only by default, checks the SHA-256 before unpacking, refuses an
archive that is not one folder of plain files and folders, checks the
manifest is `dev.codemap`'s, and replaces a `dev.codemap` it did not install
only with `--force`. It does not check the attestation.

## How the project protects itself

- `main` changes only through pull requests that pass `CI gate` and
  `PR title` and are up to date; force-pushes and deletion are blocked.
  Release tags (`v*`) cannot be moved or deleted. Neither ruleset has a bypass.
- CI runs tests on macOS, Linux and Rust 1.90, clippy, `cargo deny`,
  `actionlint`, `zizmor`, `shellcheck`, and 23 fuzz targets over the parsers
  of outside text, the picture sizes and the layout of long lines in the
  Files preview, and the text codeMap sends.
- CodeQL scans the workflows; actions are pinned to commit SHAs; jobs hold
  only the token permissions they use; secret scanning blocks pushed secrets;
  Dependabot waits seven days before proposing an update;
  [OpenSSF Scorecard](https://scorecard.dev/viewer/?uri=github.com/Jenish-Shobhit/codeMap)
  runs on pushes to `main` and weekly.
- Limits: one maintainer, so no second reviewer; no independent audit; the
  owner can change the rulesets.

## Known limits

- codeMap runs with your full permissions and no sandbox. A hostile `git`,
  `gh`, editor or herdr is beyond what it can defend.
- The keys that write run your hooks and signing program as git would:
  `commit`, `merge`, `switch`, and `reference-transaction` on every ref
  change, `D` included. Hooks kept in the repository (as husky sets
  `core.hooksPath`) are its code. Reads and snapshots run no hook. Reads,
  snapshots and writes run the clean and smudge filters `.gitattributes`
  names, if your config defines them.
- In a partial clone the keys that write can download what their git
  command needs from the remote, as git would. git before 2.44 does not know
  `GIT_NO_LAZY_FETCH`, so with it a read can download too.
- When a read makes git write an object your repository already holds, as
  when git must unfold a sparse index, git touches the time of that object
  in your repository instead of writing it again; its content stays as it
  was.
- Reads run git in the repository, so its `.git/config` applies, as when you
  type git. A clone never copies it; an unpacked archive can. git refuses
  repositories you do not own. With `core.fsmonitor=true` in your config, a
  read starts git's fsmonitor daemon, which creates `.git/fsmonitor--daemon/`
  and an `.ipc` entry in the repository.
- `e`, `E` and `b` hand the file to your editor, VS Code or browser (an HTML
  file runs its scripts there). `gh` uses your GitHub login.
- `o` opens a picture, PDF, sound, video or text file without asking, in the
  application your system picks; a flaw in that application, met with a
  crafted file, is beyond what codeMap can defend. The check and the opening
  are two steps, so someone writing to the repository at that moment could
  swap the file between them.
- `x` looks at the file a last time and then restores or deletes it, which
  are two steps too. A delete takes them back to back on the folder codeMap
  holds open. A restore is done by `git restore`, so a write that lands
  while git starts (a few milliseconds, longer in a very large repository) is
  overwritten. The look sees a change only through what the file system
  records of the file: which entry it is, its kind, size and times.
- The popups show file contents, secrets included. Customisations shows the
  whole text of instruction, skill, agent, command and memory files, as the
  agent reads them, so a secret written there shows. Status, Review, the
  Files preview and blame do not follow a link in the repository to a file
  outside it; Status and Review show the path it points at.
- Customisations and the Files preview resolve a path, then open it: someone
  writing to the repository at that moment could race that. Hard links look
  like any file.
- In a terminal without bracketed paste, a paste arrives as key presses; in
  Review a pasted `P` sends the draft.

## Scope

In scope: a break of any promise above, plus a crash, hang or runaway memory
from repository content, or a hole in `install.sh` or the release
provenance. Out of scope: the known limits above; attacks that need a
hostile program on your `PATH`, a hostile herdr, or write access to your
configuration or state directory; bugs in git, `gh` or a dependency that
codeMap does not make worse. Vulnerabilities in herdr itself go to
[herdr's security process](https://github.com/herdrdev/herdr/security).

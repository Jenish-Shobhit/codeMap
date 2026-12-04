# Troubleshooting and FAQ

[README](../README.md) · [Install](install.md) · [Keybindings](keys.md) · [Usage](usage.md) · [How it works](how-it-works.md) · **Troubleshooting** · [Roadmap](roadmap.md)

## ⌃⌥M does nothing, or arrives as ⌥⏎

Without the Kitty keyboard protocol, ⌃M is the same byte as Return, so ⌃⌥M
reaches herdr as ⌥⏎. Use a terminal that supports the protocol, such as
Ghostty or kitty, or bind a chord every terminal can send, such as
`prefix+m`:

```toml
[[keys.command]]
key = "prefix+m"
type = "plugin_action"
command = "dev.codemap.open"
description = "codeMap: what the focused agent changed"
```

## The first launch after a build is slow

On macOS the first run of a newly built binary takes about 0.7 s while the
system checks it; later launches paint in milliseconds. If you downloaded a
release archive with a browser and macOS refuses to run it, clear the
quarantine flag: `xattr -dr com.apple.quarantine codemap-v0.1.0-*`.

## Review shows "since HEAD", not the last turn

No turn has been recorded for this agent yet: the hook starts recording once
the plugin is installed, at the agent's next turn. Until then the scope is
"since `HEAD`"; press `s` to cycle scopes.

## Where do I look when something fails?

- `codemap doctor` prints the herdr socket, config, theme, state directory and
  how many agents have turns in the current repository.
- `herdr plugin log list --plugin dev.codemap` shows each action and hook run
  with its output.
- `herdr plugin list` shows whether the plugin is enabled and any manifest
  warnings.

## The install fails at `cargo build`

The GitHub install builds from source and needs `cargo` 1.90+ and its linker
on the `PATH` that herdr sees. Install them, or skip the build with the
[one-command install](install.md#one-command-install), which links a prebuilt
binary and ships with releases from v0.2.0 on:

```sh
curl -fsSL https://github.com/Jenish-Shobhit/codeMap/releases/latest/download/install.sh | sh
```

If herdr already lists a `dev.codemap` that the script did not install, such
as one from `herdr plugin install`, the script stops and prints the command
that removes it; `| sh -s -- --force` replaces it instead. A
`dev.codemap` the script installed itself is simply updated. If the script
cannot read what `herdr plugin list` prints, it stops even with `--force`:
remove the plugin with the command it prints, then run it again.

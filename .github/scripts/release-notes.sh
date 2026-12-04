#!/bin/sh
set -eu

if [ $# -ne 2 ]; then
  echo "usage: release-notes.sh TAG CHANGELOG_SECTION" >&2
  exit 2
fi
tag=$1
section=$2
repository=${GITHUB_REPOSITORY:?GITHUB_REPOSITORY is not set}
example=codemap-$tag-aarch64-apple-darwin.tar.gz

changes=$(awk -v heading="## [$section]" '
  index($0, heading) == 1 { found = 1; next }
  found && /^## \[/ { exit }
  found && /^\[[^]]+\]: / { next }
  found { print }
' CHANGELOG.md)

if [ -z "$(printf '%s' "$changes" | tr -d '[:space:]')" ]; then
  echo "CHANGELOG.md has no notes under ## [$section]" >&2
  exit 1
fi

printf '%s\n' "$changes"
cat <<NOTES

## Install

One command, no Rust needed, on macOS or Linux (x86_64 or arm64):

\`\`\`sh
curl -fsSL https://github.com/$repository/releases/latest/download/install.sh | sh
\`\`\`

It downloads the archive for your platform, checks its SHA-256, keeps it
in your data directory (\`~/.local/share/codemap\` by default) and links
it into herdr. Add \`-s -- --version $tag\` after \`sh\` to
install this release rather than the latest, or \`-s -- --keys\` to also
add the default key bindings.
[Install](https://github.com/$repository/blob/$tag/docs/install.md)
lists every option and shows how to read the script before you run it.

From GitHub (herdr builds it with \`cargo\`, so Rust 1.90+ and a linker are needed):

\`\`\`sh
herdr plugin install $repository --ref $tag
\`\`\`

Or by hand: download the archive for your platform below,
check it against its \`.sha256\` file, extract it, and link the extracted
directory with \`herdr plugin link <dir>\`. The binary inside,
\`target/release/codemap\`, also runs on its own: \`codemap [path]\`.

Then bind keys to codeMap's actions, unless \`--keys\` added them;
[Keys](https://github.com/$repository/blob/$tag/docs/keys.md) lists the
default bindings.

## Verify

Each archive has a \`.sha256\` file beside it. Check one you downloaded by
hand from the folder that holds both (\`sha256sum -c\` on Linux):

\`\`\`sh
shasum -a 256 -c $example.sha256
\`\`\`

The archives and \`install.sh\` carry signed build provenance: a
[GitHub artifact attestation](https://docs.github.com/en/actions/concepts/security/artifact-attestations)
that this repository's release workflow built them from \`$tag\`. Check it
with the [GitHub CLI](https://cli.github.com):

\`\`\`sh
gh attestation verify $example -R $repository
\`\`\`

\`codemap-$tag.intoto.jsonl\`, below, holds the same attestation, to check
without asking GitHub's API for it and to pin the tag (\`--source-ref\`
needs GitHub CLI 2.68 or newer):

\`\`\`sh
gh attestation verify $example -R $repository \\
  --bundle codemap-$tag.intoto.jsonl --source-ref refs/tags/$tag
\`\`\`
NOTES

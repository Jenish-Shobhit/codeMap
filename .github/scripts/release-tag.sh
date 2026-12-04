#!/bin/sh
set -eu

fail() {
  printf '::error::%s\n' "$*"
  exit 1
}

manifest_version() {
  sed -n 's/^version = "\(.*\)"/\1/p' "$1" | head -n 1
}

locked_version() {
  awk '
    $0 == "name = \"codemap\"" { found = 1; next }
    found && $1 == "version" { gsub(/"/, "", $3); print $3; exit }
  ' Cargo.lock
}

has_changelog_section() {
  awk -v heading="## [$1]" '
    index($0, heading) == 1 { found = 1; exit }
    END { exit !found }
  ' CHANGELOG.md
}

tag_exists_on_origin() {
  git ls-remote --exit-code --tags origin "refs/tags/$1" >/dev/null 2>&1
}

cargo_version=$(manifest_version Cargo.toml)
plugin_version=$(manifest_version herdr-plugin.toml)
lock_version=$(locked_version)
echo "Cargo.toml=$cargo_version herdr-plugin.toml=$plugin_version Cargo.lock=$lock_version"
[ -n "$cargo_version" ] || fail "Cargo.toml has no version"
[ "$plugin_version" = "$cargo_version" ] ||
  fail "herdr-plugin.toml says $plugin_version but Cargo.toml says $cargo_version"
[ "$lock_version" = "$cargo_version" ] ||
  fail "Cargo.lock says $lock_version but Cargo.toml says $cargo_version; run cargo update -p codemap"

case ${GITHUB_EVENT_NAME:-} in
  push)
    tag=$GITHUB_REF_NAME
    [ "$tag" = "v$cargo_version" ] ||
      fail "the tag $tag does not match the version $cargo_version in Cargo.toml and herdr-plugin.toml"
    has_changelog_section "$cargo_version" ||
      fail "CHANGELOG.md has no ## [$cargo_version] section"
    section=$cargo_version
    heading="Release $tag"
    note="Publishes $tag once every build and install test has passed."
    ;;
  workflow_dispatch)
    tag=v$cargo_version
    if [ "${ATTEST:-false}" = true ] && [ "${GITHUB_REF:-}" = refs/heads/main ]; then
      heading="Rehearsal of $tag"
      note="Nothing is published: no tag, no release. This rehearsal signs the build provenance and checks it, which leaves a public, permanent attestation that this workflow on main built these files; it can be removed from the repository's list under Actions > Attestations. The archives, install.sh, the notes and the provenance bundle are attached to this run as artifacts. Tag the commit this run built, ${GITHUB_SHA:-}, not a later main."
    elif [ "${ATTEST:-false}" = true ]; then
      heading="Dry run of $tag"
      note="Nothing is published: no tag, no release, no attestation. attest=true is ignored on ${GITHUB_REF:-this ref}: provenance is only rehearsed on main. The archives, install.sh and the notes are attached to this run as artifacts."
      echo "::warning::attest=true only rehearses on main; this run signs nothing"
    else
      heading="Dry run of $tag"
      note="Nothing is published: no tag, no release, no attestation. The archives, install.sh and the notes are attached to this run as artifacts."
    fi
    if has_changelog_section "$cargo_version"; then
      section=$cargo_version
    else
      section=Unreleased
      note="$note CHANGELOG.md has no ## [$cargo_version] section yet, so the notes below come from ## [Unreleased]; the release needs that section."
    fi
    if tag_exists_on_origin "$tag"; then
      note="$note $tag is already released: bump the version before a real release."
      echo "::warning::$tag already exists; bump the version before a real release"
    fi
    ;;
  *)
    fail "unexpected event '${GITHUB_EVENT_NAME:-}'"
    ;;
esac

echo "tag=$tag notes from CHANGELOG.md section [$section]"
{
  echo "tag=$tag"
  echo "version=$cargo_version"
  echo "section=$section"
} >>"$GITHUB_OUTPUT"
{
  echo "# $heading"
  echo
  echo "$note"
  echo
} >>"$GITHUB_STEP_SUMMARY"

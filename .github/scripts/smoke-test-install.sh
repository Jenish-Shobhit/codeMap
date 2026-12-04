#!/bin/sh
set -eu

fail() {
  printf 'smoke test: %s\n' "$*" >&2
  exit 1
}

directory_path() {
  CDPATH='' cd -- "$1" && pwd -P
}

absolute() {
  printf '%s/%s\n' "$(directory_path "$(dirname "$1")")" "$(basename "$1")"
}

path_without_herdr() {
  kept=
  saved_ifs=$IFS
  IFS=:
  set -f
  for dir in $PATH; do
    if [ -n "$dir" ] && [ ! -e "$dir/herdr" ]; then
      kept=${kept:+$kept:}$dir
    fi
  done
  set +f
  IFS=$saved_ifs
  printf '%s\n' "$kept"
}

write_fake_herdr() {
  cat >"$1" <<'FAKE'
#!/bin/sh
printf '%s\n' "$*" >>"$FAKE_HERDR_STATE/calls"
if [ "$*" = "--version" ]; then
  echo "herdr 999.0.0"
elif [ "$*" = "plugin list --plugin dev.codemap --json" ]; then
  echo '{"id":"cli:plugin","result":{"plugins":[],"type":"plugin_list"}}'
elif [ $# -eq 3 ] && [ "$1" = plugin ] && [ "$2" = link ]; then
  printf '%s\n' "$3" >"$FAKE_HERDR_STATE/linked"
  printf '{"id":"cli:plugin","result":{"plugin":{"plugin_id":"dev.codemap","plugin_root":"%s"},"type":"plugin_linked"}}\n' "$3"
elif [ "$*" = "config check" ]; then
  echo "config: ok"
else
  echo "fake herdr: unexpected command: $*" >&2
  exit 64
fi
FAKE
  chmod 755 "$1"
}

in_sandbox() {
  env -i \
    PATH="$work/bin:$clean_path" \
    HOME="$work/home" \
    XDG_DATA_HOME="$work/data" \
    XDG_CONFIG_HOME="$work/config" \
    XDG_STATE_HOME="$work/state" \
    TMPDIR="$work/tmp" \
    FAKE_HERDR_STATE="$work/fake" \
    "$@"
}

[ $# -eq 4 ] || fail "usage: smoke-test-install.sh INSTALL_SH ARCHIVE_DIR TAG TARGET"
[ -f "$1" ] || fail "no installer at $1"
[ -d "$2" ] || fail "no directory $2"
installer=$(absolute "$1")
archive_dir=$(directory_path "$2")
tag=$3
target=$4
version=${tag#v}
archive=codemap-$tag-$target.tar.gz
[ -f "$archive_dir/$archive" ] || fail "no $archive in $archive_dir"
[ -f "$archive_dir/$archive.sha256" ] || fail "no $archive.sha256 in $archive_dir"

work=$(mktemp -d "${RUNNER_TEMP:-${TMPDIR:-/tmp}}/codemap-smoke.XXXXXX")
trap 'rm -rf "$work"' EXIT
mkdir -p "$work/releases/download/$tag" "$work/bin" "$work/fake" \
  "$work/home" "$work/data" "$work/config" "$work/state" "$work/tmp"
cp "$archive_dir/$archive" "$archive_dir/$archive.sha256" "$work/releases/download/$tag/"
write_fake_herdr "$work/bin/herdr"
clean_path=$(path_without_herdr)

echo "Installing $archive with $installer"
status=0
in_sandbox \
  CODEMAP_RELEASES_URL="file://$work/releases" \
  CODEMAP_VERSION="$tag" \
  sh "$installer" --keys >"$work/install.log" 2>&1 || status=$?
sed 's/^/  | /' "$work/install.log"
[ "$status" -eq 0 ] || fail "install.sh exited with $status"
grep -qxF "Downloading codeMap $tag for $target" "$work/install.log" ||
  fail "install.sh did not download the $target archive for $tag"

[ -s "$work/fake/linked" ] || fail "install.sh never asked herdr to link a plugin"
linked=$(cat "$work/fake/linked")
[ "$linked" = "$work/data/codemap/versions/$tag" ] ||
  fail "herdr was asked to link $linked, not $work/data/codemap/versions/$tag"
manifest=$linked/herdr-plugin.toml
[ -f "$manifest" ] || fail "$linked has no herdr-plugin.toml"
grep -qx 'id = "dev.codemap"' "$manifest" || fail "$manifest is not for dev.codemap"
grep -qx "version = \"$version\"" "$manifest" || fail "$manifest is not version $version"
for shipped in README.md CHANGELOG.md CONTRIBUTING.md CODE_OF_CONDUCT.md SECURITY.md \
  LICENSE NOTICE docs/install.md docs/keys.md docs/assets/status.svg; do
  [ -f "$linked/$shipped" ] || fail "$linked has no $shipped, which the README or docs link to"
done
binary=$linked/target/release/codemap
[ -f "$binary" ] && [ -x "$binary" ] || fail "$linked has no executable target/release/codemap"
grep -q 'dev\.codemap\.open' "$work/config/herdr/config.toml" ||
  fail "--keys did not bind dev.codemap.open in herdr's config"

reported=$(in_sandbox "$binary" --version) || fail "codemap --version failed"
echo "codemap --version: $reported"
[ "$reported" = "codemap $version" ] || fail "codemap --version printed '$reported', not 'codemap $version'"

(cd "$work/home" && in_sandbox "$binary" doctor) >"$work/doctor.log" 2>&1 ||
  fail "codemap doctor failed: $(cat "$work/doctor.log")"
sed 's/^/  | /' "$work/doctor.log"
[ "$(head -n 1 "$work/doctor.log")" = "codemap $version" ] ||
  fail "codemap doctor did not start with 'codemap $version'"

echo "herdr was asked:"
sed 's/^/  herdr /' "$work/fake/calls"
echo "smoke test passed: $archive installs with install.sh and codemap $version runs"

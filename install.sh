#!/bin/sh
set -eu

set_defaults() {
  repository=Jenish-Shobhit/codeMap
  plugin_id=dev.codemap
  marker_name=.codemap-install
  releases_url=${CODEMAP_RELEASES_URL:-https://github.com/$repository/releases}
  requested_version=${CODEMAP_VERSION:-latest}
  home_dir=${HOME:?HOME is not set}
  install_root=${CODEMAP_INSTALL_DIR:-${XDG_DATA_HOME:-$home_dir/.local/share}/codemap}
  add_keys=0
  force=0
  uninstall=0
  work_dir=
  staging_dir=
  replaced_dir=
  final_dir=
  created_root=0
  plugin_linked=0
  installed_kind=none
  installed_root=
  installed_ours=0
}

say() {
  printf '%s\n' "$*"
}

warn() {
  printf 'codemap install: %s\n' "$*" >&2
}

die() {
  printf 'codemap install: error: %s\n' "$*" >&2
  exit 1
}

usage() {
  cat <<'USAGE'
Install codeMap, the herdr plugin, from a prebuilt release.

Usage:
  curl -fsSL https://github.com/Jenish-Shobhit/codeMap/releases/latest/download/install.sh | sh
  curl -fsSL .../install.sh | sh -s -- [options]
  sh install.sh [options]

Options:
  --version TAG  install this release, such as v0.2.0 (default: the latest)
  --dir DIR      install into DIR (default: ${XDG_DATA_HOME:-~/.local/share}/codemap)
  --keys         also add the default key bindings to herdr's config.toml,
                 leaving every key you already use alone
  --force        replace a dev.codemap that this script did not install
  --uninstall    unlink codeMap from herdr and delete DIR
  -h, --help     show this help

Environment:
  CODEMAP_VERSION       same as --version
  CODEMAP_INSTALL_DIR   same as --dir
  CODEMAP_RELEASES_URL  where releases come from, a URL or a local directory
                        (default: https://github.com/Jenish-Shobhit/codeMap/releases)
USAGE
}

parse_arguments() {
  while [ $# -gt 0 ]; do
    case $1 in
      --version)
        [ $# -ge 2 ] || die "--version needs a tag, such as --version v0.2.0"
        requested_version=$2
        shift 2
        ;;
      --version=*)
        requested_version=${1#--version=}
        shift
        ;;
      --dir)
        [ $# -ge 2 ] || die "--dir needs a directory"
        install_root=$2
        shift 2
        ;;
      --dir=*)
        install_root=${1#--dir=}
        shift
        ;;
      --keys)
        add_keys=1
        shift
        ;;
      --force)
        force=1
        shift
        ;;
      --uninstall)
        uninstall=1
        shift
        ;;
      -h | --help)
        usage
        exit 0
        ;;
      *)
        die "unknown option: $1 (see --help)"
        ;;
    esac
  done
}

normalise_urls_and_paths() {
  releases_url=${releases_url%"${releases_url##*[!/]}"}
  install_root=${install_root%"${install_root##*[!/]}"}
  case $install_root in
    /*) ;;
    *) die "the install directory must be an absolute path, got '$install_root'" ;;
  esac
  if [ "$install_root" = "$home_dir" ]; then
    die "the install directory cannot be your home directory"
  fi
}

check_install_root_is_ours_or_empty() {
  if [ -e "$install_root" ] && [ ! -d "$install_root" ]; then
    die "$install_root exists and is not a directory"
  fi
  if [ -d "$install_root" ] && [ ! -f "$install_root/$marker_name" ] &&
    [ -n "$(ls -A "$install_root")" ]; then
    die "$install_root already holds files this script did not put there; choose another directory with --dir"
  fi
}

normalise_requested_version() {
  case $requested_version in
    latest) return 0 ;;
    [0-9]*) requested_version=v$requested_version ;;
  esac
  check_tag "$requested_version"
}

check_tag() {
  case $1 in
    v[0-9]*) ;;
    *) die "'$1' is not a release tag such as v0.2.0" ;;
  esac
  case $1 in
    *[!A-Za-z0-9._+-]*) die "'$1' is not a release tag such as v0.2.0" ;;
  esac
}

detect_target() {
  os_name=$(uname -s)
  machine=$(uname -m)
  target=
  case $os_name in
    Darwin)
      case $machine in
        arm64 | aarch64) target=aarch64-apple-darwin ;;
        x86_64)
          if running_under_rosetta; then
            target=aarch64-apple-darwin
          else
            target=x86_64-apple-darwin
          fi
          ;;
      esac
      ;;
    Linux)
      case $machine in
        x86_64 | amd64) target=x86_64-unknown-linux-musl ;;
        aarch64 | arm64) target=aarch64-unknown-linux-musl ;;
      esac
      ;;
  esac
  if [ -z "$target" ]; then
    die "there is no prebuilt codeMap for $os_name $machine. Build it from source instead: herdr plugin install $repository (needs Rust 1.90 or newer and a C linker)"
  fi
}

running_under_rosetta() {
  command -v sysctl >/dev/null 2>&1 || return 1
  [ "$(sysctl -n sysctl.proc_translated 2>/dev/null || true)" = 1 ]
}

require_herdr() {
  if ! command -v herdr >/dev/null 2>&1; then
    die "herdr is not on your PATH. Install herdr first (https://herdr.dev), then run this again."
  fi
}

read_installed_plugin() {
  installed_kind=none
  installed_root=
  installed_ours=0
  if plugin_listing=$(herdr plugin list --plugin "$plugin_id" --json </dev/null 2>/dev/null); then
    parse_json_listing "$plugin_listing"
  elif plugin_listing=$(herdr plugin list </dev/null 2>/dev/null); then
    parse_text_listing "$plugin_listing"
  else
    die "'herdr plugin list' failed, so this script cannot tell whether $plugin_id is installed"
  fi
  if [ "$installed_kind" = local ] && path_is_an_installed_version "$installed_root"; then
    installed_ours=1
  fi
}

parse_json_listing() {
  compact_listing=$(printf '%s' "$1" | tr -d '\n\r' | sed 's/" *: */":/g')
  case $compact_listing in
    *"\"plugin_id\":\"$plugin_id\""*) ;;
    *) return 0 ;;
  esac
  plugin_count=$(printf '%s\n' "$compact_listing" | awk '{ n += gsub(/"plugin_id":"/, "") } END { print n + 0 }')
  if [ "$plugin_count" != 1 ]; then
    installed_kind=unknown
    return 0
  fi
  installed_root=$(printf '%s\n' "$compact_listing" | sed -n 's/.*"plugin_root":"\([^"]*\)".*/\1/p')
  case $compact_listing in
    *'"source":{"kind":"local"'*) installed_kind=local ;;
    *'"source":{"kind":"github"'*) installed_kind=github ;;
    *) installed_kind=unknown ;;
  esac
}

parse_text_listing() {
  plugin_line=$(printf '%s\n' "$1" | awk -v id="$plugin_id" 'index($0, "- " id " ") == 1 { print; exit }')
  if [ -z "$plugin_line" ]; then
    case $1 in
      *"$plugin_id"*) installed_kind=unknown ;;
    esac
    return 0
  fi
  plugin_source=$(printf '%s\n' "$plugin_line" | sed -n 's/^.*\[\([a-z]*:.*\)\]$/\1/p' | sed 's/; [0-9][0-9]* warning(s)$//')
  case $plugin_source in
    local:*)
      installed_kind=local
      installed_root=${plugin_source#local:}
      ;;
    github:*)
      installed_kind=github
      installed_root=${plugin_source#github:}
      ;;
    *) installed_kind=unknown ;;
  esac
}

path_is_an_installed_version() {
  candidate=$1
  case $candidate in
    '' | */../* | */./* | */.. | */.) return 1 ;;
  esac
  case $candidate in
    "$install_root"/versions/?*) return 0 ;;
  esac
  if [ -d "$install_root" ]; then
    physical_root=$(cd -P -- "$install_root" && pwd -P) || return 1
    case $candidate in
      "$physical_root"/versions/?*) return 0 ;;
    esac
  fi
  return 1
}

describe_installed_plugin() {
  case $installed_kind in
    local) printf 'linked from %s' "$installed_root" ;;
    github) printf 'installed from GitHub by herdr (%s)' "$installed_root" ;;
    *) printf 'installed in a way this script cannot read (see herdr plugin list)' ;;
  esac
}

refuse_foreign_plugin_unless_forced() {
  if [ "$installed_kind" = none ] || [ "$installed_ours" = 1 ]; then
    return 0
  fi
  if [ "$force" = 1 ] && [ "$installed_kind" != unknown ]; then
    say "Replacing the $plugin_id that is $(describe_installed_plugin) (--force)."
    return 0
  fi
  case $installed_kind in
    local) removal="herdr plugin unlink $plugin_id    (the files in $installed_root stay)" ;;
    github) removal="herdr plugin uninstall $plugin_id" ;;
    *) removal="herdr plugin unlink $plugin_id    or    herdr plugin uninstall $plugin_id" ;;
  esac
  {
    printf 'codemap install: error: %s is already %s.\n' "$plugin_id" "$(describe_installed_plugin)"
    printf 'This script did not install it, so it will not replace it. To remove it, run:\n\n'
    printf '  %s\n\n' "$removal"
    if [ "$installed_kind" = unknown ]; then
      printf 'then run this script again.\n'
    else
      printf 'then run this script again, or run it with --force to have it do that for you.\n'
    fi
  } >&2
  exit 1
}

cleanup() {
  exit_status=$?
  if [ -n "$work_dir" ]; then
    rm -rf "$work_dir"
  fi
  if [ -n "$staging_dir" ]; then
    rm -rf "$staging_dir"
  fi
  if [ -n "$replaced_dir" ] && [ -d "$replaced_dir" ]; then
    if [ "$plugin_linked" != 1 ] && [ -n "$final_dir" ] && [ ! -e "$final_dir" ]; then
      mv "$replaced_dir" "$final_dir"
    else
      rm -rf "$replaced_dir"
    fi
  fi
  if [ "$plugin_linked" != 1 ] && [ "$created_root" = 1 ]; then
    rm -rf "$install_root"
  fi
  exit "$exit_status"
}

make_work_dir() {
  trap cleanup EXIT
  trap 'exit 129' HUP
  trap 'exit 130' INT
  trap 'exit 143' TERM
  work_dir=$(mktemp -d "${TMPDIR:-/tmp}/codemap-install.XXXXXX") ||
    die "could not create a temporary directory"
}

fetch() {
  source_url=$1
  destination=$2
  case $source_url in
    /*)
      cp -- "$source_url" "$destination" 2>/dev/null
      return
      ;;
  esac
  if command -v curl >/dev/null 2>&1; then
    case $source_url in
      https://*) curl --proto '=https' --tlsv1.2 -fsSL --retry 3 -o "$destination" "$source_url" ;;
      *) curl -fsSL -o "$destination" "$source_url" ;;
    esac
  elif command -v wget >/dev/null 2>&1; then
    case $source_url in
      file://*) cp -- "${source_url#file://}" "$destination" 2>/dev/null ;;
      *) wget -q -O "$destination" "$source_url" ;;
    esac
  else
    die "neither curl nor wget is installed; install one and run this again"
  fi
}

redirect_target() {
  if command -v curl >/dev/null 2>&1; then
    case $1 in
      https://*) curl --proto '=https' --tlsv1.2 -fsSLI -o /dev/null -w '%{url_effective}' "$1" ;;
      *) curl -fsSLI -o /dev/null -w '%{url_effective}' "$1" ;;
    esac
  elif command -v wget >/dev/null 2>&1; then
    wget -q -S --spider "$1" 2>&1 | awk 'tolower($1) == "location:" { location = $2 } END { print location }'
  else
    die "neither curl nor wget is installed; install one and run this again"
  fi
}

resolve_tag() {
  if [ "$requested_version" != latest ]; then
    tag=$requested_version
    return 0
  fi
  case $releases_url in
    http://* | https://*)
      latest_url=$(redirect_target "$releases_url/latest") ||
        die "could not reach $releases_url/latest to find the latest release"
      case $latest_url in
        */tag/?*) tag=${latest_url##*/tag/} ;;
        *) die "could not find the latest release at $releases_url" ;;
      esac
      tag=${tag%%[?#]*}
      ;;
    *)
      fetch "$releases_url/latest" "$work_dir/latest" ||
        die "could not read $releases_url/latest to find the latest release"
      tag=$(sed -n '1p' "$work_dir/latest" | tr -d '[:space:]')
      ;;
  esac
  check_tag "$tag"
}

sha256_of() {
  if command -v sha256sum >/dev/null 2>&1; then
    sha256sum "$1" | awk '{ print tolower($1) }'
  elif command -v shasum >/dev/null 2>&1; then
    shasum -a 256 "$1" | awk '{ print tolower($1) }'
  else
    die "neither sha256sum nor shasum is installed, so the download cannot be checked. Nothing was installed."
  fi
}

download_and_verify() {
  top_folder=codemap-$tag-$target
  archive_name=$top_folder.tar.gz
  archive=$work_dir/$archive_name
  archive_url=$releases_url/download/$tag/$archive_name
  say "Downloading codeMap $tag for $target"
  fetch "$archive_url" "$archive" ||
    die "could not download $archive_url (is there a release $tag with an archive for $target?)"
  fetch "$archive_url.sha256" "$archive.sha256" ||
    die "could not download $archive_url.sha256"
  expected_sum=$(awk 'NR == 1 { print tolower($1) }' "$archive.sha256")
  case $expected_sum in
    '' | *[!0-9a-f]*) die "$archive_name.sha256 does not hold a SHA-256 sum. Nothing was installed." ;;
  esac
  [ ${#expected_sum} -eq 64 ] ||
    die "$archive_name.sha256 does not hold a SHA-256 sum. Nothing was installed."
  actual_sum=$(sha256_of "$archive")
  if [ "$actual_sum" != "$expected_sum" ]; then
    die "the SHA-256 of $archive_name is $actual_sum, but $archive_name.sha256 says $expected_sum. Nothing was installed."
  fi
  say "Checked its SHA-256 against $archive_name.sha256"
}

refuse_archive() {
  die "refusing $archive_name: $1. Nothing was installed."
}

check_archive_listing() {
  tar -tzf "$archive" >"$work_dir/entries" 2>/dev/null || refuse_archive "it is not a readable tar.gz"
  tar -tvzf "$archive" >"$work_dir/long-entries" 2>/dev/null || refuse_archive "it is not a readable tar.gz"
  [ -s "$work_dir/entries" ] || refuse_archive "it is empty"
  while IFS= read -r entry; do
    case $entry in
      "$top_folder" | "$top_folder"/ | "$top_folder"/*) ;;
      *) refuse_archive "it holds '$entry', outside $top_folder/" ;;
    esac
    case /$entry/ in
      */../* | */./*) refuse_archive "it holds the path '$entry'" ;;
    esac
  done <"$work_dir/entries"
  odd_entry=$(awk '{ kind = substr($0, 1, 1); if (kind != "-" && kind != "d") { print; exit } }' "$work_dir/long-entries")
  if [ -n "$odd_entry" ]; then
    refuse_archive "it holds something that is not a file or a folder: $odd_entry"
  fi
}

create_install_root() {
  if [ ! -d "$install_root" ]; then
    created_root=1
  fi
  mkdir -p "$install_root/versions" || die "could not create $install_root"
  if [ ! -f "$install_root/$marker_name" ]; then
    printf 'codeMap installed by install.sh. Remove it with: sh install.sh --uninstall\n' \
      >"$install_root/$marker_name"
  fi
}

unpack_into_install_root() {
  create_install_root
  staging_dir=$install_root/.staging-$$
  rm -rf "$staging_dir"
  mkdir "$staging_dir"
  tar -xzf "$archive" -C "$staging_dir" || refuse_archive "it could not be extracted"
  if [ -n "$(find "$staging_dir" -type l -print | head -n 1)" ]; then
    refuse_archive "it holds a symbolic link"
  fi
  if [ -n "$(find "$staging_dir" ! -type f ! -type d -print | head -n 1)" ]; then
    refuse_archive "it holds something that is not a file or a folder"
  fi
  [ "$(ls -A "$staging_dir")" = "$top_folder" ] ||
    refuse_archive "it does not hold exactly one folder, $top_folder"
  unpacked_plugin=$staging_dir/$top_folder
  [ -f "$unpacked_plugin/herdr-plugin.toml" ] || refuse_archive "it has no herdr-plugin.toml"
  [ -f "$unpacked_plugin/target/release/codemap" ] && [ -x "$unpacked_plugin/target/release/codemap" ] ||
    refuse_archive "it has no executable target/release/codemap"
  manifest_id=$(manifest_value id "$unpacked_plugin/herdr-plugin.toml")
  [ "$manifest_id" = "$plugin_id" ] ||
    refuse_archive "its herdr-plugin.toml is for '$manifest_id', not $plugin_id"
}

manifest_value() {
  sed -n "s/^$1[[:space:]]*=[[:space:]]*\"\\([^\"]*\\)\".*/\\1/p" "$2" | head -n 1
}

version_at_least() {
  awk -v have="$1" -v need="$2" 'BEGIN {
    split(have, h, "."); split(need, n, ".")
    for (i = 1; i <= 3; i++) {
      if (h[i] + 0 > n[i] + 0) exit 0
      if (h[i] + 0 < n[i] + 0) exit 1
    }
    exit 0
  }'
}

check_herdr_version() {
  minimum=$(manifest_value min_herdr_version "$unpacked_plugin/herdr-plugin.toml")
  [ -n "$minimum" ] || return 0
  herdr_version=$(herdr --version </dev/null 2>/dev/null | sed -n 's/^herdr[[:space:]]\{1,\}v\{0,1\}\([0-9][0-9.]*\).*/\1/p' | head -n 1)
  if [ -z "$herdr_version" ]; then
    warn "could not read herdr's version; codeMap $tag needs herdr $minimum or newer"
    return 0
  fi
  if ! version_at_least "$herdr_version" "$minimum"; then
    die "herdr $herdr_version is too old: codeMap $tag needs herdr $minimum or newer. Update herdr (https://herdr.dev) and run this again. Nothing was installed."
  fi
}

move_into_place() {
  final_dir=$install_root/versions/$tag
  if [ -e "$final_dir" ]; then
    replaced_dir=$install_root/.replaced-$$
    rm -rf "$replaced_dir"
    mv "$final_dir" "$replaced_dir"
  fi
  mv "$unpacked_plugin" "$final_dir"
}

remove_installed_plugin() {
  case $installed_kind in
    local) herdr plugin unlink "$plugin_id" </dev/null || die "herdr plugin unlink $plugin_id failed" ;;
    github) herdr plugin uninstall "$plugin_id" </dev/null || die "herdr plugin uninstall $plugin_id failed" ;;
  esac
}

relink_previous_plugin() {
  if [ "$installed_kind" = local ] && [ -d "$installed_root" ]; then
    if herdr plugin link "$installed_root" </dev/null >/dev/null 2>&1; then
      warn "linked the previous $plugin_id again, from $installed_root"
      return 0
    fi
    warn "could not link the previous $plugin_id again: herdr plugin link $installed_root"
  elif [ "$installed_kind" = github ]; then
    warn "the GitHub install of $plugin_id was removed; reinstall it with: herdr plugin install $repository"
  fi
}

link_plugin() {
  if [ "$installed_kind" != none ]; then
    remove_installed_plugin
  fi
  if herdr plugin link "$final_dir" </dev/null; then
    plugin_linked=1
    return 0
  fi
  rm -rf "$final_dir"
  if [ -n "$replaced_dir" ]; then
    mv "$replaced_dir" "$final_dir"
    replaced_dir=
  fi
  if [ "$installed_kind" != none ]; then
    relink_previous_plugin
  fi
  die "herdr plugin link $final_dir failed"
}

remove_other_versions() {
  for leftover in "$install_root"/versions/* "$install_root"/versions/.[!.]* \
    "$install_root"/.staging-* "$install_root"/.replaced-*; do
    [ -e "$leftover" ] || continue
    [ "$leftover" = "$final_dir" ] && continue
    rm -rf "$leftover"
  done
}

herdr_config_path() {
  if [ -n "${HERDR_CONFIG_PATH:-}" ]; then
    printf '%s\n' "$HERDR_CONFIG_PATH"
  elif [ -n "${XDG_CONFIG_HOME:-}" ]; then
    printf '%s/herdr/config.toml\n' "$XDG_CONFIG_HOME"
  else
    printf '%s/.config/herdr/config.toml\n' "$home_dir"
  fi
}

default_bindings() {
  printf '%s\n' \
    'ctrl+alt+m|open|codeMap: what the focused agent changed' \
    "ctrl+alt+f|files|codeMap: the focused agent's files" \
    'ctrl+alt+k|customisations|codeMap: what the focused agent runs with' \
    "ctrl+alt+g|git|codeMap: git status of the focused agent's worktree"
}

binding_block() {
  printf '[[keys.command]]\nkey = "%s"\ntype = "plugin_action"\ncommand = "%s.%s"\ndescription = "%s"\n' \
    "$1" "$plugin_id" "$2" "$3"
}

print_default_bindings() {
  default_bindings >"$work_dir/default-bindings"
  first_block=1
  while IFS='|' read -r chord action description; do
    if [ "$first_block" != 1 ]; then
      printf '\n'
    fi
    first_block=0
    binding_block "$chord" "$action" "$description"
  done <"$work_dir/default-bindings"
}

first_config_use() {
  awk -v want="$2" -v mode="$3" -v quote="'" '
    function chord(text,   parts, count, i, j, swap, joined) {
      text = tolower(text)
      gsub(/[[:space:]]/, "", text)
      count = split(text, parts, "+")
      for (i = 1; i <= count; i++) {
        if (parts[i] == "control") parts[i] = "ctrl"
        if (parts[i] == "option" || parts[i] == "opt") parts[i] = "alt"
      }
      for (i = 1; i < count; i++)
        for (j = i + 1; j < count; j++)
          if (parts[j] < parts[i]) { swap = parts[i]; parts[i] = parts[j]; parts[j] = swap }
      joined = parts[1]
      for (i = 2; i <= count; i++) joined = joined "+" parts[i]
      return joined
    }
    function quoted_values(line, values,   count, i, c, open, text) {
      count = 0
      open = ""
      for (i = 1; i <= length(line); i++) {
        c = substr(line, i, 1)
        if (open == "") {
          if (c == "\"" || c == quote) { open = c; text = "" }
          else if (c == "#") break
        } else if (c == open) {
          values[++count] = text
          open = ""
        } else {
          text = text c
        }
      }
      return count
    }
    BEGIN { if (mode == "chord") want = chord(want) }
    {
      count = quoted_values($0, values)
      for (i = 1; i <= count; i++) {
        found = (mode == "chord") ? (index(values[i], "+") > 0 && chord(values[i]) == want) : (values[i] == want)
        if (found) { sub(/^[[:space:]]+/, ""); print NR ": " $0; exit }
      }
    }
  ' "$1"
}

ends_without_newline() {
  [ -s "$1" ] && [ "$(tail -c 1 "$1" | wc -l | tr -d ' ')" = 0 ]
}

add_default_keys() {
  config=$(herdr_config_path)
  say ""
  say "Adding key bindings to $config"
  default_bindings >"$work_dir/default-bindings"
  new_bindings=$work_dir/new-bindings
  : >"$new_bindings"
  added=0
  skipped=0
  while IFS='|' read -r chord action description; do
    if [ -f "$config" ]; then
      action_use=$(first_config_use "$config" "$plugin_id.$action" exact)
      if [ -n "$action_use" ]; then
        say "  kept     $plugin_id.$action: already bound, line $action_use"
        continue
      fi
      chord_use=$(first_config_use "$config" "$chord" chord)
      if [ -n "$chord_use" ]; then
        say "  skipped  $chord for $plugin_id.$action: the key is already used, line $chord_use"
        skipped=$((skipped + 1))
        continue
      fi
    fi
    {
      printf '\n'
      binding_block "$chord" "$action" "$description"
    } >>"$new_bindings"
    added=$((added + 1))
    say "  added    $chord for $plugin_id.$action"
  done <"$work_dir/default-bindings"

  if [ "$skipped" != 0 ]; then
    say "To bind a skipped action, pick a free key for it in $config (see docs/keys.md)."
  fi
  if [ "$added" = 0 ]; then
    say "Nothing to add; $config was not changed."
    return 0
  fi

  if [ -f "$config" ] && ! check_output=$(herdr config check </dev/null 2>&1); then
    die "herdr config check already reports problems in $config, so it was not changed. Fix them and run this again with --keys:
$check_output"
  fi

  backup=
  created_config=0
  if [ -f "$config" ]; then
    backup=$config.codemap-backup-$(date +%Y%m%d-%H%M%S)
    if [ -e "$backup" ]; then
      backup=$backup-$$
    fi
    cp -p "$config" "$backup" || die "could not back up $config; it was not changed"
  else
    mkdir -p "$(dirname "$config")" || die "could not create $(dirname "$config")"
    created_config=1
  fi

  line_break=
  if ends_without_newline "$config"; then
    line_break='
'
  fi
  {
    printf '%s' "$line_break"
    if [ "$created_config" = 1 ]; then
      sed '1d' "$new_bindings"
    else
      cat "$new_bindings"
    fi
  } >>"$config"

  if ! check_output=$(herdr config check </dev/null 2>&1); then
    if [ "$created_config" = 1 ]; then
      rm -f "$config"
      die "herdr config check failed after adding the bindings, so $config was removed again:
$check_output"
    fi
    cp "$backup" "$config"
    die "herdr config check failed after adding the bindings, so $config was restored from $backup:
$check_output"
  fi

  if [ -n "$backup" ]; then
    say "Added $added binding(s). The previous config is in $backup"
  else
    say "Added $added binding(s) to a new $config"
  fi
  say ""
  say "Load them into a running herdr with:"
  say ""
  say "  herdr server reload-config"
}

print_key_instructions() {
  say ""
  say "Next, bind keys to open it. Add these to $(herdr_config_path):"
  say ""
  print_default_bindings
  say ""
  say "Then check the config and load it into a running herdr:"
  say ""
  say "  herdr config check"
  say "  herdr server reload-config"
  say ""
  say "Or run this script again with --keys to add them, leaving any key you already use alone."
}

print_mac_key_names() {
  say ""
  say "On a Mac, ctrl is Control (⌃) and alt is Option (⌥): ctrl+alt+m is ⌃⌥M."
  say "⌃⌥M needs a terminal with the Kitty keyboard protocol, such as Ghostty or kitty."
  say "More keys: https://github.com/$repository/blob/main/docs/keys.md"
}

run_install() {
  normalise_requested_version
  detect_target
  require_herdr
  read_installed_plugin
  refuse_foreign_plugin_unless_forced
  make_work_dir
  resolve_tag
  download_and_verify
  check_archive_listing
  unpack_into_install_root
  check_herdr_version
  move_into_place
  link_plugin
  remove_other_versions
  say "codeMap $tag is installed in $final_dir and linked into herdr."
  if [ "$add_keys" = 1 ]; then
    add_default_keys
  else
    print_key_instructions
  fi
  print_mac_key_names
}

run_uninstall() {
  if command -v herdr >/dev/null 2>&1; then
    read_installed_plugin
    if [ "$installed_ours" = 1 ]; then
      herdr plugin unlink "$plugin_id" </dev/null || die "herdr plugin unlink $plugin_id failed; nothing was removed"
      say "Unlinked $plugin_id from herdr."
    elif [ "$installed_kind" = none ]; then
      say "$plugin_id is not installed in herdr."
    else
      say "Left $plugin_id in herdr alone: it is $(describe_installed_plugin), not this install."
    fi
  else
    warn "herdr is not on your PATH, so nothing was unlinked"
  fi
  if [ -f "$install_root/$marker_name" ]; then
    rm -rf "$install_root"
    say "Removed $install_root."
  else
    say "Nothing to remove in $install_root."
  fi
  say "Left alone: herdr's config ($(herdr_config_path)) and codeMap's state directory (${XDG_STATE_HOME:-$home_dir/.local/state}/herdr/plugins/$plugin_id)."
}

main() {
  set_defaults
  parse_arguments "$@"
  normalise_urls_and_paths
  check_install_root_is_ours_or_empty
  if [ "$uninstall" = 1 ]; then
    run_uninstall
  else
    run_install
  fi
}

main "$@"

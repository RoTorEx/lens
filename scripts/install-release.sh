#!/bin/sh
set -eu

fail() {
    printf 'lens: %s\n' "$*" >&2
    exit 1
}

force=0
root=
while [ "$#" -gt 0 ]; do
    case "$1" in
        --force) force=1 ;;
        --dir) [ -z "$root" ] && [ -n "${2:-}" ] || fail "use one install root"; root=$2; shift ;;
        --toolbelt) [ -z "$root" ] || fail "use one install root"; root="$HOME/.toolbelt/lens" ;;
        *) fail "use lens update [--dir PATH | --toolbelt] [--force]" ;;
    esac
    shift
done

case "$(uname -s):$(uname -m)" in
    Darwin:arm64) archive=lens-macos-aarch64.tar.gz ;;
    *) fail "release installation requires Apple Silicon macOS" ;;
esac

command -v gh >/dev/null 2>&1 || fail "GitHub CLI is required to download a Lens release"
export GH_PROMPT_DISABLED=1
repo=RoTorEx/lens
tag="${LENS_RELEASE_TAG:-}"
if [ -z "$tag" ]; then
    tag=$(gh release view --repo "$repo" --json tagName --jq .tagName) \
        || fail "could not find the latest release in $repo"
fi
printf '%s\n' "$tag" | grep -Eq '^v(0|[1-9][0-9]*)\.(0|[1-9][0-9]*)\.(0|[1-9][0-9]*)$' \
    || fail "release must have a vMAJOR.MINOR.PATCH tag"

if [ -n "$root" ]; then
    bin_dir="$root/bin"
elif [ -n "${LENS_INSTALL_DIR:-}" ]; then
    bin_dir=$LENS_INSTALL_DIR
else
    root=${LENS_HOME:-${LENS_ACTIVE_HOME:-${HOME:?HOME is required}/.lens}}
    bin_dir="$root/bin"
fi
destination="$bin_dir/lens"
mark_home() {
    if [ "$(basename "$bin_dir")" = bin ]; then
        marker="$(dirname "$bin_dir")/.lens-install"
        [ -e "$marker" ] || [ -L "$marker" ] || touch "$marker"
    fi
}
[ ! -d "$destination" ] || fail "install path is a directory: $destination"
expected_version="lens ${tag#v}"
if [ "$force" -eq 0 ] && [ -x "$destination" ] \
    && [ "$("$destination" --version 2>/dev/null || true)" = "$expected_version" ]; then
    mark_home
    printf 'Already up to date (%s)\n' "$expected_version"
    exit 0
fi

mkdir -p "$bin_dir"
temp_dir=$(mktemp -d "$bin_dir/.lens-update.XXXXXXXX")
trap 'rm -rf "$temp_dir"' EXIT
trap 'exit 1' HUP INT TERM

gh release download "$tag" --repo "$repo" --dir "$temp_dir" \
    --pattern "$archive" --pattern "$archive.sha256"

expected_hash=$(awk 'NR == 1 {print $1}' "$temp_dir/$archive.sha256")
actual_hash=$(shasum -a 256 "$temp_dir/$archive" | awk '{print $1}')
[ -n "$actual_hash" ] && [ "$actual_hash" = "$expected_hash" ] \
    || fail "release archive SHA-256 mismatch"
[ "$(tar -tzf "$temp_dir/$archive")" = lens ] \
    || fail "release archive must contain just the lens binary"
tar -xOzf "$temp_dir/$archive" lens > "$temp_dir/lens"
chmod 755 "$temp_dir/lens"
[ "$("$temp_dir/lens" --version)" = "$expected_version" ] \
    || fail "downloaded binary version does not match the release"

mv -f "$temp_dir/lens" "$destination"
mark_home
printf 'Installed %s at %s\n' "$expected_version" "$destination"

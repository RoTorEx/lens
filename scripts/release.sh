#!/bin/sh
set -eu

fail() {
    printf 'lens release: %s\n' "$*" >&2
    exit 1
}

read_version() {
    sed -n 's/^version = "\([^"]*\)"$/\1/p' Cargo.toml
}

validate_version() {
    printf '%s\n' "$1" | grep -Eq '^(0|[1-9][0-9]*)\.(0|[1-9][0-9]*)\.(0|[1-9][0-9]*)(-(alpha|beta|rc)\.(0|[1-9][0-9]*))?$' \
        || fail "expected X.Y.Z or X.Y.Z-alpha.N, -beta.N, or -rc.N"
}

require_main() {
    [ "$(git branch --show-current)" = main ] || fail "switch to main to release"
    [ -z "$(git status --porcelain)" ] || fail "commit the worktree before releasing"
}

update_metadata() {
    python3 - "$current" "$target" <<'PY'
from datetime import datetime
from pathlib import Path
import re
import sys
from zoneinfo import ZoneInfo

current, target = sys.argv[1:]
number = r"0|[1-9][0-9]*"
semver = re.compile(rf"({number})\.({number})\.({number})(?:-(alpha|beta|rc)\.({number}))?")

def order(version):
    major, minor, patch, channel, sequence = semver.fullmatch(version).groups()
    return int(major), int(minor), int(patch), {"alpha": 0, "beta": 1, "rc": 2, None: 3}[channel], int(sequence or 0)

if order(target) <= order(current):
    raise SystemExit(f"Release version must be greater than {current}")

manifest, lockfile, changelog = map(Path, ("Cargo.toml", "Cargo.lock", "CHANGELOG.md"))
old_version = re.escape(current)

def replace_version(path, pattern):
    text, count = re.subn(pattern, rf'\g<1>version = "{target}"', path.read_text(), flags=re.MULTILINE)
    if count != 1:
        raise SystemExit(f"Expected one matching package version in {path}")
    return text

notes = changelog.read_text()
headings = list(re.finditer(r"^## .+$", notes, re.MULTILINE))
marker = "## [Unreleased]"
if not headings or headings[0][0] != marker or sum(h[0] == marker for h in headings) != 1:
    raise SystemExit("The first release section must be a single Unreleased section")
if any(h[0].startswith(f"## [{target}]") for h in headings[1:]):
    raise SystemExit(f"CHANGELOG.md already has {target}")
start = headings[0].end()
end = headings[1].start() if len(headings) > 1 else len(notes)
pending = re.sub(r"<!--.*?-->", "", notes[start:end], flags=re.DOTALL)
if not any(line and not line.startswith("#") and not re.match(r"\[[^]]+\]:", line)
           for raw in pending.splitlines() if (line := raw.strip())):
    raise SystemExit("Unreleased needs at least one actual change")

date = datetime.now(ZoneInfo("Europe/Warsaw")).date().isoformat()
notes = f"{notes[:start]}\n\n## [{target}] - {date}{notes[start:]}"
comparison = re.compile(r"(?m)^\[Unreleased\]: (.+/compare/)(v[^ \n]+)\.\.\.HEAD$")
notes = comparison.sub(
    lambda m: f"[Unreleased]: {m[1]}v{target}...HEAD\n[{target}]: {m[1]}{m[2]}...v{target}",
    notes,
)
files = {
    manifest: replace_version(manifest, rf'^(\[package\]\n(?:(?!\[).*\n)*?)version = "{old_version}"$'),
    lockfile: replace_version(lockfile, rf'^(\[\[package\]\]\nname = "lens"\n)version = "{old_version}"$'),
    changelog: notes,
}
for path, text in files.items():
    path.write_text(text)
PY
}

prepare() {
    head=$(git rev-parse HEAD)
    git fetch origin main
    [ "$head" = "$(git rev-parse FETCH_HEAD)" ] || fail "synchronize main with origin/main first"

    current=$(read_version)
    validate_version "$current"
    target=${VERSION:-}
    if [ -z "$target" ]; then
        printf 'Current version: %s\n' "$current"
        printf 'Release version (X.Y.Z, optionally -alpha.N, -beta.N or -rc.N): '
        read -r target || fail "set VERSION for an unattended release"
    fi
    validate_version "$target"
    tag="v$target"
    ! git show-ref --verify --quiet "refs/tags/$tag" || fail "$tag already exists"
    if git ls-remote --exit-code --refs --tags origin "refs/tags/$tag" >/dev/null; then
        fail "$tag already exists on origin"
    else
        [ "$?" -eq 2 ] || fail "cannot establish that $tag is absent on origin"
    fi

    update_metadata
    make check
    [ "$head" = "$(git rev-parse HEAD)" ] && [ -z "$(git diff --cached --name-only)" ] \
        || fail "HEAD or the index changed during verification"
    git add -- Cargo.toml Cargo.lock CHANGELOG.md
    git diff --cached --check
    git commit -m "build: release $tag" -- Cargo.toml Cargo.lock CHANGELOG.md
    git tag -a "$tag" -m "Release $target"
    printf 'Prepared %s. Publish with make release-push after review.\n' "$tag"
}

push() {
    version=$(read_version)
    validate_version "$version"
    tag="refs/tags/v$version"
    [ "$(git cat-file -t "$tag" 2>/dev/null)" = tag ] || fail "missing annotated tag $tag"
    [ "$(git rev-parse "$tag^{commit}")" = "$(git rev-parse HEAD)" ] \
        || fail "$tag must point to the current release commit"
    git push --atomic --no-follow-tags origin refs/heads/main:refs/heads/main "$tag:$tag"
}

require_main
case "${1:-}" in
    "") prepare ;;
    push) push ;;
    *) fail "use make release or make release-push" ;;
esac

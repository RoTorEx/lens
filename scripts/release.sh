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
    printf '%s\n' "$1" | grep -Eq '^(0|[1-9][0-9]*)\.(0|[1-9][0-9]*)\.(0|[1-9][0-9]*)$' \
        || fail "version must be MAJOR.MINOR.PATCH"
}

require_main() {
    [ "$(git branch --show-current)" = main ] || fail "switch to main to release"
    [ -z "$(git status --porcelain)" ] || fail "commit the worktree before releasing"
}

update_metadata() {
    release_date=$(date +%Y-%m-%d)
    temp_dir=$(mktemp -d "${TMPDIR:-/tmp}/lens-release.XXXXXXXX")
    trap 'rm -rf "$temp_dir"' EXIT
    trap 'exit 1' HUP INT TERM

    awk -v current="$current" -v target="$target" '
        $0 == "version = \"" current "\"" && !updated {
            print "version = \"" target "\""
            updated = 1
            next
        }
        { print }
        END { if (!updated) exit 1 }
    ' Cargo.toml > "$temp_dir/Cargo.toml" || fail "could not update Cargo.toml"

    awk -v target="$target" '
        $0 == "name = \"lens\"" { lens = 1 }
        lens && /^version = / && !updated {
            print "version = \"" target "\""
            updated = 1
            next
        }
        { print }
        END { if (!updated) exit 1 }
    ' Cargo.lock > "$temp_dir/Cargo.lock" || fail "could not update Cargo.lock"

    awk -v target="$target" -v release_date="$release_date" '
        $0 == "## [Unreleased]" && !updated {
            print
            print ""
            print "## [" target "] - " release_date
            updated = 1
            next
        }
        { print }
        END { if (!updated) exit 1 }
    ' CHANGELOG.md > "$temp_dir/CHANGELOG.md" || fail "missing ## [Unreleased] in CHANGELOG.md"

    cp "$temp_dir/Cargo.toml" Cargo.toml
    cp "$temp_dir/Cargo.lock" Cargo.lock
    cp "$temp_dir/CHANGELOG.md" CHANGELOG.md
}

prepare() {
    git fetch origin --tags
    if git show-ref --verify --quiet refs/remotes/origin/main; then
        git merge-base --is-ancestor origin/main HEAD \
            || fail "main must include origin/main"
    fi

    current=$(read_version)
    validate_version "$current"
    printf 'Current version: %s\n' "$current"
    printf 'Release version (MAJOR.MINOR.PATCH): '
    read -r target || fail "release version is required"
    validate_version "$target"
    awk -v current="$current" -v target="$target" 'BEGIN {
        split(current, c, "."); split(target, t, ".");
        for (i = 1; i <= 3; i++) {
            if (t[i] + 0 > c[i] + 0) exit 0;
            if (t[i] + 0 < c[i] + 0) exit 1;
        }
    }' || fail "version must be at least $current"
    tag="v$target"
    ! git show-ref --verify --quiet "refs/tags/$tag" || fail "$tag already exists"
    ! grep -Fq "## [$target] - " CHANGELOG.md || fail "$target is already in CHANGELOG.md"

    make check
    update_metadata
    make check
    git add Cargo.toml Cargo.lock CHANGELOG.md
    git commit -m "build: release $tag"
    git tag -a "$tag" -m "Release $target"
    printf 'Prepared %s. Publish with make release-push.\n' "$tag"
}

push() {
    version=$(read_version)
    validate_version "$version"
    tag="v$version"
    [ "$(git cat-file -t "refs/tags/$tag" 2>/dev/null)" = tag ] \
        || fail "missing annotated tag $tag"
    [ "$(git rev-parse "refs/tags/$tag^{commit}")" = "$(git rev-parse HEAD)" ] \
        || fail "$tag must point to the current release commit"
    git push --atomic --set-upstream origin main "refs/tags/$tag"
}

require_main
case "${1:-}" in
    "") prepare ;;
    push) push ;;
    *) fail "use make release or make release-push" ;;
esac

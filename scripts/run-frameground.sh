#!/bin/sh
set -eu

repo_dir=$(CDPATH= cd -- "$(dirname -- "$0")/.." && pwd)
revision=2a793cb792b27de277624fcd57fb64f5b4ff501a
archive_sha256=e7af02de95d902c60376f1c880204f8f7b1aedf87c529c25c0754e6191e21f47
install_root="$repo_dir/node_modules/.frameground"
app_dir="$install_root/$revision"
vite="$app_dir/node_modules/vite/bin/vite.js"

if [ ! -f "$vite" ]; then
  mkdir -p "$install_root"
  stage_dir=$(mktemp -d "$install_root/install.XXXXXX")
  trap 'rm -rf -- "$stage_dir"' EXIT
  trap 'exit 1' HUP INT TERM

  archive="$stage_dir/frameground.tar.gz"
  archive_root="frameground-$revision"
  curl --fail --silent --show-error --location --proto '=https' --max-time 90 \
    --output "$archive" "https://codeload.github.com/basta/frameground/tar.gz/$revision"
  printf '%s  %s\n' "$archive_sha256" "$archive" | shasum -a 256 -c -

  mkdir "$stage_dir/app"
  tar -xzf "$archive" -C "$stage_dir/app" --strip-components 1 \
    "$archive_root/LICENSE" "$archive_root/index.html" \
    "$archive_root/package.json" "$archive_root/package-lock.json" \
    "$archive_root/tsconfig.json" "$archive_root/tsconfig.app.json" \
    "$archive_root/tsconfig.node.json" "$archive_root/vite.config.ts" \
    "$archive_root/server" "$archive_root/src"

  # Frameground's prepare script sets Git hooks in the containing repository.
  npm --prefix "$stage_dir/app" ci --include=dev --ignore-scripts \
    --no-audit --no-fund --cache "$stage_dir/npm-cache"

  # Publish the complete install in one move. Another launch may finish first.
  node --input-type=module - "$stage_dir/app" "$app_dir" <<'JS'
import { renameSync } from 'node:fs';

const [source, destination] = process.argv.slice(2);
try {
  renameSync(source, destination);
} catch (error) {
  if (error.code !== 'EEXIST' && error.code !== 'ENOTEMPTY') throw error;
}
JS

  rm -rf -- "$stage_dir"
  trap - EXIT HUP INT TERM
fi

cd "$app_dir"
export PROJECTS_ROOT="$repo_dir/design"
exec node "$vite" --host 127.0.0.1 --port 5176 --strictPort

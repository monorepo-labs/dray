#!/bin/bash
# Clones a project onto a Boat base machine and installs what it needs, for
# Dray (#1861). Usage: setup.sh owner/name
# Writes ~/.cache/dray-base/status, done or failed, and its output beside it.
# The clone lands at ~/dray/<name>, where a task machine's `clone_github_repo`
# finds it and attaches it rather than cloning again.
set -u
slug=$1
name=${slug#*/}
dir=$HOME/.cache/dray-base
mkdir -p "$dir"
rm -f "$dir/status"
exec >"$dir/log" 2>&1
fail() { echo failed >"$dir/status"; exit 1; }

mkdir -p "$HOME/dray"
cd "$HOME/dray" || fail
if [ ! -d "$name/.git" ]; then
  gh repo clone "$slug" "$name" || git clone "https://github.com/$slug.git" "$name" || fail
fi
cd "$name" || fail
git pull --ff-only || true

if [ -f pnpm-lock.yaml ]; then
  pnpm install --frozen-lockfile || pnpm install || fail
elif [ -f yarn.lock ]; then
  yarn install || fail
elif [ -f bun.lock ] || [ -f bun.lockb ]; then
  bun install || fail
elif [ -f package-lock.json ]; then
  npm ci || fail
elif [ -f package.json ]; then
  npm install || fail
fi
echo done >"$dir/status"

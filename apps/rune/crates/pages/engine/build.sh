#!/usr/bin/env bash
# Builds Dray's browser engine for this machine: OpenCode's, at the commit Cargo.toml pins, with
# our changes. On Linux it leaves an archive and its index.json in <out-dir>; on a Mac the app
# itself, in <out-dir>/dray-browser-engine.
#
#   build.sh <out-dir>
#
# The source and Chromium land in DRAY_ENGINE_WORK (~/.cache/dray-engine), 3 GB with the build.
set -euo pipefail

here=$(cd "$(dirname "$0")" && pwd)
[ $# -eq 1 ] || { echo "usage: build.sh <out-dir>" >&2; exit 1; }
mkdir -p "$1"
out=$(cd "$1" && pwd)
work=${DRAY_ENGINE_WORK:-$HOME/.cache/dray-engine}

pin=$(sed -n 's/^browser-pane = .*rev = "\([0-9a-f]*\)".*/\1/p' "$here/../../../Cargo.toml")
[ -n "$pin" ] || { echo "no browser-pane pin in Cargo.toml" >&2; exit 1; }

src=$work/$pin
if [ ! -d "$src/.git" ]; then
  git init -q "$src"
  git -C "$src" remote add origin https://github.com/anomalyco/opencode
fi
git -C "$src" cat-file -e "$pin^{commit}" 2>/dev/null || git -C "$src" fetch -q --depth 1 origin "$pin"
# A tree of our own making, so an earlier run's changes go first.
git -C "$src" checkout -qf "$pin"

engine=$src/packages/desktop/apps/browser-engine
git -C "$src" apply "$here/engine.patch"
cp -R "$here/src/." "$engine/src/"

export CARGO_TARGET_DIR=${CARGO_TARGET_DIR:-$work/target} CEF_PATH=${CEF_PATH:-$work/cef}
case "$(uname -s)" in
  Linux) bash "$engine/scripts/package-linux.sh" "$out" ;;
  # Ad-hoc signed: for this Mac only. A release is package-release.sh's, with our certificate.
  Darwin)
    # install-local.sh deletes the folder it is given, and the ones it names `.old` and `.staging`.
    app=$out/dray-browser-engine
    for dir in "$app" "$app.old"; do
      if [ -e "$dir" ] && [ ! -d "$dir/OpenCode Browser Engine.app" ]; then
        echo "$dir is no engine of an earlier run: move it away first" >&2
        exit 1
      fi
    done
    bash "$engine/scripts/install-local.sh" "$app"
    ;;
  *) echo "On Windows, run scripts/package-windows.ps1 in $engine" >&2; exit 1 ;;
esac

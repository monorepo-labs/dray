#!/usr/bin/env bash
# The .deb and the AppImage for this machine's arch, from nothing but Docker.
#
#   build.sh [<out>]           default apps/rune/out/linux
#   build.sh --compile <out>   the binaries alone, for warm-rune-cache.yml
#   build.sh --engine <out>    the browser's engine instead, which is apart
#
# POSTHOG_* and OPENCODE_BROWSER_* are handed through where set. Crates come
# from this user's own cargo home, and the build is kept under <out>/target.
# The licences are gathered out here, which takes this machine's node and cargo.
set -euo pipefail
. "$(dirname "$0")/../env.sh"
what=app
case "${1:-}" in --engine | --compile) what=${1#--}; shift ;; esac
out=${1:-$rune/out/linux}
mkdir -p "$out"/{target,bin,cache,cargo/registry,cargo/git} "$HOME/.cargo/registry" "$HOME/.cargo/git"
out=$(cd "$out" && pwd)
[ "$what" = engine ] || node "$here/licences.mjs" "$(uname -m)-unknown-linux-gnu" > "$out/bin/LICENCES.txt"
docker build -q -t dray-rune-linux "$here/linux" >/dev/null
# The engine is built by a Rust of its own, which the image leaves to it.
if [ "$what" = engine ]; then
  mkdir -p "$out/rustup"
  set -- -e RUSTUP_HOME="$out/rustup" -e DRAY_ENGINE_WORK="$out/work"
  run='"$0/../crates/pages/engine/build.sh" "$1"'
else
  set --
  run='"$0/linux/compile.sh" "$1/bin"'
  [ "$what" = compile ] || run+=' && "$0/linux/package.sh" "$1/bin" "$1"'
fi
docker run --rm --user "$(id -u):$(id -g)" "$@" \
  -e HOME=/tmp -e XDG_CACHE_HOME="$out/cache" -e CARGO_HOME="$out/cargo" -e CARGO_TARGET_DIR="$out/target" \
  -e CARGO_BUILD_JOBS -e POSTHOG_KEY -e POSTHOG_HOST \
  -e OPENCODE_BROWSER_ENGINE_SOURCE -e OPENCODE_BROWSER_ENGINE_TRUST \
  -v "$repo:$repo" -v "$out:$out" \
  -v "$HOME/.cargo/registry:$out/cargo/registry" -v "$HOME/.cargo/git:$out/cargo/git" \
  dray-rune-linux bash -c "$run" "$here" "$out"

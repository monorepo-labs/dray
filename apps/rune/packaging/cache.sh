#!/usr/bin/env bash
# What a release takes from GitHub's cache: other people's crates, Rune among
# them, as warm-rune-cache.yml compiled them. Never one of ours.
#
#   cache.sh key <triple>     the key those are kept under
#   cache.sh paths <triple>   the folders it covers
#   cache.sh trim <triple>    after a build, leaves only what is worth keeping
#
# A key moves with what decides how they compile, and with nothing of ours: a
# bumped version or a new part leaves it be. One that is missing costs time and
# no more, as cargo builds whatever does not match.
set -euo pipefail
. "$(dirname "$0")/env.sh"
triple=${2:?usage: cache.sh key|paths|trim <triple>}
workspaces=("$rune" "$repo/apps/cli")
# A Mac's island is a SwiftUI app.
case "$triple" in *-apple-*) ;; *) workspaces+=("$repo/apps/island-linux") ;; esac
# Where release-rune.yml has linux/build.sh build, for all three.
linux_out=/home/runner/work/_temp/out

sum() { if command -v sha256sum >/dev/null; then sha256sum; else shasum -a 256; fi | cut -c1-16; }

# A lockfile's packages from elsewhere. Ours name no source.
locked() {
  awk 'BEGIN { RS = ""; ORS = "\n\n" } /\nsource = / { gsub(/\r/, ""); print }' "$1/Cargo.lock"
}

key() {
  {
    for w in "${workspaces[@]}"; do
      locked "$w"
      awk '/^\[/ { on = /^\[profile/ } on { sub(/\r$/, ""); print }' "$w/Cargo.toml"
    done
    cat "$rune/rust-toolchain.toml" "$rune/.cargo/config.toml" "$here/env.sh" "$here/cache.sh"
    # The other two workspaces go by whichever stable Rust the runner has.
    case "$triple" in
      *-linux-*) cat "$here/linux/Dockerfile" ;;
      *) rustc +stable -V ;;
    esac
  } | tr -d '\r' | sum
}

paths() {
  printf '%s\n' '~/.cargo/registry/index' '~/.cargo/registry/cache' '~/.cargo/git/db'
  case "$triple" in
    *-linux-*) echo "$linux_out/target" ;;
    *) for w in "${workspaces[@]}"; do echo "${w#"$repo/"}/target"; done ;;
  esac
}

trim() {
  local w at name ours fetched rev db
  for w in "${workspaces[@]}"; do
    at=$w/target
    case "$triple" in *-linux-*) at=${CARGO_TARGET_DIR:-$linux_out/target} ;; esac
    # cargo cleans only a folder it made or one marked so, and linux/build.sh
    # makes this one for Docker.
    [ -f "$at/CACHEDIR.TAG" ] || echo 'Signature: 8a477f597d28d172789f06886806bc55' > "$at/CACHEDIR.TAG"
    # The terminal's library stays, and not the Zig that built it: 530 MB.
    rm -rf "$at"/ghostty-vt/zig-* "$at"/ghostty-vt/.work-*
    ours=()
    while IFS= read -r name; do ours+=("$name"); done < <(
      cd "$w" && cargo metadata --locked --format-version 1 --filter-platform "$triple" | jq -r '.packages[] | select(.source == null) | .name' | tr -d '\r' | sort -u)
    [ "${#ours[@]}" -gt 0 ] || { echo "found no crate of ours in $w" >&2; exit 1; }
    for t in "" "--target $triple"; do
      # shellcheck disable=SC2086 # two words, or none
      (cd "$w" && cargo clean --locked --release --target-dir "$at" $t $(printf -- '-p %s ' "${ours[@]}"))
    done
    # What this must never let through, so it is looked for and not assumed.
    for name in "${ours[@]}"; do
      if find "$at" \( -path "*/.fingerprint/$name-*" -o -path "*/build/$name/*" -o -path "*/deps/lib${name//-/_}-*" \) \
        -print 2>/dev/null | grep -E "/(\.fingerprint/$name-[0-9a-f]{16}|build/$name/[0-9a-f]{16}|deps/lib${name//-/_}-[0-9a-f]{16}\.[a-z]+)$"; then
        echo "$name is ours, and is still in $at" >&2
        exit 1
      fi
    done
  done
  # One commit of each repository, and not its history: 1.6 GB of them.
  for fetched in "$HOME"/.cargo/git/checkouts/*/*/; do
    rev=$(git -C "$fetched" rev-parse HEAD)
    db=$HOME/.cargo/git/db/$(basename "$(dirname "$fetched")")
    [ ! -f "$db/shallow" ] || { git -C "$db" fetch -q --depth 1 "file://$fetched" "$rev"; continue; }
    git init -q --bare "$db.one"
    git -C "$db.one" fetch -q --depth 1 "file://$fetched" "$rev"
    rm -rf "$db"
    mv "$db.one" "$db"
  done
  rm -rf "$HOME/.cargo/git/checkouts" "$HOME/.cargo/registry/src"
}

case "$1" in
  key | paths | trim) "$1" ;;
  *) echo "usage: cache.sh key|paths|trim <triple>" >&2; exit 1 ;;
esac

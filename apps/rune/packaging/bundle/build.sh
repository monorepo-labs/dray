#!/usr/bin/env bash
# The Mac .app and .dmg, or the Windows installers, on the system they are for.
# Tauri's bundler makes them, as it makes today's, from the binaries built here:
# it needs a config and a binary, not a Tauri app.
#
#   build.sh             Mac: .app, .dmg. Windows: NSIS, and an MSI but for a beta
#   build.sh --compile   the first half alone, which wants no key
#   build.sh --bundle    the second, from what the first or the last run compiled
#
# The first half of a Mac's in parts, for a machine each:
#
#   build.sh --compile <triple>   one CPU's binaries, into target/<triple>
#   build.sh --beside             what goes beside them: Dray Island, what plays
#                                 other videos, the licences
#   build.sh --join               both CPUs' binaries into one of each
#
# Wants `pnpm install` at the root (the bundler is apps/desktop's
# @tauri-apps/cli) and on a Mac xcodegen, for Dray Island, and GH_TOKEN while
# the media libraries are not out (crates/decoder/README.md). Under Git Bash on
# Windows. Signing is by environment, in README.md; with none of it set a Mac
# app is signed ad hoc and a Windows one not at all.
set -euo pipefail
. "$(dirname "$0")/../env.sh"
cd "$here/bundle"
beside=target/beside
mkdir -p "$beside"
say_missing_keys

compile() { # <triple>
  target_flags "$1"
  cargo build --release --locked --manifest-path "$rune/Cargo.toml" -p dray-rune --target "$1"
}
licences() { # <triple>
  node "$here/licences.mjs" "$1" > "$beside/LICENCES.txt"
}

args=(--no-binary-patching --config "{\"version\":\"$VERSION\"}")
case "$(uname -s)" in
  Darwin)
    target=universal-apple-darwin
    # What `tauri build` sets from `minimumSystemVersion`.
    export MACOSX_DEPLOYMENT_TARGET=11.0
    one() { # <triple>
      compile "$1"
      (cd "$repo/apps/cli" && cargo build --release --locked --target "$1")
      mkdir -p "target/$1"
      cp "$rune/target/$1/release/dray-rune" "target/$1/dray"
      cp "$repo/apps/cli/target/$1/release/dray" "target/$1/dray-cli"
    }
    beside() {
      MACOSX_DEPLOYMENT_TARGET= "$repo/apps/island/build.sh" "$beside"
      local libs; libs="$(mktemp -d)"
      "$rune/crates/decoder/libs/fetch.sh" "$libs"
      rm -rf "$beside/media"
      "$rune/crates/decoder/program/build.sh" "$libs/media-libs" "$beside/media"
      # Without the links beside them, which only a compiler asks for.
      find "$libs/media-libs/lib" -type f -exec cp {} "$beside/media/" \;
      rm -rf "$libs"
      licences aarch64-apple-darwin
    }
    join() {
      mkdir -p "target/$target/release"
      lipo -create -output "target/$target/release/dray" target/{aarch64,x86_64}-apple-darwin/dray
      lipo -create -output "$beside/dray-cli-$target" target/{aarch64,x86_64}-apple-darwin/dray-cli
    }
    case "${1:-} ${2:-}" in
      "--compile "?*) one "$2"; exit ;;
      "--beside ") beside; exit ;;
      "--join ") join; exit ;;
      "--bundle ") ;;
      *) for t in aarch64-apple-darwin x86_64-apple-darwin; do one "$t"; done; beside; join ;;
    esac
    # Signed inside out: the bundler signs nothing it only copies.
    if [ "${1:-}" != --compile ] && [ -n "${APPLE_SIGNING_IDENTITY:-}" ]; then
      codesign --force --options runtime --timestamp -s "$APPLE_SIGNING_IDENTITY" "$beside/Dray Island.app"
      codesign --force --options runtime --timestamp -s "$APPLE_SIGNING_IDENTITY" "$beside"/media/*.dylib
      codesign --force --options runtime --timestamp -s "$APPLE_SIGNING_IDENTITY" -i com.yogesh.dray.media "$beside/media/dray-media"
    fi
    bundles=app,dmg
    ;;
  MINGW* | MSYS*)
    target=$(rustc -vV | sed -n 's/^host: //p' | tr -d '\r')
    # The CRT linked in, so no VC++ runtime is asked of the reader.
    export RUSTFLAGS="-C target-feature=+crt-static"
    if [ "${1:-}" != --bundle ]; then
      compile "$target"
      mkdir -p "target/$target/release"
      cp "$rune/target/$target/release/dray-rune.exe" "target/$target/release/dray-app.exe"
      "$repo/apps/desktop/scripts/cli-sidecar.sh" "$beside"
      (cd "$repo/apps/island-linux" && cargo build --release --locked --target "$target")
      cp "$repo/apps/island-linux/target/$target/release/dray-island.exe" "$beside/dray-island-$target.exe"
      licences "$target"
    fi
    # WiX takes a version of numbers alone, so a beta has no MSI. But 1.0.0-beta.4
    # is the way to 0.53.0 for every Dray on Beta: its MSI has a number between
    # that and the Tauri app's.
    case "$VERSION" in
      1.0.0-beta.*)
        bundles=nsis,msi
        args+=(--config "{\"bundle\":{\"windows\":{\"wix\":{\"version\":\"0.52.$((9000 + ${VERSION##*.}))\"}}}}")
        ;;
      *-*) bundles=nsis ;;
      *) bundles=nsis,msi ;;
    esac
    if [ -n "${WINDOWS_SIGN_COMMAND:-}" ]; then
      command=${WINDOWS_SIGN_COMMAND//\\/\\\\}
      args+=(--config "{\"bundle\":{\"windows\":{\"signCommand\":\"${command//\"/\\\"}\"}}}")
    fi
    ;;
  *) echo "Linux has linux/build.sh" >&2; exit 1 ;;
esac

[ "${1:-}" != --compile ] || exit 0

# The update's own signature, which an installed Dray checks. Without the key
# the bundler refuses to make an update at all.
if [ -z "${TAURI_SIGNING_PRIVATE_KEY:-}" ]; then
  echo "note: TAURI_SIGNING_PRIVATE_KEY is unset, so no installed Dray will take this as an update" >&2
  args+=(--config '{"bundle":{"createUpdaterArtifacts":false}}')
fi
node "$repo/apps/desktop/node_modules/@tauri-apps/cli/tauri.js" bundle --ci \
  --target "$target" --bundles "$bundles" "${args[@]}"
find "target/$target/release/bundle" -maxdepth 2 -mindepth 2

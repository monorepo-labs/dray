#!/usr/bin/env bash
# Builds Dray's browser engine for this machine: OpenCode's, at the commit Cargo.toml pins, with
# our changes. It leaves Dray-Browser-<version>-<target>.<ext> and an index.json in <out-dir>.
#
#   build.sh <out-dir>
#   build.sh --compile <out-dir>   on a Mac, all but the signing, which wants no key
#   build.sh --sign <out-dir>      the rest, from what that left
#
# On a Mac that takes a certificate: MAC_APP_SIGN names a Developer ID Application identity in the
# keychain, and APPLE_ID, APPLE_PASSWORD and APPLE_TEAM_ID have Apple notarize it. Both archs are
# built, or those ENGINE_ARCHS names. With no identity it leaves the app itself, signed for this Mac
# alone, in <out-dir>/dray-browser-engine. On Windows it runs under Git Bash.
#
# The source and Chromium land in DRAY_ENGINE_WORK (~/.cache/dray-engine), 3 GB with the build.
set -euo pipefail

here=$(cd "$(dirname "$0")" && pwd)
half=
case "${1:-}" in --compile | --sign) half=$1; shift ;; esac
[ $# -eq 1 ] || { echo "usage: build.sh [--compile | --sign] <out-dir>" >&2; exit 1; }
[ -z "$half" ] || [ "$(uname -s)" = Darwin ] || { echo "only a Mac build comes in halves" >&2; exit 1; }
mkdir -p "$1"
out=$(cd "$1" && pwd)
work=${DRAY_ENGINE_WORK:-$HOME/.cache/dray-engine}
version=$("$here/version.sh")

pin=$(sed -n 's/^browser-pane = .*rev = "\([0-9a-f]*\)".*/\1/p' "$here/../../../Cargo.toml")
[ -n "$pin" ] || { echo "no browser-pane pin in Cargo.toml" >&2; exit 1; }

src=$work/$pin
if [ ! -d "$src/.git" ]; then
  git init -q "$src"
  git -C "$src" remote add origin https://github.com/anomalyco/opencode
  # Git for Windows would turn line ends, and the patch would not apply.
  git -C "$src" config core.autocrlf false
  git -C "$src" config core.longpaths true
fi
git -C "$src" cat-file -e "$pin^{commit}" 2>/dev/null || git -C "$src" fetch -q --depth 1 origin "$pin"
# A tree of our own making, so an earlier run's changes go first.
git -C "$src" checkout -qf "$pin"

engine=$src/packages/desktop/apps/browser-engine
git -C "$src" apply "$here/engine.patch"
cp -R "$here/src/." "$engine/src/"

# VERSION's third number is Chromium's own and ours. The others are the pin's.
cef=$(grep -A1 '^name = "cef-dll-sys"$' "$engine/Cargo.lock" | sed -n 's/^version = ".*+\(.*\)"$/\1/p')
revision=$(sed -n 's/^pub const ENGINE_REVISION: u32 = \([0-9]*\);.*/\1/p' "$src/packages/desktop/crates/browser-pane/src/installer.rs")
IFS=. read -r a b c r <<< "$version"
[ "$a.$b.$((c / 1000)).$r" = "$cef.$revision" ] || {
  echo "VERSION says $version, and the pin is Chromium $cef, revision $revision" >&2
  exit 1
}

export CARGO_TARGET_DIR=${CARGO_TARGET_DIR:-$work/target} CEF_PATH=${CEF_PATH:-$work/cef}
made=$work/made
rm -rf "$made"
mkdir -p "$made"
named() { chmod 644 "$1" && mv -f "$1" "$out/Dray-Browser-$version-$2"; }

# Signed by the time it is here: Apple's word on it is put in the app itself, so it opens offline.
notarize() { # <zip>
  local dir=$made/notarize app
  rm -rf "$dir" && mkdir "$dir"
  xcrun notarytool submit "$1" --apple-id "$APPLE_ID" --password "$APPLE_PASSWORD" --team-id "$APPLE_TEAM_ID" \
    --wait --timeout 40m --output-format json | tee "$dir/said.json"
  if ! grep -Eq '"status" *: *"Accepted"' "$dir/said.json"; then
    xcrun notarytool log "$(sed -n 's/.*"id" *: *"\([^"]*\)".*/\1/p' "$dir/said.json" | head -1)" \
      --apple-id "$APPLE_ID" --password "$APPLE_PASSWORD" --team-id "$APPLE_TEAM_ID" >&2 || true
    echo "Apple did not take $1" >&2
    return 1
  fi
  ditto -x -k "$1" "$dir"
  app="$dir/OpenCode Browser Engine.app"
  xcrun stapler staple "$app"
  spctl -a -vv -t exec "$app"
  rm "$1"
  ditto -c -k --norsrc --keepParent "$app" "$1"
}

# Rust goes by the folder it is run in, and theirs names the one they build with.
cd "$engine"
case "$(uname -s)" in
  Linux)
    # Ubuntu 22.04's, as this app's own Linux packages ask for no newer. What a newer system builds
    # is for that system, and the check would only refuse it.
    limit=2.35 have=$(getconf GNU_LIBC_VERSION | cut -d' ' -f2)
    if [ "$(printf '%s\n' "$limit" "$have" | sort -V | tail -1)" != "$limit" ]; then
      echo "note: built on glibc $have, so this engine is for this machine and not for a release" >&2
      limit=
    fi
    OPENCODE_RUNE_MAX_GLIBC=${OPENCODE_RUNE_MAX_GLIBC-$limit} bash "$engine/scripts/package-linux.sh" "$made"
    case "$(uname -m)" in x86_64) target=linux-x64 ;; *) target=linux-arm64 ;; esac
    named "$made"/*.tar.zst "$target.tar.zst"
    ;;
  Darwin)
    # Both Mac scripts put it in the app's Info.plist.
    for script in package-release.sh install-local.sh; do
      sed -i '' "s/^ENGINE_VERSION=.*/ENGINE_VERSION=$version/" "$engine/scripts/$script"
      grep -qx "ENGINE_VERSION=$version" "$engine/scripts/$script"
    done
    if [ -n "$half${MAC_APP_SIGN:-}" ]; then
      for arch in ${ENGINE_ARCHS:-arm64 x64}; do
        unsigned=$out/unsigned-$arch.zip
        if [ "$half" != --sign ]; then
          case "$arch" in arm64) triple=aarch64-apple-darwin ;; *) triple=x86_64-apple-darwin ;; esac
          rustup toolchain install
          rustup target add "$triple"
          # What compiles is other people's code, and has no use for our keys.
          env -u MAC_APP_SIGN -u APPLE_ID -u APPLE_PASSWORD -u APPLE_TEAM_ID \
            bash "$engine/scripts/package-release.sh" --arch "$arch" --assemble-only "$unsigned"
        fi
        [ "$half" != --compile ] || continue
        # It notarizes with a key of App Store Connect's. We have none, so it is told so and only signs.
        NOTARY_KEY_ID=none NOTARY_ISSUER=none NOTARY_KEY=/nonexistent \
          bash "$engine/scripts/package-release.sh" --arch "$arch" --sign-zip "$unsigned" "$made/$arch"
        rm "$unsigned"
        zip=$(echo "$made/$arch"/*.zip)
        if [ -n "${APPLE_ID:-}" ]; then notarize "$zip"; else echo "note: APPLE_ID is unset, so this is not notarized" >&2; fi
        named "$zip" "macos-$arch.zip"
      done
      [ "$half" != --compile ] || exit 0
    else
      # install-local.sh deletes the folder it is given, and the ones it names `.old` and `.staging`.
      app=$out/dray-browser-engine
      for dir in "$app" "$app.old"; do
        if [ -e "$dir" ] && [ ! -d "$dir/OpenCode Browser Engine.app" ]; then
          echo "$dir is no engine of an earlier run: move it away first" >&2
          exit 1
        fi
      done
      # It takes the Chromium it finds, and this puts the one with codecs there.
      case "$(uname -m)" in arm64) arch=arm64 ;; *) arch=x64 ;; esac
      bash "$engine/scripts/package-release.sh" --arch "$arch" --component cef --assemble-only "$made/cef.zip"
      bash "$engine/scripts/install-local.sh" "$app"
      exit 0
    fi
    ;;
  MINGW* | MSYS*)
    # Paths there are short of 260 characters, and Chromium's build comes close.
    pwsh -NoProfile -File "$(cygpath -w "$engine/scripts/package-windows.ps1")" -Arch x64 \
      -Out "$(cygpath -w "$made")" -TargetDir "$(cygpath -w "$CARGO_TARGET_DIR")"
    named "$made"/*.tar.zst windows-x64.tar.zst
    ;;
  *) echo "no engine for $(uname -s)" >&2; exit 1 ;;
esac
"$here/index.sh" "$out"

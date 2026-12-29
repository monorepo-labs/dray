# What every platform's scripts share. Sourced by a bash script, from anywhere.
here=$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)
repo=$(cd "$here/../../.." && pwd)
rune=$repo/apps/rune
tauri=$repo/apps/desktop/src-tauri

# The shipped app's own name and id, read from where Dray keeps them: a package
# under another id would sit beside a reader's Dray, not replace it.
read_conf() { sed -n "s/^  \"$1\": \"\(.*\)\",*$/\1/p" "$tauri/tauri.conf.json" | head -1; }
NAME=$(read_conf productName)
ID=$(read_conf identifier)
# This app's own, which sorts above every version of that one (README.md).
VERSION=$(cat "$rune/VERSION")
SUMMARY="Desktop app for coding agents"
[ -n "$NAME" ] && [ -n "$ID" ] && [ -n "$VERSION" ] || { echo "no name or id in tauri.conf.json, or no version in VERSION" >&2; exit 1; }

# `target_flags <triple>`: dictation's engine is linked in and picks its CPU at
# build time. Unset, it tunes itself to the machine building it and links that
# machine's BLAS. The floors are cli-build's, for `dray-serve`, which
# `transcription::unsupported` checks for on the reader's.
target_flags() {
  local base="-DTRANSCRIBE_USE_SYSTEM_BLAS=OFF -DCMAKE_MSVC_RUNTIME_LIBRARY=MultiThreaded -DGGML_NATIVE=OFF"
  case "$1" in
    x86_64-unknown-linux-gnu | x86_64-pc-windows-msvc)
      base="$base -DGGML_AVX=ON -DGGML_AVX2=ON -DGGML_FMA=ON -DGGML_F16C=ON -DGGML_BMI2=ON" ;;
    aarch64-unknown-linux-gnu)
      base="$base -DGGML_CPU_ARM_ARCH=armv8.2-a+dotprod+fp16" ;;
  esac
  export TRANSCRIBE_CMAKE_ARGS="$base"
  # The rest of the release profile is in Cargo.toml.
  export CARGO_PROFILE_RELEASE_STRIP=true
  # OpenCode's own words, which its browser and terminal bring: English in the
  # program, and 10 MB of other languages left in the build folder. Dray never
  # picks one.
  export OPENCODE_RUNE_BUNDLE_I18N=1
  # The terminal's emulator, a library that crate's build script leaves in the
  # user's own cache folder and never looks for again. Beside the rest of the
  # build, so whoever keeps one keeps both (cache.sh).
  export GHOSTTY_VT_CACHE_DIR="${CARGO_TARGET_DIR:-$rune/target}/ghostty-vt"
  # Off, or the app's server would count itself a `dray-serve` release and be
  # offered that channel's updates.
  unset DRAY_CLI_VERSION
}

# A build with none of these is whole but silent: no analytics, no browser.
say_missing_keys() {
  local k
  for k in POSTHOG_KEY POSTHOG_HOST OPENCODE_BROWSER_ENGINE_SOURCE OPENCODE_BROWSER_ENGINE_TRUST; do
    [ -n "${!k:-}" ] || echo "note: $k is unset, so this build goes without it" >&2
  done
}

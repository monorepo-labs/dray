#!/usr/bin/env bash
# The libraries a release takes, made once by .github/workflows/media-libs.yml.
#
#   fetch.sh <out-dir>   leaves <out-dir>/media-libs, as PIN names it
#   fetch.sh --recipe    prints the sum of what the libraries are made by
#   fetch.sh --pinned    fails unless PIN's were made by what is here now
#
# They come from downloads.drayhq.com. Before the pin is on `main` they are not
# there yet, and then the run that made them still has them: that wants GH_TOKEN.
set -euo pipefail
here="$(cd "$(dirname "$0")" && pwd)"
sum() { if command -v sha256sum >/dev/null; then sha256sum "$@"; else shasum -a 256 "$@"; fi | cut -d' ' -f1; }
recipe() { cat "$here/build.sh" "$here/SOURCES" | sum; }
pin() { sed -n "s/^$1 //p" "$here/PIN"; }
pinned() {
  [ "$(pin recipe)" = "$(recipe)" ] && return
  echo "libs/PIN is of other libraries than libs/build.sh and libs/SOURCES make: README.md says how to pin new ones" >&2
  return 1
}
case "${1:-}" in
  --recipe) recipe; exit ;;
  --pinned) pinned; exit ;;
  "") echo "usage: $0 <out-dir>" >&2; exit 1 ;;
esac

pinned
want="$(pin sha256)"
mkdir -p "$1"
got="$1/media-libs.tar.xz"
url="https://downloads.drayhq.com/media-libs/$want/media-libs.tar.xz"
if ! curl -fsSL --retry 3 -o "$got" "$url"; then
  echo "not out yet, so from the run that made them" >&2
  rm -rf "$1/artifact"
  gh run download "$(pin run)" --repo "${GITHUB_REPOSITORY:-monorepo-labs/dray}" --name media-libs --dir "$1/artifact"
  mv "$1/artifact/media-libs.tar.xz" "$got"
  rm -rf "$1/artifact"
fi
[ "$(sum "$got")" = "$want" ] || { echo "these are not the libraries libs/PIN names" >&2; exit 1; }
rm -rf "$1/media-libs"
tar -C "$1" -xJf "$got"

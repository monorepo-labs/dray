#!/usr/bin/env bash
# The version of the engine this folder builds, as VERSION has it.
#
#   version.sh           prints it, once what is here is what it was given for
#   version.sh --raise   gives what is here the next one
#
# The sum is of the pin, the patch and our sources. A change to how it is built
# (build.sh, the Dockerfile) that readers should get wants raising by hand.
#
# The client tells engines apart by number alone, and takes only its own last
# one (76). So ours goes in Chromium's third, in thousands under the real one:
# 158.0.7001.76 is our first over CEF 158.0.7. Two engines that differ under one
# number are one engine to every reader who has the first.
set -euo pipefail
here=$(cd "$(dirname "$0")" && pwd)
sum() { if command -v sha256sum >/dev/null; then sha256sum; else shasum -a 256; fi | cut -d' ' -f1; }
pin() { sed -n 's/^browser-pane = .*rev = "\([0-9a-f]*\)".*/\1/p' "$here/../../../Cargo.toml"; }

{ read -r version; read -r given; } < "$here/VERSION"
now=$(
  cd "$here"
  { pin; find engine.patch src -type f ! -name '.*' | LC_ALL=C sort | while read -r file; do echo "$file"; cat "$file"; done; } | sum
)
case "${1:-}" in
  --raise)
    IFS=. read -r a b c revision <<< "$version"
    version=$a.$b.$((c + 1)).$revision
    printf '%s\n%s\n' "$version" "$now" > "$here/VERSION"
    ;;
  "")
    [ "$now" = "$given" ] || {
      echo "the engine changed and VERSION did not: run crates/pages/engine/version.sh --raise" >&2
      exit 1
    }
    ;;
  *) echo "usage: version.sh [--raise]" >&2; exit 1 ;;
esac
echo "$version"

#!/usr/bin/env bash
# Writes the one index.json for every archive in <dir>, and beside it `trust`:
# the rule each system's app is built with, a line each.
#
#   index.sh <dir>
#
# An app takes only the very archive it was built with. The Mac's is one app for
# two archs, so its rule names both archives.
set -euo pipefail
here=$(cd "$(dirname "$0")" && pwd)
cd "$1"
version=$("$here/version.sh")
sum() { if command -v sha256sum >/dev/null; then sha256sum "$1"; else shasum -a 256 "$1"; fi | cut -d' ' -f1; }

targets='{}' mac=
: > trust
for file in Dray-Browser-"$version"-*; do
  [ -f "$file" ] || { echo "no archive of $version in $1" >&2; exit 1; }
  target=${file#"Dray-Browser-$version-"} target=${target%%.*}
  sha=$(sum "$file")
  targets=$(jq -c --arg target "$target" --arg url "$file" --arg sha "$sha" --argjson size "$(wc -c < "$file")" \
    '.[$target] = {url: $url, size: $size, sha256: $sha}' <<< "$targets")
  case "$target" in
    macos-*) mac=${mac:+$mac,}$sha ;;
    *) echo "$target sha256:$sha" >> trust ;;
  esac
done
[ -z "$mac" ] || echo "macos sha256:$mac" >> trust
# The client writes Chromium's three numbers and its own apart in an index.
jq -n --arg version "${version%.*}-${version##*.}" --argjson targets "$targets" \
  '{schema: 1, artifact: "browser-engine", release: {version: $version, targets: $targets}}' > index.json
cat index.json trust

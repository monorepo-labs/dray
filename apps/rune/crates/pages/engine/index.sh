#!/usr/bin/env bash
# Writes the one index.json for every archive in <dir>, and beside it `trust`:
# the rule each system's app is built with, a line each.
#
#   index.sh <dir>
#
# Mac archives are trusted by who signed them. The rest are signed by nobody, so
# an app takes only the very archive it was built with.
set -euo pipefail
here=$(cd "$(dirname "$0")" && pwd)
cd "$1"
version=$("$here/version.sh")
# The team the engine's own check names, so the two can't differ.
team=$(sed -n 's/^+const DEVELOPER_ID_REQUIREMENT.*subject\.OU\] = \\"\([A-Z0-9]*\)\\"";$/\1/p' "$here/engine.patch")
[ -n "$team" ] || { echo "no team in engine.patch" >&2; exit 1; }
sum() { if command -v sha256sum >/dev/null; then sha256sum "$1"; else shasum -a 256 "$1"; fi | cut -d' ' -f1; }

targets='{}'
: > trust
for file in Dray-Browser-"$version"-*; do
  [ -f "$file" ] || { echo "no archive of $version in $1" >&2; exit 1; }
  target=${file#"Dray-Browser-$version-"} target=${target%%.*}
  sha=$(sum "$file")
  targets=$(jq -c --arg target "$target" --arg url "$file" --arg sha "$sha" --argjson size "$(wc -c < "$file")" \
    '.[$target] = {url: $url, size: $size, sha256: $sha}' <<< "$targets")
  case "$target" in macos-*) rule=publisher:$team ;; *) rule=sha256:$sha ;; esac
  echo "$target $rule" >> trust
done
# The client writes Chromium's three numbers and its own apart in an index.
jq -n --arg version "${version%.*}-${version##*.}" --argjson targets "$targets" \
  '{schema: 1, artifact: "browser-engine", release: {version: $version, targets: $targets}}' > index.json
cat index.json trust

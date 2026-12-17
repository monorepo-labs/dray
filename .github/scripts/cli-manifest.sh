#!/usr/bin/env bash
# Moves the CLI's channel manifests on the `updates` branch to a `cli-v*`
# release, which GitHub Pages then serves beside the app's stable.json and
# beta.json. What every update check reads for the newest CLI: the app's
# server rows, `dray-serve`'s own auto-update, the phone apps and both
# installers. GitHub's releases API allows 60 unauthenticated reads an hour
# per address, and servers behind one address ran it dry.
#
#   cli-manifest.sh <tag> <updates dir>
#
# Each file is `{"version": "0.27.0", "tag": "cli-v0.27.0"}`. A stable release
# writes both, a beta only cli-beta.json, so beta is a superset. Only ever
# forward, by node-semver with prerelease rules, as release.yml's `promote`:
# a stable hotfix cut while a beta is open must not move beta back. Needs
# `jq` and `semver` (npm) on PATH.
set -euo pipefail

TAG=$1
DIR=$2
NEW=${TAG#cli-v}
[ "$NEW" != "$TAG" ] || { echo "not a cli-v tag: $TAG" >&2; exit 1; }
semver "$NEW" >/dev/null || { echo "not a version: $NEW" >&2; exit 1; }

promote() {
  f="$DIR/$1"
  cur="$(jq -r '.version // empty' "$f" 2>/dev/null || true)"
  if [ -n "$cur" ] && semver -p -r ">$NEW" "$cur" >/dev/null; then
    echo "keeping $1 at $cur — $NEW is older"
  else
    jq -n --arg v "$NEW" --arg tag "$TAG" '{version: $v, tag: $tag}' > "$f"
    echo "$1: $NEW"
  fi
}

promote cli-beta.json
case $NEW in
  *-*) ;;
  *) promote cli-stable.json ;;
esac
# Pages would otherwise run these through Jekyll.
touch "$DIR/.nojekyll"

#!/usr/bin/env bash
# Holds a CLI release until an app that speaks its protocol is out, so the app's
# tag and the CLI's can be pushed together.
#
# The order matters one way only: a CLI behind the app is cured by `dray
# update`, which agents run themselves; an app behind the CLI needs a human.
# Only the CLI's newer commands ask for a newer app, as each request carries the
# oldest version that can answer it.
#
# The app is the Rune one. Until it is on Stable, every CLI waits for the one on
# Beta alone: Stable's is the Tauri app, and waiting for that would hold the CLI
# and `dray-serve`. From then on a stable CLI waits for the app on Stable, where
# rune-stable.yml puts it.
#
#   cli-publish-gate.sh <cli-tag>
#     Polls until the app its channel's feed offers speaks the tag's protocol or a
#     newer one. GATE_TIMEOUT (default 7200s) caps it; 0 checks once. Wants the
#     tags fetched.
set -euo pipefail

proto_file=crates/dray-proto/src/lib.rs
repo=${GITHUB_REPOSITORY:-monorepo-labs/dray}
feeds=${GATE_FEEDS:-https://monorepo-labs.github.io/dray}

die() { echo "::error::$*" >&2; exit 1; }
protocol_at() {
  git show "$1:$proto_file" 2>/dev/null | sed -n 's/^pub const PROTOCOL_VERSION: u32 = \([0-9]*\);$/\1/p'
}
speaks() { [ "$(protocol_at "$1" || true)" -ge "$2" ] 2>/dev/null; }

offers() { curl -fsS --retry 3 "$feeds/$1.json" | jq -r '.version // empty'; }
# beta.json stays at 1.0.0-beta.4, and is Beta only until that one is out.
on_beta() { offers rune-beta 2>/dev/null || offers beta; }

# One look. Prints "done <why>", "wait <why>" or "fail <why>".
check() {
  local want=$1 version tag coming run status conclusion id out
  if [ "$channel" = beta ]; then version=$(on_beta) || version=
  else version=$(offers stable) || version=; fi
  [ -n "$version" ] || { echo "wait $channel's feed could not be read"; return; }
  git fetch -q origin 'refs/tags/rune-v*:refs/tags/rune-v*' 2>/dev/null || true

  # The Tauri app's tags are plain `v*`, and Beta offered it before this one.
  for tag in "rune-v$version" "v$version"; do
    if speaks "$tag" "$want"; then echo "done $tag is on $channel"; return; fi
  done

  coming=
  while IFS= read -r tag; do
    if speaks "$tag" "$want"; then coming=$tag; break; fi
  done < <(git tag --list 'rune-v*' --sort=-creatordate)
  [ -n "$coming" ] || { echo "wait $channel offers $version, and no rune-v* tag speaks protocol $want yet"; return; }

  # The runs read answers the latest attempt, so a re-run release counts.
  run=$(gh api "repos/$repo/actions/workflows/release-rune.yml/runs?event=push&branch=$coming&per_page=1" \
    --jq '.workflow_runs[0] // empty | [.status, .conclusion // "-", .id] | @tsv') || run=
  IFS=$'\t' read -r status conclusion id <<< "$run"
  # A run also ends red over a spare Mac GitHub never had, with the app out.
  # `publish` says whether it is, and Beta may offer it a minute later.
  out=true
  if [ "$status" = completed ] && [ "$conclusion" != success ]; then
    out=$(gh api "repos/$repo/actions/runs/$id/jobs?per_page=100" \
      --jq 'any(.jobs[]; .name == "publish" and .conclusion == "success")') || out=true
  fi
  if [ "$out" = false ]; then
    echo "fail $coming's Release Rune run ended $conclusion"
  else
    echo "wait $coming is not on $channel yet, its run is ${status:-not started}"
  fi
}

[ $# -eq 1 ] || { echo "usage: $0 <cli-tag>" >&2; exit 2; }
want=$(protocol_at "$1" || true)
[ -n "$want" ] || die "no PROTOCOL_VERSION in $proto_file at $1"

channel=beta
if [[ "$1" != *-*-* ]]; then
  stable=$(offers stable) || stable=
  [ -n "$stable" ] || die "stable.json could not be read"
  # The Tauri app ends below 0.53.0.
  [ "$(printf '%s\n' "$stable" 0.53.0 | sort -V | head -1)" != 0.53.0 ] || channel=stable
fi

cap=${GATE_TIMEOUT:-7200} every=${GATE_EVERY:-30}
deadline=$((SECONDS + cap))
while :; do
  state=$(check "$want")
  case $state in
    done*) echo "${state#done }, and answers protocol $want"; exit ;;
    fail*) die "${state#fail }. Re-run this job once that is fixed." ;;
  esac
  echo "${state#wait } ($((SECONDS))s)"
  [ "$SECONDS" -lt "$deadline" ] || die "Waited ${cap}s for an app that speaks protocol $want to be on $channel; last seen: ${state#wait }. Re-run this job once it is."
  sleep "$every"
done

#!/usr/bin/env bash
# What release-rune.yml works out about a release.
#
#   rune-release.sh newer <version> [<feeds>]
#     Fails unless every reader on Beta would take <version>: no lower than
#     either channel's, read from the folder <feeds> or from where the apps read
#     them.
#   rune-release.sh feed <version> <dir> <url-base> <out.json>
#     Writes a feed for the files under <dir>, URLs under <url-base>, once
#     each one's signature is found to be ours, over that file, for <version>.
#     On a tag, every system's must be there.
#   rune-release.sh offer <feed.json> <feeds>
#     Puts that feed on Beta in the folder <feeds>: rune-beta.json, which the app
#     reads from 1.0.0-beta.4 on. beta.json is for whoever runs an older one or
#     the Tauri app. They take nothing numbered below 1.0.0-beta.N, so it stays
#     at the last of those, which takes them on from there.
#   rune-release.sh engine <trust> <url>
#     The browser's engine under <url> as one line of JSON, for rune-compile.yml.
#
# And where the files it signs come from, for which it wants GH_TOKEN:
#
#   rune-release.sh built <sha>
#     What build-rune.yml made of <sha>, as {"<artifact>": {id, digest}}, once a
#     build still going is done. Prints nothing where there is none to take, and
#     the release then compiles. What it signs goes by this, so it takes a run
#     started by a push of <sha> to one of $branches in this repository, and no
#     other: not a pull request's, a fork's, another branch's or one by hand.
#   rune-release.sh take <artifact> <dir>
#     Unpacks one into <dir> if it has the sum in $MADE, which is what `built`
#     said. With $MADE empty, one this very run made.
#   rune-release.sh whole mac|linux|windows…
#     Fails unless this run made every file of these. One is left only once its
#     checks have passed, so this is a build's own verdict. One older than the
#     run's `index` is the last try's, made for the engine it had.
#   rune-release.sh unclaimed <work>…
#     Those no Mac of this run has claimed or done yet, as JSON (rune-mac-claim).
#     All of them where GitHub won't say.
#   rune-release.sh wait-mac
#     Waits for `app-mac`, which a Mac leaves once it has passed every check.
set -euo pipefail
here=$(cd "$(dirname "$0")" && pwd)
conf=$here/../../apps/rune/packaging/bundle/tauri.conf.json
# build-rune.yml's own: `main`, and one for a second version of the same commit
# (apps/rune/packaging/README.md).
branches='["main", "rune-0.53.0"]'
actions=repos/${GITHUB_REPOSITORY:-}/actions

# What a build leaves of each system.
parts='{"mac": ["compiled-mac-arm64", "compiled-mac-x64"], "linux": ["packed-linux-x64", "packed-linux-arm64"], "windows": ["packed-windows"]}'

# A run's artifacts by name. Run again, it has two of one, and the last counts:
# by time, as GitHub's ids don't rise with it and its download action goes by them.
artifacts() { # <run>
  local all
  for try in 1 2 3 4 5; do
    # Without a list it is no answer, whatever its status was.
    all=$(gh api "$actions/runs/$1/artifacts?per_page=100") &&
      [ "$(jq -r '.artifacts | type' <<< "$all" 2>/dev/null)" = array ] && break
    [ "$try" -lt 5 ] || return 1
    sleep $((try * 3))
  done
  jq -c '
    [.artifacts[] | select(.expired | not)] | group_by(.name)
    | map(max_by(.created_at) | {key: .name, value: {id, digest, created_at}}) | from_entries' <<< "$all"
}

# A version as the app sorts it (`place` in releases.rs).
place() { sed -E 's/^1\.0\.0-beta\./0.53.0-0.beta./' <<< "$1"; }

# What a feed offers, from the folder <feeds> or from where the apps read it.
# Nothing where there is no such feed.
offered() { # <channel> <feeds>
  local said
  if [ -n "$2" ]; then
    [ ! -e "$2/$1.json" ] || jq -er .version "$2/$1.json"
    return
  fi
  said=$(curl -sS --retry 3 -w '\n%{http_code}' "${FEEDS_URL:-https://monorepo-labs.github.io/dray}/$1.json")
  case "${said##*$'\n'}" in
    200) jq -er .version <<< "${said%$'\n'*}" ;;
    404) ;;
    *) echo "cannot tell what $1.json offers: ${said##*$'\n'}" >&2; return 1 ;;
  esac
}

case "${1:-}" in
  newer)
    version=$2 feeds=${3:-}
    for channel in stable beta rune-beta; do
      out=$(offered "$channel" "$feeds")
      if [ -z "$out" ]; then
        # 1.0.0-beta.4 brings it, and the way there for whoever is on an older one.
        [ "$channel" = rune-beta ] || { echo "no $channel.json" >&2; exit 1; }
        [ "${GITHUB_REF_TYPE:-}" != tag ] || [[ "$version" == 1.0.0-beta.* ]] ||
          { echo "1.0.0-beta.4 goes out before $version" >&2; exit 1; }
        continue
      fi
      # Prints the range's match, and nothing for none. `-p` as betas are asked too.
      [ -n "$(npx --yes semver@7.7.3 -p -r ">=$(place "$out")" "$(place "$version")")" ] ||
        { echo "$version is older than $channel's $out: raise apps/rune/VERSION" >&2; exit 1; }
      echo "$version is no older than $channel's $out"
    done
    ;;

  feed)
    version=$2 dir=$3 base=${4%/} out=$5
    key=$(jq -r .plugins.updater.pubkey "$conf" | base64 -d | tail -1)
    while IFS= read -r sig; do
      base64 -d "$sig" > "$sig.plain"
      # The trusted comment is signed too, and names the version.
      said=$(minisign -V -Q -P "$key" -x "$sig.plain" -m "${sig%.sig}")
      rm "$sig.plain"
      [[ $'\t'"$said"$'\t' == *$'\t'"version:$version"$'\t'* ]] ||
        { echo "$(basename "$sig") is not signed as $version: $said" >&2; exit 1; }
      echo "ok: $(basename "${sig%.sig}")"
    done < <(find "$dir" -name '*.sig' | sort)

    jq -n --arg v "$version" --arg at "$(date -u +%Y-%m-%dT%H:%M:%SZ)" \
      '{version: $v, notes: "", pub_date: $at, platforms: {}}' > "$out"
    mac=$(find "$dir" -name 'Dray_universal.app.tar.gz')
    if [ -n "$mac" ]; then
      jq --arg url "$base/$(basename "$mac")" --arg sig "$(cat "$mac.sig")" \
        '.platforms += (["darwin-aarch64", "darwin-x86_64", "darwin-aarch64-app", "darwin-x86_64-app"]
          | map({key: ., value: {signature: $sig, url: $url}}) | from_entries)' "$out" > "$out.tmp"
      mv "$out.tmp" "$out"
    fi
    [ -z "$("$here/linux-release.sh" files "$dir")" ] || "$here/linux-release.sh" entries "$out" "$dir" "$base"
    [ -z "$("$here/windows-release.sh" files "$dir")" ] || "$here/windows-release.sh" entries "$out" "$dir" "$base"
    # Four for the Mac, three an arch for Linux, two for Windows: no MSI on a beta,
    # but for the ones all of Beta goes by (build.sh).
    [[ "$version" == *-* && "$version" != 1.0.0-beta.* ]] && every=11 || every=12
    if [ "${GITHUB_REF_TYPE:-}" = tag ] && [ "$(jq '.platforms | length' "$out")" != "$every" ]; then
      echo "a release wants every system, and has $(jq -c '.platforms | keys' "$out")" >&2
      exit 1
    fi
    ;;

  offer)
    cp "$2" "$3/rune-beta.json"
    [[ "$(jq -er .version "$2")" != 1.0.0-beta.* ]] || cp "$2" "$3/beta.json"
    ;;

  engine)
    jq -Rnc --arg source "${3%/}/index.json" \
      '[inputs | capture("^(?<key>[^ ]+) (?<value>.+)$")] | from_entries + {source: $source}' "$2"
    ;;

  built)
    sha=$2 none=0 failed=0 id=
    # Up to three hours, as long as a compile may take.
    for _ in $(seq 1 720); do
      unsure=
      # GitHub answering nothing for minutes is no build, never one to trust.
      if runs=$(gh api "$actions/workflows/build-rune.yml/runs?event=push&head_sha=$sha&per_page=100" |
        jq -c --arg sha "$sha" --arg repo "$GITHUB_REPOSITORY" --argjson branches "$branches" '
          [.workflow_runs[] | select(
            .event == "push" and .head_sha == $sha and .path == ".github/workflows/build-rune.yml"
            and (.head_branch as $on | $branches | index([$on]) != null)
            and .repository.full_name == $repo and .head_repository.full_name == $repo)
          | {id, status, conclusion, head_branch, html_url}]'); then
        # By its own verdict, as a Mac that never came fails the run and nothing
        # else. One that was stopped is never taken.
        for one in $(jq -r '.[] | select(.status == "completed" and .conclusion != "cancelled") | .id' <<< "$runs"); do
          whole=$(gh api "$actions/runs/$one/jobs?per_page=100" --jq 'any(.jobs[]; .name == "whole" and .conclusion == "success")') || unsure=yes
          [ "$whole" != true ] || { id=$one; break 2; }
        done
      else
        runs="" unsure=yes
      fi
      if [ -n "$unsure" ]; then
        failed=$((failed + 1))
        [ "$failed" -lt 10 ] || { echo "cannot tell whether $sha has a build" >&2; exit 0; }
      elif [ "$runs" = "[]" ]; then
        # One pushed along with its tag shows up a moment later.
        none=$((none + 1))
        [ "$none" -lt 3 ] || { echo "no build of $sha" >&2; exit 0; }
      elif jq -e 'all(.status == "completed")' <<< "$runs" >/dev/null; then
        echo "nothing to take from $runs" >&2
        exit 0
      else
        none=0 failed=0
      fi
      echo "waiting: ${runs:-no answer yet}" >&2
      sleep 15
    done
    [ -n "$id" ] || { echo "no build of $sha in three hours" >&2; exit 0; }
    echo "build: https://github.com/$GITHUB_REPOSITORY/actions/runs/$id" >&2
    made=$(artifacts "$id" | jq -c --argjson parts "$parts" '
      . as $all | ["index"] + ([$parts[]] | add)
      | map({key: ., value: $all[.]}) | from_entries
      | select(all(.[]; . != null and (.digest // "" | test("^sha256:[0-9a-f]{64}$"))))') || made=
    [ -n "$made" ] || { echo "some of what it made is missing or gone" >&2; exit 0; }
    jq . <<< "$made" >&2
    echo "$made"
    ;;

  take)
    name=$2 dir=$3
    made=${MADE:-}
    [ -n "$made" ] || made=$(artifacts "$GITHUB_RUN_ID")
    read -r id digest < <(jq -r --arg name "$name" '.[$name] | "\(.id) \(.digest)"' <<< "$made")
    [[ "$id $digest" =~ ^[0-9]+\ sha256:[0-9a-f]{64}$ ]] || { echo "no $name to take" >&2; exit 1; }
    zip=$(mktemp -d)/$name.zip
    curl -fsSL --retry 3 -K - -o "$zip" "https://api.github.com/$actions/artifacts/$id/zip" \
      <<< "header = \"Authorization: Bearer $GH_TOKEN\""
    if command -v sha256sum >/dev/null; then sum=$(sha256sum "$zip"); else sum=$(shasum -a 256 "$zip"); fi
    [ "sha256:${sum%% *}" = "$digest" ] || { echo "$name is ${sum%% *}, and was made as $digest" >&2; exit 1; }
    mkdir -p "$dir"
    unzip -q "$zip" -d "$dir"
    rm "$zip"
    echo "took $name, $digest"
    ;;

  whole)
    artifacts "$GITHUB_RUN_ID" | jq -e --argjson parts "$parts" '
      . as $all | [$ARGS.positional[] | $parts[.][]
        | select($all[.] == null or $all.index == null or $all[.].created_at < $all.index.created_at)]
      | if . == [] then "whole" else "missing: \(join(", "))" | halt_error(1) end' --args "${@:2}"
    ;;

  unclaimed)
    # A Mac too many ends at its claim, which only one can make. One too few is
    # a run without its Mac app.
    made=$(artifacts "$GITHUB_RUN_ID") || { echo "cannot tell what is claimed: taking it that nothing is" >&2; made='{}'; }
    jq -c --arg try "$GITHUB_RUN_ATTEMPT" '
      . as $all | {sign: "app-mac", arm64: "compiled-mac-arm64", x64: "compiled-mac-x64"} as $makes
      | [$ARGS.positional[] | select($all["claim-\(.)-\($try)"] == null)
        | select($all[$makes[.]] == null or $all.index == null or $all[$makes[.]].created_at < $all.index.created_at)]' --args "${@:2}" <<< "$made"
    ;;

  wait-mac)
    # Three hours: as long as a Mac may be waited for, and then its whole job.
    for _ in $(seq 1 720); do
      # The app must be no older than `index`, as `whole` asks.
      if left=$(artifacts "$GITHUB_RUN_ID") &&
        jobs=$(gh api "$actions/runs/$GITHUB_RUN_ID/jobs?per_page=100"); then
        said=$(jq -rn --argjson left "$left" --argjson jobs "$jobs" --arg claim "claim-sign-$GITHUB_RUN_ATTEMPT" '
          [$jobs.jobs[] | select(.name | test("^mac(-[2-5])?$"))] as $macs
          | if $left["app-mac"] != null and $left.index != null and $left["app-mac"].created_at >= $left.index.created_at then "made"
            elif ($macs | length == 5 and all(.status == "completed")) then "none"
            elif $left[$claim] != null and ($macs | all(.status != "in_progress")
              and any(.conclusion | IN("failure", "cancelled", "timed_out"))) then "none"
            else "wait" end')
        [ "$said" != made ] || exit 0
        # Looked at before the jobs, so what the last one left may be missed.
        [ "$said" != none ] || [ "${last:-}" != none ] || { echo "no Mac made the app" >&2; exit 1; }
        last=$said
      fi
      sleep 15
    done
    echo "no Mac app in three hours" >&2
    exit 1
    ;;

  *) echo "usage: rune-release.sh newer|feed|offer|engine|built|take|whole|unclaimed|wait-mac …" >&2; exit 1 ;;
esac

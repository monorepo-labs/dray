#!/usr/bin/env bash
# What release-rune.yml and rune-stable.yml work out about a release.
#
#   rune-release.sh newer <version> [<feeds>]
#     Fails unless every reader on Beta would take <version>: no lower than
#     either channel's, read from the folder <feeds> or from where the apps read
#     them.
#   rune-release.sh feed <version> <dir> <url-base> <out.json>
#     Writes beta.json for the files under <dir>, URLs under <url-base>, once
#     each one's signature is found to be ours, over that file, for <version>.
#     On a tag, every system's must be there.
#   rune-release.sh engine <trust> <url>
#     The browser's engine under <url> as one line of JSON, for rune-compile.yml.
#
# For the release that goes to Stable:
#
#   rune-release.sh stable <version> <feeds> [<out.json>]
#     Prints its tag and leaves its feed in <out.json>, if it may go there: the
#     folder <feeds> has it on Beta, or on Stable by now, and nothing newer on
#     Stable.
#   rune-release.sh same <feed.json>
#     Fetches every file the feed offers, and the .dmg, as a reader would, and
#     fails unless each has the sum GitHub took of it on its release and the
#     feed's own signature. Wants GH_TOKEN.
#   rune-release.sh notes <version> <changelog>
#     What CHANGELOG.md says of <version>. Fails where it says nothing.
#   rune-release.sh links <feed.json>
#     Points the files the site links to, which have no version in their names,
#     at that feed's.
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
#   rune-release.sh wait-mac
#     Waits for `app-mac`, which a Mac leaves once it has passed every check.
set -euo pipefail
here=$(cd "$(dirname "$0")" && pwd)
conf=$here/../../apps/rune/packaging/bundle/tauri.conf.json
# Where the app is until `main` has it, and `main`.
branches='["main", "worktree-ivory-topaz-lagoon"]'
actions=repos/${GITHUB_REPOSITORY:-}/actions

# What a build leaves of each system.
parts='{"mac": ["compiled-mac-arm64", "compiled-mac-x64"], "linux": ["packed-linux-x64", "packed-linux-arm64"], "windows": ["packed-windows"]}'

# A run's artifacts by name. Run again, it has two of one, and the last counts:
# by time, as GitHub's ids don't rise with it and its download action goes by them.
artifacts() { # <run>
  local all
  for try in 1 2 3 4 5; do
    all=$(gh api "$actions/runs/$1/artifacts?per_page=100") && break
    [ "$try" -lt 5 ] || return 1
    sleep $((try * 3))
  done
  jq -c '
    [.artifacts[] | select(.expired | not)] | group_by(.name)
    | map(max_by(.created_at) | {key: .name, value: {id, digest, created_at}}) | from_entries' <<< "$all"
}

# As the updaters compare, betas too: `sort -V` puts 1.0.0-beta.2 above 1.0.0.
# It prints what is in the range, and nothing for none.
no_older() { # <version> <than>
  [ -n "$(npx --yes semver@7.7.3 -p -r ">=$2" "$1")" ]
}

# The one release a feed's files are from.
release_of() { # <feed.json>
  local tag
  tag=$(jq -r '.platforms[].url | split("/")[-2]' "$1" | sort -u)
  [[ "$tag" =~ ^(rune-)?v[0-9]+\.[0-9]+\.[0-9]+$ ]] || { echo "not one stable release: $tag" >&2; return 1; }
  echo "$tag"
}

case "${1:-}" in
  newer)
    version=$2 feeds=${3:-}
    for channel in stable beta; do
      if [ -n "$feeds" ]; then
        out=$(jq -r .version "$feeds/$channel.json")
      else
        out=$(curl -fsS "https://monorepo-labs.github.io/dray/$channel.json" | jq -r .version)
      fi
      no_older "$version" "$out" ||
        { echo "$version is older than $channel's $out: raise apps/rune/VERSION" >&2; exit 1; }
      echo "$version is no older than $channel's $out"
    done
    ;;

  notes)
    version=$2
    # A heading has a date and a mark after its version, and a picture's path is
    # the site's.
    body=$(awk -v want="## $version" '
      $0 == want || index($0, want " ·") == 1 { found = 1; next }
      found && /^## / { exit }
      found { print }' "$3" | sed 's#](changelog/#](https://www.drayhq.com/changelog/#g')
    body=${body#"${body%%[![:space:]]*}"}
    [ -n "$body" ] || { echo "CHANGELOG.md has no section for $version" >&2; exit 1; }
    printf '%s\n' "$body"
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
    # Four for the Mac, three an arch for Linux, two for Windows: no MSI on a beta.
    [[ "$version" == *-* ]] && every=11 || every=12
    if [ "${GITHUB_REF_TYPE:-}" = tag ] && [ "$(jq '.platforms | length' "$out")" != "$every" ]; then
      echo "a release wants every system, and has $(jq -c '.platforms | keys' "$out")" >&2
      exit 1
    fi
    ;;

  stable)
    version=$2 feeds=$3
    [[ "$version" =~ ^[0-9]+\.[0-9]+\.[0-9]+$ ]] || { echo "$version is no stable version" >&2; exit 1; }
    out=$(jq -r .version "$feeds/stable.json") beta=$(jq -r .version "$feeds/beta.json")
    no_older "$version" "$out" || { echo "$version is older than Stable's $out" >&2; exit 1; }
    # What is on Stable by now may be put there again, whatever Beta has since.
    from=stable
    if [ "$version" != "$out" ]; then
      from=beta
      [ "$version" = "$beta" ] || { echo "Beta offers $beta, and only what Beta has goes to Stable" >&2; exit 1; }
    fi
    tag=$(release_of "$feeds/$from.json")
    [ "${tag##*v}" = "$version" ] || { echo "$from.json offers $version from $tag" >&2; exit 1; }
    [ "$(jq '.platforms | length' "$feeds/$from.json")" = 12 ] ||
      { echo "$tag has not every system's file: $(jq -c '.platforms | keys' "$feeds/$from.json")" >&2; exit 1; }
    [ -z "${4:-}" ] || cp "$feeds/$from.json" "$4"
    echo "$tag"
    ;;

  same)
    feed=$2 dir=$(mktemp -d)
    tag=$(release_of "$feed")
    key=$(jq -r .plugins.updater.pubkey "$conf" | base64 -d | tail -1)
    sums=$(gh api "repos/$GITHUB_REPOSITORY/releases/tags/$tag" --jq '.assets | map({key: .name, value: .digest}) | from_entries')
    base=$(jq -r '.platforms["darwin-aarch64"].url' "$feed")
    { jq -r '.platforms[] | "\(.url) \(.signature)"' "$feed" | sort -u
      # The one file the feed does not name, so GitHub's sum is all there is.
      echo "$(dirname "$base")/Dray_${tag##*v}_universal.dmg"
    } | while read -r url sig; do
      name=$(basename "$url")
      want=$(jq -r --arg n "$name" '.[$n] // empty' <<< "$sums")
      [[ "$want" =~ ^sha256:[0-9a-f]{64}$ ]] || { echo "GitHub's $tag has no sum of $name" >&2; exit 1; }
      curl -fsS --retry 3 -o "$dir/$name" "$url"
      sum=$(sha256sum < "$dir/$name")
      [ "sha256:${sum%% *}" = "$want" ] || { echo "$url is ${sum%% *}, and was released as $want" >&2; exit 1; }
      said=
      if [ -n "$sig" ]; then
        base64 -d <<< "$sig" > "$dir/sig"
        said=$(minisign -V -Q -P "$key" -x "$dir/sig" -m "$dir/$name")
        # The Tauri app's name no version, and this one would refuse such.
        [[ "$tag" != rune-* || $'\t'"$said"$'\t' == *$'\t'"version:${tag##*v}"$'\t'* ]] ||
          { echo "$name is not signed as ${tag##*v}: $said" >&2; exit 1; }
      fi
      rm "$dir/$name"
      echo "ok: $name, $want${sig:+, signed}"
    done
    ;;

  links)
    : "${R2_BUCKET:?}" "${R2_ACCOUNT_ID:?}"
    tag=$(release_of "$2")
    # The two scripts go by names, so files of those names will do.
    names=$(mktemp -d)
    jq -r '.platforms[].url' "$2" | sort -u | while IFS= read -r url; do touch "$names/$(basename "$url")"; done
    [ "$("$here/linux-release.sh" files "$names" | wc -l)" -eq 4 ] && [ "$("$here/windows-release.sh" files "$names" | wc -l)" -eq 2 ] ||
      { echo "$tag lacks a file the site links to" >&2; exit 1; }
    aws s3 cp "s3://${R2_BUCKET}/$tag/Dray_${tag##*v}_universal.dmg" "s3://${R2_BUCKET}/Dray_universal.dmg" \
      --endpoint-url "https://${R2_ACCOUNT_ID}.r2.cloudflarestorage.com" --metadata-directive REPLACE \
      --content-type application/x-apple-diskimage --cache-control "public, max-age=300"
    "$here/linux-release.sh" latest "$names" "$tag"
    "$here/windows-release.sh" latest "$names" "$tag"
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
    artifacts "$GITHUB_RUN_ID" | jq -c --arg try "$GITHUB_RUN_ATTEMPT" '
      . as $all | {sign: "app-mac", arm64: "compiled-mac-arm64", x64: "compiled-mac-x64"} as $makes
      | [$ARGS.positional[] | select($all["claim-\(.)-\($try)"] == null)
        | select($all[$makes[.]] == null or $all.index == null or $all[$makes[.]].created_at < $all.index.created_at)]' --args "${@:2}"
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

  *) echo "usage: rune-release.sh newer|feed|engine|stable|same|notes|links|built|take|whole|unclaimed|wait-mac …" >&2; exit 1 ;;
esac

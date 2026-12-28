#!/usr/bin/env bash
# What rune-stable.yml asks and does to put a release that is on Beta on Stable.
#
#   rune-stable.sh may <version> <feeds> [<out.json>]
#     Prints its tag and leaves its feed in <out.json>, if it may go there: the
#     folder <feeds> has it on Beta, or on Stable by now, and nothing newer on
#     Stable.
#   rune-stable.sh same <feed.json>
#     Fetches every file the feed offers, and the .dmg, as a reader would, and
#     fails unless each has the sum GitHub took of it on its release and the
#     feed's own signature. Wants GH_TOKEN.
#   rune-stable.sh notes <version> <changelog>
#     What CHANGELOG.md says of <version>. Fails where it says nothing.
#   rune-stable.sh links <feed.json>
#     Points the files the site links to, which have no version in their names,
#     at that feed's. Fails, once done, where it lacks one.
#   rune-stable.sh alone
#     Fails while a `v*` tag's release runs: its gate may have passed before this
#     one is on Stable. Wants GH_TOKEN.
set -euo pipefail
here=$(cd "$(dirname "$0")" && pwd)
# The key every installed Dray trusts, whichever app it is.
conf=$here/../../apps/desktop/src-tauri/tauri.conf.json

# As the updaters compare: `sort -V` puts 1.0.0-beta.2 above 1.0.0. It prints
# what is in the range, and nothing for none.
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
  may)
    version=$2 feeds=$3
    [[ "$version" =~ ^[0-9]+\.[0-9]+\.[0-9]+$ ]] || { echo "$version is no stable version" >&2; exit 1; }
    out=$(jq -r .version "$feeds/stable.json")
    no_older "$version" "$out" || { echo "$version is older than Stable's $out" >&2; exit 1; }
    # What is on Stable by now may be put there again, whatever Beta has since. The
    # Tauri app's may lack a system, where its build was off or failed.
    from=stable
    if [ "$version" != "$out" ]; then
      from=rune-beta
      beta=$(jq -r .version "$feeds/$from.json")
      [ "$version" = "$beta" ] || { echo "Beta offers $beta, and only what Beta has goes to Stable" >&2; exit 1; }
    fi
    tag=$(release_of "$feeds/$from.json")
    [ "${tag##*v}" = "$version" ] || { echo "$from.json offers $version from $tag" >&2; exit 1; }
    [ "$from" = stable ] || [ "$(jq '.platforms | length' "$feeds/$from.json")" = 12 ] ||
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

  links)
    : "${R2_BUCKET:?}" "${R2_ACCOUNT_ID:?}"
    tag=$(release_of "$2")
    # The two scripts go by names, so files of those names will do.
    names=$(mktemp -d)
    jq -r '.platforms[].url' "$2" | sort -u | while IFS= read -r url; do touch "$names/$(basename "$url")"; done
    aws s3 cp "s3://${R2_BUCKET}/$tag/Dray_${tag##*v}_universal.dmg" "s3://${R2_BUCKET}/Dray_universal.dmg" \
      --endpoint-url "https://${R2_ACCOUNT_ID}.r2.cloudflarestorage.com" --metadata-directive REPLACE \
      --content-type application/x-apple-diskimage --cache-control "public, max-age=300"
    "$here/linux-release.sh" latest "$names" "$tag"
    "$here/windows-release.sh" latest "$names" "$tag"
    # What the site has for a system this one lacks is the release taken back.
    left=()
    [ "$("$here/linux-release.sh" files "$names" | wc -l)" -eq 4 ] || left+=(Linux)
    [ "$("$here/windows-release.sh" files "$names" | wc -l)" -eq 2 ] || left+=(Windows)
    [ "${#left[@]}" -eq 0 ] ||
      { echo "::error::$tag has not every file for ${left[*]}: the site still hands out another release's there. Copy an older one over it by hand." >&2; exit 1; }
    ;;

  alone)
    for status in queued pending waiting in_progress; do
      left=$(gh api "repos/$GITHUB_REPOSITORY/actions/workflows/release.yml/runs?event=push&status=$status&per_page=1" --jq '.workflow_runs[0].html_url // empty')
      [ -z "$left" ] || { echo "the Tauri app is being released: $left. Run this again once it is out" >&2; exit 1; }
    done
    ;;

  *) echo "usage: rune-stable.sh may|same|notes|links|alone …" >&2; exit 1 ;;
esac

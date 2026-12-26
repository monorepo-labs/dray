#!/usr/bin/env bash
# What release-rune.yml works out about a release.
#
#   rune-release.sh newer <version> [<feeds>]
#     Fails unless <version> is a beta that every reader on Beta would take:
#     no lower than either channel's, read from the folder <feeds> or from
#     where the apps read them.
#   rune-release.sh feed <version> <dir> <url-base> <out.json>
#     Writes beta.json for the files under <dir>, URLs under <url-base>, once
#     each one's signature is found to be ours, over that file, for <version>.
#     On a tag, every system's must be there.
set -euo pipefail
here=$(cd "$(dirname "$0")" && pwd)
conf=$here/../../apps/rune/packaging/bundle/tauri.conf.json

case "${1:-}" in
  newer)
    version=$2 feeds=${3:-}
    [[ "$version" == *-* ]] || { echo "$version is no beta, and this app is only for Beta" >&2; exit 1; }
    for channel in stable beta; do
      if [ -n "$feeds" ]; then
        out=$(jq -r .version "$feeds/$channel.json")
      else
        out=$(curl -fsS "https://monorepo-labs.github.io/dray/$channel.json" | jq -r .version)
      fi
      # Prints the range's match, and nothing for none. `-p` as both are betas.
      [ -n "$(npx --yes semver@7.7.3 -p -r ">=$out" "$version")" ] ||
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
    # Four for the Mac, three an arch for Linux, one for Windows: no MSI on a beta.
    if [ "${GITHUB_REF_TYPE:-}" = tag ] && [ "$(jq '.platforms | length' "$out")" != 11 ]; then
      echo "a release wants every system, and has $(jq -c '.platforms | keys' "$out")" >&2
      exit 1
    fi
    ;;

  *) echo "usage: rune-release.sh newer|feed …" >&2; exit 1 ;;
esac

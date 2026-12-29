#!/usr/bin/env bash
# The Beta that is out updates into this one with a page open. Then, on a clean
# slate, the last Tauri Dray into this one, this one into the next, and back to
# Stable. A stable version is taken by a Tauri Dray on Stable, as once it is
# there, and nobody on it is offered an older one. From the real files over the
# real addresses, on a Mac to throw away: it trusts a certificate of its own and
# takes over two hosts.
#
#   mac.sh <app-mac> <beta.json> <shots> <engines>
#
# <app-mac> is release-rune.yml's artifact, <beta.json> its feed, <engines> a
# folder of the browser's archives and their index.json, or of the index alone
# where that engine is out. The next version is this one again, signed as the
# next with TAURI_SIGNING_PRIVATE_KEY; it never leaves the machine. Where this one
# is the Beta that is out, that one goes into the next.
set -euo pipefail
# The org's own runners are someone's real Mac, and Actions run there too.
[ "${RUNNER_ENVIRONMENT:-}" = github-hosted ] || { echo "only on a Mac of GitHub's, which is thrown away" >&2; exit 1; }
here=$(cd "$(dirname "$0")" && pwd)
repo=$(cd "$here/../../../../.." && pwd)
made=$(cd "$1" && pwd) feed=$2 engines=$4
mkdir -p "$3"; shots=$(cd "$3" && pwd)
work=$(mktemp -d)
site=$work/site certs=$work/certs
feeds=$site/monorepo-labs.github.io/dray downloads=$site/downloads.drayhq.com
mkdir -p "$feeds" "$downloads" "$certs"
app=/Applications/Dray.app
version=$(jq -r .version "$feed")
case $version in *-*) next=${version%%-*}-beta.999 ;; *) next=${version%.*}.$((${version##*.} + 1))-beta.1 ;; esac

n=0
shot() { n=$((n + 1)); screencapture -x "$shots/$(printf %02d $n)-$1.png" || true; }
say() { echo; echo "== $*"; }
fail() { echo "FAILED: $*" >&2; shot failed; tail -40 "$shots/requests.log" >&2 || true; exit 1; }
within() { # <seconds> <command…>
  local n=$1; shift
  while ! "$@" >/dev/null 2>&1; do n=$((n - 1)); [ "$n" -gt 0 ] || return 1; sleep 1; done
}
installed() { defaults read "$app/Contents/Info" CFBundleShortVersionString; }
is() { [ "$(installed)" = "$1" ]; }
# The app itself, and not its server, which is the same program.
window() { pgrep -fx "$app/Contents/MacOS/dray" | head -1; }
server() { sed -n 3p ~/.dray/serve-port; }
serving() { kill -0 "$(server)"; }
up() { [ -n "$(window)" ] && serving; }
# The app that swapped the bundle runs on under the same path until it has quit.
reopened() { up && [ "$(window)" != "$1" ]; }
quit() { kill "$(window)"; within 15 eval '! window | grep -q .' || fail "the app did not quit"; }
# Changes this app's settings while it is closed.
settings() { jq "$@" ~/.dray/rune-ui.json > "$work/ui.json" && cp "$work/ui.json" ~/.dray/rune-ui.json; }
place() { stat -f '%d:%i' "$app"; }
page() { # <seconds>
  "$work/see" "new task" 20 click
  sleep 2
  "$work/see" --command 17
  sleep 2
  "$work/see" --type example.com
  "$work/see" "documentation examples" "$1" || fail "no page"
}
engines_log() { cat ~/.dray/pages/state/engine/browser-profile-*/engine-host.log; }
# The browser's engine last started.
engine_pid() { engines_log | sed -n 's/.* pid=\([0-9]*\) listening.*/\1/p' | tail -1; }
# Whether anything of the engine of version $1 runs.
engine_runs() { pgrep -f "/browser-engine/$1/" >/dev/null; }
fetched() { grep -q "GET /browser-engine/$1/.*-macos-" "$shots/requests.log"; }

# The last Tauri Dray, installed as a reader has it, up to its offer of $1. On
# Stable unless $2 is `beta`.
shipped_offers() {
  local told=
  [ -z "${2:-}" ] || told="ade.updateChannel=\"$2\""
  hdiutil attach -nobrowse -readonly -mountpoint "$work/image" "$work/shipped.dmg" >/dev/null
  ditto "$work/image/Dray.app" "$app"
  hdiutil detach "$work/image" >/dev/null
  open "$app"
  within 60 up || fail "today's app did not open"
  sleep 10
  shot shipped
  quit
  store=$(find ~/Library/WebKit/com.yogesh.dray -name localstorage.sqlite3 | head -1)
  [ -n "$store" ] || fail "no store of today's app"
  python3 "$here/seed.py" "$store" dray.onboarded=1 dray.signInSkipped=1 ade.zoom=1.1 $told
  echo kept > ~/.dray/marker
  open "$app"
  within 60 up || fail "today's app did not open again"
  old=$(server)
  "$work/see" "restart to update" 180 || fail "$shipped was not offered $1"
  shot offered-by-stable
}

# Takes the offer of $1, which the app on screen makes.
take() {
  was=$(window)
  "$work/see" "restart to update" 10 click
  within 90 is "$1" || fail "still $(installed)"
  within 60 reopened "$was" || fail "$1 did not open by itself"
}

# This app with a page open, from the engine $1, into what the feed offers, whose
# engine is $2. $3 names the screenshots.
under_a_page() {
  quit
  # What's New lies over the button that updates.
  settings --arg v "$next" '.["ade.changelogSeenOwn"] = $v'
  open "$app"
  before=$(place)
  "$work/see" "restart to update" 180 || fail "nothing was offered"
  page 60
  shot "$3-offered"
  was=$(window) ran=$(engine_pid)
  kill -0 "$ran" || fail "no engine runs the page"
  engine_runs "$1" || fail "the page is not in engine $1"
  "$work/see" "restart to update" 10 click
  within 90 eval '[ "$(place)" != '"$before"' ]' || fail "the app was not replaced"
  within 60 reopened "$was" || fail "it did not open again"
  # At once: the engine from before the update lives up to 15 seconds.
  page 150
  shot "$3-updated"
  [ "$(engine_pid)" != "$ran" ] || fail "the page runs in the engine from before the update"
  ! engines_log | grep attach-existing || fail "the app joined an engine it did not start"
  within 20 eval '! kill -0 '"$ran" || fail "the engine from before the update stayed"
  engine_runs "$2" || fail "the page is not in engine $2"
  if [ "$1" = "$2" ]; then
    echo "both have engine $1, so none was fetched"
  else
    fetched "$2" || fail "engine $2 was not fetched"
    ! engine_runs "$1" || fail "engine $1 still runs"
    echo "engine $1 ran before, $2 was fetched and runs now, and nothing of $1 does"
    ls ~/.dray/pages/state/engine/browser-engine
  fi
  spctl --assess --type exec "$app"
}

# The app that runs, on Stable, looks and is offered nothing.
offered_nothing() {
  quit
  settings '.["ade.updateChannel"] = "stable"'
  : > "$shots/requests.log"
  open "$app"
  within 60 grep -q "GET /dray/stable.json" "$shots/requests.log" || fail "it did not look"
  ! "$work/see" "restart to update" 45 || fail "$version was offered $(jq -r .version "$feeds/stable.json")"
  is "$version" || fail "it is $(installed) by now"
  shot "$1"
}

# As a Mac that never had Dray.
clean() {
  quit
  launchctl bootout "gui/$UID/com.yogesh.dray.server" 2>/dev/null || true
  within 20 eval '! serving' || fail "the server did not stop"
  # It outlives the app by 15 seconds, and writes to its profile as it ends.
  within 30 eval '! pgrep -f /browser-engine/' || fail "the engine did not end"
  rm -rf "$app" ~/.dray ~/Library/WebKit/com.yogesh.dray ~/Library/LaunchAgents/com.yogesh.dray.server.plist
}

# Under both names: the Tauri app and the betas before 1.0.0-beta.4 read the first.
on_beta() { cp "$1" "$feeds/beta.json"; cp "$1" "$feeds/rune-beta.json"; }

say "a feed of our own"
curl -fsS -o "$feeds/stable.json" https://monorepo-labs.github.io/dray/stable.json
stable=$(jq -r .version "$feeds/stable.json")
case $stable in 0.[0-4]?.* | 0.5[0-2].*) shipped=$stable ;; *) shipped=0.52.3 ;; esac
# Until 1.0.0-beta.4 is out there is only the older feed.
curl -fsS -o "$work/out.json" https://monorepo-labs.github.io/dray/rune-beta.json ||
  curl -fsS -o "$work/out.json" https://monorepo-labs.github.io/dray/beta.json
out=$(jq -r .version "$work/out.json")
stable_url=$(jq -r '.platforms["darwin-aarch64"].url' "$feeds/stable.json")
mkdir -p "$(dirname "$site/${stable_url#https://}")" "$downloads/rune-v$out" "$downloads/rune-v$version" "$downloads/rune-v$next"
curl -fsS -o "$downloads/rune-v$out/Dray_universal.app.tar.gz" "$(jq -r '.platforms["darwin-aarch64"].url' "$work/out.json")"
curl -fsS -o "$site/${stable_url#https://}" "$stable_url"
curl -fsSL -o "$work/shipped.dmg" "https://github.com/monorepo-labs/dray/releases/download/v$shipped/Dray_${shipped}_universal.dmg"
on_beta "$work/out.json"
# Not over the one that is out, which the feed out there signs.
[ "$out" = "$version" ] || cp "$made/Dray_universal.app.tar.gz" "$downloads/rune-v$version/"
# The engine's folder on our own address, with what is out there under its number.
engine_out() {
  local dir=$downloads/browser-engine/$1 from=https://downloads.drayhq.com/browser-engine/$1 file
  mkdir -p "$dir"
  curl -fsS -o "$dir/index.json" "$from/index.json"
  for file in $(jq -r '.release.targets | to_entries[] | select(.key | startswith("macos")) | .value.url' "$dir/index.json"); do
    curl -fsS -o "$dir/$file" "$from/$file"
  done
}
# What an app was built with is in the program itself.
engine_of() { # <app.tar.gz>
  tar -xOzf "$1" Dray.app/Contents/MacOS/dray | LC_ALL=C grep -aoE 'browser-engine/[0-9.]+/index.json' | cut -d/ -f2 | sort -u
}
engine=$(engine_of "$made/Dray_universal.app.tar.gz") engine_was=$(engine_of "$downloads/rune-v$out/Dray_universal.app.tar.gz")
[ -n "$engine" ] && [ -n "$engine_was" ] || fail "an app names no engine"
echo "out: $out with engine $engine_was; this: $version with engine $engine"
if ls "$engines"/Dray-Browser-*-macos-* >/dev/null 2>&1; then
  mkdir -p "$downloads/browser-engine/$engine"
  cp "$engines"/Dray-Browser-*-macos-* "$engines/index.json" "$downloads/browser-engine/$engine/"
else
  engine_out "$engine"
fi
[ "$engine_was" = "$engine" ] || engine_out "$engine_was"
(
  cd "$certs"
  printf '[req]\ndistinguished_name=d\n[d]\n[ca]\nbasicConstraints=critical,CA:TRUE\nkeyUsage=critical,keyCertSign,cRLSign\nsubjectKeyIdentifier=hash\n' > ca.conf
  printf 'subjectAltName=DNS:monorepo-labs.github.io,DNS:downloads.drayhq.com\nextendedKeyUsage=serverAuth\nbasicConstraints=CA:FALSE\n' > site.ext
  openssl req -x509 -newkey rsa:2048 -nodes -days 30 -keyout ca.key -out ca.crt -subj "/CN=Dray try" -config ca.conf -extensions ca
  openssl req -newkey rsa:2048 -nodes -keyout site.key -out site.csr -subj "/CN=dray-try" -config ca.conf
  openssl x509 -req -in site.csr -CA ca.crt -CAkey ca.key -CAcreateserial -days 30 -extfile site.ext -out site.crt
) 2>/dev/null
sudo security add-trusted-cert -d -r trustRoot -k /Library/Keychains/System.keychain "$certs/ca.crt"
printf '127.0.0.1 monorepo-labs.github.io\n127.0.0.1 downloads.drayhq.com\n' | sudo tee -a /etc/hosts >/dev/null
touch "$shots/requests.log"
sudo python3 "$here/serve.py" "$site" "$certs" "$shots/requests.log" > "$shots/serve.log" 2>&1 &
within 20 curl -fsS https://monorepo-labs.github.io/dray/beta.json || fail "the feed does not answer"
xcrun swiftc -O -o "$work/see" "$here/see.swift"

say "the next version, for this one to go into"
cp "$made/Dray_universal.app.tar.gz" "$downloads/rune-v$next/"
file=$downloads/rune-v$next/Dray_universal.app.tar.gz
node "$repo/apps/desktop/node_modules/@tauri-apps/cli/tauri.js" signer sign --app-version "$next" "$file" >/dev/null
jq --arg v "$next" --arg sig "$(cat "$file.sig")" --arg url "https://downloads.drayhq.com/rune-v$next/Dray_universal.app.tar.gz" \
  '.version = $v | .platforms |= with_entries(select(.key | startswith("darwin")) | .value = {signature: $sig, url: $url})' "$feed" > "$work/next.json"
launchctl setenv DRAY_NO_ANALYTICS 1

say "the Beta that is out, $out, into $version with a page open"
shipped_offers "$out" beta
take "$out"
sleep 12
page 150
fetched "$engine_was" || fail "engine $engine_was did not come from our own address"
if [ "$out" = "$version" ]; then on_beta "$work/next.json"; else on_beta "$feed"; fi
under_a_page "$engine_was" "$engine" from-the-beta-out
is "$version" || fail "still $(installed)"
[ -f ~/.dray/marker ] || fail "~/.dray did not survive"
jq -e '.["ade.updateChannel"] == "beta" and .["ade.zoom"] == 1.1' ~/.dray/rune-ui.json || fail "the settings did not survive"
if [[ "$version" != *-* ]]; then
  say "Beta off on $version, with $stable on Stable and then itself"
  offered_nothing "beta-off-under-$stable"
  cp "$feed" "$feeds/stable.json"
  offered_nothing beta-off
fi
clean
cat "$shots/requests.log" > "$shots/requests-from-beta.log"
: > "$shots/requests.log"

[[ "$version" == *-* ]] && on=beta || on=
say "the last Tauri Dray, $shipped, on ${on:-Stable}, into $version"
cp "$made/Dray_universal.app.tar.gz" "$downloads/rune-v$version/"
on_beta "$feed"
# With notes, as rune-stable.yml writes it.
[ -n "$on" ] || jq '.notes = "### New\n\n- **A title.** And `more`."' "$feed" > "$feeds/stable.json"
shipped_offers "$version" $on
take "$version"
sleep 12
shot updated
codesign --verify --deep --strict "$app"
xcrun stapler validate "$app"
spctl --assess --verbose=2 --type exec "$app"
within 60 eval '! kill -0 '"$old" || fail "the old server stayed"
within 30 serving || fail "no server"
[ -f ~/.dray/marker ] || fail "~/.dray did not survive"
jq -e --arg on "$on" '(.["ade.updateChannel"] // "") as $is | $is == $on or ($on == "" and $is == "stable")' ~/.dray/rune-ui.json || fail "it is on another channel"
# Beta alone proves nothing: the app picks it by itself where nothing says.
jq -e '.["ade.zoom"] == 1.1 and .["dray.carried"] == "all"' ~/.dray/rune-ui.json || fail "the settings were not carried over"
cp ~/.dray/rune-ui.json "$shots/ui-after-update.json"

say "a page in its own browser"
page 150
shot browser
fetched "$engine" || fail "the engine did not come from our own address"
engine_runs "$engine" || fail "the page is not in engine $engine"

say "into the version after"
on_beta "$work/next.json"
[ -n "$on" ] || { quit; settings '.["ade.updateChannel"] = "beta"'; open "$app"; within 60 up || fail "it did not open"; }
under_a_page "$engine" "$engine" the-next
# The next is this very app under a higher number, so a stable one has no beta to
# leave: that was tried above.
if [ -z "$on" ]; then say "all of it passed"; exit; fi
on_beta "$feed"

say "back to Stable"
quit
settings '.["ade.updateChannel"] = "stable"'
open "$app"
"$work/see" "restart to update" 180 || fail "Stable was not offered"
shot offered-stable
was=$(window) old=$(server)
"$work/see" "restart to update" 10 click
within 90 is "$stable" || fail "still $(installed)"
within 60 reopened "$was" || fail "$stable did not open by itself"
sleep 40
shot stable-again
[ -n "$(window)" ] || fail "$stable did not stay open"
is "$stable" || fail "it did not stay on $stable"
# Not by what it asked for: it reads every feed, for the servers it lists.
[ "$(python3 "$here/seed.py" "$store" | grep -c "'ade.updateChannel': '\"stable\"'")" = 1 ] || fail "it was not told it is on Stable"
! "$work/see" "restart to update" 5 || fail "it was offered Beta again"
! kill -0 "$old" 2>/dev/null || fail "this app's server stayed under $stable"
serving || fail "$stable has no server"
[ -f ~/.dray/marker ] || fail "~/.dray did not survive"
say "all of it passed"

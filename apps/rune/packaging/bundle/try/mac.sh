#!/usr/bin/env bash
# Today's shipped Dray updates into this one, this one into the next, and back to
# Stable, from the real files over the real addresses, on a Mac to throw away:
# it trusts a certificate of its own and takes over two hosts.
#
#   mac.sh <app-mac> <beta.json> <shots> <engines>
#
# <app-mac> is release-rune.yml's artifact, <beta.json> its feed, <engines> a
# folder of the browser's archives and their index.json. The next
# version is this one again, signed as the next, which wants
# TAURI_SIGNING_PRIVATE_KEY; it never leaves the machine.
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
version=$(jq -r .version "$feed") next=${TRY_NEXT:-1.0.0-beta.999}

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

say "a feed of our own"
curl -fsS -o "$feeds/stable.json" https://monorepo-labs.github.io/dray/stable.json
stable=$(jq -r .version "$feeds/stable.json")
mkdir -p "$downloads/v$stable" "$downloads/rune-v$version" "$downloads/rune-v$next"
curl -fsS -o "$downloads/v$stable/Dray_universal.app.tar.gz" "$(jq -r '.platforms["darwin-aarch64"].url' "$feeds/stable.json")"
curl -fsSL -o "$work/shipped.dmg" "https://github.com/monorepo-labs/dray/releases/download/v$stable/Dray_${stable}_universal.dmg"
cp "$made/Dray_universal.app.tar.gz" "$downloads/rune-v$version/"
cp "$feed" "$feeds/beta.json"
engine=$downloads/browser-engine/$("$here/../../../crates/pages/engine/version.sh")
mkdir -p "$engine"
cp "$engines"/Dray-Browser-*-macos-* "$engines/index.json" "$engine/"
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

say "today's Dray, $stable, on Beta"
launchctl setenv DRAY_NO_ANALYTICS 1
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
python3 "$here/seed.py" "$store" dray.onboarded=1 dray.signInSkipped=1 'ade.updateChannel="beta"' ade.zoom=1.1
echo kept > ~/.dray/marker
open "$app"
within 60 up || fail "today's app did not open again"
old=$(server)
"$work/see" "restart to update" 180 || fail "$stable was not offered $version"
shot offered-by-stable
was=$(window)
"$work/see" "restart to update" 10 click

say "into $version"
within 90 is "$version" || fail "still $(installed)"
within 60 reopened "$was" || fail "$version did not open by itself"
sleep 12
shot updated
codesign --verify --deep --strict "$app"
xcrun stapler validate "$app"
spctl --assess --verbose=2 --type exec "$app"
within 60 eval '! kill -0 '"$old" || fail "the old server stayed"
within 30 serving || fail "no server"
[ -f ~/.dray/marker ] || fail "~/.dray did not survive"
jq -e '.["ade.updateChannel"] == "beta"' ~/.dray/rune-ui.json || fail "Beta was not carried over"
# Beta alone proves nothing: the app picks it by itself where nothing says.
jq -e '.["ade.zoom"] == 1.1 and .["dray.carried"] == "all"' ~/.dray/rune-ui.json || fail "the settings were not carried over"
cp ~/.dray/rune-ui.json "$shots/ui-after-update.json"

say "a page in its own browser"
page 150
shot browser
grep -q 'GET /browser-engine/.*-macos-' "$shots/requests.log" || fail "the engine did not come from our own address"

if [ -n "${TAURI_SIGNING_PRIVATE_KEY:-}" ]; then
  say "into the version after"
  cp "$made/Dray_universal.app.tar.gz" "$downloads/rune-v$next/"
  file=$downloads/rune-v$next/Dray_universal.app.tar.gz
  node "$repo/apps/desktop/node_modules/@tauri-apps/cli/tauri.js" signer sign --app-version "$next" "$file" >/dev/null
  jq --arg v "$next" --arg sig "$(cat "$file.sig")" --arg url "https://downloads.drayhq.com/rune-v$next/Dray_universal.app.tar.gz" \
    '.version = $v | .platforms |= with_entries(select(.key | startswith("darwin")) | .value = {signature: $sig, url: $url})' "$feed" > "$feeds/beta.json"
  quit
  open "$app"
  before=$(place)
  "$work/see" "restart to update" 180 || fail "$version was not offered $next"
  page 60
  shot offered-the-next
  was=$(window) ran=$(engine_pid)
  kill -0 "$ran" || fail "no engine runs the page"
  "$work/see" "restart to update" 10 click
  within 90 eval '[ "$(place)" != '"$before"' ]' || fail "the app was not replaced"
  within 60 reopened "$was" || fail "it did not open again"
  # At once: the engine from before the update lives up to 15 seconds.
  page 60
  shot the-next
  [ "$(engine_pid)" != "$ran" ] || fail "the page runs in the engine from before the update"
  ! engines_log | grep attach-existing || fail "the app joined an engine it did not start"
  within 20 eval '! kill -0 '"$ran" || fail "the engine from before the update stayed"
  spctl --assess --type exec "$app"
  cp "$feed" "$feeds/beta.json"
fi

say "back to Stable"
quit
jq '.["ade.updateChannel"] = "stable"' ~/.dray/rune-ui.json > "$work/ui.json" && cp "$work/ui.json" ~/.dray/rune-ui.json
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

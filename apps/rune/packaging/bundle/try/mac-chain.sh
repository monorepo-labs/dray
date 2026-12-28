#!/usr/bin/env bash
# A published Dray on one of GitHub's Macs, into the stable version in <made>/new
# by its own button, over a feed of the Mac's own. The feeds are as they are to
# be: beta.json at the last 1.0.0-beta.N, in <made>/beta, rune-beta.json past it.
#
#   mac-chain.sh stable|beta <made> <shots>
#
# stable: the last Tauri Dray, on Stable, which has the new one. beta: beta.3 on
# Beta, which finds the new one by the version between, with Stable still at the
# Tauri app's; then Beta turned off.
set -euo pipefail
[ ! -f "$(dirname "$0")/setup-alone" ] || exit 0 # Windows alone
[ "${RUNNER_ENVIRONMENT:-}" = github-hosted ] || { echo "only on a Mac of GitHub's, which is thrown away" >&2; exit 1; }
way=$1 made=$(cd "$2" && pwd)
here=$(cd "$(dirname "$0")" && pwd)
mkdir -p "$3"; shots=$(cd "$3" && pwd)
work=$(mktemp -d); site=$work/site certs=$work/certs
feeds=$site/monorepo-labs.github.io/dray downloads=$site/downloads.drayhq.com
app=/Applications/Dray.app
case $way in
  stable) from=0.52.3 url=v0.52.3 sum=445fd8202de4b8b161e4f4786dbe1d00a93c34d7cb07522f0d4b06cd28e1211d ;;
  beta) from=1.0.0-beta.3 url=rune-v1.0.0-beta.3 sum=c45bb48e1c614d0c318c2164fba772f20550506e9aa98c233d8c3cf513d27e3a ;;
  *) exit 2 ;;
esac

n=0
shot() { n=$((n + 1)); screencapture -x "$shots/$(printf %02d $n)-$1.png" || true; }
say() { echo; echo "== $*"; }
fail() { echo "FAILED: $*" >&2; shot failed; tail -30 ~/.dray/server.log >&2 || true; exit 1; }
ok() { echo "PASS  $*"; }
within() { # <seconds> <command…>
  local n=$1; shift
  while ! "$@" >/dev/null 2>&1; do n=$((n - 1)); [ "$n" -gt 0 ] || return 1; sleep 1; done
}
installed() { defaults read "$app/Contents/Info" CFBundleShortVersionString; }
is() { [ "$(installed)" = "$1" ]; }
# The app itself, and not its server, which is the same program.
window() { pgrep -fx "$app/Contents/MacOS/dray" | head -1; }
serving() { kill -0 "$(sed -n 3p ~/.dray/serve-port)"; }
up() { [ -n "$(window)" ] && serving; }
reopened() { up && [ "$(window)" != "$1" ]; }
quit() { kill "$(window)"; within 15 eval '! window | grep -q .' || fail "the app did not quit"; }
install_dmg() {
  hdiutil attach -nobrowse -readonly -mountpoint "$work/image" "$1" >/dev/null
  ditto "$work/image/Dray.app" "$app"
  hdiutil detach "$work/image" >/dev/null
}

settings() { jq "$1" ~/.dray/rune-ui.json > "$work/ui.json" && cp "$work/ui.json" ~/.dray/rune-ui.json; }
# What is offered now, pressed, to be <version>.
step() {
  local old was began
  "$work/see" "restart to update" 300 || fail "$1 was not offered"
  shot "offered-$1"
  old=$(sed -n 3p ~/.dray/serve-port) was=$(window) began=$SECONDS
  "$work/see" "restart to update" 10 click
  within 120 is "$1" || fail "still $(installed)"
  within 90 reopened "$was" || fail "$1 did not open by itself"
  ok "$1 is in, open again $((SECONDS - began))s after the press"
  sleep 12; shot "is-$1"
  within 60 eval '! kill -0 '"$old" || fail "the old server stayed"
  within 30 serving || fail "no server"
  ok "$1: its own server runs, and the old one has ended"
}
nothing() { # <what> <the feed it is to read>
  : > "$shots/requests.log"
  open "$app"
  within 60 up || fail "it did not open"
  within 60 grep -q "GET /dray/$2 " "$shots/requests.log" || fail "it did not look at $2"
  ! "$work/see" "restart to update" 40 || fail "$1: something is offered"
  is "$v" || fail "it is $(installed) by now"
  ok "$1: nothing is offered"; shot "$1"
}

sw_vers; uname -m
[ ! -e "$app" ] && [ ! -e ~/.dray ] || fail "Dray is on this Mac already"
launchctl setenv DRAY_NO_ANALYTICS 1
xcrun swiftc -O -o "$work/see" "$here/see.swift"

say "a feed of our own"
mkdir -p "$feeds" "$certs"
for f in stable cli-stable cli-beta; do curl -fsS -o "$feeds/$f.json" "https://monorepo-labs.github.io/dray/$f.json"; done
curl -fsSL -o "$work/dray.dmg" "https://downloads.drayhq.com/$url/Dray_${from}_universal.dmg"
echo "$sum  $work/dray.dmg" | shasum -a 256 -c -
b=$(jq -r .version "$made/beta/feed/beta.json") v=$(jq -r .version "$made/new/feed/beta.json")
cp "$made/beta/feed/beta.json" "$feeds/beta.json"
cp "$made/new/feed/beta.json" "$feeds/rune-beta.json"
[ "$way" = beta ] || jq '.notes = "### New\n\n- **A title.** And `more`."' "$made/new/feed/beta.json" > "$feeds/stable.json"
for one in beta new; do
  to=$downloads/rune-v$(jq -r .version "$made/$one/feed/beta.json"); mkdir -p "$to"
  cp "$made/$one/app-mac/Dray_universal.app.tar.gz" "$to/"
done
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
: > "$shots/requests.log"
sudo python3 "$here/serve.py" "$site" "$certs" "$shots/requests.log" > "$shots/serve.log" 2>&1 &
sleep 2
[ "$(curl -fsS https://monorepo-labs.github.io/dray/rune-beta.json | jq -r .version)" = "$v" ] || fail "the feed does not answer"
echo "beta.json $b, rune-beta.json $v, stable.json $(jq -r .version "$feeds/stable.json")"

say "$from from its .dmg"
install_dmg "$work/dray.dmg"
open "$app"
within 90 up || fail "$from did not open"
sleep 15; shot opened
quit
if [ "$way" = stable ]; then
  store=$(find ~/Library/WebKit/com.yogesh.dray -name localstorage.sqlite3 | head -1)
  [ -n "$store" ] || fail "no store of $from"
  python3 "$here/seed.py" "$store" dray.onboarded=1 dray.signInSkipped=1 ade.zoom=1.1 'ade.changelogSeen="0.52.3"' >/dev/null
else
  settings '. + {"dray.onboarded": "1", "dray.signInSkipped": "1", "ade.zoom": 1.1, "ade.changelogSeen": "0.52.3", "ade.changelogSeenOwn": "1.0.0-beta.3", "ade.updateChannel": "beta"}'
fi
echo kept > ~/.dray/marker
open "$app"
within 90 up || fail "$from did not open again"

if [ "$way" = beta ]; then say "into $b"; step "$b"; fi
say "into $v"
step "$v"
[ -f ~/.dray/marker ] || fail "~/.dray did not survive"
jq -c '{carried: .["dray.carried"], zoom: .["ade.zoom"], channel: .["ade.updateChannel"], onboarded: .["dray.onboarded"]}' ~/.dray/rune-ui.json
jq -e --arg way "$way" '.["ade.zoom"] == 1.1 and .["dray.onboarded"] == "1" and ((.["ade.updateChannel"] == "beta") == ($way == "beta"))' ~/.dray/rune-ui.json >/dev/null || fail "the settings or the channel are not kept"
ok "the settings are kept, and the channel"
codesign --verify --deep --strict "$app"
xcrun stapler validate "$app"
spctl --assess --verbose=2 --type exec "$app"
"$app/Contents/MacOS/dray-cli" session ls >/dev/null && ok "the CLI answers"

say "and nothing after it"
quit
if [ "$way" = beta ]; then
  nothing still-on-beta rune-beta.json
  quit; settings '.["ade.updateChannel"] = "stable"'
  nothing beta-off-under-0.52.3 stable.json
else
  nothing still-on-stable stable.json
fi
crashes=$(find ~/Library/Logs/DiagnosticReports -iname '*dray*' 2>/dev/null | wc -l)
[ "$crashes" -eq 0 ] || fail "$crashes crash reports"
ok "no crash report"

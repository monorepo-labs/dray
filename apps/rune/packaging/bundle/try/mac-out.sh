#!/usr/bin/env bash
# The published Dray on one of GitHub's Macs, from the real feeds and files.
#
#   mac-out.sh update|open <shots>
#
# update: the last Tauri Dray, put on Beta, into the Beta that is out by its own
# button. open: that Beta alone, from its .dmg. Then a page in its browser.
set -euo pipefail
[ "${RUNNER_ENVIRONMENT:-}" = github-hosted ] || { echo "only on a Mac of GitHub's, which is thrown away" >&2; exit 1; }
# Passed on an Intel Mac in run 52230865265.
[ "$1" != update ] || { mkdir -p "$2"; exit 0; }
here=$(cd "$(dirname "$0")" && pwd)
mkdir -p "$2"; shots=$(cd "$2" && pwd)
work=$(mktemp -d)
app=/Applications/Dray.app from=0.52.3
sum=445fd8202de4b8b161e4f4786dbe1d00a93c34d7cb07522f0d4b06cd28e1211d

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

sw_vers; uname -m; sysctl -n machdep.cpu.brand_string
[ ! -e "$app" ] && [ ! -e ~/.dray ] || fail "Dray is on this Mac already"
launchctl setenv DRAY_NO_ANALYTICS 1
out=$(curl -fsS https://monorepo-labs.github.io/dray/beta.json | jq -r .version)
xcrun swiftc -O -o "$work/see" "$here/see.swift"

if [ "$1" = update ]; then
  say "$from from its .dmg, on Beta"
  curl -fsSL -o "$work/dray.dmg" "https://downloads.drayhq.com/v$from/Dray_${from}_universal.dmg"
  echo "$sum  $work/dray.dmg" | shasum -a 256 -c -
  install_dmg "$work/dray.dmg"
  open "$app"
  within 90 up || fail "$from did not open"
  sleep 15; shot opened
  quit
  store=$(find ~/Library/WebKit/com.yogesh.dray -name localstorage.sqlite3 | head -1)
  [ -n "$store" ] || fail "no store of $from"
  python3 "$here/seed.py" "$store" dray.onboarded=1 dray.signInSkipped=1 'ade.updateChannel="beta"' ade.zoom=1.1 >/dev/null
  echo kept > ~/.dray/marker
  open "$app"
  within 90 up || fail "$from did not open again"
  old=$(sed -n 3p ~/.dray/serve-port)
  "$work/see" "restart to update" 300 || fail "$from was not offered $out"
  shot offered
  say "Restart to update"
  was=$(window) began=$SECONDS
  "$work/see" "restart to update" 10 click
  within 120 is "$out" || fail "still $(installed)"
  within 90 reopened "$was" || fail "$out did not open by itself"
  ok "it is $out, open again $((SECONDS - began))s after the press"
  sleep 15; shot updated
  within 60 eval '! kill -0 '"$old" || fail "the old server stayed"
  within 30 serving || fail "no server"
  ok "its own server runs, and the old one has ended"
  [ -f ~/.dray/marker ] || fail "~/.dray did not survive"
  jq -e '.["ade.updateChannel"] == "beta" and .["ade.zoom"] == 1.1 and .["dray.carried"] == "all"' ~/.dray/rune-ui.json || fail "the settings were not carried over"
  ok "Beta, the zoom and ~/.dray are kept"
else
  say "$out from its .dmg"
  curl -fsSL -o "$work/dray.dmg" "https://downloads.drayhq.com/rune-v$out/Dray_${out}_universal.dmg"
  install_dmg "$work/dray.dmg"
  open "$app"
  within 90 up || fail "$out did not open"
  sleep 15; shot opened
  ok "$out opens, with its server"
  quit
  jq --arg v "$out" '. + {"dray.onboarded": "1", "dray.signInSkipped": "1", "ade.changelogSeen": "0.52.3", "ade.changelogSeenOwn": $v}' ~/.dray/rune-ui.json > "$work/ui.json"
  cp "$work/ui.json" ~/.dray/rune-ui.json
  open "$app"
  within 60 up || fail "$out did not open again"
  sleep 8; shot app
fi
codesign --verify --deep --strict "$app"
spctl --assess --verbose=2 --type exec "$app"
ps -Ao pid,arch,command 2>/dev/null | grep '[D]ray.app/Contents/MacOS/dray' || ps -Ao pid,command | grep '[D]ray.app/Contents/MacOS/dray'
"$app/Contents/MacOS/dray-cli" session ls >/dev/null && ok "the CLI answers"

say "a page in its browser"
"$work/see" "new task" 30 click
sleep 2; "$work/see" --command 17
sleep 2; "$work/see" --type example.com
"$work/see" "documentation examples" 180 || fail "no page"
shot page
ok "a page opens"
ls ~/.dray/pages/state/engine/browser-engine
crashes=$(find ~/Library/Logs/DiagnosticReports -iname '*dray*' 2>/dev/null | wc -l)
[ "$crashes" -eq 0 ] || fail "$crashes crash reports"
ok "no crash report"

#!/bin/bash
# One agent's sign-in on the reader's Boat sign-ins sandbox, for Dray (#1861). Usage:
#   login.sh claude|codex|gh|grok|fx|pi|omp|opencode|antigravity
# Runs the agent's own login in a pseudo-terminal and leaves, in
# ~/.cache/dray-login/<agent>/: `url` and `code` once the login shows them,
# then `status`, done or failed, and on a failure `error`, the login's own
# words, and `expired` where the reader never finished. The sign-in reads
# those files and `pid` and nothing else; a base takes
# the login later sealed, sandbox to sandbox (copy_logins in byo_boat.rs). Claude's long-lived token goes to ~/.config/dray/claude.env,
# which the server's unit reads; the others write their own files. A code
# the page gives back (Claude's, Antigravity's) is written to `in` by Dray,
# then Enter.
set -u
# Where each vendor's installer puts its binary, read before the install.
export PATH="$HOME/.local/bin:$HOME/.opencode/bin:$HOME/.grok/bin:$HOME/.fx/bin:$HOME/.pi/bin:$PATH"
agent=$1
dir=$HOME/.cache/dray-login/$agent
rm -rf "$dir"
mkdir -p "$dir"
chmod 700 "$dir"
mkfifo "$dir/in"
case $agent in
  claude) cmd='claude setup-token' ;;
  codex) cmd='codex login --device-auth' ;;
  # workflow beyond gh's defaults, or GitHub refuses an agent's push to CI files.
  # In gh's own file, never a keyring, which a copy of this disk may not open.
  gh) cmd='gh auth login -h github.com -p https --insecure-storage -w -s workflow' ;;
  grok) cmd='grok login --device-auth' ;;
  # Vercel AI Gateway, fx's own default.
  fx) cmd='fx login vercel' ;;
  # A ChatGPT subscription, by device code: the one way in both take headless.
  pi) cmd='pi auth login openai-codex --no-browser' ;;
  # The same subscription by omp's device flow.
  omp) cmd='omp login openai-codex-device' ;;
  opencode) cmd='opencode auth login openai --method chatgpt-headless' ;;
  # No login subcommand: bare, agy asks how to sign in before anything else.
  antigravity) cmd='agy' ;;
  *) echo failed >"$dir/status"; exit 2 ;;
esac
# omp seals its store with a key it keeps in the keyring, so it signs in on
# the session bus dray-serve's agents use, and the keyring goes with the login
# (keyring.sh puts it back on each machine).
if [ "$agent" = omp ]; then
  export XDG_RUNTIME_DIR="${XDG_RUNTIME_DIR:-/run/user/$(id -u)}"
  export DBUS_SESSION_BUS_ADDRESS="${DBUS_SESSION_BUS_ADDRESS:-unix:path=$XDG_RUNTIME_DIR/bus}"
  # dray-serve opens the keyring at its start, but a sandbox on an image
  # older than that never has, and omp waits on it with no word (#2296).
  DRAY_KEYRING_PY=$(cat "$HOME/.cache/dray-login/keyring.py") sh "$HOME/.cache/dray-login/keyring.sh" >/dev/null 2>&1
fi

# Held open both ways, so the login never reads end-of-file while it waits.
exec 3<>"$dir/in"
# Dray writes a pasted code through this process's own fd 3, and every read of
# the log here goes through fd 4. Boat can move a new sandbox's home while the
# login runs (its lazy hydration retires the old one), leaving the paths
# naming fresh copies nothing reads or writes; open descriptors still name the
# files the login holds.
printf '%s' "$$" >"$dir/pid"
: >"$dir/log"
exec 4<"$dir/log"
log=/proc/$$/fd/4
# The others draw nothing without a terminal; 1000 columns so a link never
# wraps. gh asks questions in one and waits on the cursor's position, which
# nothing here answers, so it runs without one and asks none.
# BROWSER=true opens nothing and lets each login go on to print its link.
(
  if [ "$agent" = gh ]; then
    BROWSER=true GH_BROWSER=true $cmd <&3 >"$dir/log" 2>&1
  else
    BROWSER=true script -qfec "stty cols 1000 rows 50; $cmd" /dev/null <&3 >"$dir/log" 2>&1
  fi
  echo $? >"$dir/exit"
) &

# Ink draws the space between words as a cursor move, read here as a space.
plain() { sed -e 's/\x1b\][^\x07]*\x07//g' -e 's/\x1b\[[0-9]*[CG]/ /g' -e 's/\x1b\[[0-9;?]*[A-Za-z]//g' "$log" | tr -d '\r'; }
# Claude places its text by cursor moves, so its link is read whole from the
# terminal hyperlink around it.
linked() { perl -ne 'print "$1\n" while /\e\]8;[^;]*;(https:\/\/[^\a\e]+)/g' "$log"; }
# Why a login ended badly, in its own words: its error line, never one
# holding what the reader typed.
said() {
  plain | grep -iE 'error|denied|expired|invalid|not accepted|failed' | grep -v '\*\*\*' | tail -n1 |
    sed -e 's/^[^A-Za-z]*//' | cut -c1-300
}
fail() {
  why=$(said)
  printf '%s' "${why:-$1}" >"$dir/error"
}

# agy opens on a menu of sign-in methods, Google's first.
picked=0
# agy writes its Google sign-in here once the code is taken; one written
# since `started` is this sign-in's, and an older one is left as it was.
agy_token=$HOME/.gemini/antigravity-cli/antigravity-oauth-token
started=$(date +%s)
fresh() { [ -s "$agy_token" ] && [ "$(stat -c %Y "$agy_token")" -ge "$started" ]; }
for _ in $(seq 120); do
  [ -s "$dir/exit" ] || [ -s "$dir/url" ] && break
  if [ "$agent" = antigravity ] && [ "$picked" = 0 ] && plain | grep -q 'Select login method'; then
    printf '\r' >&3
    picked=1
  fi
  if [ ! -s "$dir/url" ]; then
    case $agent in
      claude) url=$(linked | grep -E 'oauth/authorize' | head -n1) ;;
      codex | pi | omp | opencode) url=$(plain | grep -oE 'https://auth\.openai\.com/[^ ]*' | head -n1) ;;
      gh) url=$(plain | grep -oE 'https://github\.com/login/device[^ ]*' | head -n1) ;;
      grok) url=$(plain | grep -oE 'https://accounts\.x\.ai/[^ ]*' | head -n1) ;;
      fx) url=$(plain | grep -oE 'https://vercel\.com/oauth/device[^ ]*' | head -n1) ;;
      antigravity) url=$(plain | grep -oE 'https://accounts\.google\.com/o/oauth2/auth[^ ]*' | head -n1) ;;
    esac
    case $agent in
      claude | antigravity) code=x ;;
      *) code=$(plain | grep -oE '\b[A-Z0-9]{4,5}-[A-Z0-9]{4,5}\b' | head -n1) ;;
    esac
    if [ -n "$url" ] && [ -n "$code" ]; then
      [ "$code" = x ] || printf '%s' "$code" >"$dir/code"
      printf '%s' "$url" >"$dir/url"
    fi
  fi
  sleep 1
done

# The reader has 15 minutes to finish in the browser. Claude refuses a bad
# code by asking to retry rather than exiting, so that ends it here.
refused=0
for _ in $(seq 900); do
  [ -s "$dir/exit" ] && break
  # agy goes on to its own first-run screens once signed in; the sign-in is
  # the file, so it ends there.
  if [ "$agent" = antigravity ] && fresh; then
    echo 0 >"$dir/exit"
    break
  fi
  if plain | grep -qE 'Press +Enter +to +retry'; then
    refused=1
    break
  fi
  sleep 1
done

ok=0
if [ "$refused" = 1 ]; then
  fail "That code wasn't accepted."
elif [ ! -s "$dir/url" ]; then
  fail "The sign-in didn't show a link."
elif [ "$(cat "$dir/exit" 2>/dev/null)" = 0 ]; then
  case $agent in
    claude)
      # Read off its own line: joined to the next, it took "Store this token
      # securely" in as token and Claude answered 401 (#1941).
      token=$(plain | grep -oE 'sk-ant-oat01-[A-Za-z0-9_-]{20,}' | head -n1)
      if [ -n "$token" ]; then
        mkdir -p "$HOME/.config/dray"
        (umask 077; printf 'CLAUDE_CODE_OAUTH_TOKEN=%s\n' "$token" >"$HOME/.config/dray/claude.env")
        # The server's unit reads it, so every agent it spawns has the login.
        mkdir -p "$HOME/.config/systemd/user/dray.service.d"
        printf '[Service]\nEnvironmentFile=-%%h/.config/dray/claude.env\n' \
          >"$HOME/.config/systemd/user/dray.service.d/claude-login.conf"
        ok=1
      fi
      unset token ;;
    codex) codex login status >/dev/null 2>&1 && ok=1 ;;
    gh) gh auth status >/dev/null 2>&1 && gh auth setup-git && ok=1 ;;
    pi) pi auth check --provider openai-codex >/dev/null 2>&1 && ok=1 ;;
    omp)
      # Folded into agent.db, so a base never pairs it with a stale WAL.
      python3 -c 'import os, sqlite3; sqlite3.connect(os.path.expanduser("~/.omp/agent/agent.db")).execute("PRAGMA wal_checkpoint(TRUNCATE)")' 2>/dev/null
      # Where no keyring answers, omp keeps the login unsealed and there is
      # nothing to carry.
      mkdir -p "$HOME/.config/dray"
      python3 "$HOME/.cache/dray-login/keyring.py" dump "$HOME/.config/dray/keyring.json" >/dev/null 2>&1
      omp auth export 2>/dev/null | python3 -c 'import json, sys; sys.exit(0 if json.load(sys.stdin).get("credentials") else 1)' && ok=1 ;;
    grok | fx | opencode) ok=1 ;;
    antigravity) fresh && ok=1 ;;
  esac
  [ "$ok" = 1 ] || fail "The sign-in ended without signing in."
elif [ -s "$dir/exit" ]; then
  fail "The sign-in ended without signing in."
else
  # Dray reads this as expired, and offers a fresh link.
  : >"$dir/expired"
  fail "The sign-in timed out."
fi
pkill -f "$cmd" 2>/dev/null
pkill -P $$ 2>/dev/null
# The log is the only place a login was printed. The verdict goes first:
# Dray reads a login with no `pid` and no `status` as one that died.
rm -f "$dir/log" "$dir/in"
[ "$ok" = 1 ] && echo done >"$dir/status" || echo failed >"$dir/status"
rm -f "$dir/pid"

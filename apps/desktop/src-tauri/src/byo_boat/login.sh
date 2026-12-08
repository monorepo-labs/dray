#!/bin/bash
# One agent's sign-in on a Boat base machine, for Dray (#1861). Usage:
#   login.sh claude|codex|gh
# Runs the agent's own login in a pseudo-terminal and leaves, in
# ~/.cache/dray-login/<agent>/: `url` and `code` once the login shows them,
# then `status`, done or failed. Dray reads those three files and nothing
# else: the login stays on this machine. Claude's long-lived token goes to
# ~/.config/dray/claude.env, which the server's unit reads; Codex and gh write
# their own files. Claude's code is written to `in` by Dray once pasted.
set -u
agent=$1
dir=$HOME/.cache/dray-login/$agent
rm -rf "$dir"
mkdir -p "$dir"
chmod 700 "$dir"
mkfifo "$dir/in"
case $agent in
  claude) cmd='claude setup-token' ;;
  codex) cmd='codex login --device-auth' ;;
  gh) cmd='gh auth login -h github.com -p https -w' ;;
  *) echo failed >"$dir/status"; exit 2 ;;
esac

# Held open both ways, so the login never reads end-of-file while it waits.
exec 3<>"$dir/in"
# Claude and Codex draw nothing without a terminal; 1000 columns so a link
# never wraps. gh asks questions in one and waits on the cursor's position,
# which nothing here answers, so it runs without one and asks none.
# BROWSER=true opens nothing and lets each login go on to print its link.
(
  if [ "$agent" = gh ]; then
    BROWSER=true GH_BROWSER=true $cmd <&3 >"$dir/log" 2>&1
  else
    BROWSER=true script -qfec "stty cols 1000 rows 50; $cmd" /dev/null <&3 >"$dir/log" 2>&1
  fi
  echo $? >"$dir/exit"
) &

plain() { sed -e 's/\x1b\][^\x07]*\x07//g' -e 's/\x1b\[[0-9;?]*[A-Za-z]//g' "$dir/log" | tr -d '\r'; }
# Claude places its text by cursor moves, so its link is read whole from the
# terminal hyperlink around it.
linked() { perl -ne 'print "$1\n" while /\e\]8;[^;]*;(https:\/\/[^\a\e]+)/g' "$dir/log"; }

for _ in $(seq 120); do
  [ -s "$dir/exit" ] && break
  if [ ! -s "$dir/url" ]; then
    case $agent in
      claude) url=$(linked | grep -E 'oauth/authorize' | head -n1) ;;
      codex) url=$(plain | grep -oE 'https://auth\.openai\.com/[^ ]*' | head -n1) ;;
      gh) url=$(plain | grep -oE 'https://github\.com/login/device[^ ]*' | head -n1) ;;
    esac
    case $agent in
      codex | gh) code=$(plain | grep -oE '\b[A-Z0-9]{4,5}-[A-Z0-9]{4,5}\b' | head -n1) ;;
      *) code=x ;;
    esac
    if [ -n "$url" ] && [ -n "$code" ]; then
      [ "$agent" = claude ] || printf '%s' "$code" >"$dir/code"
      printf '%s' "$url" >"$dir/url"
    fi
  fi
  sleep 1
done

# The reader has 15 minutes to finish in the browser.
for _ in $(seq 900); do
  [ -s "$dir/exit" ] && break
  sleep 1
done

ok=0
if [ "$(cat "$dir/exit" 2>/dev/null)" = 0 ]; then
  case $agent in
    claude)
      token=$(plain | tr -d ' \n' | grep -oE 'sk-ant-oat01-[A-Za-z0-9_-]{20,}' | head -n1)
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
  esac
fi
pkill -P $$ 2>/dev/null
# The log is the only place a login was printed.
rm -f "$dir/log" "$dir/in"
[ "$ok" = 1 ] && echo done >"$dir/status" || echo failed >"$dir/status"

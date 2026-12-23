#!/usr/bin/env bash
# Builds a Dray Cloud machine image on the machine itself, whatever the
# provider: run it on a fresh Ubuntu 24.04 (22.04 works too) as the user the
# machine will run as — root, or a user with passwordless sudo — then save the
# disk however the provider saves one. cloud-snapshot.sh does that on boat.
#
#   curl -fsSL <raw url of this file> | bash
#   bash cloud-image.sh            # build, start, check
#   ~/.local/bin/dray-cloud seal   # last, before saving the disk
#
# Only apt's packages land on the system disk; every toolchain, agent and the
# browser go under $HOME, since one provider caps the system disk at 10 GB.
# Point HOME at the big disk to move all of it.
#
# The machine starts its desktop and dray-serve on its own after boot:
#   systemd running   user units, kept up by linger, root included
#   no systemd        `~/.local/bin/dray-cloud boot --foreground` is the
#                     machine's start command (a container's CMD)
#
# Honours:
#   DRAY_VERSION        a cli-v* release (default: the newest)
#   DRAY_BIN_DIR        a directory holding dray and dray-serve to install
#                       instead of a release, e.g. a local build
#   NODE_MAJOR          Node.js line (default 24, the active LTS)
#   CUA_DRIVER_VERSION  a cua-driver release (default: the newest)
#   SCREEN              the desktop's size (default 1920x1080)

set -euo pipefail

NODE_MAJOR="${NODE_MAJOR:-24}"
SCREEN="${SCREEN:-1920x1080}"
BIN="$HOME/.local/bin"
SHARE="$HOME/.local/share"

die() { printf 'cloud-image: %s\n' "$*" >&2; exit 1; }
step() { printf '\033[36m●\033[0m  %s\n' "$*"; }

[ "$(uname -s)" = Linux ] || die "Linux only"
case "$(uname -m)" in
  x86_64) ARCH=x64 DEB=amd64 CFT=linux64 ;;
  aarch64) ARCH=arm64 DEB=arm64 CFT=linux-arm64 ;;
  *) die "unsupported architecture $(uname -m)" ;;
esac
command -v apt-get >/dev/null || die "needs apt (Ubuntu or Debian)"
if [ "$(id -u)" = 0 ]; then SUDO=(); else SUDO=(sudo -n); "${SUDO[@]}" true || die "needs root or passwordless sudo"; fi

# Big downloads unpack on the home disk, not a small /tmp.
mkdir -p "$BIN" "$SHARE" "$HOME/.cache/dray-image"
export TMPDIR="$HOME/.cache/dray-image"
export PATH="$BIN:$HOME/.cargo/bin:$PATH"

fetch() { curl -fsSL --retry 3 "$@"; }

step "System packages"
"${SUDO[@]}" env DEBIAN_FRONTEND=noninteractive apt-get update -qq
# The browser's libraries are named as `dray setup --tools browser` names them;
# Ubuntu 24.04 renamed a few with a t64 suffix, so the first apt knows wins.
pick() { for p in "$@"; do apt-cache show "$p" >/dev/null 2>&1 && { echo "$p"; return; }; done; die "apt knows none of: $*"; }
pkgs=(
  ca-certificates curl git unzip xz-utils jq procps less file openssh-client tzdata
  build-essential pkg-config libssl-dev
  python3 python3-pip python3-venv
  xvfb openbox x11-utils xdotool ffmpeg dbus-user-session at-spi2-core
  gnome-keyring python3-gi gir1.2-secret-1
  fontconfig fonts-liberation fonts-dejavu-core fonts-noto-color-emoji
  libnspr4 libnss3 libxcomposite1 libxdamage1 libxfixes3 libxrandr2 libgbm1 libxkbcommon0
  libcups2 libdrm2 libxshmfence1 libpango-1.0-0 libcairo2 libdbus-1-3 libxi6 libxext6 libx11-xcb1
  "$(pick libatk1.0-0t64 libatk1.0-0)" "$(pick libatk-bridge2.0-0t64 libatk-bridge2.0-0)"
  "$(pick libatspi2.0-0t64 libatspi2.0-0)" "$(pick libasound2t64 libasound2)"
  "$(pick libgtk-3-0t64 libgtk-3-0)"
)
"${SUDO[@]}" env DEBIAN_FRONTEND=noninteractive DEBCONF_NOWARNINGS=yes apt-get install -y -qq --no-install-recommends "${pkgs[@]}" >/dev/null
"${SUDO[@]}" apt-get clean
"${SUDO[@]}" rm -rf /var/lib/apt/lists/*

step "Node.js $NODE_MAJOR and pnpm"
dist="https://nodejs.org/dist/latest-v$NODE_MAJOR.x"
sums=$(fetch "$dist/SHASUMS256.txt")
tarball=$(awk -v a="linux-$ARCH.tar.xz" '$2 ~ a"$" {print $2}' <<<"$sums")
[ -n "$tarball" ] || die "no Node.js $NODE_MAJOR build for linux-$ARCH"
fetch "$dist/$tarball" -o "$TMPDIR/$tarball"
(cd "$TMPDIR" && grep " $tarball\$" <<<"$sums" | sha256sum -c --quiet -) || die "Node.js checksum mismatch"
rm -rf "$SHARE/node" && mkdir -p "$SHARE/node"
tar -xJf "$TMPDIR/$tarball" -C "$SHARE/node" --strip-components 1
for b in node npm npx corepack; do ln -sf "$SHARE/node/bin/$b" "$BIN/$b"; done
# Globals beside every other home binary, so codex and pnpm need no PATH line.
npm config set prefix "$HOME/.local" >/dev/null
npm install -g --silent pnpm @openai/codex >/dev/null
npm cache clean --force >/dev/null 2>&1
step "Rust"
[ -x "$HOME/.cargo/bin/rustup" ] || fetch https://sh.rustup.rs | sh -s -- -y -q --no-modify-path --profile minimal >/dev/null 2>&1
rustup -q component add clippy rustfmt >/dev/null 2>&1

step "GitHub CLI"
gh_tag=$(curl -fsSLI -o /dev/null -w '%{url_effective}' https://github.com/cli/cli/releases/latest | sed 's#.*/tag/##')
gh_ver=${gh_tag#v}
gh_file="gh_${gh_ver}_linux_${DEB}.tar.gz"
fetch "https://github.com/cli/cli/releases/download/$gh_tag/$gh_file" -o "$TMPDIR/$gh_file"
(cd "$TMPDIR" && fetch "https://github.com/cli/cli/releases/download/$gh_tag/gh_${gh_ver}_checksums.txt" \
  | grep " $gh_file\$" | sha256sum -c --quiet -) || die "gh checksum mismatch"
rm -rf "$SHARE/gh" && mkdir -p "$SHARE/gh"
tar -xzf "$TMPDIR/$gh_file" -C "$SHARE/gh" --strip-components 1
ln -sf "$SHARE/gh/bin/gh" "$BIN/gh"

step "Agents: Claude Code, pi, omp, fx, grok, OpenCode, Antigravity"
# Each vendor's own installer, the one Dray's install_agent runs, so each
# CLI's own updater knows how it was installed. Codex came with npm above.
# The installers see no /usr/local: boat's image carries its own copies there,
# root-owned, and pi's installer failed trying to remove its one. Ours win on
# PATH, dray-serve's included.
own() { env -u GROK_DEPLOYMENT_KEY PATH="$BIN:/usr/bin:/bin" "$@"; }
fetch https://claude.ai/install.sh | own bash >/dev/null
fetch https://pi.dev/install.sh | own sh >/dev/null
fetch https://omp.sh/install | own sh >/dev/null
fetch https://fx.sh/setup.sh | own bash >/dev/null
# GROK_DEPLOYMENT_KEY, unset above, would fetch an org's managed config.
fetch https://x.ai/cli/install.sh | own bash >/dev/null
# grok backs .bashrc up before adding its PATH line, whatever it held: on boat,
# the sandbox's own token.
rm -f "$HOME"/.bashrc.bak.[0-9]*
fetch https://opencode.ai/v2/install | own bash -s -- --no-modify-path >/dev/null
ln -sf "$HOME/.opencode/bin/opencode" "$BIN/opencode"
fetch https://antigravity.google/cli/install.sh | own bash -s -- --dir "$BIN" >/dev/null
for agent in claude codex pi omp fx grok opencode agy; do
  "$BIN/$agent" --version >/dev/null 2>&1 || die "$agent did not install into $BIN"
done

step "Bun"
# omp wants 1.4 or newer (#2296); Bun's own installer takes the newest.
fetch https://bun.sh/install | own bash >/dev/null
ln -sf "$HOME/.bun/bin/bun" "$BIN/bun"
case "$("$BIN/bun" --version)" in
  1.[4-9]* | 1.[1-9][0-9]* | [2-9]*) ;;
  *) die "bun $("$BIN/bun" --version) is older than 1.4" ;;
esac

# The keyring's default alias names the login keyring, which keyring.sh
# makes with no password at each start; omp waits on a locked or missing
# default (#2296, #2351).
mkdir -p "$HOME/.local/share/keyrings"
printf login >"$HOME/.local/share/keyrings/default"

step "Dray"
if [ -n "${DRAY_BIN_DIR:-}" ]; then
  install -m 755 "$DRAY_BIN_DIR/dray" "$DRAY_BIN_DIR/dray-serve" "$BIN/"
  dray skill install >/dev/null
else
  # DRAY_UPDATING skips the setup questions; the server is started below.
  fetch https://www.drayhq.com/install.sh | DRAY_UPDATING=1 DRAY_VERSION="${DRAY_VERSION:-}" sh >/dev/null
fi

step "Browser (Chrome for Testing)"
cft=$(fetch https://googlechromelabs.github.io/chrome-for-testing/last-known-good-versions-with-downloads.json)
chrome_url=$(jq -r --arg p "$CFT" '.channels.Stable.downloads.chrome[] | select(.platform == $p) | .url' <<<"$cft")
[ -n "$chrome_url" ] || die "no Chrome for Testing build for $CFT"
fetch "$chrome_url" -o "$TMPDIR/chrome.zip"
rm -rf "$SHARE/chrome" && mkdir -p "$SHARE/chrome"
unzip -q "$TMPDIR/chrome.zip" -d "$SHARE/chrome"
chrome="$SHARE/chrome/chrome-$CFT/chrome"
missing=$(ldd "$chrome" | awk '/not found/ {print $1}')
[ -z "$missing" ] || die "Chrome is missing libraries: $missing"
# Chrome's sandbox needs a setuid helper or user namespaces, and refuses root;
# a container often has neither, so it goes without where it must.
cat > "$BIN/google-chrome" <<EOF
#!/bin/sh
if [ "\$(id -u)" = 0 ] || ! unshare -Ur true 2>/dev/null; then set -- --no-sandbox "\$@"; fi
# No sign-in screen in front of the page under test, and no bars about flags.
exec "$chrome" --no-first-run --no-default-browser-check --test-type "\$@"
EOF
chmod 755 "$BIN/google-chrome"
ln -sf google-chrome "$BIN/chromium"

step "cua-driver (computer use)"
fetch https://cua.ai/driver/install.sh | CUA_DRIVER_RS_VERSION="${CUA_DRIVER_VERSION:-}" \
  bash -s -- --no-modify-path --no-connect --no-test >/dev/null
[ -x "$BIN/cua-driver" ] || die "cua-driver did not install into $BIN"

step "Wiring the computer MCP into Claude Code and Codex"
# The same `computer` server the agents use on boat, on this machine's desktop.
claude mcp remove -s user computer >/dev/null 2>&1 || true
claude mcp add -s user computer -e DISPLAY=:0 -- "$BIN/cua-driver" mcp >/dev/null
codex mcp remove computer >/dev/null 2>&1 || true
codex mcp add computer --env DISPLAY=:0 -- "$BIN/cua-driver" mcp >/dev/null

step "Shell setup"
for f in .profile .bashrc; do
  grep -qs '# dray-cloud' "$HOME/$f" && continue
  printf '\n# dray-cloud\n[ -x "$HOME/.local/bin/dray-cloud" ] && eval "$("$HOME/.local/bin/dray-cloud" env)"\n' >> "$HOME/$f"
done

step "The start-up helper"
cat > "$BIN/dray-cloud" <<'HELPER'
#!/usr/bin/env bash
# Starts this Dray Cloud machine's desktop and dray-serve, with or without
# systemd. Written by cloud-image.sh.
#
#   dray-cloud boot [--foreground]   start everything; --foreground stays up
#                                    and keeps it up, for an init-less machine
#   dray-cloud desktop               run the X desktop (systemd runs this)
#   dray-cloud wait-files            wait for the control plane's files
#   dray-cloud seal                  stop the server and clear what is this
#                                    machine's own, before saving the image
#   dray-cloud audit                 fail on any login, key or token left in
#                                    $HOME; seal runs it last
#   dray-cloud check                 say what runs
#   dray-cloud env                   the environment above, for a shell
set -u
SCREEN="__SCREEN__"
STATE="$HOME/.dray"

environment() {
  export PATH="$HOME/.local/bin:$HOME/.cargo/bin:$PATH"
  export DISPLAY=:0
  # systemd makes /run/user/<uid>; without it only root may.
  if [ -z "${XDG_RUNTIME_DIR:-}" ]; then
    XDG_RUNTIME_DIR=/run/user/$(id -u)
    [ -d "$XDG_RUNTIME_DIR" ] || [ "$(id -u)" = 0 ] || XDG_RUNTIME_DIR=/tmp/runtime-$(id -u)
    export XDG_RUNTIME_DIR
  fi
  # The session bus is how cua-driver reads a window's accessibility tree.
  export DBUS_SESSION_BUS_ADDRESS="unix:path=$XDG_RUNTIME_DIR/bus"
  # Claude Code refuses to skip permissions as root unless told it is boxed in.
  if [ "$(id -u)" = 0 ]; then export IS_SANDBOX=1; fi
}
environment

# Init alone is not enough: the user manager must answer (not on E2B).
systemd() { [ -d /run/systemd/system ] && systemctl --user show-environment >/dev/null 2>&1; }
x_up() { xdpyinfo >/dev/null 2>&1; }
# Boat's lightdm owns :0 and its autologin session owns the window manager,
# ending when that exits. An openbox started here in the second between
# lightdm writing the cookie and the session's own openbox ended the session,
# and lightdm put its login screen up on a new X server whose cookie no user
# holds (#2096). An Xvfb here would take :0 from it outright.
display_manager() { [ -d /run/systemd/system ] && systemctl is-enabled --quiet display-manager.service 2>/dev/null; }

desktop() {
  display_manager && exec sleep infinity
  if ! systemd && [ ! -S "$XDG_RUNTIME_DIR/bus" ]; then
    mkdir -p -m 700 "$XDG_RUNTIME_DIR"
    dbus-daemon --session --address="$DBUS_SESSION_BUS_ADDRESS" --nofork --nopidfile &
  fi
  if ! x_up; then
    rm -f /tmp/.X0-lock /tmp/.X11-unix/X0
    Xvfb :0 -screen 0 "${SCREEN}x24" -nolisten tcp -ac +extension RANDR &
    for _ in $(seq 50); do x_up && break; sleep 0.2; done
    x_up || { echo "the X server did not start" >&2; exit 1; }
  fi
  # Braced: a bare `|| openbox &` backgrounds the pgrep too, which ends at once
  # where a window manager already runs (boat's own desktop) and so ends this.
  pgrep -u "$(id -u)" -x openbox >/dev/null || { openbox & }
  # Any of them dying ends this, so systemd or the boot loop starts them again.
  if [ -n "$(jobs -p)" ]; then wait -n; exit 1; fi
  exec sleep infinity
}

# The control plane writes cloud.json and serve-token into every create, then
# names the machine they are for in cloud-machine. A server up first mints a
# token of its own and never reads the one written over it, so it waits — a
# minute at most, then starts regardless.
#
# Where the provider says which machine this is, only files marked for it
# count (#1856). A token or cloud.json already on the disk it started from, a
# project base's or a task's snapshot, is another machine's: whoever built
# that disk would hold this machine's token. The mark is written last, so
# once it names this machine both files are the ones just written.
IDENTITY="${DRAY_CLOUD_IDENTITY:-/etc/instabox/identity}"
files_mine() {
  [ -f "$STATE/cloud.json" ] && [ -f "$STATE/serve-token" ] || return 1
  local id; id=$(cat "$IDENTITY" 2>/dev/null)
  [ -n "$id" ] || return 0
  [ "$(cat "$STATE/cloud-machine" 2>/dev/null)" = "$id" ]
}
wait_files() {
  for _ in $(seq "${DRAY_CLOUD_WAIT:-60}"); do
    files_mine && return 0
    sleep 1
  done
  # Never written for this machine: the server mints its own token rather
  # than start on another machine's.
  files_mine || { [ -s "$IDENTITY" ] && rm -f "$STATE/serve-token" "$STATE/cloud.json" "$STATE/cloud-machine"; }
  return 0
}

# `dray server start` with no user manager. Where systemd is init but the
# user has no manager of its own (E2B), the CLI asks for linger and refuses,
# so the server is started detached here, as the CLI does with no systemd.
serve_start() {
  dray server status >/dev/null 2>&1 && return 0
  [ -d /run/systemd/system ] || { dray server start; return; }
  mkdir -p "$STATE"
  setsid "$HOME/.local/bin/dray-serve" >>"$STATE/server.log" 2>&1 </dev/null &
  for _ in $(seq 20); do [ -s "$STATE/serve-port" ] && return 0; sleep 0.5; done
}
# `dray server stop` answers success with no serve-port, the server left up.
serve_stop() {
  dray server stop >/dev/null 2>&1; pkill -x dray-serve
  for _ in $(seq 20); do pgrep -x dray-serve >/dev/null || break; sleep 0.5; done
  true
}

boot() {
  if systemd; then
    systemctl --user start dray-desktop dray
    return
  fi
  mkdir -p "$STATE"
  start_desktop() { setsid "$0" desktop >>"$STATE/desktop.log" 2>&1 </dev/null & desk=$!; }
  desk=
  x_up || start_desktop
  wait_files
  serve_start
  [ "${1:-}" = --foreground ] || return 0
  # Stands in for an init: brings back what dies, reaps what it adopts.
  trap 'serve_stop; exit 0' TERM INT
  while :; do
    sleep 5 & wait $!
    if [ -n "$desk" ] && ! kill -0 "$desk" 2>/dev/null; then start_desktop; fi
    serve_start
  done
}

seal() {
  # Stopped before anything goes: without serve-port nothing finds a detached
  # server again.
  if systemd; then systemctl --user stop dray; else serve_stop; fi || exit 1
  # A gh login made here would ride every machine; GitHub reaches a machine
  # through its own token alone (#1792). `bin` holds dray-serve's gh shim.
  # `relay`, `share-links` and `slack` hold the server's relay keys: kept, every machine
  # would share one public address, and its share links, and the keys behind them.
  rm -rf "$STATE/sessions" "$STATE/serve-token" "$STATE/cloud.json" "$STATE/cloud-machine" "$STATE/serve-port" "$STATE/dray.sock" \
    "$STATE/tunnel-url" "$STATE"/*.log "$HOME/.cache/dray-image" "$STATE/bin" "$HOME/.config/gh/hosts.yml" \
    "$STATE/relay" "$STATE/share-links" "$STATE/slack" "$HOME"/.*_history "$HOME/.lesshst" "$HOME"/.local/share/keyrings/*.keyring
  audit || { echo "Not sealed: remove the above, then seal again." >&2; exit 1; }
  echo "Sealed: the next boot starts with no sessions and waits for the control plane's files."
}

# Every machine is made from this disk, so a login left on it is everyone's.
audit() {
  local bad=0 f
  for f in .claude/.credentials.json .codex/auth.json .pi/agent/auth.json .omp/agent/agent.db .config/dray/keyring.json \
    .grok/auth.json .fx/auth.json \
    .local/share/opencode/auth.json .config/opencode/auth.json .gemini/antigravity-cli/antigravity-oauth-token \
    .config/gh/hosts.yml .git-credentials \
    .config/git/credentials .netrc .docker/config.json .dray/account.json .dray/org-link.json \
    .dray/credentials.json .dray/serve-token .dray/relay .dray/share-links .dray/slack; do
    [ -e "$HOME/$f" ] && { echo "found: ~/$f"; bad=1; }
  done
  # Claude Code keeps an API-key or OAuth login here beside its MCP list.
  if jq -e '.oauthAccount // .primaryApiKey' "$HOME/.claude.json" >/dev/null 2>&1; then
    echo "found: a login in ~/.claude.json"; bad=1
  fi
  # Toolchains and packages are skipped: their test fixtures carry sample keys.
  local skip=( \( -name node_modules -o -path "$HOME/.rustup" -o -path "$HOME/.nvm" -o -path "$HOME/.cargo/registry"
    -o -path "$HOME/.local/share/node" -o -path "$HOME/.local/share/chrome" -o -path "$HOME/.cache" -o -path "$HOME/.npm" -o -path "$HOME/.bun" \) -prune -o )
  while IFS= read -r f; do echo "found: $f"; bad=1; done < <(
    find "$HOME" "${skip[@]}" -type f \( -name 'id_*' ! -name '*.pub' -o -name '*.pem' -o -name '*.key' -o -name '.env' \
      -o -name '.env.*' -o -name '*_history' -o -name 'auth.json' -o -name '*credentials*' -o -name token \) -print)
  while IFS= read -r f; do echo "found a key or token in: $f"; bad=1; done < <(
    find "$HOME" "${skip[@]}" -type f -size -2M ! -path "$HOME/.local/bin/dray-cloud" -print0 \
      | xargs -0 -r grep -IlE -e '-----BEGIN ([A-Z]+ )?PRIVATE KEY-----' \
        -e 'sk-ant-[A-Za-z0-9_-]{20,}|sk-(proj-)?[A-Za-z0-9_-]{32,}|xai-[A-Za-z0-9]{32,}|AKIA[0-9A-Z]{16}' \
        -e 'gh[pousr]_[A-Za-z0-9]{30,}|github_pat_[A-Za-z0-9_]{30,}|_authToken=' \
        -e 'eyJ[A-Za-z0-9_-]{10,}\.eyJ[A-Za-z0-9_-]{10,}\.')
  [ "$bad" = 0 ] && echo "Audit: no logins, keys, tokens, .env files or shell history in $HOME."
  [ "$bad" = 0 ]
}

check() {
  x_up && echo "desktop: up on $DISPLAY" || echo "desktop: down"
  dray server status 2>&1 | head -n 1
  for t in git gh node pnpm bun cargo python3 claude codex pi omp fx grok opencode agy dray dray-serve cua-driver google-chrome; do
    printf '%-13s %s\n' "$t" "$(command -v "$t" || echo MISSING)"
  done
}

case "${1:-boot}" in
  boot) shift || true; boot "$@" ;;
  desktop) desktop ;;
  wait-files) wait_files ;;
  seal) seal ;;
  audit) audit ;;
  check) check ;;
  env)
    for v in PATH DISPLAY XDG_RUNTIME_DIR DBUS_SESSION_BUS_ADDRESS IS_SANDBOX; do
      [ -n "${!v:-}" ] && printf 'export %s=%q\n' "$v" "${!v}"
    done
    true ;;
  *) echo "usage: dray-cloud boot [--foreground] | desktop | wait-files | seal | audit | check | env" >&2; exit 2 ;;
esac
HELPER
sed -i "s/__SCREEN__/$SCREEN/" "$BIN/dray-cloud"
chmod 755 "$BIN/dray-cloud"

# systemd as init is not enough: the user's own manager has to answer too.
# E2B runs systemd but its sandbox user gets none (measured 2026-12-11:
# "Failed to connect to bus"), so that takes the no-systemd path.
user_systemd=0
if [ -d /run/systemd/system ]; then
  # Linger is what starts the user manager at boot, before anyone logs in.
  "${SUDO[@]}" loginctl enable-linger "$(id -un)" 2>/dev/null || true
  export XDG_RUNTIME_DIR="${XDG_RUNTIME_DIR:-/run/user/$(id -u)}"
  for _ in $(seq 20); do systemctl --user show-environment >/dev/null 2>&1 && { user_systemd=1; break; }; sleep 0.5; done
fi

if [ "$user_systemd" = 1 ]; then
  step "systemd user units"
  units="$HOME/.config/systemd/user"
  mkdir -p "$units/dray.service.d"
  cat > "$units/dray-desktop.service" <<UNIT
[Unit]
Description=Dray Cloud desktop (Xvfb and openbox on :0)

[Service]
ExecStart=$BIN/dray-cloud desktop
Restart=on-failure
RestartSec=2

[Install]
WantedBy=default.target
UNIT
  # What this machine adds to dray setup's own unit, which `dray server start`
  # writes.
  {
    printf '[Unit]\nWants=dray-desktop.service\nAfter=dray-desktop.service\n\n[Service]\n'
    printf 'Environment=DISPLAY=:0 DBUS_SESSION_BUS_ADDRESS=unix:path=%%t/bus\n'
    if [ "$(id -u)" = 0 ]; then printf 'Environment=IS_SANDBOX=1\n'; fi
  } > "$units/dray.service.d/desktop.conf"
  systemctl --user daemon-reload
  systemctl --user enable --now dray-desktop >/dev/null
  dray server start
  # After the start, which would read a server waiting on its files as one
  # that never came up. Applies from the next boot.
  printf '[Service]\nExecStartPre=%s wait-files\n' "$BIN/dray-cloud" > "$units/dray.service.d/cloud.conf"
  systemctl --user daemon-reload
else
  step "Starting (no systemd here: the start command is $BIN/dray-cloud boot --foreground)"
  eval "$("$BIN/dray-cloud" env)"
  mkdir -p "$HOME/.dray"
  setsid "$BIN/dray-cloud" desktop >>"$HOME/.dray/desktop.log" 2>&1 </dev/null &
  # systemd as init with no user manager (E2B): the CLI would ask for linger.
  if [ -d /run/systemd/system ]; then
    setsid "$BIN/dray-serve" >>"$HOME/.dray/server.log" 2>&1 </dev/null &
  else
    dray server start
  fi
fi

step "Checking"
for _ in $(seq 30); do [ -s "$HOME/.dray/serve-token" ] && break; sleep 1; done
[ -s "$HOME/.dray/serve-token" ] || die "the server never wrote its token"
dray session ls >/dev/null 2>&1 || die "the server does not answer"
"$BIN/dray-cloud" check
rm -rf "$TMPDIR"
step "Done. Run 'dray-cloud seal' last, before saving the disk."

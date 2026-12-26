#!/usr/bin/env bash
# Installs and opens the Linux packages as a reader would, each on a clean
# Ubuntu 22.04 of its own, and checks what an installed Dray has to do. The
# container is the scratch home: nothing of this machine's Dray is in reach.
#
#   smoke.sh <out> deb|appimage         <out> is build.sh's
#   smoke.sh <out> upgrade <old.deb>    the shipped app first, then this over it
#
# A screenshot and the logs land in <out>/smoke/<case>.
set -euo pipefail

if [ "${1:-}" != --inside ]; then
  out=$(cd "$1" && pwd) case=$2
  mkdir -p "$out/smoke/$case"
  old=()
  [ -z "${3:-}" ] || old=(-v "$(realpath "$3"):/old.deb:ro")
  # FUSE for the AppImage alone, to mount itself as it does on a desktop.
  fuse=()
  [ "$case" != appimage ] || fuse=(--device /dev/fuse --cap-add SYS_ADMIN --security-opt apparmor=unconfined)
  exec timeout 600 docker run --rm --init "${fuse[@]}" "${old[@]}" -v "$out:/out:ro" -v "$out/smoke/$case:/shots" \
    -v "$(realpath "$0"):/smoke.sh:ro" -e OWNER="$(id -u):$(id -g)" ubuntu:22.04 bash /smoke.sh --inside "$case"
fi
# Run on a real machine, the rest would install on it and stop its server.
[ -f /.dockerenv ] || { echo "--inside is for the container" >&2; exit 1; }

case=$2
export DEBIAN_FRONTEND=noninteractive DRAY_NO_ANALYTICS=1 DISPLAY=:99
home=$HOME/.dray
trap 'cp "$home/server.log" /shots/ 2>/dev/null || true; chown -R "$OWNER" /shots' EXIT
fail() { echo "FAILED: $*" >&2; tail -30 /shots/*.log >&2 || true; exit 1; }
ok() { echo "ok: $*"; }
tools() {
  apt-get install -y -qq --no-install-recommends xvfb x11-utils xdg-utils imagemagick procps openbox >/dev/null 2>&1
  Xvfb :99 -screen 0 1440x900x24 >/dev/null 2>&1 &
  sleep 1
  openbox >/dev/null 2>&1 &
}
# Waits up to $1 seconds for the rest to be true.
within() {
  local n=$(($1 * 2)); shift
  while ! "$@" >/dev/null 2>&1; do n=$((n - 1)); [ "$n" -gt 0 ] || return 1; sleep 0.5; done
}
# Not `grep -q`: it leaves at the first match, and pipefail then reads xwininfo's
# broken pipe as no window.
window() { xwininfo -root -tree | grep '"Dray"'; }
server() { sed -n 3p "$home/serve-port" 2>/dev/null; }
serving() { [ -n "$(server)" ] && kill -0 "$(server)"; }
another() { serving && [ "$(server)" != "$1" ]; }
stamp() { sed -n 2p "$home/serve-port"; }
# Whether dray:// links open the AppImage $1.
claims() { grep -qsF "$1" "$HOME/.local/share/applications/$(xdg-mime query default x-scheme-handler/dray)"; }
gone() { ! kill -0 "$1" 2>/dev/null; }

# Opens $2… and has it drawn, with a server beside it.
opens() {
  local name=$1; shift
  "$@" >"/shots/$name.log" 2>&1 &
  app=$!
  within 60 window || { import -window root "/shots/$name.png" || true; fail "$name drew no window"; }
  within 20 serving || fail "$name started no server"
  sleep 6
  import -window root "/shots/$name.png"
  ! grep -m3 'panicked at' "/shots/$name.log" "$home/server.log" >&2 || fail "$name panicked"
  ok "$name draws its window and has a server, $(readlink "/proc/$(server)/exe")"
}

# What holds however it was installed. $1 is what a server's binary ends in.
behaves() {
  local first; first=$(server)
  tr '\0' ' ' <"/proc/$first/cmdline" | grep -q -- '--serve' || fail "the server is not the app's own binary"
  dray_cli session ls >/shots/ls.log 2>&1 || fail "the CLI does not reach the server"
  ok "the CLI reaches it"
  kill "$first"
  within 10 gone "$first" || fail "the server ignored SIGTERM"
  within 20 another "$first" || fail "the app did not start the server again"
  ok "stopped by SIGTERM, and started again by the app"
  first=$(server)
  kill "$app"; within 10 gone "$app" || fail "the app ignored SIGTERM"
  sleep 3
  [ "$(server)" = "$first" ] && serving || fail "the server went with the app"
  ok "it outlives the app"
}

apt-get update -qq
case "$case" in
  deb)
    deb=$(ls /out/*.deb)
    # Its own Depends must bring everything: the tools come after.
    apt-get install -y -qq --no-install-recommends "$deb" >/dev/null 2>&1 || fail "apt could not install it"
    ! ldd /usr/bin/dray-app /usr/bin/dray-cli /usr/bin/dray-island | grep 'not found' || fail "a library is missing"
    dpkg --verify dray || fail "files differ from the package's sums"
    [ -s /usr/share/doc/dray/copyright ] || fail "no licences"
    tools
    [ "$(xdg-mime query default x-scheme-handler/dray)" = Dray.desktop ] || fail "nothing opens dray:// links"
    ok "installs, whole, and owns dray:// links"
    dray_cli() { dray-cli "$@"; }
    opens deb dray-app
    behaves
    opens link dray-app dray://settings
    ok "opens on a dray:// link"
    kill "$(server)"; kill "$app" 2>/dev/null || true
    apt-get remove -y -qq dray >/dev/null 2>&1
    [ ! -e /usr/bin/dray-app ] && [ -d "$home" ] || fail "removing it left the app, or took the home"
    [ ! -e /etc/apparmor.d/dray-browser ] && [ ! -e /usr/share/dray ] || fail "removing it left the engine's profile"
    ok "removes, and leaves ~/.dray"
    ;;
  appimage)
    image=/root/Dray.AppImage
    cp /out/*.AppImage "$image"
    # What any desktop has, and an AppImage may count on.
    apt-get install -y -qq --no-install-recommends libfontconfig1 libfreetype6 libx11-6 libx11-xcb1 libxcb1 \
      libwayland-client0 libasound2 libvulkan1 ca-certificates fonts-dejavu-core >/dev/null 2>&1
    tools
    "$image" --appimage-extract 'usr/bin/dray-cli' >/dev/null
    dray_cli() { /squashfs-root/usr/bin/dray-cli "$@"; }
    opens appimage "$image"
    behaves
    [ "$(grep -c '\.mount_' /proc/mounts)" = 1 ] || fail "the app's mount outlived it: $(grep '\.mount_' /proc/mounts)"
    ok "the app's own mount went with it"
    claims "$image" || fail "it does not open dray:// links"
    mkdir /root/moved && mv "$image" /root/moved/ && image=/root/moved/Dray.AppImage
    kill "$(server)"
    opens moved "$image"
    within 10 claims "$image" || fail "moved, it no longer opens dray:// links"
    ok "claims dray:// links, and again from another folder"
    ;;
  upgrade)
    apt-get install -y -qq --no-install-recommends /old.deb >/dev/null 2>&1 || fail "the old one did not install"
    tools
    opens old dray-app
    before=$(stamp) first=$(server) pick=$(cat "$home/serve-token")
    echo '{"kept":true}' >"$home/marker.json"
    # As the shipped app's own updater installs it, which brings in no package.
    dpkg -i "$(ls /out/*.deb)" >/shots/dpkg.log 2>&1 || fail "dpkg could not put it over the old one"
    ok "goes over the shipped app with dpkg alone"
    kill "$app" 2>/dev/null || true; within 10 gone "$app" || true
    pkill -f dray-island || true
    sleep 1
    [ "$(server)" = "$first" ] && serving || fail "the old server went before its work was done"
    dray_cli() { dray-cli "$@"; }
    opens new dray-app
    within 40 another "$first" || fail "the old server was never replaced"
    within 5 gone "$first" || fail "two servers on one home"
    [ "$(stamp)" != "$before" ] || fail "the server is still the old build"
    [ "$(cat "$home/serve-token")" = "$pick" ] && [ -f "$home/marker.json" ] || fail "~/.dray did not survive"
    ok "the old server ended once idle, one runs, ~/.dray is as it was"
    sleep 4
    import -window root /shots/new.png
    behaves
    ;;
  *) echo "no case $case" >&2; exit 1 ;;
esac

# Opens the login keyring on a sandbox with a password made here and kept
# nowhere, so an agent storing a key there never waits on an unlock prompt
# nobody can see (omp hung on one at startup). Run by dray-serve at start, in
# the session its agents inherit.
command -v gnome-keyring-daemon >/dev/null 2>&1 || exit 0
export XDG_RUNTIME_DIR="${XDG_RUNTIME_DIR:-/run/user/$(id -u)}"
export DBUS_SESSION_BUS_ADDRESS="${DBUS_SESSION_BUS_ADDRESS:-unix:path=$XDG_RUNTIME_DIR/bus}"
# No session bus, no secret service an agent could wait on.
bus="${DBUS_SESSION_BUS_ADDRESS#unix:path=}"
bus="${bus%%,*}"
[ -S "$bus" ] || exit 0
open() {
  busctl --user get-property org.freedesktop.secrets /org/freedesktop/secrets/aliases/default \
    org.freedesktop.Secret.Collection Locked 2>/dev/null | grep -q false
}
# Open already: a server restarted on a machine that kept its memory.
if ! open; then
  dir="$HOME/.local/share/keyrings"
  mkdir -p "$dir" || exit 1
  # A keyring from an earlier boot is sealed with a password nobody kept.
  rm -f "$dir"/*.keyring
  printf login >"$dir/default"
  head -c 32 /dev/urandom | base64 | tr -d '\n' |
    gnome-keyring-daemon --replace --unlock --components=secrets --daemonize >/dev/null
  for _ in $(seq 20); do open && break; sleep 0.25; done
fi
# What the sign-ins sandbox's keyring held, carried with its logins: omp keeps
# the key that opens its stored credentials there. Items replace their twins,
# so loading twice is harmless.
f="$HOME/.config/dray/keyring.json"
[ -s "$f" ] && python3 -c "$DRAY_KEYRING_PY" load "$f" >/dev/null
exit 0

# Gives a sandbox a login keyring with no password, so an agent storing a key
# there never waits on a prompt nobody can see (omp hung on one at startup,
# #2351). gnome-keyring keeps a keyring with no password unencrypted and opens
# it with no prompt, whichever daemon reads it after whichever boot. Run by
# dray-serve at start, in the session its agents inherit, and by the server
# that makes the sandbox, since a base can carry a dray-serve older than this.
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
# Answers at once, never showing a prompt: a keyring with a password is
# answered with a prompt's path, which nothing here opens.
unlock() {
  busctl --user call org.freedesktop.secrets /org/freedesktop/secrets org.freedesktop.Secret.Service \
    Unlock ao 1 /org/freedesktop/secrets/aliases/default >/dev/null 2>&1
  open
}
if ! open && ! unlock; then
  dir="$HOME/.local/share/keyrings"
  mkdir -p "$dir" || exit 1
  # A keyring with a password can only ever ask for it: an earlier keyring.sh
  # sealed one with a password it never kept.
  for f in "$dir"/*.keyring; do
    [ -f "$f" ] && [ "$(head -c 9 "$f")" != "[keyring]" ] && rm -f "$f"
  done
  [ -f "$dir/login.keyring" ] || {
    printf '[keyring]\ndisplay-name=Login\nctime=0\nmtime=0\nlock-on-idle=false\nlock-after=false\n' >"$dir/login.keyring"
    chmod 600 "$dir/login.keyring"
  }
  # Boat's own agent names a `default` keyring here at every boot and makes a
  # `Default_keyring`, so the alias names nothing and the first store asks
  # for a new keyring's password.
  printf login >"$dir/default"
  # A running daemon reads neither change; the next caller starts a fresh one
  # over D-Bus, which reads both.
  pkill -x gnome-keyring-d
  for _ in $(seq 20); do pgrep -x gnome-keyring-d >/dev/null || break; sleep 0.25; done
  for _ in $(seq 20); do unlock && break; sleep 0.25; done
fi
# What the sign-ins sandbox's keyring held, carried with its logins: omp keeps
# the key that opens its stored credentials there. Items replace their twins,
# so loading twice is harmless.
f="$HOME/.config/dray/keyring.json"
[ -s "$f" ] && python3 -c "$DRAY_KEYRING_PY" load "$f" >/dev/null
exit 0

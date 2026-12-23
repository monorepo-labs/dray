# Moves a GitHub sign-in the keyring holds into gh's own file, for Dray
# (#2413). gh prefers a keyring where a session bus answers, and a copy of
# this disk may have neither: Agent37 runs no systemd, so a fork of the
# sign-ins sandbox read "no oauth token" and no private repo cloned.
f="$HOME/.config/gh/hosts.yml"
if [ -f "$f" ] && ! grep -q oauth_token "$f"; then
  t=$(timeout 10 gh auth token -h github.com 2>/dev/null </dev/null) || t=
  # No bus here: one of its own, whose keyring daemon reads the disk's.
  [ -n "$t" ] || t=$(timeout 20 dbus-run-session -- gh auth token -h github.com 2>/dev/null </dev/null) || t=
  if [ -n "$t" ]; then
    printf '%s\n' "$t" | timeout 30 gh auth login -h github.com -p https --insecure-storage --with-token >/dev/null 2>&1
  fi
  unset t
fi
unset f

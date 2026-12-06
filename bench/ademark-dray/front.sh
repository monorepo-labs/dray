#!/bin/zsh
# Bring Dray to the front and confirm it is frontmost before any click or key.
# Prints the app pid; exits 1 if Dray is not frontmost after 3 s.
here=${0:A:h}
app=$(pgrep -f '^/Applications/Dray.app/Contents/MacOS/dray$' | head -1)
[ -z "$app" ] && { echo "dray app not running" >&2; exit 1; }
frontpid() { lsappinfo info -only pid "$(lsappinfo front)" | sed -n 's/.*pid = \([0-9]*\).*/\1/p'; }
[ "$(frontpid)" = "$app" ] || /tmp/ademark-run/activate $app
for i in $(seq 30); do
  [ "$(frontpid)" = "$app" ] && { echo "$app"; exit 0; }
  sleep 0.1
done
echo "dray $app not frontmost (front=$(frontpid))" >&2
exit 1

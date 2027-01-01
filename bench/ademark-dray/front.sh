#!/bin/zsh
# Bring Dray to the front and confirm it is frontmost before any click or key.
# Prints the app pid; exits 1 if Dray is not frontmost after 3 s. DRAY_APP picks a dev build (see run.ts).
here=${0:A:h}
want=${DRAY_APP:-/Applications/Dray.app/Contents/MacOS/dray}
app=$(ps -axo pid=,args= | while read -r p a; do [ "$a" = "$want" ] && { echo $p; break; }; done)
[ -z "$app" ] && { echo "dray app not running" >&2; exit 1; }
frontpid() { lsappinfo info -only pid "$(lsappinfo front)" | sed -n 's/.*pid = \([0-9]*\).*/\1/p'; }
[ "$(frontpid)" = "$app" ] || /tmp/ademark-run/activate $app
for i in $(seq 30); do
  [ "$(frontpid)" = "$app" ] && { echo "$app"; exit 0; }
  # A full-screen app sometimes keeps the front against activate; System Events still moves it.
  [ $i = 15 ] && osascript -e "tell application \"System Events\" to set frontmost of (first process whose unix id is $app) to true" >/dev/null 2>&1
  sleep 0.1
done
echo "dray $app not frontmost (front=$(frontpid))" >&2
exit 1

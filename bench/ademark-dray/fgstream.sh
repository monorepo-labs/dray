#!/bin/zsh
# fgstream.sh <seconds>: start a replay stream from the dev app's new-task composer and stay on it, tracking
# WebContent's memory while the reply streams on screen; a WebKit low-memory signal before and after splits
# garbage from what is held.
here=${0:A:h}
export DRAY_ENDPOINT=$HOME/.dray-worktrees/${here:h:h:t}/dray.sock
eval "$(zsh $here/devenv.sh)"
for id in $(env -u DRAY_SESSION_ID dray session ls --json --all | python3 -I -c "
import json,sys
print(' '.join(s['sessionId'] for s in json.load(sys.stdin) if not s['title'].startswith('seed') and s['status'] != 'in_progress'))"); do
  env -u DRAY_SESSION_ID dray session settle $id >/dev/null
done
zsh $here/ui.sh combo alt+1 >/dev/null
zsh $here/pause.sh 3 >/dev/null
notifyutil -p org.WebKit.lowMemory
zsh $here/pause.sh 5 >/dev/null
zsh $here/memtrack.sh 0
zsh $here/ui.sh combo cmd+n >/dev/null
zsh $here/pause.sh 2 >/dev/null
zsh $here/ui.sh text "replay:stream-1" >/dev/null
zsh $here/pause.sh 1 >/dev/null
zsh $here/ui.sh enter >/dev/null
zsh $here/memtrack.sh $1 20
zsh $here/front.sh >/dev/null && echo "still in front" || echo "lost the front"
notifyutil -p org.WebKit.lowMemory
zsh $here/pause.sh 5 >/dev/null
echo "after a low-memory signal:"
zsh $here/memtrack.sh 0

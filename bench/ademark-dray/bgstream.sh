#!/bin/zsh
# bgstream.sh <seconds>: with the dev app in front on its first thread, start a replay stream in a new
# session nobody opens (through the dev server's socket), and track WebContent's memory while it runs.
# A WebKit low-memory signal before and after splits garbage from what is held.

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
zsh $here/ui.sh click 700,733 >/dev/null
notifyutil -p org.WebKit.lowMemory
zsh $here/pause.sh 5 >/dev/null
env -u DRAY_SESSION_ID dray session new --no-worktree --project $HOME/arena/dray --title bg-stream "replay:stream-1" >/dev/null
zsh $here/memtrack.sh $1 20
zsh $here/front.sh >/dev/null && echo "still in front" || echo "lost the front"
notifyutil -p org.WebKit.lowMemory
zsh $here/pause.sh 5 >/dev/null
echo "after a low-memory signal:"
zsh $here/memtrack.sh 0

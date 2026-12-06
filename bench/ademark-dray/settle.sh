#!/bin/zsh
# Settle every benchmark thread in the arena project (no worktrees; transcripts stay, `dray session unsettle` undoes it).
for id in $(dray session ls --project $HOME/arena/dray --json | bun -e 'for (const s of JSON.parse(await Bun.stdin.text())) if (s.cwd === process.env.HOME + "/arena/dray") console.log(s.sessionId)'); do
  dray session settle $id >/dev/null || echo "failed $id"
done
dray session ls --project $HOME/arena/dray --json | bun -e 'console.log((JSON.parse(await Bun.stdin.text())).length, "left active")'

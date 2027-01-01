#!/bin/zsh
# One idle round on the release-mode dev app (devapp.sh), already launched on the bundle under test: open
# the first thread in the sidebar, then idle with the composer focused, a 5-minute WebKit memory trend,
# and one session streaming in another thread.
#   zsh round.sh <label>
# Needs `vite preview --port 14420` in apps/desktop, the replay server and seeded threads.
set -e
here=${0:A:h}
eval "$(zsh $here/devenv.sh)"
export PATH=$HOME/.bun/bin:$PATH LABEL=$1
zsh $here/ui.sh combo alt+1 >/dev/null
zsh $here/pause.sh 3 >/dev/null
zsh $here/ui.sh click 700,733 >/dev/null # the composer, where the pointer then rests
zsh $here/ui.sh shot $1-start >/dev/null
cd $here
bun run.ts idle $1-idle
bun run.ts trend $1-trend 10
bun run.ts working $1-working
bun run.ts trend $1-worktrend 3
zsh pause.sh 30 >/dev/null; bun run.ts trend $1-poststream 4

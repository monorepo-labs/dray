#!/bin/zsh
# One-time setup for run.ts: ADEMark at the pinned commit in /tmp/ademark-src/repo (helper built, replay patched),
# the arena at ~/arena/dray as a git repo pointed at the replay server, and the activator front.sh uses.
# Afterwards: attach ~/arena/dray as a project in Dray (composer → project picker → Attach project → Enter path),
# then start the replay server:
#   cd /tmp/ademark-src/repo && bun bench/replay/server.ts --port 8787 --sessions bench/replay/sessions --log /tmp/ademark-run/replay.jsonl
set -e
here=${0:A:h}
commit=1623569
src=/tmp/ademark-src
mkdir -p $src /tmp/ademark-run
if [ ! -x $src/repo/bench/native/bin/ademark-native ]; then
  gh api repos/zqkra/ademark/tarball/16235699400cbf4cb65aa389b7b0a44baf95093b > $src/ademark.tgz
  mkdir -p $src/repo && tar xzf $src/ademark.tgz -C $src/repo --strip-components 1
  patch -d $src/repo -p0 < $here/replay-device-tag.patch
  bash $src/repo/bench/native/build.sh
fi
swiftc -O $here/activate.swift -o /tmp/ademark-run/activate
swiftc -O $here/pixdiff.swift -o /tmp/ademark-run/pixdiff
if [ ! -d $HOME/arena/dray ]; then
  mkdir -p $HOME/arena && cp -R $src/repo/arena $HOME/arena/dray
  git -C $HOME/arena/dray init -q -b main
  git -C $HOME/arena/dray add -A
  git -C $HOME/arena/dray -c user.name=ademark -c user.email=ademark@example.invalid commit -qm arena
fi
mkdir -p $HOME/arena/dray/.claude
printf '{"env":{"ANTHROPIC_BASE_URL":"http://127.0.0.1:8787"}}\n' > $HOME/arena/dray/.claude/settings.local.json
echo "ready: $src/repo (ADEMark $commit), $HOME/arena/dray"

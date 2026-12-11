#!/bin/bash
# One step of a Boat base build, for Dray (#1861). Usage: run.sh <step>
# Runs $DRAY_CMD in the project's clone, ~/dray/<name>, with the build's env
# vars in its environment, and leaves ~/.cache/dray-base/<step>.status, done
# or failed, with the output beside it. Seal deletes the folder, so neither
# the output nor anything it printed is on the disk the base keeps.
set -u
step=$1
dir=$HOME/.cache/dray-base
mkdir -p "$dir"
rm -f "$dir/$step.status"
# No terminal answers a prompt here: pnpm, for one, aborts a modules purge it
# would ask about rather than go ahead, unless told it runs in CI.
export CI=true
if cd "$HOME/dray/${DRAY_REPO#*/}" && bash -lc "$DRAY_CMD" >"$dir/$step.log" 2>&1; then
  echo done >"$dir/$step.status"
else
  echo failed >"$dir/$step.status"
fi

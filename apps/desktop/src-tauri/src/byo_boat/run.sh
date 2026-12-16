#!/bin/bash
# One step of a Boat base build, for Dray (#1861). Usage: run.sh <step>
# Runs $DRAY_CMD in the project's clone, ~/dray/<name>, with the build's env
# vars in its environment, and leaves ~/.cache/dray-base/<step>.status, done,
# failed or oom, with the output beside it. Seal deletes the folder, so neither
# the output nor anything it printed is on the disk the base keeps.
set -u
step=$1
dir=$HOME/.cache/dray-base
mkdir -p "$dir"
rm -f "$dir/$step.status"
# No terminal answers a prompt here: pnpm, for one, aborts a modules purge it
# would ask about rather than go ahead, unless told it runs in CI.
export CI=true
# The kernel's OOM kills so far, where sudo may read its log: a compiler
# killed under cargo or gradle exits their parent with its own code, not 137.
oom_kills() { sudo -n dmesg 2>/dev/null | grep -c 'Out of memory: Killed process'; }
before=$(oom_kills)
if cd "$HOME/dray/${DRAY_REPO#*/}" && bash -lc "$DRAY_CMD" >"$dir/$step.log" 2>&1; then
  echo done >"$dir/$step.status"
else
  code=$?
  after=$(oom_kills)
  # oom tells Dray to move the sandbox up a size and run the step again.
  if [ "$code" = 137 ] || [ "${after:-0}" -gt "${before:-0}" ] || grep -q 'signal: 9, SIGKILL' "$dir/$step.log"; then
    echo oom >"$dir/$step.status"
  else
    echo failed >"$dir/$step.status"
  fi
fi

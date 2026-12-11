#!/bin/bash
# Makes Dray's machine image on a stock sandbox, for Dray (#1861): a provider
# that shares no image of Dray's gets one built in the reader's own account,
# once, by Dray's own cloud-image.sh, then sealed and saved there. Leaves
# ~/.cache/dray-prepare/status, done or failed, with the output beside it.
set -u
dir=$HOME/.cache/dray-prepare
mkdir -p "$dir"
rm -f "$dir/status"
if bash "$dir/cloud-image.sh" >"$dir/log" 2>&1; then
  echo done >"$dir/status"
else
  echo failed >"$dir/status"
fi

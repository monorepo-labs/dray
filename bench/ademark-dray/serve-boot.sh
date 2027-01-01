#!/bin/zsh
# What a true cold start would add: the released server's boot, from exec to writing serve-port, in a scratch home.
# A1 here cannot stop the owner's launchd server (it runs the session driving this benchmark), so this is measured apart.
# The scratch server has its own DRAY_HOME and socket, never touches launchd, and is stopped right after.
out=${0:A:h}/results/rows.jsonl
for rep in 1 2 3 4 5; do
  home=/tmp/ademark-run/serve-home-$rep
  rm -rf $home; mkdir -p $home
  t0=$(perl -MTime::HiRes=time -e 'printf "%.0f", time*1000')
  DRAY_HOME=$home DRAY_NO_ANALYTICS=1 /Applications/Dray.app/Contents/MacOS/dray --serve >$home/out.log 2>&1 &
  pid=$!
  ms=null
  for i in $(seq 600); do
    if [ -s $home/serve-port ]; then ms=$(( $(perl -MTime::HiRes=time -e 'printf "%.0f", time*1000') - t0 )); break; fi
    sleep 0.01
  done
  kill -TERM $pid 2>/dev/null; wait $pid 2>/dev/null
  echo "{\"t\":\"$(date -u +%FT%TZ)\",\"test\":\"serve-boot\",\"rep\":$rep,\"value\":$ms,\"unit\":\"ms\"}" | tee -a $out
done

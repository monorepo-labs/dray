#!/bin/zsh
# Run the release-profile dev build that `tauri dev --release` left in target/release, against the production bundle
# `vite preview --port 14420` serves. Its devUrl is baked in, so no tauri CLI is needed to relaunch it. Capped at 2 h.
#   zsh devapp.sh start | stop
src=${0:A:h}/../../apps/desktop/src-tauri
case $1 in
  start)
    cd ${src:A} && exec perl -e 'alarm 7200; exec @ARGV' target/release/dray >/tmp/ademark-run/devapp.log 2>&1 ;;
  stop)
    pid=$(ps -axo pid=,args= | awk '$2=="target/release/dray" && NF==2 {print $1}')
    [ -n "$pid" ] && kill -TERM $pid
    for i in $(seq 100); do ps -p $pid >/dev/null 2>&1 || break; sleep 0.1; done
    ps -axo pid=,args= | grep -c '[t]arget/release/dray' ;;
esac

#!/bin/zsh
# Wait until a UTC time (HH:MM:SS) or for N seconds, capped at 20 minutes.
if [[ $1 == *:* ]]; then
  target=$(date -u -j -f %H:%M:%S "$1" +%s); now=$(date -u +%s); n=$((target - now))
else
  n=$1
fi
(( n > 1200 )) && n=1200
for i in $(seq 1 $n); do sleep 1; done
date -u +%H:%M:%S

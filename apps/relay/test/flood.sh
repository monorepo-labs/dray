#!/usr/bin/env bash
# A flood of stalled visitors at one server, from many addresses, on a local
# relay reached over loopback (127.0.0.0/8, each address its own source):
#
#   flood.sh HOST PORT CA TOKEN_FILE [SECONDS]
#
# A phone from 127.0.0.1 stays up throughout, pinging every 25s, and proves
# its address after a minute. Then 100 addresses (127.0.1.x) open stubborn
# visitors that finish TLS and send nothing, 25 a second for SECONDS (default
# 120), while 127.0.0.1 and a fresh 127.0.0.250 each reconnect once a second
# as a phone would. Prints each reconnect, the relay's stream count every 5s,
# and what got through.
set -uo pipefail
here=$(dirname "$0")
host=$1 port=$2 ca=$3 token=$4 secs=${5:-120}
out=${OUT:-/tmp/rt/flood}
mkdir -p "$out"
hold() { python3 -I -B "$here/hold.py" "$host" "$@" --port "$port" --connect 127.0.0.1 --ca "$ca" --token-file "$token"; }
status() { curl -s --cacert "$ca" --resolve "relay.localhost:$port:127.0.0.1" "https://relay.localhost:$port/status"; }

hold phone --from 127.0.0.1 --every 25 --max $((secs + 90)) > "$out/phone.log" 2>&1 &
echo "phone up; proving 127.0.0.1 for 65s"
sleep 65

end=$((SECONDS + secs))
(while [ $SECONDS -lt $end ]; do hold tls --stubborn --count 100 --from 127.0.1.1-127.0.1.100 > /dev/null 2>&1 & sleep 4; done) &
for who in 127.0.0.1 127.0.0.250; do
  (while [ $SECONDS -lt $end ]; do hold once --from "$who" 2>&1 | grep ' conn ' ; sleep 1; done) > "$out/probe-$who.log" &
done
(while [ $SECONDS -lt $end ]; do echo "$(date +%H:%M:%S) $(status)"; sleep 5; done) > "$out/status.log" &
sleep "$secs"
sleep 20
for who in 127.0.0.1 127.0.0.250; do
  f="$out/probe-$who.log"
  echo "$who reconnects: $(grep -c ', ok$' "$f") ok, $(grep -vc ', ok$' "$f") refused"
done
echo "streams: $(cut -d' ' -f2- "$out/status.log" | tr '\n' ' ')"
echo "phone: $(grep -c answered "$out/phone.log") live_state calls answered, $(grep stopped "$out/phone.log" | grep -vc 'still up') drops"

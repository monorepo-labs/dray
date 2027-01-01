#!/bin/zsh
# Wait until no child of Dray's server uses over 3 % CPU (every stream ended). Capped at 300 s.
server=$(ps -axo pid=,args= | awk '$2=="/Applications/Dray.app/Contents/MacOS/dray" && $3=="--serve" {print $1}')
for i in $(seq 60); do
  busy=$(ps -axo ppid=,%cpu= | awk -v s=$server '$1==s && $2>3' | wc -l | tr -d ' ')
  [ "$busy" = 0 ] && { echo "idle after $((i * 5)) s"; exit 0; }
  sleep 5
done
echo "still busy after 300 s"
exit 1

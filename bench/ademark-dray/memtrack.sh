#!/bin/zsh
# memtrack.sh <seconds> [step]: WebContent's footprint split (WebKit Malloc, graphics, total) every `step` s,
# with the page's DOM node count when the diagnostic bundle is loaded. Run after `eval "$(zsh devenv.sh)"`.
wc=$(ps -o pid=,comm= -p $DRAY_ROOTS | awk '/WebContent/{print $1}')
step=${2:-20}
for i in $(seq 0 $step $1); do
  f=$(footprint $wc 2>/dev/null)
  total=$(echo "$f" | awk '/Footprint:/{print $(NF-4), $(NF-3)}')
  malloc=$(echo "$f" | awk '$0 ~ /WebKit Malloc$/ {print $1, $2; exit}')
  gfx=$(echo "$f" | awk '$0 ~ /\(graphics\)$/ && /Owned/ {print $1, $2; exit}')
  nodes=$(tail -1 /tmp/ademark-run/diag.jsonl 2>/dev/null | python3 -I -c 'import json,sys; print(json.loads(sys.stdin.read()).get("nodes","-"))' 2>/dev/null)
  echo "$(date -u +%T) total $total  malloc $malloc  gfx $gfx  nodes $nodes"
  [ $i -lt $1 ] && zsh ${0:A:h}/pause.sh $step >/dev/null
done

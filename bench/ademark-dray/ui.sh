#!/bin/zsh
# Drive Dray for setup steps. Every click or key first brings Dray to the front and confirms it.
#   ui.sh click X,Y        window points
#   ui.sh combo cmd+n
#   ui.sh text "hello"
#   ui.sh enter
#   ui.sh shot name        -> /tmp/ademark-run/name.png at window-point scale
here=${0:A:h}
N=/tmp/ademark-src/repo/bench/native/bin/ademark-native
P=$(zsh $here/front.sh) || exit 1
case $1 in
  click) $N click --pid $P --at $2 ;;
  combo) $N keys --pid $P --combo $2 ;;
  text) $N keys --pid $P --text "$2" ;;
  enter) $N keys --pid $P --enter ;;
  shot) f=/tmp/ademark-run/$2.png; $N screenshot --pid $P --out $f >/dev/null &&
        w=$(sips -g pixelWidth $f | awk '/pixelWidth/{print $2}') && sips --resampleWidth $((w / 2)) $f >/dev/null && echo $f ;;
esac

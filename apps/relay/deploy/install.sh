#!/usr/bin/env bash
# Installs or upgrades the relay on a VPS, run there with sudo from a
# directory holding the release binary (`dray-relay`) and this folder's
# `dray-relay.service`:
#
#   sudo ./install.sh relay.drayhq.com
#
# Needs /etc/dray-relay/zerossl.env (ZEROSSL_EAB_KID, ZEROSSL_EAB_HMAC_KEY).
# Writes /etc/dray-relay/relay.env on first install, with RELAY_ZONE and a
# named key in RELAY_KEYS (`name:key,…`, add more by hand) so a contributor's
# server is named in the logs; anyone may attach without one. A later run
# leaves it alone. Opens no port: 80 and 443 must already be allowed.
set -euo pipefail
zone=${1:?usage: install.sh <zone, e.g. relay.drayhq.com>}
here=$(cd "$(dirname "$0")" && pwd)

id -u dray-relay >/dev/null 2>&1 || useradd --system --no-create-home --shell /usr/sbin/nologin dray-relay
install -d -m 0700 -o root -g root /etc/dray-relay
test -f /etc/dray-relay/zerossl.env || { echo "missing /etc/dray-relay/zerossl.env" >&2; exit 1; }
if [ ! -f /etc/dray-relay/relay.env ]; then
  umask 077
  key() { head -c 24 /dev/urandom | base64 | tr -d '/+='; }
  printf 'RELAY_ZONE=%s\nRELAY_KEYS=yogesh:%s\n' "$zone" "$(key)" > /etc/dray-relay/relay.env
  echo "wrote /etc/dray-relay/relay.env with a key for yogesh"
fi
install -m 0755 "$here/dray-relay" /usr/local/bin/dray-relay.new
mv /usr/local/bin/dray-relay.new /usr/local/bin/dray-relay
install -m 0644 "$here/dray-relay.service" /etc/systemd/system/dray-relay.service
systemctl daemon-reload
systemctl enable dray-relay >/dev/null
systemctl restart dray-relay
systemctl --no-pager --lines=0 status dray-relay | head -3

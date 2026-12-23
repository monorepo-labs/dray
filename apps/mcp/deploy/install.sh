#!/usr/bin/env bash
# Installs or upgrades the MCP service on a plain Ubuntu box, run there with
# sudo from a directory holding the release binary (`dray-mcp`) and this
# folder's `dray-mcp.service`:
#
#   sudo ./install.sh mcp.drayhq.com [site, https://www.drayhq.com if unsaid]
#
# The first run writes /etc/dray-mcp/mcp.env, root-only, with a fresh
# MCP_SERVICE_SECRET, which the site needs too. A later run leaves it alone,
# and puts the old binary back if the new one won't run. Asks nothing, never
# prints the secret, and touches neither SSH nor the firewall: 80 and 443 must
# already be open.
set -euo pipefail
name=${1:?usage: sudo ./install.sh <name, e.g. mcp.drayhq.com> [site]}
site=${2:-https://www.drayhq.com}
here=$(cd "$(dirname "$0")" && pwd)
bin=/usr/local/bin/dray-mcp
conf=/etc/dray-mcp/mcp.env
cert=/var/lib/dray-mcp/mcp-cert.pem
stop() { echo "$*" >&2; exit 1; }

[ "$(id -u)" = 0 ] || stop "run it with sudo"
[[ $name =~ ^[a-z0-9-]+(\.[a-z0-9-]+)+$ ]] || stop "$name isn't a name like mcp.drayhq.com"
[ -f "$here/dray-mcp.service" ] || stop "dray-mcp.service isn't beside this script"
chmod +x "$here/dray-mcp" 2>/dev/null || stop "the dray-mcp binary isn't beside this script"
# Built for another processor or a newer Ubuntu, it says so here, before
# anything has changed.
version=$("$here/dray-mcp" --version) || stop "that binary doesn't run on this machine"
if [ -f "$conf" ] && ! grep -qx "MCP_ORIGIN=https://$name" "$conf"; then
  stop "$conf is for another name; change MCP_ORIGIN there first"
fi
if [ -f "$conf" ] && [ -n "${2:-}" ] && ! grep -qx "DRAY_SITE=$site" "$conf"; then
  stop "$conf names another site; change DRAY_SITE there first"
fi

id -u dray-mcp >/dev/null 2>&1 || useradd --system --no-create-home --shell /usr/sbin/nologin dray-mcp
install -d -m 0700 -o root -g root /etc/dray-mcp
if [ ! -f "$conf" ]; then
  secret=$(head -c 32 /dev/urandom | od -An -tx1 | tr -d ' \n')
  (umask 077 && printf 'MCP_ORIGIN=https://%s\nDRAY_SITE=%s\nMCP_SERVICE_SECRET=%s\n' "$name" "$site" "$secret" > "$conf.new")
  mv "$conf.new" "$conf"
  echo "wrote $conf. The site needs its MCP_SERVICE_SECRET too."
fi
[ ! -f "$bin" ] || cp -p "$bin" "$bin.old"
install -m 0755 "$here/dray-mcp" "$bin.new"
mv "$bin.new" "$bin"
install -m 0644 "$here/dray-mcp.service" /etc/systemd/system/dray-mcp.service
systemctl daemon-reload
systemctl enable --quiet dray-mcp

# Up means port 80 answers for this very start of it.
up() {
  systemctl restart dray-mcp
  for _ in $(seq 20); do
    sleep 0.5
    if systemctl is-active --quiet dray-mcp &&
      (exec 3<>/dev/tcp/127.0.0.1/80 && printf 'GET /healthz HTTP/1.0\r\n\r\n' >&3 && grep -q '^ok' <&3) 2>/dev/null; then
      return 0
    fi
  done
  return 1
}
if ! up; then
  journalctl -u dray-mcp -n 5 --no-pager -o cat >&2
  [ -f "$bin.old" ] || stop "$version didn't start"
  mv "$bin.old" "$bin"
  up || stop "$version didn't start, and neither does the one before it"
  stop "$version didn't start, so the one before it is back"
fi
echo "$version is running"
for _ in $(seq 60); do
  if [ -f "$cert" ]; then
    echo "it has its certificate: try curl https://$name/health"
    exit 0
  fi
  sleep 1
done
echo "no certificate yet. It keeps trying, and can only get one once $name"
echo "points at this machine and port 80 is open: journalctl -u dray-mcp"

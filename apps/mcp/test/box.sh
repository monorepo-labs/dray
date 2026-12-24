#!/usr/bin/env bash
# deploy/install.sh on a stand-in box: a systemd Ubuntu in Docker, on a network
# with no way out, with Pebble, Let's Encrypt's own test CA, in its place.
# First `cargo build --release` in apps/mcp.
#
#   box.sh up      the box, Pebble and its DNS, which names nothing yet
#   box.sh test    installs, points the DNS, and checks each step (about 2 min)
#   box.sh down    all of it gone
set -euo pipefail
here=$(cd "$(dirname "$0")/.." && pwd)
name=mcp.test
net=mcp-box
in_box() { docker exec -i mcp-box "$@"; }
dns() { in_box curl -sf -d "$2" "http://mcp-box-dns:8055/$1" >/dev/null; }
ok() { echo "ok    $*"; }
bad() { echo "WRONG $*"; in_box journalctl -u dray-mcp -n 15 --no-pager -o cat; exit 1; }
check() { local what=$1; shift; if "$@"; then ok "$what"; else bad "$what"; fi; }
served() { in_box curl -s --max-time 5 --cacert /root/ca.pem --resolve "$name:443:127.0.0.1" "https://$name$1"; }
wait_for() { for _ in $(seq "$1"); do if "${@:2}" >/dev/null 2>&1; then return 0; fi; sleep 1; done; return 1; }
serial() { in_box sh -c "echo | openssl s_client -connect 127.0.0.1:443 -servername $name 2>/dev/null | openssl x509 -noout -serial"; }
pid() { in_box systemctl show -p MainPID --value dray-mcp; }

case ${1:-} in
up)
  docker build -q -t mcp-box - <<'IMAGE' >/dev/null
FROM ubuntu:24.04
RUN apt-get update -q && apt-get install -yq --no-install-recommends systemd systemd-sysv ca-certificates curl openssl >/dev/null
CMD ["/sbin/init"]
IMAGE
  docker network create --internal "$net" >/dev/null
  docker run -d --name mcp-box-dns --network "$net" ghcr.io/letsencrypt/pebble-challtestsrv:latest -defaultIPv4 "" -defaultIPv6 "" >/dev/null
  docker create --name mcp-box-ca --network "$net" --network-alias pebble -e PEBBLE_VA_NOSLEEP=1 \
    ghcr.io/letsencrypt/pebble:latest -config /box.json -dnsserver mcp-box-dns:8053 >/dev/null
  config=$(mktemp)
  docker cp mcp-box-ca:/test/config/pebble-config.json - | tar -xO | sed 's/"httpPort": 5002/"httpPort": 80/' > "$config"
  chmod 644 "$config" && docker cp -q "$config" mcp-box-ca:/box.json && rm "$config"
  docker start mcp-box-ca >/dev/null
  docker run -d --name mcp-box --network "$net" --privileged --tmpfs /run --tmpfs /run/lock mcp-box >/dev/null
  ;;
test)
  in_box mkdir -p /root/new
  docker cp -q "$here/target/release/dray-mcp" mcp-box:/root/new/dray-mcp
  docker cp -q "$here/deploy/." mcp-box:/root/new/
  docker cp mcp-box-ca:/test/certs/pebble.minica.pem - | in_box tar -xO | in_box sh -c 'cat > /root/pebble.pem && chmod 644 /root/pebble.pem && cp /root/pebble.pem /etc/pebble.pem'

  said=$(in_box /root/new/install.sh "$name")
  check "it installs and runs before its name exists" grep -q "is running" <<<"$said"
  check "and says it has no certificate yet" grep -q "no certificate yet" <<<"$said"
  secret=$(in_box sed -n 's/^MCP_SERVICE_SECRET=//p' /etc/dray-mcp/mcp.env)
  check "the secret is 32 bytes" test ${#secret} = 64
  check "and is never printed" bash -c '! grep -q "$1" <<<"$2"' _ "$secret" "$said"
  check "its file is root's alone" test "$(in_box stat -c '%U %a' /etc/dray-mcp/mcp.env)" = "root 600"
  check "it runs as its own user" test "$(in_box ps -o user= -p "$(pid)")" = dray-mcp
  check "443 hangs up without a certificate" bash -c '! docker exec mcp-box curl -sk --max-time 3 https://127.0.0.1/health'

  in_box sh -c 'printf "ACME_LETSENCRYPT_DIRECTORY=https://pebble:14000/dir\nACME_ROOT_CERT=/etc/pebble.pem\n" >> /etc/dray-mcp/mcp.env'
  dns add-a "{\"host\":\"$name.\",\"addresses\":[\"$(docker inspect -f '{{range .NetworkSettings.Networks}}{{.IPAddress}}{{end}}' mcp-box)\"]}"
  said=$(in_box /root/new/install.sh "$name")
  check "with its name pointed at it, it gets a certificate" grep -q "has its certificate" <<<"$said"
  check "a second run keeps the secret" test "$(in_box sed -n 's/^MCP_SERVICE_SECRET=//p' /etc/dray-mcp/mcp.env)" = "$secret"
  in_box curl -sfk https://pebble:15000/roots/0 | in_box sh -c 'cat > /root/ca.pem'
  check "443 serves under it" test "$(served /health)" = ok
  check "/ says how to connect" grep -q "remote MCP server: https://$name$" <<<"$(served /)"
  check "/mcp says how to connect" grep -q "remote MCP server: https://$name/mcp$" <<<"$(served /mcp)"
  check "port 80 only sends on to https" grep -qi "location: https://$name/mcp" <<<"$(in_box curl -si http://127.0.0.1/mcp)"
  check "the key is the service's alone" test "$(in_box stat -c '%U %a' /var/lib/dray-mcp/mcp-key.pem)" = "dray-mcp 600"

  was=$(serial)
  in_box systemctl restart dray-mcp; sleep 1
  check "a restart serves the same certificate at once" test "$(serial)" = "$was"
  in_box sh -c 'kill -9 $(systemctl show -p MainPID --value dray-mcp)'
  check "killed, it comes back" wait_for 10 served /health
  in_box sh -c 'rm /var/lib/dray-mcp/* && systemctl restart dray-mcp'
  check "its state lost, it gets another" wait_for 40 served /health

  in_box sh -c 'printf "#!/bin/sh\n[ \"\$1\" = --version ] && echo dray-mcp broken || exit 1\n" > /root/new/dray-mcp'
  if said=$(in_box /root/new/install.sh "$name" 2>&1); then bad "a broken upgrade passed"; fi
  check "an upgrade that won't start is undone" grep -q "the one before it is back" <<<"$said"
  check "and the old one serves" test "$(served /health)" = ok
  in_box sh -c 'printf nonsense > /root/new/dray-mcp'
  before=$(pid)
  if in_box /root/new/install.sh "$name" >/dev/null 2>&1; then bad "a file that isn't a program passed"; fi
  check "one that can't run here changes nothing" test "$(pid)" = "$before"
  check "nothing it logged holds the secret" bash -c '! docker exec mcp-box journalctl -u dray-mcp --no-pager | grep -q "$1"' _ "$secret"
  ;;
down)
  docker rm -f mcp-box mcp-box-ca mcp-box-dns >/dev/null 2>&1 || true
  docker network rm "$net" >/dev/null 2>&1 || true
  docker rmi mcp-box >/dev/null 2>&1 || true
  ;;
*) sed -n '2,9s/^# \?//p' "$0"; exit 2 ;;
esac

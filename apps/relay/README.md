# Dray relay

Remote access and public links for every Dray server, in place of opentunnel
(#1669). A phone or another Mac reaches a `dray-serve` at a stable address,
through one small service of ours, which sees nothing but ciphertext. It runs
on a VPS, at `relay.drayhq.com`, and every server uses it unless told
otherwise.

**A public link (`dray share`) is one more server to the relay**: its own
Ed25519 key in `<DRAY_HOME>/share-links/<session>-<port>/`, its own bridge
and certificate, its own `<id>.relay.drayhq.com`, so nothing here tells it
from Remote access. Its name is in CT logs like any other, so `dray-serve`
checks a key the link carries (`?dray=…`, then a cookie) inside the TLS it
ends, and the host alone reaches nothing. A settled session's link names go
back to a pool under a fresh key, and a server that has shared keeps one
certified there, so a new link usually costs no certificate and no wait:
certificates grow with links open at once, not links ever made. Putting
`relay.drayhq.com` on the Public Suffix List would also make Let's
Encrypt's 50 a week count per server rather than for all of drayhq.com: a
later option, not done.

## How it works

```
phone ──TLS──▶ relay :443 ───────────┐   routes by SNI, reads nothing else
                                     │
dray-serve ◀──── bridge WebSocket ───┘   one per server, dialled out by it
   │
   └─ ends the phone's TLS with its own key, then the serve wire as ever
```

- **Each server keeps one WebSocket open to the relay**, the bridge, at
  `wss://relay.drayhq.com/v1/bridge?key=…`. Both ends ping every 10s and give
  up after 30s of silence (opentunnel: 15s and 45s). A dropped bridge comes
  back after a jittered backoff from 250ms to 8s (opentunnel: 30s), at once on
  a network change or when the relay says it is restarting (`drain`).
- **A server's address is one name**, `<id>.relay.drayhq.com`, port 443. The
  id is a hash of the server's Ed25519 key, proved by signing the relay's
  challenge on every attach, so nothing is registered anywhere: the server's
  keys in `<DRAY_HOME>/relay/` are its identity, and the address follows them.
- **A visitor's TLS is routed, never ended.** On 443 the relay reads the
  ClientHello's SNI, finds the bridge for that id and carries the bytes over
  it, the hello included. `dray-serve` ends TLS with a key that never leaves
  it, so the token in the client's hello, and everything after it, is
  unreadable to the relay and its host. The serve wire's own token auth passes
  through untouched. Only the zone's own name, `relay.drayhq.com`, ends TLS
  here, under the relay's own certificate: the bridge and `/healthz`.
- **A visitor arriving while its server reconnects is held** up to 10s rather
  than refused, so a client's retry lands the moment the bridge is back.
- **Streams have their own flow control**: 256 KiB of credit each way, handed
  back in 64 KiB steps, so one slow visitor fills its own window and never
  stalls the bridge or another visitor.
- **Nothing to lose.** Bridges live in memory, and a restart costs every
  server one reconnect; the newest attach for an id wins. The state directory
  holds the ACME accounts and the relay's own certificate, a cache: lost, they
  are made again.

The wire is in [crates/dray-relay](../../crates/dray-relay/src/lib.rs), shared
with `dray-serve`'s side, [relay.rs](../desktop/src-tauri/src/relay.rs).

### Certificates

A server sends a CSR for exactly its name over its authenticated bridge and
keeps the key. The relay checks the CSR names that server and nothing else,
then orders the certificate over **ACME HTTP-01, answered on its own port
80**: [ZeroSSL](https://zerossl.com) first, through an EAB-bound account with
no published rate limits, and **Let's Encrypt** if ZeroSSL fails or stalls
(2½ minutes per CA). The relay's own certificate comes the same way. Each is
renewed once a third of its life is left. Measured: about 20s per certificate
from ZeroSSL.

HTTP-01 is why addresses are one label: it issues no wildcards. It is also
why there is no DNS token: the zone is two static records, `relay` and
`*.relay`, both pointing at the VPS, so moving hosts is a DNS change. Compared
with opentunnel, which issues wildcards over DNS-01 through a Cloudflare token
for its whole zone and sweeps the TXT records it leaves behind, there is no
DNS write at all. What we give up is opentunnel's secret route label: a
server's id is in certificate-transparency logs. The 256-bit token is what
keeps strangers out, and it always was.

Let's Encrypt's limit is 50 new certificates a week per registered domain
(drayhq.com, shared with the site), so it is only ever the backup. Putting
`relay.drayhq.com` on the Public Suffix List would make that limit per server.

### Trust

The relay never holds a server token or a server's TLS key, and cannot read
the traffic it carries. It does answer HTTP-01 for every name under the zone,
so whoever runs it could get a certificate for a server's name: the power any
host of a domain has over it, and opentunnel's operator over theirs. Issuance
is public in CT logs. A CAA record on `relay.drayhq.com` naming the relay's
two ACME accounts (`accounturi=`) would keep anyone else from issuing.

Any Dray server may attach, which is what [Limits](#limits) are for. A relay
URL may still carry a named key from `RELAY_KEYS` (`?key=…`), so a
contributor's server is named in the logs rather than `public`, and is not
metered on attach; logs never print the key. `RELAY_CLOSED=1` takes named keys
alone, the way back to a contributors-only relay. A server refused for good
(`not_allowed`: closed relay, blocklist) stops its bridge and says so on the
This Mac row; Remote access tries again once a minute.

Anyone can now serve a page at `<id>.relay.drayhq.com` with a valid
certificate, as on any tunnel service. Nothing on drayhq.com is at risk from
that: its cookies are host-only, so a page under the relay never sees them.
Abuse is answered with the blocklist below, and `relay.drayhq.com` on the
Public Suffix List would make browsers treat each server as its own site.

## Limits

Sized for the box (2 vCPU, 3.7 GB, 500 Mbps), in
[limits.rs](src/limits.rs) and [issuer.rs](src/issuer.rs). All in memory, so a
restart forgives everyone. An IPv6 address counts by its /64.

| What | Limit | Against |
|---|---|---|
| Connections on 443, all together | 40,000 | file descriptors (65,536) |
| Connections from one address not yet a visitor or a bridge | 32 (each step 10s at most) | connections that never finish arriving |
| Connections on 80, all together | 4,096 (each 10s at most) | memory, file descriptors |
| Connections on 80 from one address | 64 | one host taking them all |
| Bridges, all together | 15,000 | memory, ~100 KB each |
| Bridges from one address | 100 | one host filling the relay |
| Attaches from one address | 60 at once, then 1 a second | reconnect loops, scans for ids |
| Attaches by one server | 20 at once, then 1 every 3s | a server in a loop |
| New visitors from one address | 60 at once, then 2 a second | connection floods |
| Visitors from one address at once | 64 | holding streams open |
| New visitors to one server | 200 at once, then 10 a second, bar its proven addresses | floods aimed at one server |
| Visitors on one server at once | 256; a proven address takes the youngest unproven one's slot | the same |
| A visitor routed to a server, to finish TLS | 15s to its first application-data record | stalled handshakes holding a server's slots |
| A visitor whose server has closed, to close too | 5s | visitors ignoring the close, which held a slot for good |
| A visitor with no byte moving either way | 5 minutes | dead and abandoned sockets |
| Bytes through one server, both ways | 8 MB/s (64 Mbit/s), 16 MB burst | eight servers taking the whole link |
| Certificates for one server | 5 a day | a broken server |
| Certificates for one address | 20 a day | farming certificates with fresh ids |
| Certificates, all together | 1,200 an hour, 16 at once | the CAs' patience on switch-over day |

A refused attach answers `rate_limited` or `full`, and the server backs off
and tries again. A refused visitor is closed. Named keys skip the attach
limits only.

**A server's address is public** (CT logs; a scanner finds a new one within
a minute), so its 256 slots must not be something a stranger can hold. The
relay can't read a token, so it goes by time
([guard.rs](src/guard.rs)):

- Every client pings within 25s (iOS and Android every 25s, the app and
  piped ports every 15s), so 5 minutes of silence is only ever a suspended or
  vanished client, which reconnects once back. Bytes either way count, so a
  long download with the phone sending nothing is never cut.
- Every server closes a connection that has not passed its token within
  ~20s of TLS (`ADMIT` twice in serve.rs), and before this a visitor could
  ignore that close and keep the slot: the relay passed the server's FIN on
  and waited for the visitor's. It now gets 5s.
- So a stream up 60s and not closed by its server holds the token. Its
  address is **proven** for that server for a day (32 kept per server). A
  proven address skips the server's 10-a-second arrival budget, which a flood
  from many addresses drains, and finds a slot even when the server is full,
  by ending its youngest unproven stream. A flood can't become proven, so it
  can't lock out a phone or Mac that has connected from that address before.

A phone on an address new to the server (a fresh mobile IP) still shares
the arrival budget with everyone else during a flood. Measured on a local
relay with [flood.sh](test/flood.sh): see the PR.

**Blocklist**: one server id or IP address per line in
`/var/lib/dray-relay/blocked` (`#` for comments), read again within 30s of an
edit. A blocked address is dropped at accept; a blocked id is refused on
attach and to visitors.

## Logs

One logfmt line per event on stdout, kept by journald
(`journalctl -u dray-relay`):

```
bridge.attach  id key version peer session replaced
bridge.drop    id session reason after_s streams     reason: silent 30s, read: …, closed by server, replaced…
bridge.refused peer reason                           bad_signature, not_allowed, blocked, rate_limited, full, draining…
visitor.close  id conn peer up down after_s held_ms known proven [reason]
                                                     known: a proven address; proven: this stream proved it
                                                     reason: handshake_timeout, linger_timeout, idle_timeout, evicted…
visitor.miss   id peer waited_ms                     no bridge within the 10s hold
visitor.refused peer reason [sni]                    rate_limited_ip/_server, too_many_streams…, blocked
blocked.loaded entries
cert.issued / cert.failed  id after_ms [reason]     a server's certificate
acme.issued / acme.failed  ca name [reason]         per CA tried
cert.own_issued / own.installed                     the relay's own
relay.start / relay.drain / relay.fatal
```

`dray-serve` logs its side as `[tunnel relay <time>] …` in its server log:
connecting, connected (id, relay instance, address), dropped (after how long,
why, next try), network changes and probes, certificates.

`https://relay.drayhq.com/healthz` answers `ok`; `/status` counts bridges and
streams, naming nobody.

## Choosing a relay

Every server uses `wss://relay.drayhq.com/`. Another relay, a test one or this
one with a named key, is named by either:

- `DRAY_RELAY=wss://…` in the server's environment, or
- the same URL as the first line of `<DRAY_HOME>/relay-url` — `~/.dray/relay-url`
  for a release, which is the way for a Mac, whose launchd server gets no
  environment of yours.

Then Remote access off and on (`dray server tunnel off && dray server tunnel
on`), or restart the server. Public links take the relay named when each is
made. Deleting `<DRAY_HOME>/relay/` gives the server a new id, and a new
address; deleting `<DRAY_HOME>/share-links/` does that for its links. The word
`opentunnel`, once the way back to it, now means this relay: OpenTunnel is
gone from Dray.

## Switching everyone over

The release that makes the relay the default changes every server's address,
so it tells readers to pair again with a full-window highlight. Its entry for
CHANGELOG.md, under that release's `### New`, ready to paste in the release
commit (a section lands only there, since the site publishes whatever the file
holds the moment it merges):

```markdown
- **Reconnect your phone and other Macs. Remote access is now more reliable and faster.**
  Each server has a new address. Scan its pairing code again on your phone,
  and add it again on your other Macs.
  ![](changelog/relay-reconnect.png)
  <!-- highlight: desktop · required if remote-access · otherwise: Remote access is now more reliable and faster · otherwise image: changelog/relay-faster.png · action: Open Servers settings → settings/servers -->
```

A reader whose machine has Remote access on gets it first on What's New,
across the page, marked Action needed, so it reads as something to do before a
word is read. Anyone else, with nothing to reconnect, gets a plain card titled
"Remote access is now more reliable and faster", its own picture, and no
action. The app reads that off its own server's switch as the page opens
(`settle` in apps/desktop/src/lib/changelog.ts). The pictures are drawn in
[whatsNewIllustrations.tsx](../desktop/src/demo/whatsNewIllustrations.tsx) and
already sit in `apps/web/public/changelog/` as `relay-reconnect.png` and
`relay-faster.png`, copies of `relay-link-white.png` and
`relay-comeback-white.png` from `apps/desktop/demo/whats-new/`. The off card's times are the silent-drop test on the
deployed relay, the mean of every run: 19.1s for opentunnel and 1.9s for the
relay, shown as about 20 and 2.

## Deploy

On any Linux VPS with 80 and 443 open (today an OVH box in Warsaw,
57.128.243.153, `ssh relay-vps`):

1. **DNS**: `relay.drayhq.com` and `*.relay.drayhq.com`, A records to the box,
   DNS only (never proxied: a proxy would end the TLS that must end in the
   server). A short TTL, 300s or less, keeps a move quick.
2. **Secrets**: `/etc/dray-relay/zerossl.env`, root-only, with
   `ZEROSSL_EAB_KID` and `ZEROSSL_EAB_HMAC_KEY` from ZeroSSL's developer page.
3. **Install or upgrade**: build `cargo build --release` here, copy
   `target/release/dray-relay` and [deploy/](deploy/) to the box, and run
   `sudo ./install.sh relay.drayhq.com` there. It makes the `dray-relay`
   user, writes `/etc/dray-relay/relay.env` on first run (`RELAY_ZONE`, and
   `RELAY_KEYS` with a key for yogesh; add `name:key` pairs by hand), and
   installs [dray-relay.service](deploy/dray-relay.service): ports 443 and 80
   through `CAP_NET_BIND_SERVICE` alone, state in `/var/lib/dray-relay`,
   restarted always, enabled at boot. An upgrade restarts it, which drains:
   every server reconnects within about a second.
4. **Check**: `curl https://relay.drayhq.com/healthz`, then
   `journalctl -u dray-relay` for `own.installed`, and `bridge.attach` and
   `cert.issued` once a server is on it.

**Moving hosts**: install on the new box, switch the two DNS records, stop the
old one. Its drain sends every server back at once, and they resolve the name
again and land on the new box: same addresses, same server certificates, no
re-pairing. Copying `/var/lib/dray-relay` across keeps the ACME accounts and
the relay's own certificate; without it, the new box orders a fresh one as
DNS reaches it. Measured in the PR: the bridge back on the new host 10ms after
the old one drained, no fresh connection failing.

**Regions later**: bridges live in one process's memory, so two hosts must
not share a name. A region is its own host and zone
(`<id>.eu.relay.drayhq.com`), the server choosing one by URL; nothing in the
wire changes.

The relay's own certificate and its ACME orders are
[crates/dray-certs](../../crates/dray-certs/src/lib.rs), shared with the MCP
service: a change there is a change to both.

Test-only settings: `RELAY_DEV_CA` (a local CA in place of ACME),
`HTTPS_PORT`/`HTTP_PORT`, `RELAY_PUBLIC_PORT`, `RELAY_STATE_DIR`,
`RELAY_INSTANCE`, `ACME_ZEROSSL_DIRECTORY`, `ACME_LETSENCRYPT_DIRECTORY`,
`ACME_ROOT_CERT`, `RELAY_NO_LETSENCRYPT=1`, `RELAY_CLOSED=1`. `ACME_EMAIL` sets
the accounts' contact.

## Testing

`cargo test` here and in `crates/dray-relay`. End to end on Linux, with sudo:
[test/](test/) holds a network namespace for the server
([netns.sh](test/netns.sh)), a probe that opens a fresh connection through
the relay every second the way a phone reconnects ([probe.py](test/probe.py)),
drops stamped into a log ([scenario.sh](test/scenario.sh)), and the timings
read back ([recovery.py](test/recovery.py)).

Slots: [hold.py](test/hold.py) opens visitors that stop at a chosen stage
(nothing sent, the hello alone, TLS, the token) and prints how long each
was held; `--stubborn` ignores the server's close, as a flood would, and
`phone` pings with `live_state` every 25s the way the apps do. Against the
deployed relay, one address is enough for the timeouts; a flood from many
addresses wants a local relay, which [flood.sh](test/flood.sh) drives over
loopback.

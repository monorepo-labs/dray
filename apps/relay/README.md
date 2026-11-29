# Dray relay

Remote access for Dray servers without opentunnel (#1669). A phone or another
Mac reaches a `dray-serve` at a stable address, through one small service of
ours, which sees nothing but ciphertext. It runs on a VPS, at
`relay.drayhq.com`.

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

Only contributors may attach: the relay URL carries a key from `RELAY_KEYS`,
one per person so one can be revoked alone. Logs name the person, never the
key. A server whose key is refused (`not_allowed`) stops its bridge and says
so on the This Mac row; Remote access tries again once a minute.

## Logs

One logfmt line per event on stdout, kept by journald
(`journalctl -u dray-relay`):

```
bridge.attach  id key version peer session replaced
bridge.drop    id session reason after_s streams     reason: silent 30s, read: …, closed by server, replaced…
bridge.refused peer reason                           bad_signature, not_allowed, draining, attach_timeout
visitor.close  id conn peer up down after_s held_ms [reason]
visitor.miss   id peer waited_ms                     no bridge within the 10s hold
visitor.refused peer reason [sni]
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

## Turning it on for a server

While opentunnel stays the default, a server uses the relay when either names
one:

- `DRAY_RELAY=wss://relay.drayhq.com/?key=<your key>` in its environment, or
- the same URL as the first line of `<DRAY_HOME>/relay-url` — `~/.dray/relay-url`
  for a release, which is the way for a Mac, whose launchd server gets no
  environment of yours.

Then Remote access off and on (`dray server tunnel off && dray server tunnel
on`), or restart the server. The address changes, so pair the phone again.
Deleting the file and toggling again goes back to opentunnel. Deleting
`<DRAY_HOME>/relay/` gives the server a new id, and a new address.

## Switching everyone over

The release that makes the relay the default changes every server's address,
so it tells readers to pair again with a full-window highlight. Its entry for
CHANGELOG.md, under that release's `### New`, ready to paste (it stays out of
the file until then, since the site publishes whatever is there):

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
[whatsNewIllustrations.tsx](../desktop/src/demo/whatsNewIllustrations.tsx);
copy them from `apps/desktop/demo/whats-new/` to `apps/web/public/changelog/`:
`relay-link-white.png` as `relay-reconnect.png`, and `relay-comeback-white.png`
as `relay-faster.png`. The off card's times are the silent-drop test from the
PR, 11.8s and 4.0s rounded; measure again on the deployed relay before the
release and redraw if they moved.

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

Test-only settings: `RELAY_DEV_CA` (a local CA in place of ACME),
`HTTPS_PORT`/`HTTP_PORT`, `RELAY_PUBLIC_PORT`, `RELAY_STATE_DIR`,
`RELAY_INSTANCE`, `ACME_ZEROSSL_DIRECTORY`, `ACME_LETSENCRYPT_DIRECTORY`,
`ACME_ROOT_CERT`, `RELAY_NO_LETSENCRYPT=1`, `RELAY_OPEN=1`. `ACME_EMAIL` sets
the accounts' contact.

## Testing

`cargo test` here and in `crates/dray-relay`. End to end on Linux, with sudo:
[test/](test/) holds a network namespace for the server
([netns.sh](test/netns.sh)), a probe that opens a fresh connection through
the relay every second the way a phone reconnects ([probe.py](test/probe.py)),
drops stamped into a log ([scenario.sh](test/scenario.sh)), and the timings
read back ([recovery.py](test/recovery.py)).

# dray-mcp

`mcp.drayhq.com`: one MCP address for every Dray server a person has. The
design, and what it can and can't see, is *One address for everyone* in
[MCP-PLAN.md](../desktop/MCP-PLAN.md).

An assistant posts to `https://mcp.drayhq.com`, or to `/mcp` on it, the first
address people were given, with a token from drayhq.com. Each names itself in
its guide, its 401 and its metadata, since clients compare the address they
were given with the one named back. The service asks
the site which servers that token reaches ([site.rs](src/site.rs)), picks the
one a call is about or asks them all for a list ([router.rs](src/router.rs)),
and passes it down the line each server dialled in on
([lines.rs](src/lines.rs)). What crosses that line is `crates/dray-mcp`, which
the server is built with too.

**Nothing that passes may be written down**: no file, no database, no log line
about a call. Errors are counted by kind alone ([health.rs](src/health.rs)).

| Setting | |
|---|---|
| `MCP_ORIGIN` | This service's own address, as the site has it. An `https` one is served on 443 and 80, under a certificate of its own for that name. |
| `DRAY_SITE` | The site, `https://www.drayhq.com`. |
| `MCP_SERVICE_SECRET` | Shared with the site, so only this may ask for permits. |
| `DRAY_MCP_LISTEN` | Speak plain HTTP here instead. `127.0.0.1:48080` when unset and `MCP_ORIGIN` is `http`. |

## Certificate

TLS ends in this process, so no host or proxy reads what passes.
[crates/dray-certs](../../crates/dray-certs/src/lib.rs), which the relay uses
too, orders the certificate from Let's Encrypt, answers its check on port 80,
and renews it once a third of its life is left. No account or key is needed
first; with `ZEROSSL_EAB_KID` and `ZEROSSL_EAB_HMAC_KEY` set it asks ZeroSSL
before. Without a certificate it hangs up on 443 and keeps trying, 30 seconds
to 10 minutes apart.

## Deploy

On a plain Ubuntu of its own with 80 and 443 open. **Not the relay's box**: the
relay promises to read nothing, and this reads. In order, with the yes each
step needs in the plan's *Going live*:

1. **DNS**: an A record to the box, DNS only.
2. **Install or upgrade**: from here, on an Ubuntu no newer than the box's,

   ```bash
   cargo build --release
   ssh <box> mkdir -p dray-mcp
   scp target/release/dray-mcp deploy/* <box>:dray-mcp/
   ssh <box> sudo dray-mcp/install.sh mcp.drayhq.com
   ```

   It asks nothing, so a key-only login is enough. The first run makes the
   secret, in `/etc/dray-mcp/mcp.env`, root-only, and never prints it. An
   upgrade keeps it, and puts the old binary back if the new one won't start.
   Servers dial back within seconds.
3. **Check**: `curl https://mcp.drayhq.com/health` says `ok`.

`journalctl -u dray-mcp` has starts, certificates and an hourly count of
errors by kind, never a call. Core files and swap are off for it, so what
passes never reaches the disk that way either.

**Taking it off**: `sudo systemctl disable --now dray-mcp`.

One address may hold 1,024 connections that have yet to sign in. Signed-in
calls aren't counted by address, since one cloud assistant's users share a few.
In all it holds 40,000 servers' lines, past which a new server is told to try
again, and 8,192 other connections. An idle caller is hung up on after 10
seconds.

**What the box takes** (2 vCPU, 4 GB, loaded from one address 90 ms away,
2026-12-23): 20,000 lines held with none lost, at about 17 KB each, and calls
no slower for them. Calls level off near 2,300 a second. Up to 200 at once are
as quick as one; at 500, 95 in 100 are back within 0.3 s; at 1,500 within 2 s;
at 3,000 within 9 s. It slows rather than fails: 5 calls were lost of 23,000 at
6,000 at once. That was before the cap on one address, which now closes what
one sends past 1,024 new connections at once.

## On one machine

Run the site with `MCP_ORIGIN=http://127.0.0.1:48080` and a
`MCP_SERVICE_SECRET` on a scratch database, this with the same two and
`DRAY_SITE=http://localhost:3000`, and a debug `dray-serve` with
`DRAY_ACCOUNT_URL=http://localhost:3000`, linked with `dray login`. `cargo
test` here needs none of that.

`cargo run --release --example load` finds how many servers and calls one
takes, standing in for the site, the servers and the assistants
([load.rs](examples/load.rs)).

[test/box.sh](test/box.sh) tries the install on a stand-in box: a systemd
Ubuntu in Docker, with Pebble as the CA and nothing reaching the internet.

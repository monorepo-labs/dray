# Tear models: the relay

Model tests for Dray's blind relay, run by [Tear](https://github.com/anomalyco/tear).
One Rust host crate, two tests:

- **`pump`**: both ends of a bridge's streams (`crates/dray-relay`): `Streams`
  and `pump` on each side, the apps on each socket, and a wire that routes frames
  the way both bridge loops do (controls first, data in order). Actions open
  streams, write 1 B to 300 KB, half-close, pause and resume a reader, reset from
  either end, and drop the bridge. Checks: every byte arrives in order and once,
  nothing extra, everything written arrives while a reader reads, a close
  arrives after the last byte, a reset ends both pumps, a stream both apps closed
  ends `Ok` with the right counts, and no stream is left in either map.
- **`relay`**: the relay in-process (`apps/relay`): its real port-443 listener on
  loopback TCP, `bridge::serve` over an in-memory WebSocket, the guard and the
  limits, on a paused tokio clock. Two stand-in servers sign the challenge and
  pump each visitor to an app the test drives. Actions attach (newest wins),
  close, vanish (silent socket), visit, send and half-close from either end,
  reset, drop a visitor, drain, and wait 1 to 305 s. Checks: a visitor reaches
  its server's newest bridge, bytes arrive in order and once both ways, a
  close reaches the server, a held visitor is routed once its server attaches
  and dropped within HOLD otherwise, LINGER ends a stream whose server closed,
  drain reaches every bridge, and after IDLE every stream is gone and every
  per-address slot is given back.

The relay is a binary crate, so its modules are compiled in by `#[path]`, and
its root (`Relay`, `Keys`) comes from its own `main.rs` through `build.rs`. No
relay logic is copied.

## Run

From this folder, with the Tear CLI from `tear/node_modules` (`bun install` in `tear/`):

```sh
../node_modules/.bin/tear test Cargo.toml --test pump --runs 500
../node_modules/.bin/tear test Cargo.toml --test relay --runs 300
../node_modules/.bin/tear test Cargo.toml --test pump --plant-bug    # window frames lost: caught
../node_modules/.bin/tear test Cargo.toml --test relay --plant-bug   # end frames ignored: caught
cargo test repro                                                     # the finding below, without Tear
```

`--masks run` turns the known bug below from a skip into a failure.

## Findings

### A reset doesn't stop a pump parked on its own socket (`reset-misses-parked-read`)

`Streams::reset` and `reset_all` say the pump "stops both ways". They close the
stream's credit and drop its inbound queue, which wakes a pump only where it
waits on the bridge. `pump`'s up half acquires credit *before* it reads its
socket, so it sits in `read` holding the permit; its down half finishes on the
far side's `end`, or sits in `write_all` to an app that isn't reading. Reset in
either state and the pump runs on, the stream gone from the map but its task,
socket and buffers alive until the app writes or closes.

Shrunk (pump model): open; the relay-side app writes 1 byte and half-closes;
the server side resets the stream. The server's pump never ends.

```sh
../node_modules/.bin/tear test Cargo.toml --test pump --masks run \
  --replay tpbt1_VFBCVAEB1vbgYTnIFL8EAAABAAAAAQACAAAAEgAAAAIBAgAAEgAAADEAAAACAQIABTEAAAArAAAAAgECAAkrAF1JvbE
```

`cargo test repro` shows it on the crate alone: `end`, then `reset`, and the
pump is still running an hour later (virtual clock).

Where it lands: the relay's own `carry` already drops the pump on a cut ("a
visitor that reads nothing can leave it parked in a write no reset would
wake") and its guard ends the rest within LINGER or IDLE, so the relay is
covered. `dray-serve` (`relay.rs`) is not: it runs `tokio::join!(pump, serve)`
per visitor and relies on `ResetAll` to end every pump when a bridge drops. A
visitor that half-closed, then a relay reset (guard cut, eviction) or a bridge
drop, leaves that visitor's task, TLS session and upstream connection open on
the server until the upstream writes or closes. dray-serve's own websocket
usually does close soon after, so in practice it is a slow leak rather than
something a user sees; nothing on screen changes.

## Known flake in the `relay` model

Visitors are real loopback TCP and the relay's clock is paused, so the kernel's
own timers still run on real time. Visitors set `nodelay`, or Nagle held a
second small write for a delayed ACK that a virtual minute never reached. One
trial in a 341-trial run at `--max-steps 30` still failed `visitor-bytes-delivered`
with a 40 KB send, and its token passed on replay: treat a failure there as
unconfirmed until `--twice` reproduces it.

## What Tear doesn't drive here

- **dray-serve's side (`apps/desktop/src-tauri/src/relay.rs`)**: reconnect
  backoff, drain, certificates. It lives in the desktop crate and reaches
  `store`, `settings` and the rest, so this crate stands in for it instead.
- **Eviction and proving**: a proven visitor takes an unproven slot only with a
  server at 256 streams, past what a trial opens.
- **The throttle** (8 MB/s per server): trials move kilobytes.
- **TLS on the relay's own name, ACME, the blocklist file**: not stateful in
  the ways above, and covered by the relay's own tests.

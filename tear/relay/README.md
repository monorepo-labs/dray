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
cargo test regression                                                # the finding below, without Tear
```

## Findings

### A reset didn't stop a pump parked on its own socket (fixed in #2129)

`Streams::reset` and `reset_all` closed the stream's credit and dropped its
inbound queue, which woke a pump only where it waited on the bridge. A pump
whose up half sat reading its own socket, with its down half done or writing
to an app that wasn't reading, ran on after the reset. On `dray-serve` that
kept a reset visitor's task, TLS session and upstream connection open.

Shrunk: open; the relay-side app writes 1 byte and half-closes; the server
side resets the stream. The `pump` model now fails this as `reset-ends-pumps`,
and `cargo test regression` checks it on the crate alone:

```sh
../node_modules/.bin/tear test Cargo.toml --test pump \
  --replay tpbt1_VFBCVAEB1vbgYTnIFL8EAAABAAAAAQACAAAAEgAAAAIBAgAAEgAAADEAAAACAQIABTEAAAArAAAAAgECAAkrAF1JvbE
```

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

# BYO sandbox models (Tear)

Tear model tests for task machines on the reader's own provider
(`apps/desktop/src-tauri/src/byo_boat/`), Boat, Instabox, Agent37 and E2B.
They drive the app's real code (`boat_start_machine`, `watch`, `boat_wake`,
`boat_drop`, `delete`, `stopped`) against the app's own provider fake
(`byo_boat/fakes.rs`, included by path). A proxy sits between the two to take
the provider away or hold a call. A stand-in answers for each machine's
dray-serve. Each host process gets its own `DRAY_HOME` under the temp dir.

```sh
cd tear/byo-boat
../node_modules/.bin/tear test Cargo.toml --runs 30          # every test
../node_modules/.bin/tear test Cargo.toml machines-e2b       # one
```

- `machines-<provider>`: turns, settle, the minute's `watch`, wake, drop,
  delete, the provider's own stop, outages, in rounds of two. `--plant-bug`
  makes `watch` skip its pass.
- `start-cut-<provider>`: `boat_start_machine` with this server stopping
  after N provider calls (an update's restart, a quit, a crash).
- `start-outage-<provider>`: the same with the provider unreachable from
  call N on. `--plant-bug` drops the row a start leaves.

A cut stops the start alone: what the app does in tasks of their own, such as
taking back a sandbox whose create was cut off, goes on, and is waited for. A
wake saves the address the provider answers, so the world keeps pointing each
finished row back at the stand-in.

Not driven: a start that succeeds. Once the sandbox runs, the start waits for
dray-serve at the provider's public `wss://` name. That name is never local,
so the start can't finish against the fake. `machines-*` begin from the row
a start leaves (`machines::add_byo`). Sign-ins and base builds are not
modelled.

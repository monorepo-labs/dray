# Tear models

[Tear](https://github.com/anomalyco/tear) model tests for Dray's most stateful
parts. They drive the real code and shrink any failure to a short list of
steps, with a `tpbt1_…` token that replays it. Nothing here is imported by the
app, and nothing in the app is changed for them.

```sh
cd tear && bun install       # the tear CLI, @anomaly/tear 0.3.1
```

| Folder | What it drives | How |
|---|---|---|
| [sessions/](sessions) | the message queue, auto-continue, settle and merge | a real `dray-serve` per trial on a scratch `DRAY_HOME`, with a fake `claude` and `gh` first on its `PATH` |
| [byo-boat/](byo-boat) | BYO sandbox start, stop, idle stop, wake, delete | a Rust host calling the app core, against the app's own provider fake (`byo_boat/fakes.rs`) |
| [relay/](relay) | the relay's wire and stream pump | a Rust host over `crates/dray-relay` and the relay's own modules |

## sessions

Build the server first: `cd apps/desktop/src-tauri && cargo build --no-default-features --features serve --bin dray-serve`
(`DRAY_SERVE_BIN` points elsewhere). Then, from `tear/`:

```sh
bun run queue          # sessions/queue.tear.ts
bun run settle         # sessions/settle.tear.ts
bun run auto-continue  # sessions/autocontinue.tear.ts
```

The fake `claude` ([sessions/fake/claude](sessions/fake/claude)) speaks
stream-json and does nothing on its own: each turn step (tool start, tool
result, the closing `result`, a usage-limit end, exiting) is a line the test
writes to its control FIFO. What it read on stdin is logged, so the checks
read what reached the agent, not what the server says it sent. `TEAR_KEEP=1`
keeps a trial's scratch folder.

- **queue**: sends while a turn runs, cancel, tool start and end, turn end,
  the agent dying, Stop; two at once in a round. Checks each prompt reaches
  the agent once, in the order sent, never after a cancel, and that nothing
  is left queued or busy with the agent idle.
- **settle**: a worktree task, its PR merged from the merge card with
  settle, settled and unsettled from the sidebar, racing sends (some a
  little late) and turn ends. Checks a settled task runs no agent, no turn
  is killed, a removed tree is recorded, and an idle task's merge settles it.
- **auto-continue**: a turn ending on the usage limit, Cancel, turning it
  back on, a send first. The schedule fires a minute past the reset, so
  "time passes" is the server coming back with it due, which startup
  re-arms at once: the path an update restart takes.

`--plant-bug` runs each with a bug planted at the harness boundary (a cancel
whose prompt still goes out, an agent left running past a settle, a cancel the
server never hears), since app code is not touched.

These drive real processes, so Tear doesn't schedule `dray-serve`'s own
threads: a token replays the steps exactly, and a race replays most times
rather than every time.

## What they found

Every bug these models found is fixed, and the same checks now hold the fix:
queue order, settle against a send, a send to a settled task and a dead
agent's queue (#2133), BYO sandbox leaks and a wake stopped again (#2135),
and a stream reset missing a parked pump (#2129, also a plain `cargo test
regression` in [relay/](relay)).

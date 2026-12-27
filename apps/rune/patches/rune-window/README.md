# Rune's `rune-window`, with keys kept in order

Rune's window crate at the commit `apps/rune/Cargo.toml` pins, with `keys-in-order.patch` on it. The workspace's `[patch]` puts it in place of Rune's own, for OpenCode's crates too.

Nothing of Rune is copied into this repo. `build.rs`, through [patched.rs](../patched.rs), takes the source from Cargo's own checkout of Rune, patches the copy in `target` and compiles that. It needs `git`, and no network.

## What it fixes

On X11 with IBus running, keys typed fast came out in the wrong order: "early" as "ealry". Korean did it at ordinary speed.

Rune asks IBus about each key and carries on; the answer comes back later on a connection of its own. Each time the caret moves, Rune also tells IBus where, and libX11 waits there for the reply. Answers to keys that arrive during that wait are put back on its queue:

1. **Newest first.** Each goes to the head of the queue, so two answers come off reversed.
2. **With one flag for all of them.** libX11 notes that *an* answer waits, not how many. The next key it sees uses the flag up: a later key, which then goes past unasked, or the first answer, after which the second is taken for a new key and sent to IBus again.

Ubuntu makes it common: it starts IBus with `IBUS_ENABLE_SYNC_MODE=0`, so several keys are out at once. libX11 1.8.13 still does it.

| Where | What changes |
|---|---|
| `xim/mod.rs` | A run of answers is put back in order, and only its first goes through `XFilterEvent` |
| `xim/ffi.rs` | Tells libX11 1.8.10 and later apart: they hand out committed text oldest first already, so there only the keys between are turned round |
| `events/input.rs` | The answers waiting are read before a new key is shown to libX11 |
| `events/input.rs` | A key IBus is not asked about queues behind answers not yet delivered |

Wayland never had it: there the compositor talks to IBus and sends one stream.

Left as Rune has it, all rarer:

- On libX11 1.8.9 and older, an answer that arrives as the box loses focus can still let one later key past.
- A single commit over 256 bytes stays on libX11's list and holds up the ones after it.
- IBus dying while the caret moves can hang the app.

## Test

It needs an X server and IBus, so it runs only when asked. Everything it starts is its own.

```bash
sudo apt install xvfb xdotool openbox ibus ibus-hangul ibus-mozc ibus-libpinyin
cargo test --workspace --test ibus -- --ignored
```

It types plain text, shortcuts, a held key, dead keys, Compose, Korean, Japanese and Chinese, with IBus started both ways.

## Moving the pin

`build.rs` reads the new commit by itself. [rune-runtime](../rune-runtime/README.md) has steps of its own. Change the `rev` of every `rune-*` line in `apps/rune/Cargo.toml`, these included, then:

1. **Does Rune have the fix?** Take out the `[patch]` line and run the test. If it passes, delete this folder, its `[patch]` line and the pins under "What our patched crates of Rune are built on" that no other folder here names.
2. **"no longer applies"**: in a clone of Rune at the new commit, `git apply --3way --directory=crates/rune-window/src keys-in-order.patch`, fix, then write it again with `git diff --relative=crates/rune-window/src HEAD`.
3. **Features or dependencies changed**: compare `Cargo.toml` here with Rune's `crates/rune-window/Cargo.toml` and bring them over. Ours leaves out the web.

It applies as it is to Rune at `fe9b5cfd54` (23 December 2026), which still has the bug: the test fails there without it and passes with it.

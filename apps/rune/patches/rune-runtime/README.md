# Rune's `rune-runtime`, with pictures swapped in place

Rune's runtime crate at the commit `apps/rune/Cargo.toml` pins, with `pictures-in-place.patch` on it, put in through the workspace's `[patch]` as [rune-window](../rune-window/README.md) is.

Nothing of Rune is committed here. `build.rs`, through [patched.rs](../patched.rs), copies Rune's source from Cargo's checkout to `src`, which git ignores, and patches it there. It needs `git`, and no network.

## What it fixes

Rune can put new shapes, loops or pictures in the last frame without going over every element in the window. But a picture only on its own: with a loop running, or a shape drawn in the same frame, one new picture had the whole window walked again. A bot's face is both, a body in a picture and eyes in a shape, so a single working bot cost a walk of the whole window for every frame.

| Where | What changes |
|---|---|
| `runtime/frame/idle_paint.rs`, `try_skip_idle_build_active` | New pictures are taken up first, then the shapes in place |
| `runtime/frame/idle_paint.rs`, `try_skip_quiet_loop_build` | The same, with loops running |

A picture that changed size, came or went still has the window walked, as before.

## How it is put together

`lib.rs` is ours: Rune's own `lib.rs`, included, with two modules declared outside it, since the compiler cannot resolve them from inside an `include!`. The build script renames their files to `mod.rs` so theirs are found.

## Moving the pin

The `rev` of every line in this `Cargo.toml` moves with those in `apps/rune/Cargo.toml`. Then:

1. **Does Rune do it now?** Take out the `[patch]` line and run the app with a bot working and `perf` or Instruments on it. If `RuntimeCore::build` is not in the frames, delete this folder, its `[patch]` line and its `exclude`.
2. **"no longer applies"**: in a clone of Rune at the new commit, `git apply --3way --directory=crates/rune-runtime/src pictures-in-place.patch`, fix, then write it again with `git diff --relative=crates/rune-runtime/src HEAD`.
3. **Features or dependencies changed**: compare `Cargo.toml` here with Rune's `crates/rune-runtime/Cargo.toml` and bring them over.

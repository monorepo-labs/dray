# Rune's `rune-media-av`, letting go of video stills on a Mac

Rune's media crate at the commit `apps/rune/Cargo.toml` pins, with `stills-let-go.patch` on it. It is put in place, and moves with the pin, as [rune-window](../rune-window/README.md) does: nothing of Rune is copied into this repo.

## What it fixes

A video's still comes from AVFoundation as a `CGImage`, which Rune draws into a bitmap to get its pixels. The drawing converts the colours, and CoreGraphics keeps the converted picture in a cache of its own: the last 32, long after the image is dropped, a window at rest or minimised included. Most are marked as free to take back and cost nothing. Some stay charged to the app, up to 8 MB for each 1080p still: 62 MB after a day's use of thirty chats.

`asset.rs` now converts the image with vImage, which keeps nothing. Where vImage refuses an image, it is drawn as before.

The pixels are the same, byte for byte: compared over whole frames of Rec. 709, Rec. 601, untagged, Display P3, HLG, PQ, 10 bit, grey, half transparent, upright and odd-sized recordings, and a 4K one scaled down. It takes 1–2 ms a still where drawing took 4–7.

Left as Rune has it: a dark recording gets lighter when it starts to play. The still is right. The player decodes with the camera's curve, in another crate (`rune-media-surface`).

## Test

```bash
cargo test --workspace --test stills
```

On a Mac it takes the same still three times and asks the system what it kept.

## Moving the pin

As for [rune-window](../rune-window/README.md#moving-the-pin), with this folder's names: take out the `[patch]` line and run the test to see if Rune has the fix, and compare `Cargo.toml` here with Rune's `crates/rune-media-av/Cargo.toml`.

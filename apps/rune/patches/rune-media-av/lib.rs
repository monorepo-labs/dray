//! Rune's `rune-media-av` at the pin with `stills-let-go.patch` applied. `build.rs` writes it.
#![allow(warnings, clippy::all)]

// `clippy --all-targets` builds the tests too, and Rune's own need hooks only its workspace turns on.
#[cfg(not(test))]
include!(concat!(env!("OUT_DIR"), "/rune-media-av/src/lib.rs"));

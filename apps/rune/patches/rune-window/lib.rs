//! Rune's `rune-window` at the pin with `keys-in-order.patch` applied. `build.rs` writes it.
#![allow(warnings, clippy::all)]

include!(concat!(env!("OUT_DIR"), "/rune-window/src/lib.rs"));

//! Rune's `rune-runtime` at the pin with `pictures-in-place.patch` applied. `build.rs` writes
//! `src` and the rest of this file.
#![allow(warnings, clippy::all)]

// Not from the `include!`, whose names may not shadow the ones a glob brings in.
#[path = "src/a11y/mod.rs"]
pub mod a11y;
#[path = "src/runtime/mod.rs"]
pub mod runtime;

include!(concat!(env!("OUT_DIR"), "/rune-runtime/src/lib.rs"));

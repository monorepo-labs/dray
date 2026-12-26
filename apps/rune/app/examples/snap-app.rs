//! `./snap app`: the whole window, every part in it, on a made-up world.

use ui_base::snapshot;

#[path = "../src/emulator.rs"]
mod emulator;
#[path = "../src/parts.rs"]
mod parts;
#[path = "../src/world.rs"]
mod world;

fn main() {
    snapshot::run(&[("chat", world::fill)]);
}

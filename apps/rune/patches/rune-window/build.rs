//! Copies `rune-window` out of Cargo's own checkout of Rune and patches the copy.

#[path = "../patched.rs"]
mod patched;

fn main() {
    patched::write("rune-window", &["src"], "keys-in-order.patch");
}

//! Copies `rune-media-av` out of Cargo's own checkout of Rune and patches the copy.

#[path = "../patched.rs"]
mod patched;

fn main() {
    patched::write("rune-media-av", &["src", "shaders"], "stills-let-go.patch");
}

//! Plays what the system's own player can't, with FFmpeg.
//!
//! FFmpeg runs in a small program of its own (`program/`), one for each player,
//! which the app hands the bytes of the video and which hands back frames and
//! sound. A video may come from anyone: on a Mac that program is shut in a
//! sandbox that gives it no file and no network, and one that breaks takes its
//! player down and nothing else.
//!
//! [`open`] starts one. [`Player`] has the calls of Rune's that Dray makes, and
//! its sound is the clock its picture keeps to. README.md says what it reads and
//! how the libraries get into a release.

mod player;
mod program;
mod tape;
mod wire;

pub use player::{Player, open};
pub use program::{alone, here};

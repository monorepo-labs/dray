//! The terminal emulator: a shell's output in, a grid of cells out, and what is
//! typed at it sent back.

mod buffer;
mod engine;
mod glyphs;
mod keys;
mod links;
mod metrics;
mod mouse;
mod rows;
mod scan;
mod select;
mod tails;
mod theme;
mod view;

pub use metrics::{Size, set_scale};
pub use theme::Theme;
pub use view::{Engine, Said, Say};

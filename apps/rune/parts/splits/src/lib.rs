//! Two chats side by side, dropping one on another, the grid.
//!
//! A stand-in. PARTS.md, "splits", says what goes here.

use ui_base::Part;

pub struct Splits;

impl Part for Splits {
    fn id(&self) -> &'static str {
        "splits"
    }
}

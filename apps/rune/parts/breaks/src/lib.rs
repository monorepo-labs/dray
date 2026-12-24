//! The break screen, over every display.
//!
//! A stand-in. PARTS.md, "breaks", says what goes here.

use ui_base::Part;

pub struct Breaks;

impl Part for Breaks {
    fn id(&self) -> &'static str {
        "breaks"
    }
}

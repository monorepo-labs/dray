//! The row of next steps above the composer.
//!
//! A stand-in. PARTS.md, "handoff", says what goes here.

use ui_base::Part;

pub struct Handoff;

impl Part for Handoff {
    fn id(&self) -> &'static str {
        "handoff"
    }
}

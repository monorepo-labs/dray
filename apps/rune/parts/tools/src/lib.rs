//! Tool calls in the transcript: one row each, grouped runs, and what they expand to.
//!
//! A stand-in. PARTS.md, "tools", says what goes here.

use ui_base::Part;

pub struct Tools;

impl Part for Tools {
    fn id(&self) -> &'static str {
        "tools"
    }
}

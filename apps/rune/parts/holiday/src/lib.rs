//! The seasonal scene behind the new-task page.
//!
//! A stand-in. PARTS.md, "holiday", says what goes here.

use ui_base::Part;

pub struct Holiday;

impl Part for Holiday {
    fn id(&self) -> &'static str {
        "holiday"
    }
}

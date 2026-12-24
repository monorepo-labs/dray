//! The Dray account card and the assistants connected to it.
//!
//! A stand-in. PARTS.md, "assistants", says what goes here.

use ui_base::Part;

pub struct Assistants;

impl Part for Assistants {
    fn id(&self) -> &'static str {
        "assistants"
    }
}

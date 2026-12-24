//! App and server updates, What's new.
//!
//! A stand-in. PARTS.md, "updates", says what goes here.

use ui_base::Part;

pub struct Updates;

impl Part for Updates {
    fn id(&self) -> &'static str {
        "updates"
    }
}

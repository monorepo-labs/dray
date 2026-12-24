//! The composer's `/`, `@`, `#` and `&` menus.
//!
//! A stand-in. PARTS.md, "mentions", says what goes here.

use ui_base::Part;

pub struct Mentions;

impl Part for Mentions {
    fn id(&self) -> &'static str {
        "mentions"
    }
}

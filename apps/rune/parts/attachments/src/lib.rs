//! Attaching by picker, paste and drop, the tray, uploads to another machine.
//!
//! A stand-in. PARTS.md, "attachments", says what goes here.

use ui_base::Part;

pub struct Attachments;

impl Part for Attachments {
    fn id(&self) -> &'static str {
        "attachments"
    }
}

//! The microphone button and dictating into the composer.
//!
//! A stand-in. PARTS.md, "dictation", says what goes here.

use ui_base::Part;

pub struct Dictation;

impl Part for Dictation {
    fn id(&self) -> &'static str {
        "dictation"
    }
}

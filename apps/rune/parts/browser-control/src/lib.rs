//! What agents drive: the dray browser verbs, screenshots, recording.
//!
//! A stand-in. PARTS.md, "browser-control", says what goes here.

use ui_base::Part;

pub struct BrowserControl;

impl Part for BrowserControl {
    fn id(&self) -> &'static str {
        "browser-control"
    }
}

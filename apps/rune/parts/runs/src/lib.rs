//! Subagents and background tasks: the list, one run read in a tab, stop and stop all.
//!
//! A stand-in. PARTS.md, "runs", says what goes here.

use ui_base::Part;

pub struct Runs;

impl Part for Runs {
    fn id(&self) -> &'static str {
        "runs"
    }
}

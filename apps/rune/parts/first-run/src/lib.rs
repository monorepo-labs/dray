//! First launch, the second half: a bot, importing sessions, a first task.
//!
//! A stand-in. PARTS.md, "first-run", says what goes here.

use ui_base::Part;

pub struct FirstRun;

impl Part for FirstRun {
    fn id(&self) -> &'static str {
        "first-run"
    }
}

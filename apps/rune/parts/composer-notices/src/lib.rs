//! What sits above the composer when it can't send: offline, logged out, agent missing, sandbox asleep.
//!
//! A stand-in. PARTS.md, "composer-notices", says what goes here.

use ui_base::Part;

pub struct ComposerNotices;

impl Part for ComposerNotices {
    fn id(&self) -> &'static str {
        "composer-notices"
    }
}

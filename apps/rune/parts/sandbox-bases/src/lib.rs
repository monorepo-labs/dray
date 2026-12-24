//! A project's base: its setup, building it, the log.
//!
//! A stand-in. PARTS.md, "sandbox-bases", says what goes here.

use ui_base::Part;

pub struct SandboxBases;

impl Part for SandboxBases {
    fn id(&self) -> &'static str {
        "sandbox-bases"
    }
}

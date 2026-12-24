//! First launch: agents, tools, a project, signing in.
//!
//! A stand-in. PARTS.md, "onboarding", says what goes here.

use ui_base::Part;

pub struct Onboarding;

impl Part for Onboarding {
    fn id(&self) -> &'static str {
        "onboarding"
    }
}

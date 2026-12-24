//! The account gate and its nudge.
//!
//! A stand-in. PARTS.md, "sign-in", says what goes here.

use ui_base::Part;

pub struct SignIn;

impl Part for SignIn {
    fn id(&self) -> &'static str {
        "sign-in"
    }
}

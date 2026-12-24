//! Secret requests, the vault and its unlock card.
//!
//! A stand-in. PARTS.md, "secrets", says what goes here.

use ui_base::Part;

pub struct Secrets;

impl Part for Secrets {
    fn id(&self) -> &'static str {
        "secrets"
    }
}

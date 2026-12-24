//! A bot's routines, runs and library.
//!
//! A stand-in. PARTS.md, "bot-panel", says what goes here.

use ui_base::Part;

pub struct BotPanel;

impl Part for BotPanel {
    fn id(&self) -> &'static str {
        "bot-panel"
    }
}

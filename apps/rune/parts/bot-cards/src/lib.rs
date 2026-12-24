//! Merge and issue cards posted in a bot's chat.
//!
//! A stand-in. PARTS.md, "bot-cards", says what goes here.

use ui_base::Part;

pub struct BotCards;

impl Part for BotCards {
    fn id(&self) -> &'static str {
        "bot-cards"
    }
}

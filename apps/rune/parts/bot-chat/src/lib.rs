//! What a bot's chat adds: reactions, relays, merge cards, stalled tasks, the welcome.
//!
//! A stand-in. PARTS.md, "bot-chat", says what goes here.

use ui_base::Part;

pub struct BotChat;

impl Part for BotChat {
    fn id(&self) -> &'static str {
        "bot-chat"
    }
}

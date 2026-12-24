//! "Waiting on you" above a bot's composer: questions, stalled tasks, subtasks.
//!
//! A stand-in. PARTS.md, "bot-waiting", says what goes here.

use ui_base::Part;

pub struct BotWaiting;

impl Part for BotWaiting {
    fn id(&self) -> &'static str {
        "bot-waiting"
    }
}

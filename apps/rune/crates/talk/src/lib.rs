//! What a message in a chat can carry: a reply and what it answers, a
//! reaction, the tasks and bots it names, and the reader's own words
//! (`Replies.tsx`, `Reactions.tsx`, `PartyChip.tsx`, `UserMessage.tsx`).

mod commands;
mod gesture;
mod ink;
mod landing;
mod lit;
mod party;
mod queued;
mod reactions;
mod reply;
mod said;
mod swipe;

use std::collections::HashSet;

use ui_base::App;

pub use commands::ask_commands;
pub use landing::{Landing, writing};
pub use lit::{light, lit};
pub use party::{Party, icon_chip, party_chip};
pub use queued::queued;
pub use reactions::{REACTIONS, React, react_button, reaction_badge, reader_reactions};
pub use reply::{Reply, quote_width, reply_beside, reply_button, reply_quote, reply_strip, set_reply};
pub use said::{Jump, Said, said};
pub use swipe::swipe_reply;

/// What the crate remembers of the chats on screen.
#[derive(Default)]
pub struct Talk {
    /// Long messages shown whole, by event.
    opened: HashSet<String>,
    commands: commands::Commands,
    lit: lit::Lit,
    swipe: swipe::Swiping,
}

/// Cuts every long message short again, as a chat left and come back to is.
pub fn fold_all(app: &mut App) {
    app.part_mut::<Talk>().opened.clear();
}

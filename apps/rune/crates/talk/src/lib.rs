//! What a message in a chat can carry: a reply and what it answers, a
//! reaction, the tasks and bots it names, and the reader's own words
//! (`Replies.tsx`, `Reactions.tsx`, `PartyChip.tsx`, `UserMessage.tsx`).

mod gesture;
mod ink;
mod lit;
mod party;
mod queued;
mod reactions;
mod reply;
mod said;
mod swipe;

use std::collections::{HashMap, HashSet};

use ui_base::dray_core::events::ReplyRef;

pub use lit::{light, lit};
pub use party::{Party, party_chip};
pub use queued::queued;
pub use reactions::{REACTIONS, React, react_button, reaction_badge, reader_reactions};
pub use reply::{
    Reply, clear_reply, read_reply, reply_beside, reply_button, reply_quote, reply_strip, set_reply, take_reply,
};
pub use said::{Jump, Said, said};
pub use swipe::swipe_reply;

/// What the crate remembers of the chats on screen.
#[derive(Default)]
pub struct Talk {
    /// What each session's composer is replying to. Not saved: a reply is a
    /// moment's intent, not text worth keeping.
    replying: HashMap<String, ReplyRef>,
    /// Long messages shown whole, by event.
    opened: HashSet<String>,
    lit: lit::Lit,
    swipe: swipe::Swiping,
}

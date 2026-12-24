//! What each chat's next message replies to (`lib/replyTarget.ts`). A Reply
//! button sets it, the composer sends it, and the strip over the text shows it.

use std::collections::HashMap;

use dray_core::events::ReplyRef;

use crate::App;

#[derive(Default)]
struct Replies(HashMap<String, ReplyRef>);

/// The key of what `session`'s chat scrolls in. No `/`: Rune reads one as a path.
pub fn chat_scroller(session: &str) -> String {
    format!("chat-{session}")
}

/// Puts `reply` in a chat's composer, over any earlier one.
pub fn set_reply(app: &mut App, session: &str, reply: ReplyRef) {
    app.part_mut::<Replies>().0.insert(session.into(), reply);
}

/// Takes it out, and answers what it was.
pub fn take_reply(app: &mut App, session: &str) -> Option<ReplyRef> {
    app.part_mut::<Replies>().0.remove(session)
}

pub fn reply<'a>(app: &'a App, session: &str) -> Option<&'a ReplyRef> {
    app.part::<Replies>()?.0.get(session)
}

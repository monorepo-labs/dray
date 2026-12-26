//! What each chat's next message replies to (`lib/replyTarget.ts`). A Reply
//! button sets it, the composer sends it, and the strip over the text shows it.

use std::collections::HashMap;

use dray_core::events::ReplyRef;
use rune::{Key, KeyEvent, Mods, Tx};

use crate::App;

#[derive(Default)]
struct Replies(HashMap<String, ReplyRef>);

/// The key of what `session`'s chat scrolls in. No `/`: Rune reads one as a path.
pub fn chat_scroller(session: &str) -> String {
    format!("chat-{session}")
}

/// Has the arrows and Space move `session`'s chat while nothing has the
/// keyboard, as a browser does after a click in it. True where `key` did.
pub fn scroll_chat(session: &str, key: &KeyEvent, tx: &mut Tx) -> bool {
    /// How far an arrow goes.
    const LINE: f64 = 40.0;
    let Mods {
        cmd, ctrl, alt, shift, ..
    } = key.mods;
    if tx.focused().is_some() || cmd || ctrl || alt {
        return false;
    }
    let scroller = chat_scroller(session);
    match &key.key {
        // By, not to: a held key's presses come faster than frames.
        Key::Up if !shift => tx.scroll_by_f64(scroller, None, Some(-LINE)),
        Key::Down if !shift => tx.scroll_by_f64(scroller, None, Some(LINE)),
        Key::Text(typed) if typed == " " => tx.scroll_page(scroller, if shift { -1 } else { 1 }),
        _ => return false,
    }
    true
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

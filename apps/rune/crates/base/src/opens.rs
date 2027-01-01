//! What the reader opens in a chat: it opens under the line they pressed. A chat follows its
//! end, and would take the height that comes for something new to follow.

use std::collections::HashMap;

use rune::Tx;

use crate::{App, chat_scroller};

/// By chat, when the reader last opened something in it.
#[derive(Default)]
struct Opened(HashMap<String, f64>);

/// How long what opens may take to get its height, whatever its chat hears meanwhile: some of it
/// is measured first.
const MEASURED: f64 = 0.1;

/// Call it where a press opens or shuts something a chat may hold: the line pressed stays where
/// it is. What the chat hears next is followed again, if the reader is still at its end.
pub fn opens(app: &mut App, tx: &mut Tx) {
    // All on screen, since few of those pressed know their chat. Another one's end is back with
    // the next it hears.
    for chat in app.store.shown() {
        tx.release_stick_bottom(chat_scroller(&chat));
        app.part_mut::<Opened>().0.insert(chat, tx.clock());
    }
}

/// Whether what makes the chat taller is what the reader opened in it.
pub fn is_opening(app: &App, chat: &str) -> bool {
    app.part::<Opened>().is_some_and(|o| o.0.contains_key(chat))
}

/// The chat is at its end, and follows it.
pub fn follows(app: &mut App, chat: &str) {
    app.part_mut::<Opened>().0.remove(chat);
}

/// Something came in the chat.
pub(crate) fn came(app: &mut App, chat: &str, now: f64) {
    let opened = &mut app.part_mut::<Opened>().0;
    if opened.get(chat).is_some_and(|at| now - at >= MEASURED) {
        opened.remove(chat);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_chat_follows_again_with_what_it_hears_once_what_opened_is_measured() {
        let mut app = App::bare();
        app.store.select("a");
        opens(&mut app, &mut Tx::default());
        assert!(is_opening(&app, "a") && !is_opening(&app, "b"));
        came(&mut app, "a", MEASURED / 2.0);
        assert!(is_opening(&app, "a"), "its height may be yet to come");
        came(&mut app, "b", 1.0);
        assert!(is_opening(&app, "a"), "another chat's");
        came(&mut app, "a", MEASURED);
        assert!(!is_opening(&app, "a"));
        opens(&mut app, &mut Tx::default());
        follows(&mut app, "a");
        assert!(!is_opening(&app, "a"));
    }
}

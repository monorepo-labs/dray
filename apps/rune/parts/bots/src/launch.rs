//! A launch opens on the first bot rather than the new-task page.

use rune::Tx;
use ui_base::cloud::server_of_path;
use ui_base::store::LOCAL;
use ui_base::{Action, App, Page};

use crate::State;

#[derive(Clone, Copy, Default, PartialEq)]
pub(crate) enum Launch {
    #[default]
    Waiting,
    /// The bot is open, or the reader went somewhere first.
    Over,
}

/// Once the tasks here and on the first bot's own server are in, or its chat
/// reads as none and a second one starts. Only while the reader has gone nowhere.
pub(crate) fn open_first(app: &mut App, tx: &mut Tx) -> bool {
    if app.part::<State>().is_some_and(|s| s.launch == Launch::Over) {
        return false;
    }
    if app.moves() != 0 || app.nav.page != Page::NewTask || app.nav.settings_open() {
        app.part_mut::<State>().launch = Launch::Over;
        return false;
    }
    let Some(first) = app.store.bots.first() else {
        return false;
    };
    let heard = |server: &str| app.store.lists_read.contains(server);
    if app.nav.settled || !heard(LOCAL) || !heard(server_of_path(&first.path)) {
        return false;
    }
    let id = first.id.clone();
    app.part_mut::<State>().launch = Launch::Over;
    app.act(Action::OpenBot(id), tx);
    true
}

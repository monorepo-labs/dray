//! A launch opens on the first bot rather than the new-task page. So does the
//! Feed being turned off while it is open.

use rune::Tx;
use ui_base::cloud::server_of_path;
use ui_base::store::LOCAL;
use ui_base::{Action, App, Page};

use crate::State;

#[derive(Clone, Copy, Default, PartialEq)]
pub(crate) enum Launch {
    #[default]
    Waiting,
    /// The Feed was up as it went off, that many moves in. The reader is in
    /// Settings, and stays there.
    Again(u64),
    /// The bot is open, or the reader went somewhere first.
    Over,
}

/// The Feed is going off: what lies under Settings becomes what a launch opens.
pub(crate) fn again(app: &mut App) {
    if app.nav.page == Page::Feed {
        app.part_mut::<State>().launch = Launch::Again(app.moves());
    }
}

/// Once the tasks here and on the first bot's own server are in, or its chat
/// reads as none and a second one starts. Only while the reader has gone nowhere.
pub(crate) fn open_first(app: &mut App, tx: &mut Tx) -> bool {
    let launch = app.part::<State>().map_or(Launch::Waiting, |s| s.launch);
    let stayed = match launch {
        Launch::Waiting => app.moves() == 0 && !app.nav.settings_open(),
        Launch::Again(moves) => app.moves() == moves,
        Launch::Over => return false,
    };
    if !stayed || app.nav.page != Page::NewTask {
        app.part_mut::<State>().launch = Launch::Over;
        return false;
    }
    let heard = |server: &str| app.store.lists_read.contains(server);
    let Some(first) = app.bots_here().first().copied() else {
        // The space hides them all: one it shows later is no launch of theirs.
        let all = heard(LOCAL) && app.store.servers.on().iter().all(|s| heard(s));
        if all && !app.store.bots.is_empty() {
            app.part_mut::<State>().launch = Launch::Over;
        }
        return false;
    };
    if app.nav.settled || !heard(LOCAL) || !heard(server_of_path(&first.path)) {
        return false;
    }
    let id = first.id.clone();
    app.part_mut::<State>().launch = Launch::Over;
    let settings = app.nav.settings;
    app.act(Action::OpenBot(id), tx);
    app.nav.settings = settings;
    true
}

//! Ways into this part's states for `examples/snap-sandboxes.rs`, which can
//! press nothing. Nothing in the app calls these.

use rune::{TextEdit, Tx};
use ui_base::App;
use ui_base::cloud::SignInAgent;

pub use crate::fixture::{AnswerTo, answers_by, servers};
use crate::state::State;
use crate::{acp, connect, signin, state};

/// The tab read, as it is once on screen.
pub fn open(app: &mut App) {
    state::open(app);
}

/// Presses Remove in account `id`'s menu.
pub fn remove(app: &mut App, id: &str) {
    state::disconnect(app, id);
}

/// The connect dialog for `id`, on its key step where `key` is some.
pub fn connect(app: &mut App, id: &str, key: Option<&str>) {
    connect::replace(app, id);
    if let Some(key) = key {
        connect::at_key(app, TextEdit::new(key));
    }
}

/// Presses its Connect.
pub fn submit(app: &mut App) {
    connect::submit(app, &mut Tx::default());
}

/// A sign-in for `agent`, where the fixture's answer puts it.
pub fn sign_in(app: &mut App, id: &str, agent: SignInAgent) {
    signin::open(app, id, agent);
}

/// Picks the key way in.
pub fn pick_key(app: &mut App, provider: Option<&str>, key: &str) {
    signin::at_key(app, provider, TextEdit::new(key));
}

/// The sign-in or connect that just went off, with no answer yet.
pub fn waiting(app: &mut App) {
    let state = app.part_mut::<State>();
    signin::unanswered(&mut state.signing);
    connect::unanswered(&mut state.connect);
}

/// The added agent's own sign-in, the first one listed.
pub fn acp(app: &mut App, id: &str) {
    let agent = state::overview(app, id).and_then(|o| o.acp_agents.first()).cloned();
    if let Some(agent) = agent {
        acp::open(app, id, agent);
    }
}

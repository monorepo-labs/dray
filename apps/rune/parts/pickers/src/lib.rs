//! What a task runs on: the agent, its model, effort and speed, the stance it
//! takes, and the agents' own updates (`components/composer/ModelSelector.tsx`,
//! `ModelLibraryDialog.tsx`, `PermissionSelector.tsx`, `AgentUpdateLine.tsx`).

mod binding;
mod keys;
mod library;
mod model;
mod provider;
mod recheck;
mod stance;
#[cfg(test)]
mod tests;
mod updates;

use std::collections::HashMap;
use std::hash::{DefaultHasher, Hash, Hasher};

use rune::{El, KeyEvent, TextEdit, Tx};
use serde_json::Value;
use ui_base::agents::{agent_off, enabled_agents};
use ui_base::dray_core::harness::Harness;
use ui_base::{Action, App, Page, Part, Place, shortlist};

pub use binding::For;
use binding::{Binding, StartList};
pub use library::Library;
pub use updates::{AgentUpdate, Updates};

pub struct Pickers;

/// What the pickers remember. Public for the snapshots, which put it in odd states.
#[derive(Default)]
pub struct State {
    /// The shortlist's dialog, while it is up.
    pub library: Option<Library>,
    /// What each picker's shortlist was last searched for, by its menu's id.
    searched: HashMap<&'static str, TextEdit>,
    pub updates: Updates,
    provider: provider::Switch,
    start: StartList,
    rechecked: recheck::Rechecked,
    /// The list whose defaults were last starred.
    seeded: Option<u64>,
}

impl Part for Pickers {
    fn id(&self) -> &'static str {
        "pickers"
    }

    fn draw(&self, place: Place, app: &App) -> Option<El> {
        match place {
            Place::ComposerModel(_) => Some(model::picker(app, For::Composer)),
            Place::ModelPicker(server, out) => Some(model::picker(app, For::Bot(server.into(), out.to_vec()))),
            Place::StartModel(pick, server) => Some(model::picker(app, For::Start(pick.clone(), server.into()))),
            Place::ComposerStance(_) => stance::picker(app),
            Place::AgentUpdate => updates::line(app),
            _ => None,
        }
    }

    fn holds_send(&self, _session: Option<&str>, app: &App) -> Option<String> {
        updates::holds_send(app)
    }

    fn connected(&self, app: &mut App) {
        updates::connected(app);
    }

    fn event(&self, name: &str, _payload: &Value, app: &mut App, _tx: &mut Tx) {
        if name == "servers_changed" {
            updates::servers_moved(app);
        }
    }

    fn focus(&self, focused: bool, app: &mut App, _tx: &mut Tx) {
        if focused {
            recheck::everywhere(app);
        }
    }

    fn key(&self, key: &KeyEvent, app: &mut App, tx: &mut Tx) -> bool {
        keys::model(key, app, tx) || keys::key(key, app, tx)
    }

    fn frame(&self, clock: f64, app: &mut App, tx: &mut Tx) -> bool {
        leave_agent_off(app, tx);
        seed(app);
        let closed = model::close_locked(app) | stance::close_locked(app);
        updates::run_next(app);
        provider::settle(app, clock) | closed
    }
}

/// A new task never starts on an agent the reader switched off. Only the
/// composer moves: a session already on one keeps it.
fn leave_agent_off(app: &mut App, tx: &mut Tx) {
    if app.nav.page != Page::NewTask {
        return;
    }
    let harness = app.store.controls.harness;
    // An added agent is judged on its own switch, never on whether this server
    // has answered yet: that lands a beat after the composer.
    let off = match harness {
        Harness::Acp(_) => agent_off(app, harness),
        _ => !enabled_agents(app).contains(&harness),
    };
    if off {
        let first = enabled_agents(app)[0];
        app.chats(|store| store.set_harness(first));
        app.act(Action::Picked, tx);
    }
}

/// Stars what a list newly on hand owes the shortlist.
fn seed(app: &mut App) {
    let of = Binding::of(app, &For::Composer);
    if of.models.is_empty() {
        return;
    }
    let mut hash = DefaultHasher::new();
    of.harness.wire_name().hash(&mut hash);
    of.models.iter().for_each(|m| m.id.as_str().hash(&mut hash));
    let seen = Some(hash.finish());
    if app.part::<State>().is_some_and(|s| s.seeded == seen) {
        return;
    }
    let (harness, models) = (of.harness, of.models.to_vec());
    shortlist::seed_stars(app, harness, &models);
    app.part_mut::<State>().seeded = seen;
}

//! Settings' Servers tab: a card per org with a row per server, and what each
//! row does: its switch and ⋯, updates, Remote access and its pairing code.
//!
//! `model` and `orgs` belong in `ui-machines`: they move there once that crate
//! has something in it.

mod model;
mod orgs;
mod page;
mod remote;
mod rows;
mod said;
/// Public for the snapshots, which put the page in a state no fixture has.
pub mod state;
#[cfg(test)]
mod tests;

use rune::{El, Tx};
use ui_base::{Action, App, Part, Place, ServerAsk, Value};

pub struct Servers;

impl Part for Servers {
    fn id(&self) -> &'static str {
        "servers"
    }

    fn draw(&self, place: Place, app: &App) -> Option<El> {
        match place {
            Place::SettingsTab("servers") => Some(page::body(app)),
            _ => None,
        }
    }

    fn connected(&self, app: &mut App) {
        state::connect(app);
    }

    fn frame(&self, _: f64, app: &mut App, _: &mut Tx) -> bool {
        state::shut_orphan(app)
    }

    fn event(&self, name: &str, payload: &Value, app: &mut App, tx: &mut Tx) {
        state::hear(app, model::LOCAL, name, payload, tx);
    }

    fn act(&self, action: &Action, app: &mut App, tx: &mut Tx) -> bool {
        match action {
            Action::Server(ServerAsk::Link { server, org }) => {
                state::link_when_up(app, server.clone(), org.id.clone(), 30);
            }
            Action::Server(ServerAsk::PickTailscale(id)) => state::pick(app, id, state::Way::Tailscale, tx),
            _ => return false,
        }
        true
    }
}

//! Adding a server: its address, its host key, putting Dray on one that has
//! none, and Tailscale. The Servers tab opens each with a [`ServerAsk`] and
//! draws the Tailscale controls as a [`Place`].

mod add;
mod copied;
mod host_key;
#[doc(hidden)]
pub mod scene;
mod setup;
mod tailnet;
mod tailscale;
#[cfg(test)]
mod tests;
mod wire;

use std::collections::{HashMap, HashSet};

use rune::{El, Tx};
use ui_base::{Action, App, Part, Place, ServerAsk, Tailscale, Value};

pub struct AddServer;

/// The dialogs up, one of each at most.
#[derive(Default)]
pub(crate) struct State {
    add: Option<add::Add>,
    /// Over Add server, or on its own for a saved row.
    trust: Option<host_key::Trust>,
    setup: Option<setup::Setup>,
    /// The adds out with no dialog on them, by ticket, whose answers count all the same.
    unseen: HashSet<String>,
    /// The Tailscale guide, open: by the control that opened it, and goes with.
    guide: Option<String>,
    /// The last press of each server's Tailscale need, by the server's id.
    presses: HashMap<String, tailnet::Press>,
    /// The copy buttons wearing a check mark, and which copy each is from.
    copied: HashMap<String, u64>,
    copies: u64,
    /// Every remote server as last said, or `None` before anything has.
    servers: Option<Vec<wire::Row>>,
    runs: u64,
}

pub(crate) fn state(app: &App) -> Option<&State> {
    app.part::<State>()
}

impl Part for AddServer {
    fn id(&self) -> &'static str {
        "add-server"
    }

    fn draw(&self, place: Place, app: &App) -> Option<El> {
        match place {
            Place::Tailscale(Tailscale::Need(server, need)) => Some(tailnet::need(app, server, need)),
            Place::Tailscale(Tailscale::Choice(server)) => Some(tailnet::choice(app, server)),
            Place::Tailscale(Tailscale::Note) => Some(tailnet::note(app)),
            Place::Overlay => {
                app.float(|layer| {
                    add::view(app, layer);
                    setup::view(app, layer);
                    host_key::view(app, layer);
                    tailnet::guide(app, layer);
                });
                None
            }
            _ => None,
        }
    }

    fn connected(&self, app: &mut App) {
        setup::reconnected(app);
    }

    fn event(&self, name: &str, payload: &Value, app: &mut App, tx: &mut Tx) {
        match name {
            "server_adding" => add::at_stage(app, payload),
            "server_installing" => setup::printed(app, payload, tx),
            "servers_changed" => {
                app.part_mut::<State>().servers = Some(wire::rows(payload));
                setup::settle(app);
            }
            _ => {}
        }
    }

    fn act(&self, action: &Action, app: &mut App, _: &mut Tx) -> bool {
        let Action::Server(ask) = action else { return false };
        match ask.clone() {
            ServerAsk::Add(orgs) => add::open(app, orgs),
            ServerAsk::Orgs(orgs) => add::offer(app, orgs),
            ServerAsk::Leave => {
                add::abandon(app);
                let state = app.part_mut::<State>();
                state.trust = None;
                state.setup = None;
                state.guide = None;
            }
            ServerAsk::Trust { id, line, fix } => match wire::fix(&fix) {
                Some(wire::Fix::TrustHost(key)) => host_key::ask(app, line, key, host_key::Then::Connect(id)),
                _ => return false,
            },
            ServerAsk::SetUp { id, line, name } => setup::open(app, line, name, setup::Connect::Saved(id)),
            ServerAsk::PickTailscale(_) | ServerAsk::Link { .. } => return false,
        }
        true
    }
}

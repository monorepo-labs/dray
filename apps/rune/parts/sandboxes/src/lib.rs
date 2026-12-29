//! Settings › Sandboxes: the accounts tasks run on (Boat, Instabox, Agent37,
//! E2B and plugins), their keys, and the agents signed in on each.
//!
//! Each project's base and the plugin marketplace are other parts, drawn where
//! [`Place::SandboxSize`], [`Place::SandboxBases`] and [`Place::PluginMarket`] ask for them.

mod acp;
mod agents;
mod connect;
mod fixture;
mod marks;
mod page;
mod signin;
#[doc(hidden)]
pub mod snap;
mod stand_in;
mod state;

use rune::{El, Tx};
use ui_base::{Action, App, Part, Place};

pub struct Sandboxes;

impl Part for Sandboxes {
    fn id(&self) -> &'static str {
        "sandboxes"
    }

    fn draw(&self, place: Place, app: &App) -> Option<El> {
        matches!(place, Place::SettingsTab("sandboxes")).then(|| page::page(app))
    }

    fn connected(&self, app: &mut App) {
        state::reread(app);
    }

    fn act(&self, action: &Action, app: &mut App, _: &mut Tx) -> bool {
        match action {
            Action::ConnectSandbox(provider) => connect::add(app, provider),
            Action::SandboxChanged(account) => {
                state::read(app, account);
                return false;
            }
            _ => return false,
        }
        true
    }
}

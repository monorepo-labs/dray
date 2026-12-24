//! The marketplace for sandbox plugins, at the foot of Settings' Sandboxes tab
//! (`components/settings/PluginMarket.tsx`): install, update and remove on one
//! server, the reader's own pick once there are two. Trackers are added in
//! Settings › Integrations.

mod install;
mod row;
mod rows;
mod section;
pub mod state;
#[cfg(test)]
mod tests;

use rune::{El, Tx};
use serde_json::Value;
use ui_base::servers::MACHINES_READ;
use ui_base::{App, Part, Place};

pub struct PluginMarket;

impl Part for PluginMarket {
    fn id(&self) -> &'static str {
        "plugin-market"
    }

    fn draw(&self, place: Place, app: &App) -> Option<El> {
        matches!(place, Place::PluginMarket).then(|| section::draw(app))
    }

    /// A link that comes back may be to a server started again, with other plugins.
    fn connected(&self, app: &mut App) {
        if state::shown(app) {
            ui_plugins::refresh(app, |_, _| {});
        }
    }

    /// `dray plugin add` and `rm` change a server's plugins behind the app.
    fn event(&self, name: &str, _: &Value, app: &mut App, _: &mut Tx) {
        match name {
            "plugins_changed" if state::shown(app) => ui_plugins::refresh(app, |_, _| {}),
            "servers_changed" | MACHINES_READ => state::servers_moved(app),
            _ => {}
        }
    }
}

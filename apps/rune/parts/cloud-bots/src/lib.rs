//! Settings' Dray Cloud tab: bots that live there.

mod agents;
mod glyphs;
mod intro;
mod marks;
mod page;
mod rows;
mod setup;
mod signin;
pub mod state;
mod words;

#[cfg(test)]
#[path = "../fixtures/far.rs"]
mod far;
#[cfg(test)]
mod tests;

use rune::{El, Tx};
use ui_base::servers::{LOCAL, MACHINES_READ};
use ui_base::{App, Part, Place, Value};

pub struct CloudBots;

impl Part for CloudBots {
    fn id(&self) -> &'static str {
        "cloud-bots"
    }

    fn draw(&self, place: Place, app: &App) -> Option<El> {
        matches!(place, Place::SettingsTab("cloud")).then(|| page::draw(app))
    }

    fn frame(&self, _: f64, app: &mut App, _: &mut Tx) -> bool {
        state::catch_up(app)
    }

    fn event(&self, name: &str, _: &Value, app: &mut App, _: &mut Tx) {
        if ["servers_changed", MACHINES_READ].contains(&name) && app.machines.from() == LOCAL {
            state::settle(app, true);
        }
    }
}

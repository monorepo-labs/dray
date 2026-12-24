//! Settings' Dray Cloud tab: bots that live there.

mod account;
mod agents;
mod glyphs;
mod intro;
mod machines;
mod marks;
mod page;
mod rows;
mod setup;
mod signin;
pub mod state;

#[cfg(test)]
mod tests;

pub use agents::CLAUDE;
use rune::{El, Tx};
use ui_base::{App, Part, Place, Value};

pub struct CloudBots;

impl Part for CloudBots {
    fn id(&self) -> &'static str {
        "cloud-bots"
    }

    fn draw(&self, place: Place, app: &App) -> Option<El> {
        matches!(place, Place::SettingsTab("cloud")).then(|| page::draw(app))
    }

    fn connected(&self, app: &mut App) {
        state::read_machines(app);
    }

    fn event(&self, name: &str, payload: &Value, app: &mut App, _: &mut Tx) {
        if name == "servers_changed" {
            state::hear_machines(app, payload.clone());
        }
    }
}

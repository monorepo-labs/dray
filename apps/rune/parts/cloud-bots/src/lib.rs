//! Settings' Dray Cloud tab: bots that live there.
//!
//! A stand-in. PARTS.md, "cloud-bots", says what goes here.

use rune::El;
use ui_base::{App, Part, Place, stand_in};

pub struct CloudBots;

impl Part for CloudBots {
    fn id(&self) -> &'static str {
        "cloud-bots"
    }

    fn draw(&self, place: Place, app: &App) -> Option<El> {
        matches!(place, Place::SettingsTab("cloud")).then(|| stand_in(app.look(), "Dray Cloud"))
    }
}

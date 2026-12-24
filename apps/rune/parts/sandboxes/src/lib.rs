//! Boat, Dray Cloud and sandbox plugins.
//!
//! A stand-in. PARTS.md, "sandboxes", says what goes here.

use rune::El;
use ui_base::{App, Part, Place, stand_in};

pub struct Sandboxes;

impl Part for Sandboxes {
    fn id(&self) -> &'static str {
        "sandboxes"
    }

    fn draw(&self, place: Place, app: &App) -> Option<El> {
        matches!(place, Place::SettingsTab("sandboxes")).then(|| stand_in(app.look(), "Sandboxes"))
    }
}

//! Settings' machines, remote access, and more than one server at once.
//!
//! A stand-in. PARTS.md, "servers", says what goes here.

use rune::El;
use ui_base::{App, Part, Place, stand_in};

pub struct Servers;

impl Part for Servers {
    fn id(&self) -> &'static str {
        "servers"
    }

    fn draw(&self, place: Place, app: &App) -> Option<El> {
        matches!(place, Place::SettingsTab("servers")).then(|| stand_in(app.look(), "Servers"))
    }
}

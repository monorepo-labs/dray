//! Shortcuts, Spaces and Projects.
//!
//! A stand-in. PARTS.md, "settings-spaces", says what goes here.

use rune::El;
use ui_base::{App, Part, Place, stand_in};

pub struct SettingsSpaces;

impl Part for SettingsSpaces {
    fn id(&self) -> &'static str {
        "settings-spaces"
    }

    fn draw(&self, place: Place, app: &App) -> Option<El> {
        matches!(place, Place::SettingsTab("shortcuts" | "spaces" | "projects"))
            .then(|| stand_in(app.look(), "This tab"))
    }
}

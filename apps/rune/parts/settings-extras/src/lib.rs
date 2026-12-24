//! Import, Changelog, Island, Labs and Breaks.
//!
//! A stand-in. PARTS.md, "settings-extras", says what goes here.

use rune::El;
use ui_base::{App, Part, Place, stand_in};

pub struct SettingsExtras;

impl Part for SettingsExtras {
    fn id(&self) -> &'static str {
        "settings-extras"
    }

    fn draw(&self, place: Place, app: &App) -> Option<El> {
        matches!(
            place,
            Place::SettingsTab("import" | "changelog" | "island" | "labs" | "breaks")
        )
        .then(|| stand_in(app.look(), "This tab"))
    }
}

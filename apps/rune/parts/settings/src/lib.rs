//! The settings page: its frame, tabs and the settings no other part owns.
//!
//! A stand-in. PARTS.md, "settings", says what goes here.

use rune::El;
use ui_base::{App, Page, Part, Place, stand_in};

pub struct Settings;

impl Part for Settings {
    fn id(&self) -> &'static str {
        "settings"
    }

    fn draw(&self, place: Place, app: &App) -> Option<El> {
        matches!(place, Place::Page(Page::Settings)).then(|| stand_in(app.look(), "Settings"))
    }
}

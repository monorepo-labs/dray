//! Connecting Linear, GitHub, GitLab and plugins.
//!
//! A stand-in. PARTS.md, "tracker-settings", says what goes here.

use rune::El;
use ui_base::{App, Part, Place, stand_in};

pub struct TrackerSettings;

impl Part for TrackerSettings {
    fn id(&self) -> &'static str {
        "tracker-settings"
    }

    fn draw(&self, place: Place, app: &App) -> Option<El> {
        matches!(place, Place::SettingsTab("integrations")).then(|| stand_in(app.look(), "Integrations"))
    }
}

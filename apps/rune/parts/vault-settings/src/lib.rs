//! Settings' Vault tab.
//!
//! A stand-in. PARTS.md, "vault-settings", says what goes here.

use rune::El;
use ui_base::{App, Part, Place, stand_in};

pub struct VaultSettings;

impl Part for VaultSettings {
    fn id(&self) -> &'static str {
        "vault-settings"
    }

    fn draw(&self, place: Place, app: &App) -> Option<El> {
        matches!(place, Place::SettingsTab("secrets")).then(|| stand_in(app.look(), "Vault"))
    }
}

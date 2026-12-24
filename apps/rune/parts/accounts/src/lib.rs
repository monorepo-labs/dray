//! Settings' agents and accounts, and signing in.
//!
//! A stand-in. PARTS.md, "accounts", says what goes here.

use rune::El;
use ui_base::{App, Part, Place, stand_in};

pub struct Accounts;

impl Part for Accounts {
    fn id(&self) -> &'static str {
        "accounts"
    }

    fn draw(&self, place: Place, app: &App) -> Option<El> {
        matches!(place, Place::SettingsTab("accounts")).then(|| stand_in(app.look(), "Accounts"))
    }
}

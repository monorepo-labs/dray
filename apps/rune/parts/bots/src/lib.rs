//! Making and editing a bot.
//!
//! A stand-in. PARTS.md, "bots", says what goes here.

use rune::El;
use ui_base::{App, Page, Part, Place, stand_in};

pub struct Bots;

impl Part for Bots {
    fn id(&self) -> &'static str {
        "bots"
    }

    fn draw(&self, place: Place, app: &App) -> Option<El> {
        matches!(place, Place::Page(Page::NewBot)).then(|| stand_in(app.look(), "New bot"))
    }
}

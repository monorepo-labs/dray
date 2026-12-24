//! Permission and question cards.
//!
//! A stand-in. PARTS.md, "cards", says what goes here.

use rune::El;
use ui_base::{App, Part, Place, stand_in};

pub struct Cards;

impl Part for Cards {
    fn id(&self) -> &'static str {
        "cards"
    }

    fn draw(&self, place: Place, app: &App) -> Option<El> {
        matches!(place, Place::Ask(_)).then(|| stand_in(app.look(), "A card waiting for an answer"))
    }
}

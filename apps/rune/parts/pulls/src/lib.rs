//! The pull requests page and a task's pull request.
//!
//! A stand-in. PARTS.md, "pulls", says what goes here.

use rune::El;
use ui_base::{App, Page, Part, Place, stand_in};

pub struct Pulls;

impl Part for Pulls {
    fn id(&self) -> &'static str {
        "pulls"
    }

    fn draw(&self, place: Place, app: &App) -> Option<El> {
        matches!(place, Place::Page(Page::Pulls)).then(|| stand_in(app.look(), "Pull requests"))
    }
}

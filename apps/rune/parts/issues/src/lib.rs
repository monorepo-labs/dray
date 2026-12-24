//! The issues page and a task's issue.
//!
//! A stand-in. PARTS.md, "issues", says what goes here.

use rune::El;
use ui_base::{App, Page, Part, Place, stand_in};

pub struct Issues;

impl Part for Issues {
    fn id(&self) -> &'static str {
        "issues"
    }

    fn draw(&self, place: Place, app: &App) -> Option<El> {
        matches!(place, Place::Page(Page::Issues)).then(|| stand_in(app.look(), "Issues"))
    }
}

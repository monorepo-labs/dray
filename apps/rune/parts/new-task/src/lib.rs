//! The page a task starts on, and drafts.
//!
//! A stand-in. PARTS.md, "new-task", says what goes here.

use rune::El;
use ui_base::{App, Page, Part, Place, stand_in};

pub struct NewTask;

impl Part for NewTask {
    fn id(&self) -> &'static str {
        "new-task"
    }

    fn draw(&self, place: Place, app: &App) -> Option<El> {
        matches!(place, Place::Page(Page::NewTask)).then(|| stand_in(app.look(), "New task"))
    }
}

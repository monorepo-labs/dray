//! The Files view: tree, viewer, editor and its tabs.
//!
//! A stand-in. PARTS.md, "files", says what goes here.

use rune::El;
use ui_base::{App, Part, Place, View, stand_in};

pub struct Files;

impl Part for Files {
    fn id(&self) -> &'static str {
        "files"
    }

    fn draw(&self, place: Place, app: &App) -> Option<El> {
        matches!(place, Place::View(View::Files, _)).then(|| stand_in(app.look(), "Files"))
    }
}

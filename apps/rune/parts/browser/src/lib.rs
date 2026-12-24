//! The in-app browser, over OpenCode's browser-pane and engine.
//!
//! A stand-in. PARTS.md, "browser", says what goes here.

use rune::El;
use ui_base::{App, Part, Place, View, stand_in};

pub struct Browser;

impl Part for Browser {
    fn id(&self) -> &'static str {
        "browser"
    }

    fn draw(&self, place: Place, app: &App) -> Option<El> {
        matches!(place, Place::View(View::Browser, _)).then(|| stand_in(app.look(), "Browser"))
    }
}

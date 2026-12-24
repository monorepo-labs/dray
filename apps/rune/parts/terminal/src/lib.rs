//! Terminal tabs over the server's PTYs.
//!
//! A stand-in. PARTS.md, "terminal", says what goes here.

use rune::El;
use ui_base::{App, Part, Place, View, stand_in};

pub struct Terminal;

impl Part for Terminal {
    fn id(&self) -> &'static str {
        "terminal"
    }

    fn draw(&self, place: Place, app: &App) -> Option<El> {
        matches!(place, Place::View(View::Terminal, _)).then(|| stand_in(app.look(), "Terminal"))
    }
}

//! Docs a task writes, read and edited beside the chat.
//!
//! A stand-in. PARTS.md, "docs", says what goes here.

use rune::El;
use ui_base::{App, PanelTab, Part, Place, stand_in};

pub struct Docs;

impl Part for Docs {
    fn id(&self) -> &'static str {
        "docs"
    }

    fn draw(&self, place: Place, app: &App) -> Option<El> {
        matches!(place, Place::Panel(PanelTab::Docs, _)).then(|| stand_in(app.look(), "Docs"))
    }
}

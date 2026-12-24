//! The Diff view and the panel's changes.
//!
//! A stand-in. PARTS.md, "changes", says what goes here.

use rune::El;
use ui_base::{App, PanelTab, Part, Place, View, stand_in};

pub struct Changes;

impl Part for Changes {
    fn id(&self) -> &'static str {
        "changes"
    }

    fn draw(&self, place: Place, app: &App) -> Option<El> {
        matches!(
            place,
            Place::View(View::Changes, _) | Place::Panel(PanelTab::Changes, _)
        )
        .then(|| stand_in(app.look(), "Changes"))
    }
}

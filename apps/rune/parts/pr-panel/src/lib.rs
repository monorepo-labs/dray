//! A task's pull request in the panel: checks, reviews, merge.
//!
//! A stand-in. PARTS.md, "pr-panel", says what goes here.

use rune::El;
use ui_base::{App, PanelTab, Part, Place, stand_in};

pub struct PrPanel;

impl Part for PrPanel {
    fn id(&self) -> &'static str {
        "pr-panel"
    }

    fn draw(&self, place: Place, app: &App) -> Option<El> {
        matches!(place, Place::Panel(PanelTab::Pull, _)).then(|| stand_in(app.look(), "The pull request"))
    }
}

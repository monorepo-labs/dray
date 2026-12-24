//! One issue: body, comments, files, filing a new one.
//!
//! A stand-in. PARTS.md, "issue-panel", says what goes here.

use rune::El;
use ui_base::{App, PanelTab, Part, Place, stand_in};

pub struct IssuePanel;

impl Part for IssuePanel {
    fn id(&self) -> &'static str {
        "issue-panel"
    }

    fn draw(&self, place: Place, app: &App) -> Option<El> {
        matches!(place, Place::Panel(PanelTab::Issue, _)).then(|| stand_in(app.look(), "The issue"))
    }
}

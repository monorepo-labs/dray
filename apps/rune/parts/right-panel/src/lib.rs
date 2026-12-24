//! The panel beside the chat: its tabs, tasks, plan, attachments and routines.
//!
//! A stand-in. PARTS.md, "right-panel", says what goes here.

use rune::El;
use ui_base::{App, Part, Place, stand_in};

pub struct RightPanel;

impl Part for RightPanel {
    fn id(&self) -> &'static str {
        "right-panel"
    }

    fn draw(&self, place: Place, app: &App) -> Option<El> {
        matches!(place, Place::RightPanel(_)).then(|| stand_in(app.look(), "Panel"))
    }
}

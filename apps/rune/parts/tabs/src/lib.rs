//! The titlebar row: a task's view tabs, subagent and bot-task tabs, breadcrumbs, split panes.
//!
//! A stand-in. PARTS.md, "tabs", says what goes here.

use rune::El;
use ui_base::{App, Part, Place, stand_in};

pub struct Tabs;

impl Part for Tabs {
    fn id(&self) -> &'static str {
        "tabs"
    }

    fn draw(&self, place: Place, app: &App) -> Option<El> {
        matches!(place, Place::Titlebar).then(|| stand_in(app.look(), "Tabs"))
    }
}

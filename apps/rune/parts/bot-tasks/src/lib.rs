//! A bot's Tasks tab and the crew beside a chat.
//!
//! A stand-in. PARTS.md, "bot-tasks", says what goes here.

use rune::El;
use ui_base::{App, PanelTab, Part, Place, stand_in};

pub struct BotTasks;

impl Part for BotTasks {
    fn id(&self) -> &'static str {
        "bot-tasks"
    }

    fn draw(&self, place: Place, app: &App) -> Option<El> {
        matches!(place, Place::Panel(PanelTab::Tasks, _)).then(|| stand_in(app.look(), "Tasks"))
    }
}

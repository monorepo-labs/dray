//! The titlebar row's seam. The `tabs` part draws the row and owns its order,
//! drags, closes and reopens. The browser keeps its own pages and answers for
//! them here; open files and terminals are the store's, so `tabs` answers for those.

use rune::{Color, El, Tx};
use serde_json::Value;

use crate::{App, Page, View};

pub use ui_store::terminals::NEW_TASK_ROW;

/// One tab of a view that can hold several.
pub struct Tab {
    /// Stable, and its kind is its prefix: `page:<id>`, `blank:<id>`, `file:<path>`, `terminal…`.
    pub key: String,
    pub icon: El,
    pub label: String,
    /// The one its view shows while the view is up.
    pub active: bool,
    /// Sized by its own label rather than by the row: a terminal.
    pub fixed: bool,
    /// Not closed or duplicated, while a recording films it.
    pub locked: bool,
    pub duplicates: bool,
    /// A page's own colour, which its tab wears while lit.
    pub fill: Option<Color>,
    /// Laid over the whole tab, out of the row's flow: the agent's beam.
    pub overlay: Option<El>,
    /// The machine it runs on, where that is not the row's own.
    pub machine: Option<String>,
    /// The bot's task it belongs to, whose title its name then carries.
    pub task: Option<String>,
}

impl Tab {
    pub fn new(key: impl Into<String>, icon: El, label: impl Into<String>) -> Tab {
        Tab {
            key: key.into(),
            icon,
            label: label.into(),
            active: false,
            fixed: false,
            locked: false,
            duplicates: false,
            fill: None,
            overlay: None,
            machine: None,
            task: None,
        }
    }
}

/// What the row asks of whoever answered with a tab.
#[derive(Clone, Copy, Debug)]
pub enum TabAct<'a> {
    /// Make it the one its view shows. The row brings the view up itself.
    Pick(&'a str),
    /// The reader closed it. The answer is kept, and handed back to `Reopen`.
    Close(&'a str),
    Duplicate(&'a str),
    /// Puts a closed one back without showing it, and answers its key now.
    Reopen(&'a str, &'a Value),
    /// A new browser tab awaiting its address, shown at once.
    NewPage,
}

/// Where a new shell can open: what +'s Terminal submenu and the new-tab page list.
#[derive(Clone, Debug, PartialEq)]
pub enum TerminalPlace {
    /// The row's own folder, on its own machine.
    Own { server: String },
    /// A task open as a tab in a bot's row.
    Task {
        server: String,
        session: String,
        title: String,
        working: bool,
    },
    /// Another machine's home folder.
    Machine { server: String },
}

/// What a new browser tab can become in its own slot, instead of a page.
#[derive(Clone, Debug, PartialEq)]
pub enum Turn {
    Diff,
    Files,
    Terminal(TerminalPlace),
}

impl App {
    /// The tabs `view` holds in `row`. `None` where nobody keeps any, or they
    /// have not loaded: not the same as holding none.
    pub fn tabs(&self, view: View, row: &str) -> Option<Vec<Tab>> {
        self.parts().iter().find_map(|p| p.tabs(view, row, self))
    }

    /// Asks the parts to act on a tab. `None` where nobody took it.
    pub fn tab(&mut self, row: &str, act: TabAct, tx: &mut Tx) -> Option<Value> {
        self.parts().iter().find_map(|p| p.tab(row, act, self, tx))
    }

    /// What the new-tab page on screen may turn itself into, with [`Action::Turn`](crate::Action::Turn).
    pub fn turns(&self) -> Vec<Turn> {
        self.parts().iter().find_map(|p| p.turns(self)).unwrap_or_default()
    }

    /// The session the sidebar lights: the one selected, or the bot's chat where
    /// one of its tasks is open as a tab in its row.
    pub fn row_owner(&self) -> Option<String> {
        let own = self.parts().iter().find_map(|p| p.row_owner(self));
        own.or_else(|| self.nav.session.clone())
    }

    /// The view `row` is on, whether or not it is the one on screen.
    pub fn view_of(&self, row: &str) -> View {
        if self.nav.page != Page::NewTask && self.nav.session.as_deref() == Some(row) {
            return self.nav.view;
        }
        self.views.get(row).copied().unwrap_or_default()
    }

    /// Puts `row` on `view`, without bringing the row on screen.
    pub fn set_view(&mut self, row: &str, view: View) {
        if self.nav.session.as_deref() == Some(row) {
            self.nav.view = view;
        }
        self.views.insert(row.into(), view);
    }

    /// The files the main sheet is on, by their files key, and the folder they
    /// are of: a task's Files view, or a Files tab lit in a bot's row.
    pub fn files_shown(&self) -> Option<(String, String)> {
        self.parts().iter().find_map(|p| p.files_shown(self))
    }

    /// The radius of the main sheet's top-left corner: nothing where the row's
    /// first tab is lit and runs straight down into it.
    pub fn sheet_corner(&self) -> f32 {
        let own = self.parts().iter().find_map(|p| p.sheet_corner(self));
        own.unwrap_or(ui_theme::radius::SHEET)
    }
}

use rune::Color;
use ui_kit::At;

/// One tab a part puts in the titlebar's row, for the row to lay out and draw.
#[derive(Clone, Debug, PartialEq)]
pub struct RowTab {
    /// `page:7`, `blank:1`. Its icon is [`Place::TabMark`](crate::Place::TabMark).
    pub key: String,
    pub label: String,
    /// The one its view shows. Lit only while that view is on screen.
    pub active: bool,
    /// A browser page's own colour, which its tab wears while lit.
    pub fill: Option<Color>,
    /// Off for a page being recorded: no cross, no middle-click.
    pub closable: bool,
}

/// What the row asks of a tab that is another part's. A `Pick` of the key
/// `blank:new` opens a new browser tab, as the row's + menu does.
#[derive(Clone, Debug, PartialEq)]
pub enum TabAsk {
    Pick,
    Close,
    /// Close it as something never shut, so ⌘⇧T has nothing to bring back.
    Drop,
    /// Its place among the tabs of its own kind.
    Move(usize),
    /// Its right-click menu.
    Menu(At),
    /// Put a closed page back, unloaded until it is picked. The key is unused.
    Park(ParkedPage),
}

/// A closed or reopened browser page.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ParkedPage {
    pub url: String,
    pub title: String,
    pub favicon: String,
}

/// Where the new tab's Terminal card can open a shell.
#[derive(Clone, Debug, PartialEq)]
pub enum TerminalPlace {
    /// The row's own folder, on the machine named.
    Own { machine: String },
    /// A task tab open in a bot's row. `machine` is `None` on this one.
    Task {
        session: String,
        title: String,
        working: bool,
        machine: Option<String>,
    },
    /// Another machine's home folder.
    Machine { machine: String },
}

/// What a blank tab may turn into, set by the row with `part_mut` for the
/// browser it lists. Unset, a blank may become any view, with one terminal.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct TurnSlot {
    pub session: String,
    pub views: Vec<crate::View>,
    pub places: Vec<TerminalPlace>,
}

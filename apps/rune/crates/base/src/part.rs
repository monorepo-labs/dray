use std::sync::Arc;

use dray_core::events::AgentEvent;
use dray_core::harness::Harness;
use rune::{El, KeyEvent, Tx};
use serde_json::Value;
use ui_store::TermTab;
use ui_turns::{Item, Transcript};

use crate::App;

/// What the main column shows.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Page {
    /// The new-task composer, and what the app opens on.
    #[default]
    NewTask,
    /// The selected session.
    Task,
    Issues,
    Pulls,
    NewBot,
    Settings,
}

/// The tabs of a task, in the titlebar.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum View {
    #[default]
    Chat,
    Browser,
    Changes,
    Files,
    Terminal,
    /// One subagent's or background task's transcript. Which one, `runs` holds.
    Run,
}

/// The right panel's tabs.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum PanelTab {
    #[default]
    Tasks,
    Changes,
    Pull,
    Issue,
    Docs,
    More,
}

/// A spot on screen some part fills. Whoever draws the frame asks for it by
/// name, so a part can be written, or be missing, without its neighbours knowing.
#[derive(Clone, Copy)]
pub enum Place<'a> {
    /// Exactly one part answers these: the first in the registry that does.
    Frame,
    Titlebar,
    Sidebar,
    /// The foot of the sidebar.
    SidebarFoot,
    Page(Page),
    View(View, &'a str),
    /// The panel beside a session's chat, with its tabs. Its body is a [`Place::Panel`].
    RightPanel(&'a str),
    Panel(PanelTab, &'a str),
    /// The composer: a session's, or the new task's for `None`.
    Composer(Option<&'a str>),
    /// One transcript event that is not prose and not a tool call: a merge or
    /// issue card, a secret's row.
    Row(&'a str, &'a Arc<AgentEvent>),
    /// A tool call or a group of them, in the transcript that holds its results.
    Work(&'a str, &'a Transcript, &'a Item),
    /// An open card: a permission, a question, a secret or the vault. Secrets
    /// asked for together come as the first; `turns::secret_card` has the rest.
    Ask(&'a AgentEvent),
    /// One of Settings' tabs, by its id.
    SettingsTab(&'a str),
    /// One terminal of a row on its own, where no session's browser sits beside
    /// it: a sign-in's, in a dialog. Its links leave for the system browser.
    Terminal(&'a str, &'a TermTab),

    /// Every part that answers these is drawn, in registry order.
    AboveComposer(Option<&'a str>),
    ComposerTools(Option<&'a str>),
    /// The menu open over a composer, `None` while none is. It places itself
    /// against its parent, which is the card's own size, and is drawn after it.
    ComposerMenu(Option<&'a str>),
    /// Over the whole window: notices, dialogs, a picker.
    Overlay,
}

/// What a composer holds, for the menus over it.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Typing {
    /// The task it writes to, or the new one's for `None`.
    pub session: Option<String>,
    pub text: String,
    /// In bytes, as Rune's editor counts.
    pub caret: usize,
    /// Where its agent runs. `None` with no project picked.
    pub cwd: Option<String>,
    pub harness: Option<Harness>,
}

/// Something one part asks of the rest. It is offered to each in registry
/// order until one takes it; what no part takes, [`App`] does itself.
#[derive(Clone, Debug, PartialEq)]
pub enum Action {
    /// Select a session and show its chat.
    Open(String),
    Go(Page),
    Show(View),
    /// `None` shuts the right panel.
    Panel(Option<PanelTab>),
    OpenFile {
        session: String,
        path: String,
        line: Option<u32>,
    },
    /// A web link, which opens in the task's own browser.
    OpenUrl(String),
    /// Put text at the composer's caret.
    Insert(String),
    /// A composer's text or caret moved, or it came on screen.
    Typed(Typing),
    /// A menu's pick: put this whole text in `session`'s composer, and the caret there.
    Compose {
        session: Option<String>,
        text: String,
        caret: usize,
    },
    /// A composer sent this text.
    Sent {
        session: Option<String>,
        text: String,
    },
    OpenSettings(&'static str),
    Notice(String),
    /// A merge the reader pressed went through.
    Merged,
    Terminal(TermAct),
}

/// What the titlebar asks of a row's terminals. Each names the row first; the
/// tabs themselves are read off `store.terminals`.
#[derive(Clone, Debug, PartialEq)]
pub enum TermAct {
    /// Puts the tab in the row, lights it and gives it the keyboard.
    Open(String, TermTab),
    /// Puts it in the row and leaves the reader where they are.
    Restore(String, TermTab),
    /// Lights the tab with this key.
    Light(String, String),
    /// Puts the row back on its own view.
    Unlight(String),
    /// Closes the tab with this key and ends its shell.
    Close(String, String),
    /// Gives the row's lit terminal the keyboard, as a menu that opened it shuts.
    Focus(String),
}

/// One screen or behaviour, in a crate of its own under `parts/`.
///
/// A part is a unit struct. What it remembers goes in a struct it keeps on the
/// app with [`App::part_mut`], so the view can read it and nobody else names it.
#[allow(unused_variables)]
pub trait Part: Sync {
    fn id(&self) -> &'static str;

    /// Once, at launch, before the first frame.
    fn init(&self, app: &mut App) {}

    /// Draws `place`, or `None` where it is not this part's. Runs on every
    /// redraw: no I/O, and anything long goes behind `rune::memo`.
    fn draw(&self, place: Place, app: &App) -> Option<El> {
        None
    }

    /// The link came up, first time or again.
    fn connected(&self, app: &mut App) {}

    /// The window came to the front, or left it. Polls rest while it is away.
    fn focus(&self, focused: bool, app: &mut App, tx: &mut Tx) {}

    /// Pull requests were read again, or one was merged: what a part works out
    /// from them may have moved.
    fn pulls_read(&self, app: &mut App, tx: &mut Tx) {}

    /// One event from the server, after the store has folded it in.
    fn event(&self, name: &str, payload: &Value, app: &mut App, tx: &mut Tx) {}

    /// A key typed in a composer, before its editor reads it. Answer true to
    /// claim it, as an open menu does with the arrows and Enter.
    fn typing_key(&self, session: Option<&str>, key: &KeyEvent, app: &mut App, tx: &mut Tx) -> bool {
        false
    }

    /// A key no focused field took. Answer true to claim it.
    fn key(&self, key: &KeyEvent, app: &mut App, tx: &mut Tx) -> bool {
        false
    }

    /// Answer true to take it.
    fn act(&self, action: &Action, app: &mut App, tx: &mut Tx) -> bool {
        false
    }
}

use std::sync::Arc;

use dray_core::events::AgentEvent;
use rune::{App as Host, El, KeyEvent, Tx};
use serde_json::Value;
use ui_turns::{Item, Transcript};
use ui_wire::Reply;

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

    /// Every part that answers these is drawn, in registry order.
    AboveComposer(Option<&'a str>),
    ComposerTools(Option<&'a str>),
    /// Over the whole window: notices, dialogs, a picker.
    Overlay,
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
    OpenSettings(&'static str),
    Notice(String),
    /// The reader asked to quit: the window's close button or ⌘Q. Whoever takes
    /// it asks them, then calls `confirm_quit` or `dismiss_quit`; where nobody
    /// does, the app quits.
    Quit,
    /// The Mac menu's Check for Updates….
    CheckForUpdates,
}

/// The slow half of a command this machine answers itself. It runs on a thread
/// of its own.
pub type Work = Box<dyn FnOnce() -> Reply + Send>;

/// One screen or behaviour, in a crate of its own under `parts/`.
///
/// A part is a unit struct. What it remembers goes in a struct it keeps on the
/// app with [`App::part_mut`], so the view can read it and nobody else names it.
#[allow(unused_variables)]
pub trait Part: Sync {
    fn id(&self) -> &'static str;

    /// Once, at launch, before the first frame.
    fn init(&self, app: &mut App) {}

    /// Sets the real window up before it opens: menus, what the OS tells it. A
    /// snapshot never calls this. Rune keeps one of each hook, so say here only
    /// what no other part does.
    fn window(&self, host: Host<App>, app: &mut App) -> Host<App> {
        host
    }

    /// Something changed, before the frame that shows it. Answer true to draw
    /// what you changed. It runs often: compare, then act.
    fn tick(&self, app: &mut App, tx: &mut Tx) -> bool {
        false
    }

    /// Answers a command that never reaches the server, as Tauri's own do in
    /// the React app. `None` where it is not this part's.
    fn answer(&self, cmd: &str, args: &Value, app: &mut App) -> Option<Work> {
        None
    }

    /// Draws `place`, or `None` where it is not this part's. Runs on every
    /// redraw: no I/O, and anything long goes behind `rune::memo`.
    fn draw(&self, place: Place, app: &App) -> Option<El> {
        None
    }

    /// The link came up, first time or again.
    fn connected(&self, app: &mut App) {}

    /// One event from the server, after the store has folded it in, or one this
    /// machine raised with [`App::emit`].
    fn event(&self, name: &str, payload: &Value, app: &mut App, tx: &mut Tx) {}

    /// A key no focused field took. Answer true to claim it.
    fn key(&self, key: &KeyEvent, app: &mut App, tx: &mut Tx) -> bool {
        false
    }

    /// Answer true to take it.
    fn act(&self, action: &Action, app: &mut App, tx: &mut Tx) -> bool {
        false
    }
}

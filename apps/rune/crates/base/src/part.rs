use std::sync::Arc;

use dray_core::events::AgentEvent;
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
    Plan,
}

/// A section of the More tab that another part draws. The todo list and the
/// attachments are the panel's own.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum More {
    /// Subagents and background tasks.
    Runs,
    Library,
    Routines,
    /// Drawn in place of every section while it is there: a routine's details,
    /// a library document.
    Detail,
}

/// What the panel has to know of a tab before it draws it.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct TabFacts {
    /// Drawn after the tab's name.
    pub count: Option<usize>,
    /// The panel opens on it where the reader has picked none: an open pull request.
    pub leads: bool,
    /// Whether it is reading now. `None` where it has nothing to re-read, which
    /// draws no Refresh.
    pub refreshing: Option<bool>,
}

/// One picture or recording the full-window viewer steps through.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Shown {
    /// A path on the server, or an address. Its identity in the set.
    pub src: String,
    pub name: String,
    pub video: bool,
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
    /// The panel beside the issues and pull requests pages: its frame.
    PagePanel(Page),
    /// What that panel holds: the picked row's details, or `None` with none picked.
    Detail(Page),
    /// The titlebar's button that opens and shuts the panel.
    PanelToggle,
    More(More, &'a str),
    /// The full-window viewer over a set, at one of it. It asks for what comes
    /// next with [`Action::Viewer`], which whoever drew it takes.
    Viewer(&'a [Shown], usize),
    /// A bot's subagents and background tasks, under its task list.
    BotRuns(&'a str),
    /// One terminal of a row on its own, where no session's browser sits beside
    /// it: a sign-in's, in a dialog. Its links leave for the system browser.
    Terminal(&'a str, &'a TermTab),

    /// Every part that answers these is drawn, in registry order.
    AboveComposer(Option<&'a str>),
    ComposerTools(Option<&'a str>),
    /// Over the whole window: notices, dialogs, a picker.
    Overlay,
    /// The full-window page of a part whose [`Part::cover`] says it is up.
    Cover,
    /// The mute button in the titlebar row of a full-window page. Exactly one part answers it.
    MuteButton,
    /// Behind a page's contents, on its card, clipped with it and taking no
    /// click. The card is wrapped in [`crate::over_backdrop`] while there is one.
    Backdrop(Page),
    /// The foot of a page, in the room its contents leave above it.
    Foot(Page),
    /// Over the new task's wordmark, in its 120 × 40 box.
    OnWordmark,
}

/// What a full-window page leaves of the app under it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Cover {
    /// The app stays as it was, out of reach of keys and the pointer.
    Over,
    /// The app is not drawn at all.
    Instead,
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
    /// Read again what that tab of the panel shows, for the session on screen or
    /// the row a page has open.
    RefreshPanel(PanelTab),
    /// The open viewer moves to that [`Shown::src`], or `None` to shut.
    Viewer(Option<String>),
    /// Show a subagent in a tab of its own, by its spawning call's id.
    OpenRun {
        session: String,
        run: String,
    },
    /// A merge the reader pressed went through.
    Merged,
    Terminal(TermAct),
    /// Bring the sign-in gate up over the app (`askSignIn`).
    SignIn,
    /// The reader chose Sign out, so the gate it leads to doesn't say they were signed out.
    SignedOut,
    /// A task's pull request reads merged (`notePrMerged`).
    PrMerged,
    /// A [`Cover`] came down, so what was under it is seen now.
    Uncovered,
    /// Where something a [`Place::Backdrop`] keeps clear of now lies, in window
    /// points, or `None` once it is gone. Whoever draws it says so from `on_layout_tx`.
    Lies(Landmark, Option<[f32; 4]>),
    /// The cursor over a page with a backdrop, in window points; `None` as it leaves.
    PagePointer(Option<[f32; 2]>),
    /// The window came on screen, or went off it: hidden, minimised, or covered whole.
    WindowShown(bool),
}

/// What a page's backdrop keeps clear of.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Landmark {
    /// The new task's form: the wordmark, the toolbar and the box.
    Composer,
    /// The list open below the box: files, tasks or commands.
    ComposerList,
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

    /// What the right panel needs to know of `tab` for `session`, or `None` where
    /// this part has nothing in it. An empty `session` asks of a page's panel.
    fn panel_tab(&self, tab: PanelTab, session: &str, app: &App) -> Option<TabFacts> {
        None
    }

    /// After every handler and event, before the next draw: where a part answers
    /// for a change it did not make, as a React effect does. True if it changed
    /// anything. Runs often, so it must be cheap where nothing moved.
    fn settled(&self, app: &mut App, tx: &mut Tx) -> bool {
        false
    }

    /// Whether this part's page has the window. Of several, the last in the
    /// registry is on top and alone gets the keys.
    fn cover(&self, app: &App) -> Option<Cover> {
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

    /// A key no focused field took. Answer true to claim it.
    fn key(&self, key: &KeyEvent, app: &mut App, tx: &mut Tx) -> bool {
        false
    }

    /// Answer true to take it.
    fn act(&self, action: &Action, app: &mut App, tx: &mut Tx) -> bool {
        false
    }
}

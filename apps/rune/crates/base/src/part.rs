use std::sync::Arc;

use dray_core::events::AgentEvent;
use rune::{El, KeyEvent, Tx};
use serde_json::Value;
use ui_store::TermTab;
use ui_turns::{Item, Transcript};

use crate::{App, Tab, TabAct, Turn};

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
    /// One subagent's or background task's transcript: the one `App::runs` names.
    Run,
    /// A bot row's Diff or Files tab, on a session picked in its side column.
    Pick,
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
    /// The branch and directory at the titlebar row's far end, for a session.
    Branch(&'a str),
    /// Diff or Files on a session other than the one on screen, its side column
    /// led by [`Place::PickTarget`] with the same `tab`.
    Picked {
        view: View,
        tab: &'a str,
        /// Where Files keeps this tab's open files.
        store: &'a str,
        session: &'a str,
    },
    /// The row that says which session a picked tab shows, and changes it.
    PickTarget(&'a str),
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
    /// A task from a bot's chat or its Tasks tab, which opens as a tab in the
    /// bot's row. `alone` (⌘-click) goes to it with a row of its own.
    OpenTask {
        id: String,
        alone: bool,
    },
    /// A subagent's conversation, as a tab in its session's row.
    OpenRun {
        session: String,
        run: String,
        title: String,
    },
    /// The new browser tab on screen becomes one of [`App::turns`](crate::App::turns).
    Turn(Turn),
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

    /// The tabs of `view` it keeps in a titlebar row, in the order they opened.
    /// `None` while they load, or where `view` is not its own. Runs on every redraw.
    fn tabs(&self, view: View, row: &str, app: &App) -> Option<Vec<Tab>> {
        None
    }

    /// Acts on a tab of its own; `None` where the key is not. See [`TabAct`].
    fn tab(&self, row: &str, act: TabAct, app: &mut App, tx: &mut Tx) -> Option<Value> {
        None
    }

    /// The `tabs` part's answer to [`App::turns`].
    fn turns(&self, app: &App) -> Option<Vec<Turn>> {
        None
    }

    /// The `tabs` part's answer to [`App::sheet_corner`].
    fn sheet_corner(&self, app: &App) -> Option<f32> {
        None
    }

    /// Answer true to take it.
    fn act(&self, action: &Action, app: &mut App, tx: &mut Tx) -> bool {
        false
    }
}

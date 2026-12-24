use std::sync::Arc;

use dray_core::events::AgentEvent;
use rune::{El, KeyEvent, PanicReport, Tx};
use serde_json::Value;
use ui_turns::{Item, Transcript};

use crate::{App, DigitRow, Mods};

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

    /// In place of the whole window, frame and overlays both: the sign-in gate
    /// while it stands in front of the app. The first part that answers.
    Gate,
    /// Over everything, the gate too: onboarding.
    Front,
}

/// How much of the keyboard something covering the app keeps from it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Hold {
    /// The shell's shortcuts, which would act on what the reader cannot see.
    /// Those of the app as a whole (theme, zoom, settings) still work.
    Shell,
    /// Every shortcut.
    All,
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
    /// Open the session a notice or a banner names, or its parent where it is hidden.
    OpenNotice(String),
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

    /// One event from the server, after the store has folded it in.
    fn event(&self, name: &str, payload: &Value, app: &mut App, tx: &mut Tx) {}

    /// A shortcut, which reaches the parts ahead of a focused field, or any
    /// other key no focused element took. Answer true to claim it. One left
    /// alone goes on to the field, so answer true only for what is on screen.
    fn key(&self, key: &KeyEvent, app: &mut App, tx: &mut Tx) -> bool {
        false
    }

    /// Any key, before the shortcuts: for a menu or a recorder that takes a
    /// chord as its own (React's `stopPropagation`).
    fn key_first(&self, key: &KeyEvent, app: &mut App, tx: &mut Tx) -> bool {
        false
    }

    /// A digit pressed under `row`'s modifiers, from 0. Never
    /// [`DigitRow::SessionJump`], which the app answers.
    fn digit(&self, row: DigitRow, slot: usize, app: &mut App, tx: &mut Tx) -> bool {
        false
    }

    /// The held modifiers moved. None are once the window loses focus.
    fn modifiers(&self, held: Mods, app: &mut App, tx: &mut Tx) {}

    /// An Escape nothing on screen answered. Answer true to take it.
    fn escape(&self, app: &mut App, tx: &mut Tx) -> bool {
        false
    }

    /// Whether this part covers the app, and what keys it leaves it.
    fn hold(&self, app: &App) -> Option<Hold> {
        None
    }

    /// The session rows in the order they are drawn, for the digits that jump
    /// to one. The sidebar's.
    fn jump_rows(&self, app: &App) -> Option<Vec<String>> {
        None
    }

    /// The window came to the front, or left it.
    fn focus(&self, focused: bool, app: &mut App, tx: &mut Tx) {}

    /// Another session is selected, or none is ([`App::selected`]).
    fn moved(&self, app: &mut App, tx: &mut Tx) {}

    /// A notice opened a session in `project`, which the project filter may hide.
    fn followed(&self, project: &str, app: &mut App, tx: &mut Tx) {}

    /// Something panicked and was caught: drawing, which shows the crash screen,
    /// or a handler, which only loses what it was doing.
    fn crashed(&self, report: &PanicReport, app: &mut App) {}

    /// Answer true to take it.
    fn act(&self, action: &Action, app: &mut App, tx: &mut Tx) -> bool {
        false
    }
}

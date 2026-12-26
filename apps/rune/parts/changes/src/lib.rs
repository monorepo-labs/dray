//! The Diff view and the panel's changes (`components/ChangesPanel.tsx`,
//! `components/changes/`).
//!
//! `changes` and `commit` decide what to diff, `reads` asks the server, and
//! `panel`, `view` and `pane` draw what it answered.

mod bits;
mod changes;
mod commit;
mod data;
mod pane;
mod panel;
mod reads;
#[cfg(test)]
mod tests;
mod view;
#[cfg(test)]
mod window_tests;

use std::collections::HashMap;
use std::hash::{DefaultHasher, Hash, Hasher};

use rune::{El, KeyEvent, Tx, el};
use ui_base::dray_core::store::SessionStatus;
use ui_base::servers::SERVER_CONNECTED;
use ui_base::{Action, App, Page, PanelTab, Part, Place, Shortcut, TabFacts, Value, View, pressed};

pub use crate::commit::SubTab;
use crate::reads::{Reads, Slot};

pub struct Changes;

/// What this part remembers.
#[derive(Default)]
struct State {
    reads: Reads,
    /// By the session each is about. A bot's row can hold several at once.
    views: HashMap<String, view::ViewState>,
    panels: HashMap<String, panel::PanelState>,
    derived: panel::Derived,
}

fn state(app: &mut App) -> &mut State {
    app.part_mut::<State>()
}

fn held(app: &App) -> &State {
    app.part::<State>().expect("made in init")
}

impl Part for Changes {
    fn id(&self) -> &'static str {
        "changes"
    }

    fn init(&self, app: &mut App) {
        state(app);
    }

    fn draw(&self, place: Place, app: &App) -> Option<El> {
        match place {
            Place::View(View::Changes, id) => Some(view::view(app, id)),
            Place::Panel(PanelTab::Changes, id) => Some(panel::panel(app, id)),
            Place::Overlay => Some(leaving(app)),
            _ => None,
        }
    }

    fn panel_tab(&self, tab: PanelTab, session: &str, app: &App) -> Option<TabFacts> {
        if tab != PanelTab::Changes || session.is_empty() {
            return None;
        }
        let read = held(app).reads.ranges.get(&(session.into(), Slot::Panel));
        Some(TabFacts {
            refreshing: Some(read.is_some_and(|r| r.loading)),
            ..TabFacts::default()
        })
    }

    fn event_from(&self, server: &str, name: &str, _: &Value, app: &mut App, _: &mut Tx) {
        if name == SERVER_CONNECTED {
            reads::read_again(app, server);
        }
    }

    fn frame(&self, _: f64, app: &mut App, _: &mut Tx) -> bool {
        view::rest(app)
    }

    fn key(&self, key: &KeyEvent, app: &mut App, tx: &mut Tx) -> bool {
        // In a text field the same chord selects to the start of the line.
        if tx.text_focused() {
            return false;
        }
        let is = |s| pressed(app, s, key, tx);
        let step = is(Shortcut::SubtabNext) as isize - is(Shortcut::SubtabPrev) as isize;
        step != 0 && view::step(app, step)
    }

    fn act(&self, action: &Action, app: &mut App, _tx: &mut Tx) -> bool {
        if *action != Action::RefreshPanel(PanelTab::Changes) {
            return false;
        }
        if let Some(id) = app.nav.session.clone() {
            reads::read_range(app, &id, Slot::Panel);
        }
        true
    }
}

/// Lets go of a screen's picks when its session is left, as React's do with the
/// component that held them. What was read stays in the caches.
fn leaving(app: &App) -> El {
    let id = app.nav.session.clone().unwrap_or_default();
    let on_task = app.nav.page == Page::Task;
    let page = fx("changes/page", on_task, move |app, _| {
        if on_task {
            view::uncovered(app);
        }
    });
    let session = fx("changes/session", id, |app, _| {
        let on = app.nav.session.clone().unwrap_or_default();
        let state = state(app);
        state.views.retain(|id, v| *id == on || v.mounted > 0);
        state.panels.retain(|id, _| *id == on);
        state.derived.keep(|id| id == on || state.views.contains_key(id));
        let views: Vec<_> = state.views.keys().cloned().collect();
        state.reads.keep(|id| id == on || views.iter().any(|v| v == id));
    });
    el().absolute(0.0, 0.0).child(page).child(session)
}

/// An effect: runs `f` when it is first drawn, and again whenever `deps` move.
fn fx(name: &str, deps: impl Hash, f: impl Fn(&mut App, &mut Tx) + 'static) -> El {
    let mut hash = DefaultHasher::new();
    deps.hash(&mut hash);
    el().key(format!("{name}/{:x}", hash.finish()))
        .absolute(0.0, 0.0)
        .size(0.0, 0.0)
        .a11y_hidden()
        .on_mount(f)
}

fn busy(app: &App, id: &str) -> bool {
    app.store.status_of(id) == SessionStatus::InProgress
}

/// Counts a session's turns as they end while a screen of it is up.
#[derive(Default)]
struct Turns {
    busy: bool,
    ended: u64,
}

impl Turns {
    /// The falling edge alone: a turn starting has written nothing.
    fn see(&mut self, busy: bool) {
        self.ended += (self.busy && !busy) as u64;
        self.busy = busy;
    }
}

/// How a snapshot finds a session's screens: what a reader would have pressed.
#[derive(Default)]
pub struct Pose {
    pub tab: Option<SubTab>,
    /// History's open commit, as the server sends one.
    pub commit: Option<serde_json::Value>,
    /// The file picked on that tab.
    pub file: Option<&'static str>,
    /// The open commit's whole message is up.
    pub message: bool,
    /// The panel's open rows.
    pub rows: &'static [&'static str],
}

/// Puts `id`'s screens in `pose`.
pub fn pose(app: &mut App, id: &str, pose: Pose) {
    let cwd = app.store.session(id).map(|i| i.cwd.clone()).unwrap_or_default();
    let state = state(app);
    state.panels.entry(id.into()).or_default().open(pose.rows);
    state.views.entry(id.into()).or_default().pose(pose, cwd);
}

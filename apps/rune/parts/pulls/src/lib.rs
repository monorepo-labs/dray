//! The pull requests page: every open one in the projects on screen, filed by
//! what it wants from the reader, and a pane beside the list that starts a task
//! on the picked one (`PullsView.tsx`, `PullDetail.tsx`).
//!
//! The pull request itself is drawn by whoever answers [`Place::PullBody`].

mod data;
mod inbox;
mod lists;
mod missing;
mod page;
mod pane;
mod prs;
mod reads;
mod start;
#[cfg(test)]
mod tests;

use std::cell::Cell;
use std::collections::{HashMap, HashSet};
use std::rc::Rc;

use rune::{El, KeyEvent, ScrollPos, TextEdit, Tx};
use ui_base::dray_core::models::Model;
use ui_base::store::Read;
use ui_base::theme::SCROLL_BAR;
use ui_base::{Action, App, ModelPick, Page, PanelTab, Part, Place, Shortcut, Value, pressed};

use inbox::{InboxRow, PrSearch, Section};
use prs::Unavailable;
use reads::{Marks, PullRead};

pub struct Pulls;

#[derive(Default)]
struct State {
    /// The page is on screen, which is when it reads.
    open: bool,
    /// Which wait for the next read is the live one.
    turn: u64,
    /// Numbers each read of marks.
    reads: u64,

    searches: HashMap<String, (PrSearch, i64)>,
    searched_at: i64,
    searching: bool,
    search_error: Option<Unavailable>,
    /// Every owner any search has met, in the order met.
    owners: Vec<String>,
    /// The checkout here of each searched repo.
    checkouts: HashMap<String, String>,
    space_repos: Vec<String>,
    /// The last `repo_checkouts` question for every project, and for the space's.
    asked: [Option<Value>; 2],

    marks: HashMap<String, Marks>,
    /// The keys All last set out to read.
    planned: Option<Vec<String>>,
    /// Sessions with a turn running, to notice one end.
    busy: HashSet<String>,
    /// Keys the reader's own refresh is waiting on.
    refreshing: HashSet<String>,

    field: Option<TextEdit>,
    /// What the list is searched for: the field, once typing pauses.
    query: String,
    typed: u64,
    folded: HashSet<Section>,
    /// The list's width, which decides the columns a row has.
    width: Option<f32>,
    /// How far down the list is, and where it goes back to as the page returns.
    scrolled: Rc<Cell<f32>>,
    /// Whether the list, and what is typed in the start box, are too tall for
    /// their boxes: then a bar takes its room from them.
    overflows: bool,
    words_overflow: bool,
    back_to: Option<f32>,

    picked: Option<InboxRow>,
    /// The last one open, which the panel's shortcut puts back.
    cursor: Option<InboxRow>,
    pane: Pane,
    /// Numbers each pane opened.
    panes: u64,
    /// Counts connections, to tell a refusal from a link that dropped.
    links: u64,
    pulls: HashMap<(String, String), PullRead>,

    /// What the reader has written for each pull request, by its url.
    drafts: HashMap<String, TextEdit>,
    /// What each agent can run on each server.
    models: HashMap<(String, String), Vec<Model>>,
    asked_models: HashSet<(String, String)>,
    sent: Option<start::Sent>,
    missing: missing::State,
}

/// What the pane holds for one pull request. Picking another starts it afresh.
#[derive(Default)]
struct Pane {
    /// Which opening this is, so an old one's answer can't land in it.
    id: u64,
    url: String,
    ticked: HashSet<String>,
    starting: bool,
    cloning: Option<start::Cloning>,
    /// The machine a plain task runs on, by its checkout or stand-in: the one it
    /// opened on, or the reader's pick.
    machine: Option<String>,
    error: Option<String>,
    /// What a plain task runs on, and the task it was taken from. The reader's
    /// own pick is taken from nowhere and stays.
    picks: Option<ModelPick>,
    seeded: Option<String>,
    touched: bool,
}

impl State {
    /// What the list's bar takes from its rows.
    fn gutter(&self) -> f32 {
        gutter(self.overflows)
    }
}

fn gutter(overflows: bool) -> f32 {
    if overflows { SCROLL_BAR } else { 0.0 }
}

/// Notes in `held` whether a box that said `at` overflows.
fn overflowed(held: &mut bool, at: ScrollPos, tx: &mut Tx) {
    let over = at.max[1] > 0.5;
    if *held == over {
        tx.live_only();
    }
    *held = over;
}

fn state(app: &App) -> &State {
    app.part::<State>().expect("made in init")
}

/// Opens the page on pull request `number` with `words` in its box, as a press
/// on its row and typing would. For snapshots, which can do neither.
pub fn stage(app: &mut App, number: u64, words: &str) {
    reads::opened(app);
    let row = data::listing(app).rows.into_iter().find(|r| r.mark.number == number);
    if let Some(row) = &row {
        *start::draft_mut(app, &row.mark.url) = TextEdit::new(words);
    }
    reads::pick(app, row);
}

/// An agent says it opened or changed a pull request, ahead of its turn's end.
fn pull_request_changed(app: &mut App, event: &Value) {
    let said = &event["payload"];
    if said["type"] != "repo_changed" || said["pullRequest"] != true {
        return;
    }
    let id = event["sessionId"].as_str().unwrap_or_default();
    let project = app.store.session(id).map(|i| i.project_path.clone());
    reads::changed(app, project.as_deref());
}

/// The turn that ended may have opened a pull request, and on some agents
/// nothing else says so. Only the task on screen is asked after.
fn turn_ended(app: &mut App, status: &Value) {
    let id = status["sessionId"].as_str().unwrap_or_default();
    let busy = &mut app.part_mut::<State>().busy;
    if status["status"] == "in_progress" {
        busy.insert(id.into());
    } else if busy.remove(id) && app.nav.session.as_deref() == Some(id) {
        reads::changed(app, None);
    }
}

impl Part for Pulls {
    fn id(&self) -> &'static str {
        "pulls"
    }

    fn init(&self, app: &mut App) {
        app.part_mut::<State>().field = Some(TextEdit::new(""));
    }

    fn draw(&self, place: Place, app: &App) -> Option<El> {
        match place {
            Place::Page(Page::Pulls) => Some(page::page(app)),
            Place::Detail(Page::Pulls) => pane::pane(app),
            _ => None,
        }
    }

    /// Keeps the window's panel to what is picked: a pick changes from a row, a
    /// filter, a key and a read alike.
    fn frame(&self, _: f64, app: &mut App, tx: &mut Tx) -> bool {
        if app.nav.page != Page::Pulls {
            return false;
        }
        let panel = state(app).picked.as_ref().map(|_| PanelTab::Pull);
        let moved = app.nav.panel != panel;
        if moved {
            app.act(Action::Panel(panel), tx);
        }
        moved
    }

    fn connected(&self, app: &mut App) {
        let state = app.part_mut::<State>();
        state.links += 1;
        if let Some(sent) = &mut state.sent {
            sent.unsure = true;
        }
        reads::reconnected(app);
    }

    fn landed(&self, read: &Read, app: &mut App, _: &mut Tx) {
        match read {
            Read::Sessions | Read::Settled => start::seed(app),
            Read::Projects => reads::machines_moved(app),
            _ => {}
        }
    }

    fn focus(&self, on: bool, app: &mut App, _: &mut Tx) {
        if on {
            reads::returned(app);
        }
    }

    fn event(&self, name: &str, payload: &Value, app: &mut App, _: &mut Tx) {
        match name {
            "clone_progress" => start::clone_progress(app, payload),
            // The list itself is read on the same event, so this waits for it.
            "projects_changed" => reads::later(app, 500, |app, _| {
                reads::sync(app);
                start::models_moved(app);
            }),
            "agent_event" => pull_request_changed(app, payload),
            "session_status" => turn_ended(app, payload),
            // One back is read through its own checkouts, one gone by repo.
            "servers_changed" => reads::machines_moved(app),
            // A task may be the pull request's own, or in a repo not read yet.
            "session_created" | "session_changed" | "session_deleted" | "live_state" => {
                start::seed(app);
                reads::sync(app);
            }
            _ => {}
        }
    }

    fn key(&self, key: &KeyEvent, app: &mut App, tx: &mut Tx) -> bool {
        if app.nav.page != Page::Pulls {
            return false;
        }
        let is = |s| pressed(app, s, key, tx);
        if is(Shortcut::PanelToggle) {
            page::toggle_pane(app);
        } else if is(Shortcut::PanelRefresh) {
            match data::listing(app).picked {
                Some(_) => app.act(Action::RefreshPanel(PanelTab::Pull), tx),
                None => reads::refresh(app),
            }
        } else if is(Shortcut::IssuesSearch) {
            page::select_search(app, tx);
        } else {
            return false;
        }
        true
    }

    fn act(&self, action: &Action, app: &mut App, _: &mut Tx) -> bool {
        match action {
            Action::PickComments(keys) => {
                app.part_mut::<State>().pane.ticked = keys.iter().cloned().collect();
            }
            Action::PullWritten => {
                reads::written(app);
                return false;
            }
            // Answered false: the pull request's own part reads its body again.
            Action::RefreshPanel(PanelTab::Pull) if app.nav.page == Page::Pulls => {
                reads::pull(app, true);
                return false;
            }
            // The panel is shut by whoever keeps it; the page lets go of the pick.
            Action::Panel(None) if app.nav.page == Page::Pulls => {
                reads::pick(app, None);
                return false;
            }
            Action::PickStartModel(pick) if app.nav.page == Page::Pulls => {
                let pane = &mut app.part_mut::<State>().pane;
                pane.picks = Some(pick.clone());
                pane.touched = true;
                start::models(app);
            }
            Action::PickStartMachine(path) if app.nav.page == Page::Pulls => {
                app.part_mut::<State>().pane.machine = Some(path.clone());
                start::models(app);
            }
            _ => return false,
        }
        true
    }
}

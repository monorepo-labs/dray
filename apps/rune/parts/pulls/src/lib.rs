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

use std::collections::{HashMap, HashSet};

use rune::{El, KeyEvent, TextEdit, Tx};
use ui_base::dray_core::models::Model;
use ui_base::{Action, App, ModelPick, Page, Part, Place, Shortcut, Value, pressed};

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
    /// The `repo_checkouts` questions already put.
    asked: Vec<Value>,

    marks: HashMap<String, Marks>,
    /// Keys the reader's own refresh is waiting on.
    refreshing: HashSet<String>,

    field: Option<TextEdit>,
    /// What the list is searched for: the field, once typing pauses.
    query: String,
    typed: u64,
    folded: HashSet<Section>,
    /// The list's width, which decides the columns a row has.
    width: Option<f32>,

    picked: Option<InboxRow>,
    /// The last one open, which the panel's shortcut puts back.
    cursor: Option<InboxRow>,
    pane: Pane,
    pulls: HashMap<(String, String), PullRead>,

    /// What the reader has written for each pull request, by its url.
    drafts: HashMap<String, TextEdit>,
    models: HashMap<String, Vec<Model>>,
    asked_models: HashSet<String>,
    sent: Option<start::Sent>,
    missing: missing::State,
}

/// What the pane holds for one pull request. Picking another starts it afresh.
#[derive(Default)]
struct Pane {
    url: String,
    ticked: HashSet<String>,
    starting: bool,
    /// The repo being cloned, and git's last word on it.
    cloning: Option<(String, String)>,
    error: Option<String>,
    touched: Option<ModelPick>,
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
            Place::PagePane(Page::Pulls) => pane::pane(app),
            _ => None,
        }
    }

    fn connected(&self, app: &mut App) {
        if let Some(sent) = &mut app.part_mut::<State>().sent {
            sent.unsure = true;
        }
        reads::sync(app);
    }

    fn window_focused(&self, on: bool, app: &mut App, _: &mut Tx) {
        if on {
            reads::sync(app);
        }
    }

    fn event(&self, name: &str, payload: &Value, app: &mut App, _: &mut Tx) {
        match name {
            "clone_progress" => start::clone_progress(app, payload),
            // The list itself is read on the same event, so this waits for it.
            "projects_changed" => reads::later(app, 500, |app, _| reads::sync(app)),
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
            match state(app).picked {
                Some(_) => reads::pull(app, true),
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
            // Only this page asks for the picker yet; the issues page will too.
            Action::PickStartModel(pick) if app.nav.page == Page::Pulls => {
                app.part_mut::<State>().pane.touched = Some(pick.clone());
                start::models(app);
            }
            _ => return false,
        }
        true
    }
}

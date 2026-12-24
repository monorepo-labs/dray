//! What the panel remembers of its own: which rows are open, what a missing
//! CLI's buttons said, and git's word for each folder's branch.

use std::collections::{HashMap, HashSet};
use std::time::Duration;

use dray_core::store::SessionStatus;
use rune::{ScrollPos, Tx};
use ui_base::{Action, App, Page, PanelTab, json};
use ui_prs::{PAGE_VIEW, PrAction, PrUnavailable, TASK_VIEW};

use crate::{repo_work, selected};

/// The folder asked from, and the branch asked about.
pub type Branch = (String, String);

/// The two places that draw the panel, each with its own open rows and buttons.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Seat {
    /// The tab beside a task's chat.
    Task,
    /// The pull requests page's pane.
    Page,
}

impl Seat {
    /// The name `ui_prs` knows its reads by.
    pub const fn view(self) -> &'static str {
        match self {
            Seat::Task => TASK_VIEW,
            Seat::Page => PAGE_VIEW,
        }
    }
}

/// What a pull request's row has open, dropped with the row.
#[derive(Default)]
pub struct Row {
    pub collapsed: bool,
    pub deleting: bool,
    pub comments: HashSet<String>,
}

/// The missing CLI's own buttons.
#[derive(Default)]
pub struct Missing {
    pub copied: bool,
    /// Moves with each copy, so an earlier one's timer cannot end this one's mark.
    copies: u64,
    pub checking: bool,
    pub still: bool,
}

#[derive(Default)]
pub struct SeatState {
    pub on: Option<Branch>,
    /// How many of it are drawn. Two for a moment, where one takes the
    /// other's place and mounts first.
    drawn: u32,
    pub rows: HashMap<String, Row>,
    pub missing: Missing,
    /// Whether its rows are too tall for it: then a bar takes its room from them.
    pub overflows: bool,
}

#[derive(Default)]
pub struct Panel {
    seats: [SeatState; 2],
    /// What git says each folder's HEAD is on.
    heads: HashMap<String, Option<String>>,
    /// The one open on the pull requests page. Another starts clean.
    pull: String,
    /// The selected task and whether it was mid-turn, so a turn's end is told
    /// from a switch to an idle task.
    turn: Option<(String, bool)>,
}

/// The rows scrolled, or changed size.
pub fn scrolled(app: &mut App, seat: Seat, at: ScrollPos, tx: &mut Tx) {
    let held = app.part_mut::<Panel>().seat_mut(seat);
    let over = at.max[1] > 0.5;
    if held.overflows == over {
        tx.live_only();
    }
    held.overflows = over;
}

impl Panel {
    pub fn seat(&self, seat: Seat) -> &SeatState {
        &self.seats[seat as usize]
    }

    fn seat_mut(&mut self, seat: Seat) -> &mut SeatState {
        &mut self.seats[seat as usize]
    }

    pub fn head(&self, cwd: &str) -> Option<&str> {
        self.heads.get(cwd)?.as_deref()
    }

    pub fn row_mut(&mut self, seat: Seat, url: &str) -> Option<&mut Row> {
        self.seat_mut(seat).rows.get_mut(url)
    }

    /// Notes whether the selected task is mid-turn. True when its turn has just ended.
    fn turn(&mut self, now: Option<(String, bool)>) -> bool {
        let last = std::mem::replace(&mut self.turn, now);
        let (Some((was, true)), Some((is, false))) = (&last, &self.turn) else {
            return false;
        };
        was == is
    }
}

fn panel(app: &mut App) -> &mut Panel {
    app.part_mut::<Panel>()
}

/// Points a seat at a branch, or at none. It is read once either way, and
/// polled only while the seat is on screen.
pub fn aim(app: &mut App, seat: Seat, on: Option<Branch>) {
    let state = panel(app).seat_mut(seat);
    if state.on != on {
        (state.on, state.missing) = (on, Missing::default());
    }
    point(app, seat);
    settle(app, seat);
}

fn point(app: &mut App, seat: Seat) {
    let state = panel(app).seat(seat);
    let active = state.drawn > 0;
    let (cwd, branch) = state.on.clone().unwrap_or_default();
    ui_prs::show_prs(app, seat.view(), &cwd, Some(&branch), active);
}

/// The seat came on screen, or left it.
pub fn seen(app: &mut App, seat: Seat, on: bool) {
    let state = panel(app).seat_mut(seat);
    state.drawn = if on {
        state.drawn + 1
    } else {
        state.drawn.saturating_sub(1)
    };
    point(app, seat);
}

/// Shuts everything the reader had open in a seat, as React's unmount does.
fn clear(app: &mut App, seat: Seat) {
    let state = panel(app).seat_mut(seat);
    state.missing = Missing::default();
    let rows = std::mem::take(&mut state.rows);
    for url in rows.keys() {
        ui_prs::forget_merge(app, &merge_key(seat, url));
    }
    settle(app, seat);
}

/// The main column turned to `page`, which takes down the other's panel.
/// Settings only covers what was there.
pub fn turned_to(app: &mut App, page: Page) {
    if !matches!(page, Page::Task | Page::Settings) {
        clear(app, Seat::Task);
    }
    if !matches!(page, Page::Pulls | Page::Settings) {
        forget_pull(app);
    }
}

/// The pull requests page opened a pull request, named by its checkout and number.
pub fn open_pull(app: &mut App, name: &str, on: Branch) {
    let state = panel(app);
    if state.pull != name {
        state.pull = name.into();
        clear(app, Seat::Page);
    }
    aim(app, Seat::Page, Some(on));
}

/// The page shut it, unless it has opened another since.
pub fn close_pull(app: &mut App, name: &str) {
    if app.nav.page != Page::Settings && panel(app).pull == name {
        forget_pull(app);
    }
}

fn forget_pull(app: &mut App) {
    panel(app).pull.clear();
    clear(app, Seat::Page);
}

/// Reads again what the panel shows, as its Refresh does.
pub fn refresh(app: &mut App) {
    if app.nav.page == Page::Pulls {
        ui_prs::refresh_prs(app, PAGE_VIEW);
        ui_prs::refresh_detail(app);
    } else {
        ui_prs::refresh_prs(app, TASK_VIEW);
    }
}

/// After any read: a row for each pull request on both seats, the first open.
pub fn settle_all(app: &mut App) {
    settle(app, Seat::Task);
    settle(app, Seat::Page);
}

fn settle(app: &mut App, seat: Seat) {
    let read = ui_prs::prs(app, seat.view());
    let cured = !read.prs.is_empty() || !read.error.is_some_and(PrUnavailable::cli_missing);
    let prs: Vec<_> = read
        .prs
        .iter()
        .map(|pr| {
            let deletable = pr.state != "OPEN" && pr.head_ref_exists && !pr.is_cross_repository;
            let mergeable = pr.state != "MERGED";
            (pr.url.clone(), deletable, mergeable)
        })
        .collect();
    let state = panel(app).seat_mut(seat);
    if cured {
        state.missing = Missing::default();
    }
    let stays = |url: &str| prs.iter().any(|(kept, _, mergeable)| kept == url && *mergeable);
    let done: Vec<_> = state.rows.keys().filter(|url| !stays(url)).cloned().collect();
    state.rows.retain(|url, _| prs.iter().any(|(kept, ..)| kept == url));
    for (i, (url, deletable, _)) in prs.into_iter().enumerate() {
        let row = state.rows.entry(url).or_insert_with(|| Row {
            collapsed: i != 0,
            ..Row::default()
        });
        row.deleting &= deletable;
    }
    for url in done {
        ui_prs::forget_merge(app, &merge_key(seat, &url));
    }
}

/// The name `ui_prs` keeps a row's armed merge by.
pub fn merge_key(seat: Seat, url: &str) -> String {
    format!("pr/{seat:?}/{url}/merge")
}

/// Opens a row or shuts it. What was open inside goes with it, an armed merge first.
pub fn toggle(app: &mut App, seat: Seat, url: &str) {
    if let Some(row) = panel(app).row_mut(seat, url) {
        *row = Row {
            collapsed: !row.collapsed,
            ..Row::default()
        };
        ui_prs::forget_merge(app, &merge_key(seat, url));
    }
}

/// Runs a write on `number`, the row that was pressed.
pub fn act(app: &mut App, seat: Seat, number: u64, action: PrAction, tx: &mut Tx) {
    if seat == Seat::Task {
        // Pinned: with no pick the panel follows an open pull request, so a
        // merge would turn to Changes under the reader waiting to see it land.
        app.act(Action::Panel(Some(PanelTab::Pull)), tx);
    }
    ui_prs::act(app, seat.view(), number, action, |_, _| {});
}

/// Asks again where the CLI is, or only asks the forge where it was a login
/// that was missing.
pub fn recheck(app: &mut App, seat: Seat) {
    let view = seat.view();
    let cmd = match ui_prs::prs(app, view).error {
        // The recheck also forgets glab's hosts, read before the login.
        Some(PrUnavailable::GlabNotAuthenticated(_)) => {
            return app.call("recheck_gh", json!({}), move |app, _, _| ui_prs::refresh_prs(app, view));
        }
        Some(PrUnavailable::NoCli) => "recheck_gh",
        Some(PrUnavailable::NoGlab) => "recheck_glab",
        _ => return ui_prs::refresh_prs(app, view),
    };
    let state = panel(app).seat_mut(seat);
    (state.missing.checking, state.missing.still) = (true, false);
    let on = state.on.clone();
    app.call(cmd, json!({}), move |app, reply, _| {
        let found = reply.is_ok_and(|v| v == true);
        let state = panel(app).seat_mut(seat);
        // Asked from a branch the reader has left.
        if state.on != on {
            return;
        }
        (state.missing.checking, state.missing.still) = (false, !found);
        if found {
            ui_prs::refresh_prs(app, view);
        }
    });
}

/// Copies the command that cures it, and says so for a moment.
pub fn copy_cure(app: &mut App, seat: Seat, command: String, tx: &mut Tx) {
    tx.copy(command);
    let missing = &mut panel(app).seat_mut(seat).missing;
    missing.copied = true;
    missing.copies += 1;
    let copy = missing.copies;
    // None in a snapshot, where the mark stays.
    let Some(handle) = app.handle() else { return };
    std::thread::spawn(move || {
        std::thread::sleep(Duration::from_millis(1600));
        handle.update(move |app, _| {
            let missing = &mut panel(app).seat_mut(seat).missing;
            missing.copied &= missing.copies != copy;
        });
    });
}

/// Reads git and the forge again where the selected task's turn has just ended.
pub fn look_turn(app: &mut App) {
    let now = selected(app).map(|i| {
        let busy = app.store.status_of(&i.session_id) == SessionStatus::InProgress;
        (i.session_id.clone(), busy)
    });
    if panel(app).turn(now) {
        repo_moved(app, true);
    }
}

/// The selected task's repo moved, and maybe its pull request.
pub fn repo_moved(app: &mut App, pull_request: bool) {
    look_head(app);
    if pull_request {
        ui_prs::refresh_prs(app, TASK_VIEW);
    }
}

/// Asks git which branch the selected task is on now. Its record is a guess
/// made when it was, and an agent may have moved since.
pub fn look_head(app: &mut App) {
    let Some(cwd) = selected(app).and_then(|i| repo_work(app, i)) else {
        return;
    };
    app.call("work_status", json!({ "cwd": cwd }), move |app, reply, _| {
        let heads = &mut panel(app).heads;
        match reply {
            Ok(status) => heads.insert(cwd, status["branch"].as_str().map(str::to_string)),
            Err(_) => heads.remove(&cwd),
        };
    });
}

#[cfg(test)]
mod tests;

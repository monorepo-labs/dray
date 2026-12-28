//! A bot's Tasks tab, and the cards its tasks are waiting behind, answered
//! above the chat they were started from (`TasksPanel.tsx`, `Crew.tsx`).

mod asks;
mod groups;
mod menu;
mod pr;
mod rails;
mod row;
mod status;
mod tasks;

use std::collections::HashSet;

use rune::{El, Tx};
use serde_json::Value;
use ui_base::dray_core::github::PrMark;
use ui_base::dray_core::store::SessionIndexItem;
use ui_base::store::crew::{self, CrewRow};
use ui_base::store::{LOCAL, Read};
use ui_base::{Action, App, Page, PanelTab, Part, Place, error_text};

pub use groups::Counts;
use ui_prs::MergeVia;

pub struct BotTasks;

/// What only this part remembers.
#[derive(Default)]
struct State {
    /// The task under the pointer, which draws its buttons.
    hovered: Option<String>,
    /// The task whose row itself has the focus.
    on_row: Option<String>,
    /// The task the keyboard is on a button of.
    focused: Option<String>,
    /// Delete was pressed once, on this task's menu.
    armed: Option<String>,
    /// The tasks whose subtasks are all listed, past the first few.
    unfolded: HashSet<String>,
    /// The task whose card is up, held by id: a newer one moves the count and
    /// never the card.
    picked: Option<String>,
    /// The chat the cards are above, and who asked when last looked at.
    asked: (String, Vec<String>),
    /// The card last scrolled to.
    shown: Option<String>,
    /// The session and list the cards were last worked out for.
    seen: (Option<String>, u64),
}

/// A machine other than this one that a task runs on.
struct Machine {
    id: String,
    /// What the reader calls it.
    name: String,
    /// Nothing reaches it now.
    down: bool,
}

impl Part for BotTasks {
    fn id(&self) -> &'static str {
        "bot-tasks"
    }

    fn init(&self, app: &mut App) {
        app.part_mut::<State>();
    }

    fn draw(&self, place: Place, app: &App) -> Option<El> {
        match place {
            Place::Panel(PanelTab::Tasks, id) => Some(tasks::panel(app, id)),
            Place::AboveComposer(Some(id)) if app.nav.group.is_none() => asks::card(app, id),
            Place::TaskStatus(id) => status::draw(app, id),
            _ => None,
        }
    }

    fn event(&self, _: &str, _: &Value, app: &mut App, tx: &mut Tx) {
        look(app, tx);
    }

    /// However a chat came up, the bot's own row included, which says nothing of
    /// its own here: no event need follow.
    fn frame(&self, _: f64, app: &mut App, tx: &mut Tx) -> bool {
        look(app, tx)
    }

    fn landed(&self, _: &Read, app: &mut App, tx: &mut Tx) {
        keep_up(app, tx);
    }

    fn pulls_read(&self, app: &mut App, _: &mut Tx) {
        if let Some(id) = app.nav.session.clone() {
            row::watch_merges(app, &id);
        }
    }

    fn act(&self, action: &Action, app: &mut App, tx: &mut Tx) -> bool {
        // A chat opened with a task already waiting needs its card read at once.
        if let Action::Open(id) | Action::OpenTask { id, .. } = action {
            // Back from another page, the card is brought into view again.
            if app.nav.page != Page::Task {
                app.part_mut::<State>().asked = Default::default();
            }
            asks::follow(app, id, tx);
        }
        false
    }
}

/// [`keep_up`] once the open chat or the list has moved. Whether it had.
fn look(app: &mut App, tx: &mut Tx) -> bool {
    let at = (app.nav.session.clone(), app.store.list_version);
    let moved = app.part::<State>().is_some_and(|s| s.seen != at);
    if moved {
        keep_up(app, tx);
        app.part_mut::<State>().seen = at;
    }
    moved
}

/// Reads and merges the chat that is open waits on.
fn keep_up(app: &mut App, tx: &mut Tx) {
    if let Some(id) = app.nav.session.clone() {
        asks::follow(app, &id, tx);
        row::watch_merges(app, &id);
    }
}

/// Sends a write about a task. What went wrong is said only while the reader
/// has gone nowhere since.
fn ask(app: &mut App, cmd: &str, args: Value, done: impl FnOnce(&mut App, Value, &mut Tx) + Send + 'static) {
    let here = app.store.here();
    app.call(cmd, args, move |app, reply, tx| match reply {
        Ok(reply) => done(app, reply, tx),
        Err(e) => app.store.fail(here, error_text(&e)),
    });
}

fn state(app: &App) -> &State {
    app.part::<State>().expect("made in init")
}

/// The machine a task runs on, where it is not this one.
fn machine(app: &App, id: &str) -> Option<Machine> {
    let id = app.wire().server_of_session(id);
    let servers = &app.machines.servers;
    (id != LOCAL).then(|| Machine {
        name: servers.name(&id),
        down: servers.shown_offline(&id),
        id,
    })
}

fn pr_of<'a>(app: &'a App, row: &CrewRow) -> Option<&'a PrMark> {
    crew::own_pr(row, |item| mark(app, item), |id| app.store.session(id))
}

/// The pull request on `item`'s branch. While its machine is down the repo is
/// read by name through this one, and its own last reading stands in until then.
fn mark<'a>(app: &'a App, item: &SessionIndexItem) -> Option<&'a PrMark> {
    let branch = ui_prs::session_branch(item, None);
    let own = ui_prs::pr_for(app, &item.project_path, branch.as_deref());
    let down = machine(app, &item.session_id).is_some_and(|m| m.down);
    let slug = ui_prs::known_slug(app, &item.project_path).filter(|_| down);
    slug.and_then(|slug| ui_prs::pr_for(app, &ui_prs::slug_key(slug), branch.as_deref()))
        .or(own)
}

/// The merge this machine would run for a task whose own is down.
fn merge_via(app: &App, id: &str, pr: &PrMark) -> Option<MergeVia> {
    let machine = machine(app, id).filter(|m| m.down)?;
    let slug = ui_prs::pr_repo_slug(&pr.url)?;
    Some(MergeVia::here(&machine.id, &machine.name, slug))
}

/// How many of a chat's tasks are working, ready to merge, waiting on checks
/// and the rest: the bot composer's status line.
pub fn counts(app: &App, id: &str) -> Counts {
    groups::counts(&app.store.crew_of(id), |row| pr_of(app, row))
}

#[cfg(test)]
mod tests;

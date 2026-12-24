//! A bot's Tasks tab, and the cards its tasks are waiting behind, answered
//! above the chat they were started from (`TasksPanel.tsx`, `Crew.tsx`).

mod asks;
mod crew;
mod groups;
mod menu;
mod pr;
mod rails;
mod row;
mod status;
mod tasks;

use std::collections::{HashMap, HashSet};

use rune::{El, Tx};
use serde_json::Value;
use ui_base::dray_core::github::PrMark;
use ui_base::dray_core::store::SessionIndexItem;
use ui_base::store::Read;
use ui_base::{Action, App, Page, PanelTab, Part, Place, error_text};

use crew::{CrewRow, Live, crew_rows};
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
    /// The ports a task left only serving is on, as the server judged it.
    serving: HashMap<String, Vec<u16>>,
    /// The task whose card is up, held by id: a newer one moves the count and
    /// never the card.
    picked: Option<String>,
    /// The chat the cards are above, and who asked when last looked at.
    asked: (String, Vec<String>),
    /// The card last scrolled to.
    shown: Option<String>,
    /// Worktrees asked to go, held for good once they do.
    removing: HashSet<String>,
    /// The session and list the cards were last worked out for.
    seen: (Option<String>, u64),
}

/// The other machines tasks run on, by session id. For `machines` to fill once
/// it is in; a task it does not name runs here.
#[derive(Default)]
pub struct Elsewhere(pub HashMap<String, Machine>);

#[derive(Clone, Debug, Default)]
pub struct Machine {
    pub id: String,
    /// What the reader calls it.
    pub name: String,
    /// Nothing reaches it now.
    pub down: bool,
}

impl Part for BotTasks {
    fn id(&self) -> &'static str {
        "bot-tasks"
    }

    fn init(&self, app: &mut App) {
        app.part_mut::<State>();
        app.part_mut::<Elsewhere>();
    }

    fn draw(&self, place: Place, app: &App) -> Option<El> {
        match place {
            Place::Panel(PanelTab::Tasks, id) => Some(tasks::panel(app, id)),
            Place::AboveComposer(Some(id)) => asks::card(app, id),
            Place::TaskStatus(id) => status::draw(app, id),
            _ => None,
        }
    }

    fn event(&self, name: &str, payload: &Value, app: &mut App, tx: &mut Tx) {
        note_serving(&mut app.part_mut::<State>().serving, name, payload);
        let at = (app.nav.session.clone(), app.store.list_version);
        if app.part::<State>().is_some_and(|s| s.seen != at) {
            keep_up(app, tx);
            app.part_mut::<State>().seen = at;
        }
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

/// Reads and merges the chat that is open waits on.
fn keep_up(app: &mut App, tx: &mut Tx) {
    if let Some(id) = app.nav.session.clone() {
        asks::follow(app, &id, tx);
        row::watch_merges(app, &id);
    }
}

/// Sends a write about a task. What went wrong is said only while the reader
/// has gone nowhere since (`failUnlessLeft`).
fn ask(app: &mut App, cmd: &str, args: Value, done: impl FnOnce(&mut App, Value, &mut Tx) + Send + 'static) {
    let at = (app.nav.page, app.nav.session.clone());
    app.call(cmd, args, move |app, reply, tx| match reply {
        Ok(reply) => done(app, reply, tx),
        Err(e) => fail_unless_left(app, &at, &e, tx),
    });
}

/// Says what went wrong with a write, where the reader is still `at` the page
/// and session they made it from.
fn fail_unless_left(app: &mut App, at: &(Page, Option<String>), e: &Value, tx: &mut Tx) {
    if (app.nav.page, app.nav.session.as_ref()) == (at.0, at.1.as_ref()) {
        app.act(Action::Notice(error_text(e)), tx);
    }
}

fn state(app: &App) -> &State {
    app.part::<State>().expect("made in init")
}

/// The machine a task runs on, where it is not this one.
fn machine<'a>(app: &'a App, id: &str) -> Option<&'a Machine> {
    app.part::<Elsewhere>()?.0.get(id)
}

/// Everything `id` started. A bot's chat spans a session for each agent it has
/// been on, so the earlier ones' tasks are its own.
fn crew<'a>(app: &'a App, id: &'a str) -> Vec<CrewRow<'a>> {
    let store = &app.store;
    let bot = store.session(id).and_then(|i| store.bot_at(&i.cwd));
    let mut chat: Vec<_> = store
        .sessions
        .iter()
        .filter(|i| bot.is_some() && !i.archived && i.routine_run.is_none())
        .filter(|i| store.bot_at(&i.cwd).map(|b| &b.id) == bot.map(|b| &b.id))
        .collect();
    chat.sort_by_key(|i| ui_base::store::time::millis(&i.created));
    let earlier: Vec<&str> = chat
        .iter()
        .map(|i| i.session_id.as_str())
        .take_while(|i| *i != id)
        .collect();
    let serving = &state(app).serving;
    let live = Live {
        status: &|i| store.status(i),
        asking: &|id| store.asking(id),
        tasked: &|id| store.tasks.get(id).is_some_and(|t| !t.is_empty()),
        serving: &|id| serving.get(id).map_or(&[], Vec::as_slice),
    };
    crew_rows(&store.sessions, id, &live, &earlier)
}

fn pr_of<'a>(app: &'a App, row: &CrewRow) -> Option<&'a PrMark> {
    crew::own_pr(row, |id| {
        let own = (id == row.item.session_id).then_some(row.item);
        mark(app, own.or_else(|| app.store.session(id))?)
    })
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
    groups::counts(&crew(app, id), |row| pr_of(app, row))
}

/// The server's verdict on who is left only serving. A task set that moves
/// voids it, here as there.
fn note_serving(held: &mut HashMap<String, Vec<u16>>, name: &str, payload: &Value) {
    let mut note = |p: &Value| {
        let Some(id) = p["sessionId"].as_str() else { return };
        let ports = p["ports"].as_array().into_iter().flatten();
        let ports: Vec<u16> = ports.filter_map(|p| p.as_u64()?.try_into().ok()).collect();
        if ports.is_empty() {
            held.remove(id);
        } else {
            held.insert(id.into(), ports);
        }
    };
    match name {
        "session_serving" => note(payload),
        "agent_event" if payload["payload"]["type"] == "background_tasks_changed" => {
            note(&serde_json::json!({ "sessionId": payload["sessionId"] }));
        }
        "session_deleted" => note(payload),
        "live_state" => {
            held.clear();
            for serving in payload["serving"].as_array().into_iter().flatten() {
                note_serving(held, "session_serving", serving);
            }
        }
        _ => {}
    }
}

#[cfg(test)]
mod tests;

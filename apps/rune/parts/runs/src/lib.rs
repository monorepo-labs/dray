//! Subagents and background tasks: their list in the panel, and one subagent's
//! conversation in a tab (`SubagentPanel.tsx`, `SubagentView.tsx`).
//!
//! Which runs are open is [`App::runs`], which the titlebar and the chat share.

mod event;
mod list;
mod view;

use rune::{El, Tx};
use ui_base::dray_core::store::SessionStatus;
use ui_base::{Action, App, More, PanelTab, Part, Place, View};

pub use view::Conversation;

pub struct Runs;

#[derive(Default)]
struct State {
    /// A finished row under the pointer, whose time makes way for its arrow.
    hovered: Option<String>,
    fx: view::Saved,
}

impl Part for Runs {
    fn id(&self) -> &'static str {
        "runs"
    }

    fn draw(&self, place: Place, app: &App) -> Option<El> {
        match place {
            Place::View(View::Run, id) => Some(view::draw(app, id)),
            Place::More(More::Runs, id) => list::draw(app, id),
            Place::RunRow(id, run, at) => Some(list::run_row(app, id, run, at)),
            _ => None,
        }
    }

    fn act(&self, action: &Action, app: &mut App, tx: &mut Tx) -> bool {
        let Action::OpenRun { session, run } = action else {
            return false;
        };
        open(app, session, run, tx);
        true
    }
}

/// `openSubagent`: a subagent opens as a tab of its session's row, once it has
/// something to show. A shell has nothing past its call, so it keeps the panel.
fn open(app: &mut App, session: &str, id: &str, tx: &mut Tx) {
    let transcript = app.transcript(session);
    if let Some(run) = transcript.as_ref().and_then(|t| t.run(id))
        && run.has_tab()
        && has_row(app, session)
    {
        if run.can_open() {
            open_tab(app, session, id);
        }
        return;
    }
    app.runs.expanded = Some(id.into());
    let tab = if of_bot(app, session) {
        PanelTab::Tasks
    } else {
        PanelTab::More
    };
    app.act(Action::Panel(Some(tab)), tx);
}

fn open_tab(app: &mut App, session: &str, id: &str) {
    if let Some(run) = app.transcript(session).as_ref().and_then(|t| t.run(id)) {
        app.runs.open(session, run);
        app.nav.view = View::Run;
    }
}

/// Whether the titlebar's row is this session's own, so a tab has somewhere to go.
/// One open in a bot's row is not: the row is the bot's.
fn has_row(app: &App, session: &str) -> bool {
    app.nav.session.as_deref() == Some(session) && app.nav.row.is_none()
}

fn of_bot(app: &App, session: &str) -> bool {
    let cwd = app.store.session(session).map(|i| i.cwd.as_str());
    cwd.is_some_and(|cwd| app.store.bot_at(cwd).is_some())
}

/// Whether a child is running to stop anything in. One that was killed leaves
/// its runs looking unfinished, and their tasks died with it.
fn live(app: &App, session: &str) -> bool {
    app.store.status_of(session) == SessionStatus::InProgress || app.store.tasks.contains_key(session)
}

#[cfg(test)]
mod tests;

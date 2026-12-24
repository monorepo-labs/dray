//! The page a task starts on: which project, machine, worktree and branch it
//! gets, the drafts saved for later, and warming an agent while it is written.
//!
//! What the next task starts with is [`ui_base::Start`]; the composer sends on it.

mod branches;
mod drafts;
mod groups;
mod machines;
mod marks;
mod paths;
mod prewarm;
mod state;
mod tools;

use rune::{El, KeyEvent, ScrollSpec, Tx, col};
use ui_base::{Action, App, Page, Part, Place, Shortcut, Value, pressed};

pub use machines::{Account, Login, Machines, Server, Size, Sizes};
use state::State;

pub struct NewTask;

/// How far down the window the composer sits. Held there rather than centred,
/// so it grows downwards alone as the reader types.
const DROP: f32 = 0.13;

impl Part for NewTask {
    fn id(&self) -> &'static str {
        "new-task"
    }

    fn init(&self, app: &mut App) {
        state::init(app);
    }

    fn draw(&self, place: Place, app: &App) -> Option<El> {
        match place {
            Place::Page(Page::NewTask) => Some(page(app)),
            Place::ComposerTools(None) => Some(tools::row(app)),
            Place::Overlay => {
                tools::float(app);
                None
            }
            _ => None,
        }
    }

    fn connected(&self, app: &mut App) {
        state::connected(app);
    }

    fn event(&self, name: &str, _: &Value, app: &mut App, tx: &mut Tx) {
        state::event(app, name, tx);
    }

    fn key(&self, key: &KeyEvent, app: &mut App, tx: &mut Tx) -> bool {
        if pressed(app, Shortcut::ComposerDraft, key, tx) {
            return state::save_draft(app, tx);
        }
        if app.nav.page != Page::NewTask {
            return false;
        }
        let is = |s| pressed(app, s, key, tx);
        let took = if is(Shortcut::ProjectNext) {
            state::next_project(app)
        } else if is(Shortcut::ServerNext) {
            let next = state::next_server(app);
            next.is_some_and(|path| {
                state::select(app, Some(path));
                true
            })
        } else if is(Shortcut::WorktreeToggle) && state::offers_worktree(app) {
            state::toggle_worktree(app);
            true
        } else {
            false
        };
        if took {
            state::settle(app, tx);
        }
        took
    }

    fn act(&self, action: &Action, app: &mut App, tx: &mut Tx) -> bool {
        match action {
            // The rest of the app moves the page; this only tidies up behind it.
            Action::Open(_) => state::leave(app, tx),
            Action::Go(Page::NewTask) => state::compose(app, tx),
            Action::Picked => state::settle(app, tx),
            Action::Write(key, text) => state::heard(app, key, text, false, tx),
            Action::Typed(key, text) => {
                state::heard(app, key, text, true, tx);
                return true;
            }
            Action::Dictating(on) => {
                state::dictating(app, *on, tx);
                return true;
            }
            Action::Sending => {
                state::sending(app, tx);
                return true;
            }
            Action::Sent(made) => {
                state::sent(app, *made, tx);
                return true;
            }
            Action::PickProject(path) => {
                state::select(app, path.clone());
                state::settle(app, tx);
                return true;
            }
            Action::SwitchBranch(how) => {
                state::switch(app, *how);
                return true;
            }
            Action::OpenDraft(id) => {
                state::open_draft(app, id, tx);
                return true;
            }
            Action::DeleteDraft(id) => {
                state::delete_draft(app, id, tx);
                return true;
            }
            _ => {}
        }
        false
    }
}

fn page(app: &App) -> El {
    col()
        .key("new-task")
        .w_full()
        .h_full()
        .min_h(0.0)
        .items_center()
        .scroll(ScrollSpec::default())
        .child(
            col()
                .w_full()
                .pt(app.window.get().size.1 * DROP)
                .children(app.draw_all(Place::AboveComposer(None)))
                .children(app.draw(Place::Composer(None))),
        )
}

/// The machines a task could go to, for a scene to fill.
pub fn machines(app: &mut App) -> &mut Machines {
    &mut app.part_mut::<State>().machines
}

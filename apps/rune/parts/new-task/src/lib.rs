//! The page a task starts on: which project, machine, worktree and branch it
//! gets, the drafts saved for later, and warming an agent while it is written.
//!
//! What the next task starts with is [`ui_base::Start`]; the composer sends on it.

mod branches;
mod drafts;
mod groups;
mod paths;
mod prewarm;
mod state;
mod tools;

use rune::{El, KeyEvent, ScrollSpec, Tx, col};
use ui_base::kit::bent;
use ui_base::landing::{PAGE, landing};
use ui_base::{Action, App, Page, Part, Place, Shortcut, Value, holiday, pressed};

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
            Place::ComposerTools(None) => tools::row(app),
            Place::StartMachine(checkouts, path) => tools::start_machine(app, checkouts, path),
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

    fn event_from(&self, server: &str, name: &str, _: &Value, app: &mut App, _: &mut Tx) {
        state::event(app, server, name);
    }

    fn frame(&self, _: f64, app: &mut App, tx: &mut Tx) -> bool {
        state::follow(app, tx)
    }

    fn key(&self, key: &KeyEvent, app: &mut App, tx: &mut Tx) -> bool {
        if pressed(app, Shortcut::ComposerDraft, key, tx) {
            return state::save_draft(app);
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
            state::settle(app);
        }
        took
    }

    fn act(&self, action: &Action, app: &mut App, tx: &mut Tx) -> bool {
        match action {
            // The rest of the app moves the page; this only tidies up behind it.
            Action::Open(id) | Action::OpenTask { id, .. } => state::opening(app, id),
            Action::OpenBot(id) => {
                // One with no chat comes up on this page, which `follow` sees.
                let bot = app.store.bots.iter().find(|b| b.id == *id);
                if let Some(chat) = bot.and_then(|b| app.store.bot_session(b)) {
                    let chat = chat.session_id.clone();
                    state::opening(app, &chat);
                }
            }
            Action::Go(Page::NewTask) => state::compose(app),
            Action::Picked => state::settle(app),
            Action::Compose { session, text, .. } => state::heard(app, session, text, false),
            Action::Typed(typing) => state::heard(app, &typing.session, &typing.text, true),
            Action::Dictating(on) => {
                state::dictating(app, *on);
                return true;
            }
            Action::Sending(send) => {
                state::sending(app, send);
                return true;
            }
            // Heard, never taken: the composer has its own half to do.
            Action::PromptSent(prompt) => state::sent(app, prompt.id.as_deref(), true, tx),
            Action::GiveBack(back) => state::sent(app, back.prompt.id.as_deref(), false, tx),
            Action::PickProject(path) => {
                state::select(app, path.clone());
                state::settle(app);
                return true;
            }
            Action::SwitchBranch { branch, stash } => {
                state::switch(app, branch.clone(), *stash);
                return true;
            }
            Action::NewTaskIn(path) => {
                state::compose_in(app, path.clone(), tx);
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
    let composer = col()
        .w_full()
        .shrink_by(0.0)
        .pt(app.window.get().size.1 * DROP)
        .children(app.draw(Place::Composer(None)));
    // As tall as the page, so what stands at its foot has the room the composer
    // leaves, and taller where the composer needs it.
    let column = col().w_full().min_h_frac(1.0).child(composer);
    let page = col()
        .w_full()
        .h_full()
        .min_h(0.0)
        .scroll(ScrollSpec::default())
        .child(column.children(app.draw(Place::Foot(Page::NewTask))));
    let page = app.look().scroll_box(PAGE, page);
    match landing(app) {
        Some(l) => bent(app.look(), page, &l.wave, holiday::horizon(app)[0]),
        None => page,
    }
}

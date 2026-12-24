//! The composer: the box a prompt is typed in, its toolbar, and sending
//! (`ChatInput.tsx`, and what `App.tsx` and `useSessions.ts` do around it).

mod attach_line;
mod context;
mod errands;
mod fit;
mod keys;
mod parse;
mod send;
mod state;
mod suggest;
mod view;

pub use ui_attachments::MAX_UPLOAD_BYTES;

use rune::{El, KeyEvent, Tx};
use ui_base::{Action, App, Part, Place, Value};

pub struct Composer;

impl Part for Composer {
    fn id(&self) -> &'static str {
        "composer"
    }

    fn draw(&self, place: Place, app: &App) -> Option<El> {
        match place {
            Place::Composer(session) => Some(view::draw(app, session)),
            Place::Overlay => {
                attach_line::float(app);
                None
            }
            _ => None,
        }
    }

    fn init(&self, app: &mut App) {
        state::hold_back(app);
    }

    fn connected(&self, app: &mut App) {
        suggest::connected(app);
    }

    fn focus(&self, focused: bool, app: &mut App, _: &mut Tx) {
        if let Some(shown) = &mut state::state(app).shown {
            shown.editor.window_focused(focused);
        }
    }

    fn event_from(&self, server: &str, name: &str, payload: &Value, app: &mut App, _: &mut Tx) {
        suggest::event(app, server, name, payload);
    }

    fn frame(&self, _: f64, app: &mut App, tx: &mut Tx) -> bool {
        attach_line::follow(app, tx);
        state::sync(app, tx)
    }

    fn key(&self, key: &KeyEvent, app: &mut App, tx: &mut Tx) -> bool {
        keys::elsewhere(app, key, tx)
    }

    fn act(&self, action: &Action, app: &mut App, tx: &mut Tx) -> bool {
        match action {
            // Heard, never taken: the new-task page and the menus follow it too.
            Action::Compose { session, text, caret } => {
                state::composed(app, session, text, *caret, tx);
                return false;
            }
            Action::Insert(text) => state::insert(app, text, tx),
            Action::AppendDraft { composer, text } => state::append(app, composer, text, tx),
            Action::ReplaceInDraft { composer, old, new } => state::replace(app, composer, old, new, tx),
            Action::ComposerError(None) => app.store.error = None,
            Action::ComposerError(Some(why)) => app.store.say(why),
            Action::FocusComposer => state::focus(app, tx),
            Action::Submit => drop(send::submit(app, tx)),
            Action::SendPrompt(text) => send::prompt(app, text.clone(), tx),
            // Heard, as the new-task page has its own half to do.
            Action::GiveBack(back) => {
                errands::let_go(app, &back.prompt);
                send::back(app, back, tx);
                return false;
            }
            _ => return errands::heard(app, action, tx),
        }
        true
    }
}

#[cfg(test)]
mod tests;

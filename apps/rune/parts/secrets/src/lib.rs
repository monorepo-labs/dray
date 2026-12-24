//! The cards an agent raises for a secret or a sign-in, and the line each
//! leaves once it is answered.
//!
//! A value goes from its field to the server answering, which writes it to an
//! owner-only file and tells the agent the path. It is held masked, wiped with
//! its card, and never logged.

pub mod ask;
mod bits;
pub mod choices;
mod group;
mod machine_picker;
mod machines;
mod names;
mod picker;
mod rows;
mod sign_in;
mod single;
pub mod state;
#[cfg(test)]
mod tests;
mod vault_menu;

use std::sync::Arc;

use rune::{El, Tx};
use ui_base::dray_core::events::{AgentEvent, AgentEventPayload as P};
use ui_base::{App, Part, Place, Value};

use crate::ask::card_asks;
pub use crate::state::State;
use crate::state::takes_caret;

pub struct Secrets;

impl Part for Secrets {
    fn id(&self) -> &'static str {
        "secrets"
    }

    fn init(&self, app: &mut App) {
        app.part_mut::<State>();
    }

    fn draw(&self, place: Place, app: &App) -> Option<El> {
        match place {
            Place::Ask(event) | Place::AskBeside(event) => match &event.payload {
                P::VaultUnlockRequested { request_id, names } => {
                    let session = &event.session_id;
                    let key = format!("vault/{request_id}");
                    Some(ui_vault::unlock_card(
                        app,
                        &key,
                        session,
                        names,
                        takes_caret(app, session),
                    ))
                }
                P::SecretRequested { bot: false, .. } => Some(card(app, event)),
                _ => None,
            },
            Place::Overlay => Some(state::watch(app)),
            Place::Row(_, event) => rows::draw(app, event),
            _ => None,
        }
    }

    fn event(&self, name: &str, payload: &Value, app: &mut App, _: &mut Tx) {
        let answered = &payload["payload"];
        if name == "agent_event"
            && answered["type"] == "secret_answered"
            && let Some(id) = answered["requestId"].as_str()
        {
            state::answered(app, id);
        }
    }
}

/// `SecretCard`: several names asked together draw as one card with a field
/// each, a name asked alone as it always has.
fn card(app: &App, event: &AgentEvent) -> El {
    let asks = card_asks(app, event);
    match asks.as_slice() {
        // Drawn with the group's first.
        [] => rune::el(),
        [ask] => match &ask.sign_in {
            Some(sign_in) => sign_in::draw(app, ask.clone(), sign_in),
            None => single::draw(app, ask.clone()),
        },
        _ => group::draw(app, Arc::new(asks)),
    }
}

/// The chat a card was already up in became the one being read, as a pane
/// beside another does when it is clicked.
fn read_again(app: &mut App, session: &str, tx: &mut Tx) {
    let Some(open) = app.transcript(session) else { return };
    for event in &open.asks {
        let asks = card_asks(app, event);
        let up = |id: &str| app.part::<State>().is_some_and(|s| s.is_up(id, asks.len() > 1));
        match asks.as_slice() {
            [] => {}
            [first, ..] if !up(&first.id) => {}
            [ask] if ask.sign_in.is_some() => sign_in::take_caret(app, ask, tx),
            [ask] => single::read_again(app, ask, tx),
            _ => group::take_caret(app, &Arc::new(asks), tx),
        }
    }
}

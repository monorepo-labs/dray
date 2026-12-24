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
pub mod machines;
mod names;
mod picker;
mod rows;
mod sign_in;
mod single;
pub mod state;
#[cfg(test)]
mod tests;
mod vault_menu;

use rune::{El, Tx};
use ui_base::{App, Part, Place, Value};

use crate::ask::{Ask, card_asks};
pub use crate::state::State;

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
            Place::Ask(event) => Some(card(app, Ask::of(event)?)),
            Place::Row(_, event, _) => rows::draw(app, event),
            _ => None,
        }
    }

    fn event(&self, name: &str, payload: &Value, app: &mut App, _: &mut Tx) {
        machines::event(app, name, payload);
        let answered = &payload["payload"];
        if name == "agent_event"
            && answered["type"] == "secret_answered"
            && let Some(id) = answered["requestId"].as_str()
        {
            app.part_mut::<State>().forget(id);
        }
    }
}

/// `SecretCard`: several names asked together draw as one card with a field
/// each, a name asked alone as it always has.
fn card(app: &App, ask: Ask) -> El {
    let mut asks = card_asks(app, ask);
    match asks.len() {
        // Drawn with the group's first.
        0 => rune::el(),
        1 => {
            let ask = asks.remove(0);
            match ask.sign_in.clone() {
                Some(sign_in) => sign_in::draw(app, ask, &sign_in),
                None => single::draw(app, ask),
            }
        }
        _ => group::draw(app, asks),
    }
}

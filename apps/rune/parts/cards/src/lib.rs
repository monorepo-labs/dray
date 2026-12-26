//! The cards an agent waits behind: may it run this, and what does the reader want.
//!
//! `permission` and `question` draw one each, `form` holds a question's answers
//! and the rules of its keys, and `keys` says which card a keystroke reaches.

mod form;
mod keys;
mod permission;
mod question;
#[cfg(test)]
mod tests;

use std::collections::{HashMap, HashSet};

use rune::{El, KeyEvent, Tx};
use ui_base::dray_core::events::{AgentEvent, AgentEventPayload as P};
use ui_base::servers::held::{Card, Closes, answer_card};
use ui_base::store::request_of;
use ui_base::{App, Part, Place, Value, error_text};

use form::Form;

pub struct Cards;

/// What the reader did to the cards, by request. It outlives a card that leaves
/// the screen: this is the only copy of a half-filled form.
#[derive(Default)]
struct State {
    forms: HashMap<String, Form>,
    /// The option Return presses, where the reader moved it.
    picks: HashMap<String, String>,
    /// Answered here. The reply can only be used once, so its buttons are off
    /// until the reader leaves the chat and comes back.
    sent: HashSet<String>,
    /// Questions that took the caret since the reader came to this chat.
    focused: HashSet<String>,
    /// Closed by the server, and drawn until they are gone.
    decided: Vec<String>,
    /// Cards on screen beside another session's chat, first to arrive first.
    crew: Vec<String>,
    /// The card last clicked, which has the keys until it goes from the screen.
    preferred: Option<String>,
    /// How wide a command or a preview is, and the room it has.
    widths: HashMap<String, [f32; 2]>,
    /// The chat that has the keys, and the visit it was opened on: another pane
    /// of the same grid takes the first and not the second.
    chat: Option<String>,
    visit: u64,
}

impl State {
    /// Another chat came on screen: its cards start as new, but for their answers.
    fn arrive(&mut self) {
        self.sent.clear();
        self.focused.clear();
        self.picks.clear();
        self.widths.clear();
        for request in std::mem::take(&mut self.decided) {
            self.forms.remove(&request);
        }
        self.forms.values_mut().for_each(Form::put_away);
    }
}

/// Answers a card on the server that asked. While that one is down the card
/// closes here, and the answer goes once it is back.
fn respond(app: &mut App, session: &str, request: &str, cmd: &'static str, what: (&str, Value)) {
    if !app.part_mut::<State>().sent.insert(request.into()) {
        return;
    }
    let mut args = ui_base::json!({ "sessionId": session, "requestId": request });
    args[what.0] = what.1;
    let card = Card {
        session: session.into(),
        harness: app.store.session(session).map(|s| s.harness.wire_name()),
        // The store closes one of these by its request alone.
        seq: 0,
        closes: Closes::Permission(request.into()),
    };
    let here = app.store.here();
    answer_card(app, cmd, args, card, move |app, reply| {
        if let Err(e) = reply {
            app.store.fail(here, error_text(&e));
        }
    });
}

impl Part for Cards {
    fn id(&self) -> &'static str {
        "cards"
    }

    fn init(&self, app: &mut App) {
        app.part_mut::<State>();
    }

    fn frame(&self, _: f64, app: &mut App, _: &mut Tx) -> bool {
        let (chat, visit) = (app.nav.session.clone(), app.nav.visit);
        let state = app.part_mut::<State>();
        let moved = state.chat != chat;
        if moved {
            state.chat = chat;
            state.preferred = None;
        }
        let came = std::mem::replace(&mut state.visit, visit) != visit;
        if came {
            state.arrive();
        }
        moved || came
    }

    fn event(&self, name: &str, payload: &Value, app: &mut App, _: &mut Tx) {
        let payload = &payload["payload"];
        if name != "agent_event" || payload["type"] != "permission_decided" {
            return;
        }
        if let Some(request) = payload["requestId"].as_str() {
            app.part_mut::<State>().decided.push(request.into());
        }
    }

    fn key(&self, key: &KeyEvent, app: &mut App, tx: &mut Tx) -> bool {
        keys::press(app, key, tx)
    }

    fn draw(&self, place: Place, app: &App) -> Option<El> {
        let (ask, beside) = match place {
            Place::Ask(ask) => (ask, false),
            Place::AskBeside(ask) => (ask, true),
            _ => return None,
        };
        let request = request_of(ask)?;
        let card = match &ask.payload {
            P::PermissionRequested { .. } => permission::draw(app, ask, request, beside)?,
            P::QuestionsAsked { questions, .. } => question::draw(app, ask, request, questions, beside)?,
            _ => return None,
        };
        Some(keys::claims(request, card, beside))
    }
}

/// Whether `ask` is the open chat's own. In a grid, only the focused pane's is.
fn own(app: &App, ask: &AgentEvent) -> bool {
    app.nav.session.as_ref() == Some(&ask.session_id)
}

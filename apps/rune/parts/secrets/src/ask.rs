//! One secret an agent asked for, and which asks one card draws.

use std::sync::Arc;

use ui_base::App;
use ui_base::dray_core::events::{AgentEvent, AgentEventPayload as P, SecretTask, SignIn};
use ui_turns::secret_card;

/// An open `secret_requested`, with the session it is open in.
#[derive(Clone, Debug)]
pub struct Ask {
    pub session: String,
    pub seq: u64,
    pub id: String,
    pub name: String,
    pub label: Option<String>,
    pub reason: String,
    pub url: Option<String>,
    pub saved_names: Vec<String>,
    pub closest: Option<String>,
    /// A bot's task on another machine asked; this machine keeps its secrets.
    pub task: Option<SecretTask>,
    pub sign_in: Option<SignIn>,
}

impl Ask {
    /// `None` for anything but an ask that draws a card: a task's own record
    /// of asking its bot draws a line.
    pub fn of(event: &AgentEvent) -> Option<Ask> {
        let P::SecretRequested {
            request_id,
            name,
            label,
            reason,
            url,
            saved_names,
            closest,
            bot: false,
            task,
            sign_in,
            ..
        } = &event.payload
        else {
            return None;
        };
        Some(Ask {
            session: event.session_id.clone(),
            seq: event.seq,
            id: request_id.clone(),
            name: name.clone(),
            label: label.clone(),
            reason: reason.clone(),
            url: url.clone(),
            saved_names: saved_names.clone(),
            closest: closest.clone(),
            task: task.clone(),
            sign_in: sign_in.clone(),
        })
    }

    pub fn saved_there(&self) -> bool {
        self.task.as_ref().is_some_and(|t| t.saved_there)
    }
}

/// Whether `request`'s card is still up in `session`.
pub fn is_open(app: &App, session: &str, request: &str) -> bool {
    let of = |e: &AgentEvent| matches!(&e.payload, P::SecretRequested { request_id, .. } if request_id == request);
    app.transcript(session).is_some_and(|t| t.asks.iter().any(|e| of(e)))
}

/// The asks the card for `event` draws, none where its group's first draws them.
pub fn card_asks(app: &App, event: &AgentEvent) -> Vec<Arc<Ask>> {
    let open = app.transcript(&event.session_id);
    let asks = open.as_ref().map_or(&[][..], |t| &t.asks);
    match asks.iter().find(|e| e.id == event.id) {
        Some(led) => secret_card(asks, led)
            .into_iter()
            .filter_map(|e| Ask::of(e))
            .map(Arc::new)
            .collect(),
        // Drawn from outside the log, as the crew's card is before its chat is read.
        None => Ask::of(event).map(Arc::new).into_iter().collect(),
    }
}

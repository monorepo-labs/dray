//! One secret an agent asked for, and which asks one card draws.

use std::collections::HashSet;
use std::sync::Arc;

use ui_base::App;
use ui_base::dray_core::events::{AgentEvent, AgentEventPayload as P, SecretTask, SignIn};

/// An open `secret_requested`, with the session it is open in.
#[derive(Clone, Debug)]
pub struct Ask {
    pub session: String,
    pub id: String,
    pub name: String,
    pub label: Option<String>,
    pub reason: String,
    pub url: Option<String>,
    pub saved_names: Vec<String>,
    pub closest: Option<String>,
    /// A bot's task on another machine asked; this machine keeps its secrets.
    pub task: Option<SecretTask>,
    pub group: Option<String>,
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
            group,
            sign_in,
            ..
        } = &event.payload
        else {
            return None;
        };
        Some(Ask {
            session: event.session_id.clone(),
            id: request_id.clone(),
            name: name.clone(),
            label: label.clone(),
            reason: reason.clone(),
            url: url.clone(),
            saved_names: saved_names.clone(),
            closest: closest.clone(),
            task: task.clone(),
            group: group.clone(),
            sign_in: sign_in.clone(),
        })
    }

    pub fn saved_there(&self) -> bool {
        self.task.as_ref().is_some_and(|t| t.saved_there)
    }
}

/// The requests of `session` that have been answered, as its log says.
fn answered<'a>(app: &'a App, session: &str) -> HashSet<&'a str> {
    let events = app.store.chats.get(session).map(|c| c.events.as_slice());
    let closed = events.unwrap_or_default().iter().filter_map(|e| match &e.payload {
        P::SecretAnswered { request_id, .. } => Some(request_id.as_str()),
        _ => None,
    });
    closed.collect()
}

/// Whether `request`'s card is still up in `session`.
pub fn is_open(app: &App, session: &str, request: &str) -> bool {
    !answered(app, session).contains(request)
}

/// `secretCard`: the asks one card draws, led by `ask`. Its whole group where
/// it is the group's first, none where another ask leads, and itself where it
/// was asked alone.
pub fn card_asks(app: &App, ask: Ask) -> Vec<Arc<Ask>> {
    let Some(group) = ask.group.clone() else {
        return vec![Arc::new(ask)];
    };
    let answered = answered(app, &ask.session);
    let events = app.store.chats.get(&ask.session).map(|c| c.events.as_slice());
    let of_group = events.unwrap_or_default().iter().filter(|e| match &e.payload {
        P::SecretRequested {
            group: Some(g),
            request_id,
            ..
        } => *g == group && !answered.contains(request_id.as_str()),
        _ => false,
    });
    let asks: Vec<Arc<Ask>> = of_group.filter_map(|e| Ask::of(e)).map(Arc::new).collect();
    match asks.first() {
        Some(first) if first.id != ask.id => Vec::new(),
        Some(_) => asks,
        // Drawn from outside the log, as the crew's card is before its chat is read.
        None => vec![Arc::new(ask)],
    }
}

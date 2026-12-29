//! A card's answer whose session's server could not be reached: sent once that
//! server is back, then dropped whatever it answers, since a task gone or a
//! child that died with its machine has nobody left to tell.

use chrono::{SecondsFormat, Utc};
use serde_json::{Value, json};
use ui_wire::Reply;

use crate::Host;

#[derive(Default)]
pub(crate) struct Held {
    answers: Vec<Answer>,
    next: u64,
}

#[derive(Clone)]
struct Answer {
    id: u64,
    server: String,
    cmd: String,
    args: Value,
    requests: Vec<String>,
}

impl Held {
    /// Whether `request`'s answer is waiting for its server: its card is closed
    /// here, so a reconnect's `live_state` must not draw it again.
    pub fn holds(&self, request: &str) -> bool {
        self.answers.iter().any(|h| h.requests.iter().any(|r| r == request))
    }
}

/// What a card answered here closes, so it leaves the chat at once.
#[derive(Clone, Debug)]
pub struct Card {
    pub session: String,
    /// The session's agent, as the wire spells it. `None` reads as Claude Code.
    pub harness: Option<String>,
    /// Its newest ask's own `seq`: only what sorts after an ask closes it.
    pub seq: u64,
    pub closes: Closes,
}

#[derive(Clone, Debug)]
pub enum Closes {
    /// A permission or question, by its request.
    Permission(String),
    /// Secrets asked for together: each one's request, and its name.
    Secrets(Vec<(String, String)>),
}

/// The server failed to carry the call, as opposed to refusing it.
fn unreached(error: &Value) -> bool {
    let said = error.as_str().unwrap_or_default();
    [
        "is not connected",
        "lost the connection to",
        "connection closed before the server answered",
    ]
    .iter()
    .any(|w| said.contains(w))
}

/// Answers a card on its session's server. Where that server can't be reached,
/// the card closes here and the answer goes once it is back, which counts as
/// done.
pub fn answer_card<H: Host>(
    app: &mut H,
    cmd: &str,
    args: Value,
    card: Card,
    done: impl FnOnce(&mut H, Reply) + Send + 'static,
) {
    let server = app.wire().server_of_session(&card.session);
    let machines = app.machines();
    if !machines.servers.connected(&server) {
        hold(app, &server, cmd, args, &card);
        return done(app, Ok(Value::Null));
    }
    let (held, to, again) = (args.clone(), server.clone(), cmd.to_string());
    app.call_on(Some(&server), cmd, args, move |app, reply| match reply {
        Err(e) if unreached(&e) => {
            hold(app, &to, &again, held, &card);
            done(app, Ok(Value::Null));
        }
        reply => done(app, reply),
    });
}

/// Answers a secret card. A decline is held like any card's answer; a value
/// first wakes a stopped sandbox, since it can't wait in this app.
pub fn answer_secret_card<H: Host>(
    app: &mut H,
    cmd: &str,
    args: Value,
    card: Card,
    declined: bool,
    done: impl FnOnce(&mut H, Reply) + Send + 'static,
) {
    if declined {
        return answer_card(app, cmd, args, card, done);
    }
    let server = app.wire().server_of_session(&card.session);
    if !app.machines().servers.asleep(&server) {
        return app.call_on(Some(&server), cmd, args, done);
    }
    let cmd = cmd.to_string();
    app.wake(&server.clone(), move |app, woken| match woken {
        Ok(()) => app.call_on(Some(&server), &cmd, args, done),
        Err(e) => done(app, Err(e.into())),
    });
}

fn hold<H: Host>(app: &mut H, server: &str, cmd: &str, args: Value, card: &Card) {
    let requests = match &card.closes {
        Closes::Permission(request) => vec![request.clone()],
        Closes::Secrets(asked) => asked.iter().map(|(request, _)| request.clone()).collect(),
    };
    let held = &mut app.machines().held;
    held.next += 1;
    held.answers.push(Answer {
        id: held.next,
        server: server.into(),
        cmd: cmd.into(),
        args,
        requests,
    });
    for payload in closing(&card.closes) {
        // Never logged: the server's own answer lands once it is back.
        let event = json!({
            "id": format!("held-{}", uuid::Uuid::new_v4()),
            "sessionId": card.session,
            "harness": card.harness.as_deref().unwrap_or("claude_code"),
            "seq": card.seq,
            "ts": Utc::now().to_rfc3339_opts(SecondsFormat::Millis, true),
            "turnId": null,
            "subagent": null,
            "payload": payload,
        });
        app.hear(server, "agent_event", event);
    }
}

/// What closes a card without drawing a row: a decision marked automatic, or a
/// secret withdrawn. The server's own answer draws the row once it lands.
fn closing(card: &Closes) -> Vec<Value> {
    match card {
        Closes::Permission(request) => vec![json!({
            "type": "permission_decided", "requestId": request, "toolUseId": "",
            "behavior": "deny", "label": "", "automatic": true,
        })],
        Closes::Secrets(asked) => asked
            .iter()
            .map(|(request, name)| {
                json!({ "type": "secret_answered", "requestId": request, "name": name, "outcome": "withdrawn" })
            })
            .collect(),
    }
}

/// Sends every answer held for `server`, oldest first.
pub(crate) fn flush<H: Host>(app: &mut H, server: &str) {
    let mine = app.machines().held.answers.iter().filter(|h| h.server == server);
    let mut mine: Vec<Answer> = mine.cloned().collect();
    mine.reverse();
    send_next(app, mine);
}

/// `left` is newest first, so the oldest comes off the end.
fn send_next<H: Host>(app: &mut H, mut left: Vec<Answer>) {
    let Some(answer) = left.pop() else { return };
    let Answer {
        id, server, cmd, args, ..
    } = answer;
    let sent = cmd.clone();
    app.call_on(Some(&server), &cmd, args, move |app, reply| {
        if let Err(e) = reply {
            if unreached(&e) {
                return;
            }
            log::warn!("held answer refused: {sent}: {e}");
        }
        app.machines().held.answers.retain(|h| h.id != id);
        send_next(app, left);
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::{Fake, up};
    use std::sync::{Arc, Mutex};

    /// `box:task` lives on `box`.
    fn app(connected: bool) -> Fake {
        let mut app = Fake::default();
        app.wire.note_session("task", "box");
        up(&mut app, "box", connected);
        app.commands();
        app.heard.clear();
        app
    }

    fn permission(request: &str) -> Card {
        Card {
            session: "task".into(),
            harness: None,
            seq: 7,
            closes: Closes::Permission(request.into()),
        }
    }

    fn secret(request: &str, name: &str) -> Card {
        Card {
            closes: Closes::Secrets(vec![(request.into(), name.into())]),
            ..permission("")
        }
    }

    fn closed(app: &Fake) -> Vec<Value> {
        let events = app.heard.iter().filter(|h| h.1 == "agent_event");
        events.map(|h| h.2["payload"].clone()).collect()
    }

    /// Answers `p` and gives what the card was told.
    fn answer(app: &mut Fake, cmd: &str, card: Card, declined: Option<bool>) -> Reply {
        let told = Arc::new(Mutex::new(None));
        let tell = told.clone();
        let done = move |_: &mut Fake, reply| *tell.lock().unwrap() = Some(reply);
        let args = json!({ "requestId": "r" });
        match declined {
            Some(declined) => answer_secret_card(app, cmd, args, card, declined, done),
            None => answer_card(app, cmd, args, card, done),
        }
        told.lock().unwrap().take().expect("the card was told")
    }

    #[test]
    fn sends_straight_away_where_the_server_is_up() {
        let mut app = app(true);
        answer(&mut app, "respond_permission", permission("p1"), None).unwrap();
        assert_eq!(app.sent[0].args, json!({ "requestId": "r" }));
        assert_eq!(app.commands(), ["box respond_permission"]);
        assert!(closed(&app).is_empty() && !app.machines.held.holds("p1"));
    }

    #[test]
    fn closes_the_card_at_once_while_the_server_is_down_and_sends_once_it_is_back() {
        let mut app = app(false);
        answer(&mut app, "respond_permission", permission("p1"), None).unwrap();
        assert!(app.commands().is_empty());
        assert_eq!(
            closed(&app),
            [json!({
                "type": "permission_decided", "requestId": "p1", "toolUseId": "",
                "behavior": "deny", "label": "", "automatic": true,
            })]
        );
        assert!(app.machines.held.holds("p1"));
        // The core reads what closes it as one of its own events.
        let event = app.heard[0].2.clone();
        serde_json::from_value::<dray_core::events::AgentEvent>(event).unwrap();

        // Its server still has the card open until the answer lands.
        let mut state = json!({ "asks": [{ "sessionId": "task", "payload": { "requestId": "p1" } }] });
        crate::heard(&mut app, "box", "live_state", &mut state);
        assert_eq!(state["asks"], json!([]));

        up(&mut app, "box", true);
        assert_eq!(app.commands(), ["box respond_permission"]);
        assert!(!app.machines.held.holds("p1"));
    }

    #[test]
    fn holds_a_call_that_lost_its_connection_and_drops_one_refused_once_back() {
        let mut app = app(true);
        app.replies.push_back(Err("box is not connected".into()));
        answer(&mut app, "answer_secret_request", secret("s1", "GH_TOKEN"), Some(true)).unwrap();
        assert_eq!(
            closed(&app),
            [json!({ "type": "secret_answered", "requestId": "s1", "name": "GH_TOKEN", "outcome": "withdrawn" })]
        );
        up(&mut app, "box", false);
        app.replies.push_back(Err("this card is already closed".into()));
        up(&mut app, "box", true);
        assert!(!app.machines.held.holds("s1"));
    }

    #[test]
    fn holds_an_answer_through_a_second_drop_while_resending() {
        let lost = || Err("lost the connection to box".into());
        let mut app = app(true);
        app.replies.push_back(lost());
        answer(&mut app, "respond_permission", permission("p2"), None).unwrap();
        assert!(app.machines.held.holds("p2"));

        up(&mut app, "box", false);
        app.replies.push_back(lost());
        up(&mut app, "box", true);
        assert!(app.machines.held.holds("p2"));

        up(&mut app, "box", false);
        up(&mut app, "box", true);
        assert_eq!(app.commands().len(), 3);
        assert!(!app.machines.held.holds("p2"));
    }

    #[test]
    fn sends_what_it_held_oldest_first() {
        let mut app = app(false);
        for (cmd, request) in [("first", "a"), ("second", "b"), ("third", "c")] {
            answer(&mut app, cmd, permission(request), None).unwrap();
        }
        up(&mut app, "box", true);
        assert_eq!(app.commands(), ["box first", "box second", "box third"]);
    }

    #[test]
    fn keeps_a_refusal_that_is_not_about_reaching_the_server() {
        let mut app = app(true);
        app.replies.push_back(Err("paste the value first".into()));
        let told = answer(&mut app, "answer_questions", permission("q1"), None);
        assert_eq!(told, Err("paste the value first".into()));
        assert!(closed(&app).is_empty());
    }

    #[test]
    fn wakes_a_stopped_sandbox_for_a_value_instead_of_holding_it() {
        let mut app = app(true);
        let boat = json!({ "phase": "stopped", "stopsAt": null, "warning": false, "note": null });
        app.machines.servers.list = vec![crate::fixture::server(
            "box",
            json!({ "status": "disconnected", "boat": boat }),
        )];
        answer(&mut app, "answer_secret_request", secret("s2", "GH_TOKEN"), Some(false)).unwrap();
        assert_eq!(app.sent[0].args, json!({ "id": "box" }));
        assert_eq!(app.commands(), ["local resume_boat", "box answer_secret_request"]);
        assert!(closed(&app).is_empty());
    }
}

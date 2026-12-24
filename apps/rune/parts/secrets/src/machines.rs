//! A machine as a card draws it, and the way an answer gets to one. What each
//! holds and how its vault stands is `ui_vault`'s.

use std::sync::Arc;

use rune::{Icon, SecretString};
use ui_base::dray_core::vault::{Keeper, VaultState};
use ui_base::icons::{Machine, ServerKind, machine_glyph, machine_named};
use ui_base::servers::held::{Card, Closes, answer_secret_card};
use ui_base::{App, Value, error_text, json};
use ui_vault::{LOCAL, Sealed, server_of_session, vault};

use crate::ask::Ask;

pub const ANSWER: &str = "answer_secret_requests";

/// Its saved secrets sit behind a passphrase nobody has typed yet.
pub fn passphrase_locked(app: &App, server: &str) -> bool {
    vault(app, server).is_some_and(|v| v.state == VaultState::Locked && v.keeper == Keeper::Passphrase)
}

/// Its vault waits on a first passphrase.
pub fn unset(app: &App, server: &str) -> bool {
    vault(app, server).is_some_and(|v| v.state == VaultState::NoPassphrase)
}

/// The vault an answer's passphrase opens, as its wait is kept: a bot's task's
/// machine is one this app may not reach itself.
pub fn opening(app: &App, ask: &Ask, on_task: bool) -> String {
    let server = server_of_session(app, &ask.session);
    match ask.task.as_ref().filter(|_| on_task) {
        Some(task) => format!("{server}/{}", task.machine_id),
        None => server,
    }
}

/// The laptop for this one, the boat for a sandbox, the rack for any other.
pub fn mark(app: &App, server: &str) -> &'static Icon {
    let kind = app.cloud.server(server).map(|s| ServerKind::from_wire(&s.kind));
    machine_glyph(server == LOCAL, kind)
}

/// [`mark`] for a machine known by the name a card recorded.
pub fn mark_named(app: &App, name: &str) -> &'static Icon {
    let servers = app.cloud.servers();
    let known: Vec<_> = servers
        .iter()
        .map(|s| Machine {
            id: &s.id,
            name: &s.name,
            local: s.id == LOCAL,
            kind: Some(ServerKind::from_wire(&s.kind)),
        })
        .collect();
    machine_named(name, &known)
}

/// Goes on once the machine `session` runs on is up: a sandbox asleep wakes
/// first, since a value can't wait in this app.
pub fn awake(app: &mut App, session: &str, then: impl FnOnce(&mut App, Result<(), String>) + Send + 'static) {
    let server = server_of_session(app, session);
    if !app.cloud.asleep_by_id(&server) {
        return then(app, Ok(()));
    }
    let woken = app.cloud.wake_if_asleep(&server);
    app.wait(woken, move |app, woken, _| {
        then(app, woken.map(drop).map_err(|e| e.to_string()));
    });
}

/// A value another machine sealed, as the card's answer.
pub fn sealed_reply(sealed: Sealed) -> Value {
    json!({ "requestId": sealed.request_id, "sealed": sealed.sealed, "machine": sealed.machine })
}

/// Answers a card's asks on its session's machine. A `declined` card closes
/// even while that one is down, and its answer goes once it is back.
pub fn answer(
    app: &mut App,
    asks: &[Arc<Ask>],
    declined: bool,
    answers: Vec<Value>,
    passphrase: Option<SecretString>,
    land: impl FnOnce(&mut App, Result<(), String>) + Send + 'static,
) {
    let session = &asks[0].session;
    let passphrase = passphrase.map(|p| p.expose_secret(str::to_string));
    let args = json!({ "sessionId": session, "answers": answers, "passphrase": passphrase });
    let card = Card {
        session: session.clone(),
        harness: app.store.session(session).map(|s| s.harness.wire_name()),
        seq: asks.iter().map(|a| a.seq).max().unwrap_or_default(),
        closes: Closes::Secrets(asks.iter().map(|a| (a.id.clone(), a.name.clone())).collect()),
    };
    answer_secret_card(app, ANSWER, args, card, declined, |app, reply| {
        land(app, reply.map(drop).map_err(|e| error_text(&e)));
    });
}

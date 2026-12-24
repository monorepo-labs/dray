//! A machine as a card draws it, and the way an answer gets to one. What each
//! holds and how its vault stands is `ui_vault`'s.

use rune::{Icon, SecretString, Tx};
use ui_base::dray_core::vault::{Keeper, VaultState};
use ui_base::icons::dray;
use ui_base::{App, Reply, Value, error_text, json};
use ui_vault::{LOCAL, Sealed, server_of_session, vault};

use crate::ask::Ask;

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
        None => server.into(),
    }
}

/// The laptop for this one, the boat for a sandbox, the rack for any other.
pub fn mark(app: &App, server: &str) -> &'static Icon {
    let boat = || app.cloud.server(server).is_some_and(|s| s.kind == "boat");
    match server {
        LOCAL => &dray::LAPTOP,
        _ if boat() => &dray::BOAT,
        _ => &dray::SERVERS,
    }
}

/// [`mark`] for a machine known by the name a card recorded.
pub fn mark_named(app: &App, name: &str) -> &'static Icon {
    if let Some(server) = app.cloud.servers().iter().find(|s| s.name == name) {
        return mark(app, &server.id);
    }
    // Both, whichever this is: another client may have written the line.
    let here = matches!(name, "Mac" | "this machine");
    mark(app, if here { LOCAL } else { name })
}

/// Goes on once the machine `session` runs on is up: a sandbox asleep wakes
/// first, since a value can't wait in this app.
pub fn awake(app: &mut App, session: &str, then: impl FnOnce(&mut App, Result<(), String>) + Send + 'static) {
    let server = server_of_session(app, session);
    if !app.cloud.asleep_by_id(server) {
        return then(app, Ok(()));
    }
    let woken = app.cloud.wake_if_asleep(server);
    app.wait(woken, move |app, woken, _| {
        then(app, woken.map(drop).map_err(|e| e.to_string()));
    });
}

/// A value another machine sealed, as the card's answer.
pub fn sealed_reply(sealed: Sealed) -> Value {
    json!({ "requestId": sealed.request_id, "sealed": sealed.sealed, "machine": sealed.machine })
}

/// Answers the card's asks on its session's machine.
pub fn answer(
    app: &mut App,
    session: &str,
    answers: Vec<Value>,
    passphrase: Option<SecretString>,
    land: impl FnOnce(&mut App, Result<(), String>, &mut Tx) + Send + 'static,
) {
    const CMD: &str = "answer_secret_requests";
    let server = server_of_session(app, session).to_string();
    let passphrase = passphrase.map(|p| p.expose_secret(str::to_string));
    let args = json!({ "sessionId": session, "answers": answers, "passphrase": passphrase });
    let land = move |app: &mut App, reply: Reply, tx: &mut Tx| {
        land(app, reply.map(drop).map_err(|e| error_text(&e)), tx);
    };
    // `ui_vault`'s own shape for another server, until `crates/machines` has one for all.
    if server == LOCAL {
        app.call(CMD, args, land);
    } else {
        app.call(
            "server_invoke",
            json!({ "server": server, "cmd": CMD, "args": args }),
            land,
        );
    }
}

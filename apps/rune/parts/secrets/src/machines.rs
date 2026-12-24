//! A machine as a card draws it, and the way an answer gets to one. What each
//! holds and how its vault stands is `ui_vault`'s.

use rune::{Icon, Tx};
use ui_base::dray_core::vault::{Keeper, VaultState};
use ui_base::icons::dray;
use ui_base::{App, Reply, Value, error_text, json};
use ui_vault::{LOCAL, Machines, Sealed, passphrase_problem, server_of_session, vault};

/// Its saved secrets sit behind a passphrase nobody has typed yet.
pub fn passphrase_locked(app: &App, server: &str) -> bool {
    vault(app, server).is_some_and(|v| v.state == VaultState::Locked && v.keeper == Keeper::Passphrase)
}

/// Its vault waits on a first passphrase.
pub fn unset(app: &App, server: &str) -> bool {
    vault(app, server).is_some_and(|v| v.state == VaultState::NoPassphrase)
}

/// The laptop for this one, the rack for any other. A sandbox's boat waits on
/// `crates/machines`, which will know which those are.
pub fn mark(server: &str) -> &'static Icon {
    match server {
        LOCAL => &dray::LAPTOP,
        _ => &dray::SERVERS,
    }
}

/// [`mark`] for a machine known by the name a card recorded.
pub fn mark_named(app: &App, name: &str) -> &'static Icon {
    let other = app
        .part::<Machines>()
        .is_some_and(|m| m.servers.iter().any(|m| m.name == name));
    // Both, whichever this is: another client may have written the line.
    let here = !other && matches!(name, "Mac" | "this machine");
    mark(if here { LOCAL } else { name })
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
    passphrase: Option<String>,
    land: impl FnOnce(&mut App, Result<(), String>, &mut Tx) + Send + 'static,
) {
    const CMD: &str = "answer_secret_requests";
    let server = server_of_session(app, session).to_string();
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

/// Whether a new passphrase and its repeat can be set.
pub fn passphrase_ready(passphrase: &str, repeat: &str) -> bool {
    passphrase_problem(passphrase, repeat).is_none()
}

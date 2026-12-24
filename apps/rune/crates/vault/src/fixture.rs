//! Vaults and half-filled forms for tests and snapshots.

use serde_json::{Value, json};
use ui_base::App;
use ui_base::dray_core::vault::{Keeper, VaultState};

use crate::{Machine, Machines, State, hear, unlock::Form};

/// Another connected server, with `session` living on it.
pub fn machine(app: &mut App, id: &str, name: &str, session: &str) {
    let held = app.part_mut::<Machines>();
    held.sessions.insert(session.into(), id.into());
    held.servers.push(Machine {
        id: id.into(),
        name: name.into(),
        connected: true,
        cloud: false,
        boat: false,
    });
}

/// `server` says its vault is so.
pub fn vault_is(app: &mut App, server: &str, keeper: Keeper, state: VaultState) {
    hear(app, server, "vault_changed", &status(keeper, state));
}

/// A vault's state as a server sends it.
pub fn status(keeper: Keeper, state: VaultState) -> Value {
    json!({ "keeper": keeper, "state": state })
}

/// Types into the form drawn under `key`.
pub fn fill(app: &mut App, key: &str, passphrase: &str, repeat: &str) {
    let form = form(app, key);
    form.passphrase.replace_str(passphrase);
    form.repeat.replace_str(repeat);
}

/// Leaves the form drawn under `key` waiting on its server.
pub fn sending(app: &mut App, key: &str) {
    form(app, key).sending = Some(Default::default());
}

/// Leaves the form drawn under `key` with what its server refused it for.
pub fn refused(app: &mut App, key: &str, error: &str) {
    form(app, key).error = Some(error.into());
}

fn form<'a>(app: &'a mut App, key: &str) -> &'a mut Form {
    app.part_mut::<State>().forms.entry(key.into()).or_default()
}

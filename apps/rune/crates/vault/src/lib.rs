//! The vault's state on each server and its unlock form.
//!
//! [`Vaults`] is a part with nothing of its own to draw: it hears each server
//! say whether its saved secrets read now, and which names it has saved. The
//! cards and Settings read that here, and draw [`unlock_form`] and
//! [`unlock_card`] where they need them.

pub mod fixture;
mod keys;
mod machines;
mod names;
mod status;
mod unlock;
mod wait;

use std::collections::{HashMap, HashSet};

use serde_json::Value;
use ui_base::dray_core::vault::VaultStatus;
use ui_base::rune::{El, KeyEvent, Tx};
use ui_base::{App, Part};

pub use keys::{ends_with_field, keep_caret, secret_field, secret_form};
pub use machines::{LOCAL, call, machine_name, reachable, server_of_session};
pub use names::{SavedElsewhere, Sealed, holders, machine_label, read_missing, saved_elsewhere, seal_from};
pub use status::{
    MIN_PASSPHRASE, change_vault_passphrase, lock_vault, locked, passphrase_problem, reset_vault, unlock_vault, vault,
};
pub use unlock::{passphrase_input, unlock_card, unlock_form};
pub use wait::{note_wait, too_many_tries, vault_wait};

/// Listens for what every server says of its vault.
pub struct Vaults;

#[derive(Default)]
struct State {
    /// Absent until told; `None` from a server too old to have a vault.
    vaults: HashMap<String, Option<VaultStatus>>,
    /// The names each server has saved, never a value.
    names: HashMap<String, Vec<String>>,
    reading: HashSet<String>,
    /// The unlock forms on screen, by the key their caller drew them under.
    forms: HashMap<String, unlock::Form>,
    /// Vaults taking no passphrase for now.
    waits: HashMap<String, wait::Wait>,
    counting: bool,
}

impl Part for Vaults {
    fn id(&self) -> &'static str {
        "vault"
    }

    fn event(&self, name: &str, payload: &Value, app: &mut App, _: &mut Tx) {
        let from = app.machines.from().to_string();
        hear(app, &from, name, payload);
    }

    fn hears(&self, window: El, _: &App) -> El {
        keys::hears(window)
    }

    fn key_first(&self, key: &KeyEvent, app: &mut App, tx: &mut Tx) -> bool {
        ends_with_field(app, key, tx)
    }
}

/// One event from `server`. A connect's `live_state` always comes first, so
/// nothing here ever has to ask for a vault's state.
pub fn hear(app: &mut App, server: &str, name: &str, payload: &Value) {
    match name {
        "live_state" => status::set(app, server, status::read(&payload["vault"])),
        "vault_changed" => status::set(app, server, status::read(payload)),
        "secrets_changed" => {}
        _ => return,
    }
    // A reconnect is a restart, maybe of an older list; an unlock seals in plain files.
    names::read(app, server);
}

#[cfg(test)]
mod tests;

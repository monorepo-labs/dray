//! The machines the tab lists, and what each has saved.

use rune::{Icon, Tx};
use serde::Deserialize;
use serde_json::json;
use ui_base::dray_core::vault::VaultState;
use ui_base::icons::dray;
use ui_base::{App, error_text};
use ui_vault::{LOCAL, Machines};

use crate::state::state;

/// A saved secret. Its value never comes back.
#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
pub struct Secret {
    pub name: String,
    #[serde(default)]
    pub modified: String,
    /// Agents use it without asking.
    #[serde(default)]
    pub always: bool,
}

/// `MachineIcon.tsx`.
pub fn machine_icon(app: &App, server: &str) -> &'static Icon {
    let mut servers = app.part::<Machines>().into_iter().flat_map(|m| &m.servers);
    if server == LOCAL {
        &dray::LAPTOP
    } else if servers.any(|m| m.id == server && m.boat) {
        &dray::BOAT
    } else {
        &dray::SERVERS
    }
}

/// Whether `name` can name a secret: `^[A-Za-z_][A-Za-z0-9_]{0,63}$`.
pub fn name_ok(name: &str) -> bool {
    let mut chars = name.chars();
    let word = |c: char| c.is_ascii_alphanumeric() || c == '_';
    chars.next().is_some_and(|c| word(c) && !c.is_ascii_digit()) && chars.all(word) && name.len() <= 64
}

/// Reads `server`'s saved secrets into its card, if it still has one.
pub fn read(app: &mut App, server: &str) {
    let from = server.to_string();
    ui_vault::call(app, server, "list_secrets", json!({}), move |app, reply, _: &mut Tx| {
        let Some(card) = state(app).cards.get_mut(&from) else {
            return;
        };
        let list = reply
            .map_err(|e| error_text(&e))
            .and_then(|list| serde_json::from_value::<Vec<Secret>>(list).map_err(|e| e.to_string()));
        match list {
            Ok(list) => {
                card.rows.retain(|name, _| list.iter().any(|s| s.name == *name));
                card.secrets = Some(list);
                card.list_error = None;
            }
            Err(e) => card.list_error = Some(e),
        }
    });
}

/// One event from `server`: what it has saved moved. `ui_vault` hears the vault's own.
pub fn hear(app: &mut App, server: &str, name: &str) {
    if name == "secrets_changed" && state(app).cards.contains_key(server) {
        read(app, server);
    }
}

/// What the lock's tooltip and screen reader say.
pub fn lock_tip(state: VaultState) -> &'static str {
    match state {
        VaultState::Open => "Unlocked",
        VaultState::Locked => "Locked",
        VaultState::NoPassphrase => "No passphrase",
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_name_is_what_a_shell_takes() {
        for ok in ["GITHUB_TOKEN", "_x", "a", &"A".repeat(64)] {
            assert!(name_ok(ok), "{ok}");
        }
        for bad in ["", "1ST", "MY-KEY", "MY KEY", "CLÉ", &"A".repeat(65)] {
            assert!(!name_ok(bad), "{bad}");
        }
    }
}

//! `lib/serverVault.ts`: each server's vault as it last said, whether its
//! saved secrets read now, and what keeps its key.

use serde_json::{Value, json};
use ui_base::dray_core::vault::{Keeper, VaultState, VaultStatus};
use ui_base::rune::Tx;
use ui_base::{App, error_text};

use crate::{State, machines, wait};

/// The fewest characters a new passphrase takes, as the server checks it.
pub const MIN_PASSPHRASE: usize = 8;

/// `server`'s vault. `None` until it is known, and from a server too old to
/// have one, whose secrets are still plain files.
pub fn vault(app: &App, server: &str) -> Option<VaultStatus> {
    *app.part::<State>()?.vaults.get(server)?
}

/// Whether `server`'s vault is locked, as it last said.
pub fn locked(app: &App, server: &str) -> bool {
    vault(app, server).is_some_and(|v| v.state == VaultState::Locked)
}

/// Unlocks `server`'s vault, or sets its passphrase where it has none. Every
/// Unlock vault card on it closes and the asks behind them go ahead.
pub fn unlock_vault(app: &mut App, server: &str, passphrase: &str, land: impl Land) {
    ask(app, server, "unlock_vault", json!({ "passphrase": passphrase }), land);
}

/// Locks `server`'s passphrase vault: saved values stop reading until unlocked.
pub fn lock_vault(app: &mut App, server: &str, land: impl Land) {
    ask(app, server, "lock_vault", json!({}), land);
}

/// Rewraps `server`'s vault key under `next`, once `current` opens it.
pub fn change_vault_passphrase(app: &mut App, server: &str, current: &str, next: &str, land: impl Land) {
    let args = json!({ "old": current, "new": next });
    ask(app, server, "change_vault_passphrase", args, land);
}

/// Deletes every secret saved on `server` and starts its vault over.
pub fn reset_vault(app: &mut App, server: &str, land: impl Land) {
    ask(app, server, "reset_vault", json!({}), land);
}

/// Why a new passphrase and its repeat cannot be set yet, or `None` where they can.
pub fn passphrase_problem(passphrase: &str, repeat: &str) -> Option<String> {
    // The unit JavaScript counts in, so every client draws the line in one place.
    if passphrase.encode_utf16().count() < MIN_PASSPHRASE {
        return Some(format!("At least {MIN_PASSPHRASE} characters"));
    }
    (passphrase != repeat).then(|| "Passphrases differ".into())
}

/// What runs once the server has answered, with its own sentence where it refused.
pub trait Land: FnOnce(&mut App, Result<(), String>, &mut Tx) + Send + 'static {}
impl<F: FnOnce(&mut App, Result<(), String>, &mut Tx) + Send + 'static> Land for F {}

fn ask(app: &mut App, server: &str, cmd: &str, args: Value, land: impl Land) {
    let at = server.to_string();
    machines::call(app, server, cmd, args, move |app, reply, tx| {
        let done = match reply {
            Ok(status) => {
                set(app, &at, read(&status));
                Ok(())
            }
            Err(e) => Err(error_text(&e)),
        };
        land(app, done, tx);
    });
}

pub(crate) fn set(app: &mut App, server: &str, status: Option<VaultStatus>) {
    app.part_mut::<State>().vaults.insert(server.into(), status);
    wait::set(app, server, status.and_then(|s| s.retry_after_ms));
}

pub(crate) fn read(payload: &Value) -> Option<VaultStatus> {
    let said = payload.as_object()?;
    let field = |name| said.get(name).cloned().unwrap_or_default();
    Some(VaultStatus {
        // One a newer server added is some keystore's, like all but a passphrase.
        keeper: serde_json::from_value(field("keeper")).unwrap_or(Keeper::File),
        state: serde_json::from_value(field("state")).unwrap_or(VaultState::Open),
        retry_after_ms: field("retryAfterMs").as_u64(),
    })
}

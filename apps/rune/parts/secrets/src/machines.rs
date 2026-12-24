//! The machines a card can name, save on or take a value from: what it needs
//! of `lib/serverSecrets.ts`, `lib/serverVault.ts` and the server list.
//!
//! The app holds one server until PARTS.md's "machines" is in, so [`Machines::others`]
//! stays empty and every card answers for [`LOCAL`]. That job and "vault" own
//! this state; when they land, this file is the one that changes.

use std::collections::{HashMap, HashSet};
use std::time::Duration;

use rune::{Icon, Tx};
use ui_base::dray_core::vault::{Keeper, VaultState, VaultStatus};
use ui_base::icons::dray;
use ui_base::{App, Reply, Value, error_text, json};

use crate::State;

/// The server the app is attached to, as the server list names it.
pub const LOCAL: &str = "local";

/// Another connected machine.
#[derive(Clone, Debug)]
pub struct Machine {
    pub id: String,
    pub name: String,
    pub boat: bool,
}

#[derive(Default)]
pub struct Machines {
    /// Every other connected machine, in the server list's order.
    pub others: Vec<Machine>,
    /// Each machine's vault as it last said: `None` from a server too old to
    /// have one, absent until asked.
    pub vaults: HashMap<String, Option<VaultStatus>>,
    /// The names each has saved, never a value.
    pub names: HashMap<String, Vec<String>>,
    /// Which machine a session runs on, where it is not this one.
    pub homes: HashMap<String, String>,
    reading: HashSet<String>,
    /// A card has been drawn, so the lists are kept up to date from here on.
    listening: bool,
}

/// A saved secret on a machine the card can take it from.
#[derive(Clone, Debug, PartialEq)]
pub struct SavedElsewhere {
    pub name: String,
    pub server: String,
    pub locked: bool,
}

impl Machines {
    pub fn server_of(&self, session: &str) -> &str {
        self.homes.get(session).map_or(LOCAL, String::as_str)
    }

    pub fn vault(&self, server: &str) -> Option<VaultStatus> {
        self.vaults.get(server).copied().flatten()
    }

    /// Its saved secrets sit behind a passphrase nobody has typed yet.
    pub fn passphrase_locked(&self, server: &str) -> bool {
        self.vault(server)
            .is_some_and(|v| v.state == VaultState::Locked && v.keeper == Keeper::Passphrase)
    }

    pub fn unset(&self, server: &str) -> bool {
        self.vault(server).is_some_and(|v| v.state == VaultState::NoPassphrase)
    }

    pub fn locked(&self, server: &str) -> bool {
        self.vault(server).is_some_and(|v| v.state == VaultState::Locked)
    }

    /// A machine as a card names it: the Mac by kind, any other by its name.
    pub fn label<'a>(&'a self, server: &'a str) -> &'a str {
        if server == LOCAL {
            return if cfg!(target_os = "macos") {
                "Mac"
            } else {
                "this machine"
            };
        }
        self.others.iter().find(|m| m.id == server).map_or(server, |m| &m.name)
    }

    /// The laptop for this one, the boat for a sandbox, the rack for any other.
    pub fn icon(&self, server: &str) -> &'static Icon {
        let boat = || self.others.iter().any(|m| m.id == server && m.boat);
        match server {
            LOCAL => &dray::LAPTOP,
            _ if boat() => &dray::BOAT,
            _ => &dray::SERVERS,
        }
    }

    /// [`Machines::icon`] for a machine known by the name a card recorded.
    pub fn icon_named(&self, name: &str) -> &'static Icon {
        let known = self.others.iter().find(|m| m.name == name).map(|m| m.id.as_str());
        let here = matches!(name, "Mac" | "this machine").then_some(LOCAL);
        self.icon(known.or(here).unwrap_or(name))
    }

    /// Every machine a card on `here` can take a value from. `with_here`
    /// counts `here`, for a card whose own names are another machine's.
    fn sources(&self, here: &str, with_here: bool) -> Vec<&str> {
        // A machine from before the vault mints no key to seal to.
        if self.vault(here).is_none() {
            return Vec::new();
        }
        std::iter::once(LOCAL)
            .chain(self.others.iter().map(|m| m.id.as_str()))
            .filter(|s| with_here || *s != here)
            .collect()
    }

    /// The machines holding `name`, a locked one last since it can't seal.
    pub fn holders(&self, here: &str, name: &str) -> Vec<String> {
        let holds = |s: &&str| self.names.get(*s).is_some_and(|n| n.iter().any(|n| n == name));
        let mut holders: Vec<String> = self
            .sources(here, false)
            .into_iter()
            .filter(holds)
            .map(String::from)
            .collect();
        holders.sort_by_key(|h| self.locked(h));
        holders
    }

    /// Every name saved on another machine, machine by machine.
    pub fn saved_elsewhere(&self, here: &str, with_here: bool) -> Vec<SavedElsewhere> {
        let rows = |server: &str| {
            let locked = self.locked(server);
            let names = self.names.get(server).cloned().unwrap_or_default();
            let row = |name| SavedElsewhere {
                name,
                server: server.into(),
                locked,
            };
            names.into_iter().map(row).collect::<Vec<_>>()
        };
        self.sources(here, with_here).into_iter().flat_map(rows).collect()
    }
}

/// Sends `cmd` to `server`. The wire has one server, so a call for another
/// goes nowhere yet, and none is made: `others` is empty.
fn invoke(
    app: &mut App,
    server: &str,
    cmd: &str,
    args: Value,
    land: impl FnOnce(&mut App, Result<Value, String>, &mut Tx) + Send + 'static,
) {
    log::debug!("{cmd} for {server}");
    app.call(cmd, args, move |app, reply: Reply, tx| {
        land(app, reply.map_err(|e| error_text(&e)), tx);
    });
}

fn machines(app: &mut App) -> &mut Machines {
    &mut app.part_mut::<State>().machines
}

/// A card was drawn: asks this machine for its vault and its saved names, and
/// keeps both fresh from here on.
pub fn listen(app: &mut App) {
    let m = machines(app);
    m.listening = true;
    if !m.names.contains_key(LOCAL) || !m.vaults.contains_key(LOCAL) {
        read(app, LOCAL.into(), 3);
    }
}

/// One of the server's events.
pub fn event(app: &mut App, name: &str, payload: &Value) {
    let vault = match name {
        "live_state" => Some(serde_json::from_value(payload["vault"].clone()).ok()),
        "vault_changed" => serde_json::from_value(payload.clone()).ok().map(Some),
        "secrets_changed" => None,
        _ => return,
    };
    let m = machines(app);
    if let Some(vault) = vault {
        m.vaults.insert(LOCAL.into(), vault);
    }
    if m.listening {
        read(app, LOCAL.into(), 3);
    }
}

/// Reads a machine's vault and names. One that does not answer, as one
/// mid-restart, is asked again rather than read as holding nothing.
fn read(app: &mut App, server: String, tries: u8) {
    if !machines(app).reading.insert(server.clone()) {
        return;
    }
    let of = server.clone();
    invoke(app, &server, "vault_status", json!({}), move |app, reply, _| {
        let vault = match reply {
            Ok(status) => serde_json::from_value::<VaultStatus>(status).ok(),
            // A build from before the vault lists names but can't seal one, so
            // it is no source.
            Err(e) if e.contains("unknown command") => None,
            Err(_) => return retry(app, of, tries),
        };
        let m = machines(app);
        m.vaults.insert(of.clone(), vault);
        if vault.is_none() {
            m.names.insert(of.clone(), Vec::new());
            m.reading.remove(&of);
            return;
        }
        let server = of.clone();
        invoke(app, &server, "list_secrets", json!({}), move |app, reply, _| {
            let Ok(list) = reply else { return retry(app, of, tries) };
            let name = |s: &Value| s["name"].as_str().map(String::from);
            let names = list.as_array().into_iter().flatten().filter_map(name).collect();
            let m = machines(app);
            m.names.insert(of.clone(), names);
            m.reading.remove(&of);
        });
    });
}

fn retry(app: &mut App, server: String, tries: u8) {
    machines(app).reading.remove(&server);
    if tries > 1 {
        after(app, Duration::from_secs(5), move |app| read(app, server, tries - 1));
    }
}

/// Runs `then` in a while. Never in a snapshot, whose clock stands still.
pub fn after(app: &App, wait: Duration, then: impl FnOnce(&mut App) + Send + 'static) {
    let Some(handle) = app.handle() else { return };
    std::thread::spawn(move || {
        std::thread::sleep(wait);
        handle.update(move |app, _| then(app));
    });
}

/// Deletes every secret saved on `server` and starts its vault over.
pub fn reset_vault(
    app: &mut App,
    server: &str,
    land: impl FnOnce(&mut App, Result<(), String>, &mut Tx) + Send + 'static,
) {
    let of = server.to_string();
    invoke(app, server, "reset_vault", json!({}), move |app, reply, tx| {
        let done = reply.map(|status| {
            let status = serde_json::from_value(status).ok();
            machines(app).vaults.insert(of, status);
        });
        land(app, done, tx);
    });
}

/// What [`seal_from`] seals: `saved`, kept on `from`, for the card `request`
/// on `session`'s machine, under the name `asked`.
pub struct Seal {
    pub session: String,
    pub request: String,
    pub asked: String,
    pub from: String,
    pub saved: String,
}

/// Seals a value to the key the asking card's machine mints for it, and
/// answers that card's reply. The value never reaches this app.
pub fn seal_from(
    app: &mut App,
    seal: Seal,
    land: impl FnOnce(&mut App, Result<Value, String>, &mut Tx) + Send + 'static,
) {
    let m = machines(app);
    let here = m.server_of(&seal.session).to_string();
    let label = m.label(&seal.from).to_string();
    let mint = json!({ "sessionId": seal.session, "requestId": seal.request });
    invoke(app, &here, "secret_delivery_key", mint, move |app, key, tx| {
        let key = match key {
            Ok(key) => key,
            Err(e) => return land(app, Err(e), tx),
        };
        let args = json!({ "name": seal.saved, "publicKey": key, "asked": seal.asked });
        invoke(app, &seal.from, "seal_secret_for", args, move |app, sealed, tx| {
            // The keeping machine says "that machine"; the reader knows it by name.
            let sealed = sealed.map_err(|e| e.replacen("that machine", &label, 1));
            let reply = sealed.map(|s| json!({ "requestId": seal.request, "sealed": s, "machine": label }));
            land(app, reply, tx);
        });
    });
}

/// Answers the card's asks on its session's machine.
pub fn answer(
    app: &mut App,
    session: &str,
    answers: Vec<Value>,
    passphrase: Option<String>,
    land: impl FnOnce(&mut App, Result<(), String>, &mut Tx) + Send + 'static,
) {
    let here = machines(app).server_of(session).to_string();
    let args = json!({ "sessionId": session, "answers": answers, "passphrase": passphrase });
    invoke(app, &here, "answer_secret_requests", args, move |app, reply, tx| {
        land(app, reply.map(drop), tx);
    });
}

/// The fewest characters a new passphrase takes, as the server checks it.
const MIN_PASSPHRASE: usize = 8;

/// Whether a new passphrase and its repeat can be set.
pub fn passphrase_ready(passphrase: &str, repeat: &str) -> bool {
    // JavaScript's length, which is what React checks.
    passphrase.encode_utf16().count() >= MIN_PASSPHRASE && passphrase == repeat
}

#[cfg(test)]
mod tests {
    use super::*;

    const OPEN: VaultStatus = VaultStatus {
        keeper: Keeper::Passphrase,
        state: VaultState::Open,
    };
    const LOCKED: VaultStatus = VaultStatus {
        state: VaultState::Locked,
        ..OPEN
    };

    fn two() -> Machines {
        let machine = |id: &str| Machine {
            id: id.into(),
            name: id.into(),
            boat: false,
        };
        let names = |n: &[&str]| n.iter().map(|n| n.to_string()).collect::<Vec<_>>();
        Machines {
            others: vec![machine("a"), machine("b")],
            vaults: [(LOCAL, OPEN), ("a", LOCKED), ("b", OPEN)]
                .map(|(s, v)| (s.to_string(), Some(v)))
                .into(),
            names: [
                ("local", names(&["X"])),
                ("a", names(&["X", "Y"])),
                ("b", names(&["Y"])),
            ]
            .map(|(s, n)| (s.to_string(), n))
            .into(),
            ..Machines::default()
        }
    }

    #[test]
    fn a_locked_machine_is_offered_last_and_this_one_never() {
        assert_eq!(two().holders(LOCAL, "Y"), ["b", "a"]);
        assert_eq!(two().holders(LOCAL, "X"), ["a"]);
        assert_eq!(two().holders("a", "X"), [LOCAL]);
    }

    #[test]
    fn a_server_from_before_the_vault_takes_nothing() {
        let mut m = two();
        m.vaults.insert(LOCAL.into(), None);
        assert!(m.holders(LOCAL, "Y").is_empty());
        assert!(m.saved_elsewhere(LOCAL, true).is_empty());
    }

    #[test]
    fn this_machine_counts_where_the_cards_names_are_anothers() {
        let of = |with| {
            let rows = two().saved_elsewhere(LOCAL, with);
            rows.into_iter().map(|r| (r.server, r.name)).collect::<Vec<_>>()
        };
        assert_eq!(of(false).len(), 3);
        assert_eq!(of(true)[0], ("local".into(), "X".into()));
    }

    #[test]
    fn a_passphrase_is_long_enough_and_typed_twice_alike() {
        assert!(!passphrase_ready("short", "short"));
        assert!(!passphrase_ready("long enough", "long enougH"));
        assert!(passphrase_ready("long enough", "long enough"));
    }
}

//! The machines a task can go to: the reader's servers, and their own sandbox
//! accounts (`lib/servers.ts`, `lib/byoBoat.ts`).
//!
//! Only this machine's server is asked today. The server list and what each
//! holds come with PARTS.md's "machines" and "cloud", which fill [`Machines`].

use std::collections::HashMap;

use serde::Deserialize;
use ui_base::{App, Prefs, Value, json};

use crate::paths::LOCAL;

/// Sandbox picks by project key: the first Boat account's, kept apart as an
/// older app reads them, and every other account's.
const BOAT_PICKS: &str = "dray.boatPicks";
const OTHER_PICKS: &str = "dray.sandboxPicks";

#[derive(Clone, Debug, Default)]
pub struct Server {
    pub id: String,
    pub name: String,
    pub connected: bool,
    /// One task's own machine, or a bot's: no new task is sent there by hand.
    pub cloud: bool,
    /// Reached through another server, so it can't clone for itself.
    pub via: bool,
}

/// One sandbox account a server here holds a key for.
#[derive(Clone, Debug, Default, Deserialize)]
pub struct Account {
    /// The provider's own for its first account, else `boat-1a2b3c4d`.
    pub id: String,
    pub provider: String,
    pub account: Login,
}

#[derive(Clone, Debug, Default, Deserialize)]
pub struct Login {
    pub connected: bool,
    #[serde(default)]
    pub login: Option<String>,
    #[serde(default)]
    pub org: Option<String>,
}

#[derive(Clone, Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Size {
    pub id: String,
    pub name: String,
    pub vcpu: u32,
    pub memory_gb: u32,
}

/// What an account's plan starts, and the one new tasks get.
#[derive(Clone, Debug, Default, Deserialize)]
pub struct Sizes {
    pub sizes: Vec<Size>,
    pub picked: String,
}

impl Sizes {
    pub fn current(&self) -> Option<&Size> {
        self.sizes.iter().find(|z| z.id == self.picked)
    }
}

#[derive(Default)]
pub struct Machines {
    pub servers: Vec<Server>,
    /// Connected ones, in provider order.
    pub accounts: Vec<Account>,
    /// An installed plugin's name, by its id.
    pub plugins: HashMap<String, String>,
    pub sizes: HashMap<String, Sizes>,
    /// Replies the read that is out still owes.
    owed: u8,
    /// Asked for again while it was, by something its answer can't know of.
    again: bool,
}

impl Machines {
    pub fn server(&self, id: &str) -> Option<&Server> {
        self.servers.iter().find(|s| s.id == id)
    }

    /// Whether it can be asked anything now. This machine always can: a call to
    /// it waits for its server to come back.
    pub fn connected(&self, id: &str) -> bool {
        id == LOCAL || self.server(id).is_some_and(|s| s.connected)
    }

    pub fn cloud(&self, id: &str) -> bool {
        self.server(id).is_some_and(|s| s.cloud)
    }

    /// Where a new task may be sent by hand: up, and not one task's own.
    pub fn offered(&self, id: &str) -> bool {
        self.connected(id) && !self.cloud(id)
    }

    /// What the reader calls it.
    pub fn name<'a>(&'a self, id: &'a str) -> &'a str {
        match self.server(id) {
            _ if id == LOCAL && cfg!(target_os = "macos") => "This Mac",
            _ if id == LOCAL => "This machine",
            Some(server) => &server.name,
            None => id,
        }
    }

    pub fn provider<'a>(&'a self, id: &'a str) -> &'a str {
        match id {
            "boat" => "Boat",
            "instabox" => "Instabox",
            "agent37" => "Agent37",
            "e2b" => "E2B",
            plugin => self.plugins.get(plugin).map_or(plugin, String::as_str),
        }
    }

    /// Its provider, with the account's own name only where two accounts share
    /// that provider ("Boat · Acme"), numbered where they answer the same.
    pub fn account_label(&self, account: &Account) -> String {
        let provider = self.provider(&account.provider);
        let own = |a: &Account| {
            let named = a.account.org.clone().or(a.account.login.clone());
            named.unwrap_or_else(|| provider.into())
        };
        let shared: Vec<&Account> = self
            .accounts
            .iter()
            .filter(|a| a.provider == account.provider)
            .collect();
        if shared.len() < 2 {
            return provider.into();
        }
        let name = own(account);
        let before = shared.iter().take_while(|a| a.id != account.id);
        match before.filter(|a| own(a) == name).count() {
            0 => format!("{provider} · {name}"),
            n => format!("{provider} · {name} {}", n + 1),
        }
    }

    pub fn account(&self, id: &str) -> Option<&Account> {
        self.accounts.iter().find(|a| a.id == id)
    }
}

/// The account the new tasks of the project keyed `key` go to.
pub fn picked(prefs: &Prefs, key: &str) -> Option<String> {
    let boat = prefs.get(BOAT_PICKS).and_then(Value::as_array);
    if boat.is_some_and(|keys| keys.iter().any(|k| k == key)) {
        return Some("boat".into());
    }
    let other = prefs.get(OTHER_PICKS)?.get(key)?.as_str()?;
    is_account_id(other).then(|| other.into())
}

/// A provider's own id, or one of its other accounts': `boat`, `boat-1a2b3c4d`.
/// The reserved words are what a machine pick already means.
fn is_account_id(id: &str) -> bool {
    const RESERVED: [&str; 7] = ["cloud", "here", "local", "plugin", "sandbox", "this", "none"];
    let (provider, slot) = id.split_once('-').map_or((id, None), |(p, s)| (p, Some(s)));
    let low = |b: u8| b.is_ascii_lowercase() || b.is_ascii_digit();
    (2..=32).contains(&provider.len())
        && provider.as_bytes()[0].is_ascii_lowercase()
        && provider.bytes().all(low)
        && slot.is_none_or(|s| s.len() == 8 && s.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f')))
        && !RESERVED.contains(&provider)
}

/// Picks account `id` for them, or none.
pub fn pick(prefs: &mut Prefs, key: &str, id: Option<&str>) {
    if picked(prefs, key).as_deref() == id {
        return;
    }
    let mut boat = prefs
        .get(BOAT_PICKS)
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();
    boat.retain(|k| k != key);
    let mut others = prefs
        .get(OTHER_PICKS)
        .and_then(Value::as_object)
        .cloned()
        .unwrap_or_default();
    others.remove(key);
    match id {
        Some("boat") => boat.push(key.into()),
        Some(id) => drop(others.insert(key.into(), id.into())),
        None => {}
    }
    prefs.set(BOAT_PICKS, boat);
    prefs.set(OTHER_PICKS, others);
}

/// Provider order, a provider's first account ahead of its others.
fn rank(account: &Account) -> (usize, bool, String) {
    const BUILT_IN: [&str; 4] = ["boat", "instabox", "agent37", "e2b"];
    let provider = BUILT_IN.iter().position(|p| *p == account.provider);
    (
        provider.unwrap_or(BUILT_IN.len()),
        account.id != account.provider,
        account.id.clone(),
    )
}

/// Asks for every account and its sizes again. A server from before either
/// command has none. One read at a time: each checks its keys over the network,
/// so an older one could land last and take a new account away.
pub fn refresh(app: &mut App, then: fn(&mut App)) {
    let held = state(app);
    if held.owed > 0 {
        held.again = true;
        return;
    }
    held.owed = 2;
    app.call("sandbox_plugins", json!({}), move |app, reply, _| {
        let named = |p: &Value| Some((p["id"].as_str()?.to_string(), p["name"].as_str()?.to_string()));
        let plugins = reply
            .ok()
            .and_then(|r| r.as_array().map(|list| list.iter().filter_map(named).collect()));
        state(app).plugins = plugins.unwrap_or_default();
        read(app, then);
    });
    app.call("sandbox_accounts", json!({}), move |app, reply, _| {
        let accounts = reply.ok().and_then(|r| serde_json::from_value::<Vec<Account>>(r).ok());
        let mut accounts = accounts.unwrap_or_default();
        accounts.retain(|a| a.account.connected && is_account_id(&a.id));
        accounts.sort_by_key(rank);
        let ids: Vec<String> = accounts.iter().map(|a| a.id.clone()).collect();
        state(app).accounts = accounts;
        for id in ids {
            refresh_sizes(app, &id, then);
        }
        then(app);
        read(app, then);
    });
}

/// One of a read's replies landed.
fn read(app: &mut App, then: fn(&mut App)) {
    let held = state(app);
    held.owed -= 1;
    if held.owed == 0 && std::mem::take(&mut held.again) {
        refresh(app, then);
    }
}

/// Reads account `id`'s sizes again. One that can't be read keeps the last.
pub fn refresh_sizes(app: &mut App, id: &str, then: fn(&mut App)) {
    let own = id.to_string();
    app.call("boat_sizes", for_account(id, json!({})), move |app, reply, _| {
        if let Some(sizes) = reply.ok().and_then(|r| serde_json::from_value(r).ok()) {
            state(app).sizes.insert(own, sizes);
            then(app);
        }
    });
}

/// The size account `id`'s next task gets, kept by the key's server so its
/// bots' tasks get it too.
pub fn set_size(app: &mut App, id: &str, size: &str, then: fn(&mut App)) {
    if let Some(sizes) = state(app).sizes.get_mut(id) {
        sizes.picked = size.into();
    }
    let own = id.to_string();
    let args = for_account(id, json!({ "size": size }));
    app.call("boat_set_size", args, move |app, reply, _| {
        if reply.is_err() {
            refresh_sizes(app, &own, then);
        }
    });
}

/// The first Boat account's calls name none, as every app before the others did.
fn for_account(id: &str, mut args: Value) -> Value {
    if id != "boat" {
        args["provider"] = id.into();
    }
    args
}

fn state(app: &mut App) -> &mut Machines {
    &mut app.part_mut::<crate::State>().machines
}

#[cfg(test)]
mod tests {
    use super::*;

    fn account(id: &str, org: Option<&str>) -> Account {
        Account {
            id: id.into(),
            provider: id.split('-').next().unwrap().into(),
            account: Login {
                connected: true,
                login: Some("ada".into()),
                org: org.map(Into::into),
            },
        }
    }

    #[test]
    fn an_account_is_named_only_beside_another_of_its_provider() {
        let mut m = Machines {
            accounts: vec![account("boat", Some("Acme")), account("e2b", None)],
            ..Machines::default()
        };
        assert_eq!(m.account_label(&m.accounts[0]), "Boat");
        assert_eq!(m.account_label(&m.accounts[1]), "E2B");
        m.accounts.push(account("boat-1a2b3c4d", Some("Acme")));
        m.accounts.push(account("boat-9f8e7d6c", None));
        assert_eq!(m.account_label(&m.accounts[0]), "Boat · Acme");
        assert_eq!(m.account_label(&m.accounts[2]), "Boat · Acme 2");
        assert_eq!(m.account_label(&m.accounts[3]), "Boat · ada");
        m.accounts[3].account.login = None;
        assert_eq!(m.account_label(&m.accounts[3]), "Boat · Boat");
    }

    #[test]
    fn a_project_has_one_sandbox_pick_at_most() {
        let mut prefs = Prefs::default();
        assert_eq!(picked(&prefs, "p"), None);
        pick(&mut prefs, "p", Some("boat"));
        pick(&mut prefs, "q", Some("e2b"));
        assert_eq!(picked(&prefs, "p").as_deref(), Some("boat"));
        assert_eq!(picked(&prefs, "q").as_deref(), Some("e2b"));
        pick(&mut prefs, "p", Some("e2b"));
        assert_eq!(picked(&prefs, "p").as_deref(), Some("e2b"));
        assert_eq!(prefs.get(BOAT_PICKS), Some(&json!([])));
        pick(&mut prefs, "p", None);
        assert_eq!(picked(&prefs, "p"), None);
    }

    #[test]
    fn a_second_accounts_pick_is_kept_apart_from_boats_first() {
        let mut prefs = Prefs::default();
        pick(&mut prefs, "q", Some("boat-1a2b3c4d"));
        assert_eq!(picked(&prefs, "q").as_deref(), Some("boat-1a2b3c4d"));
        assert_eq!(prefs.get(BOAT_PICKS), Some(&json!([])));
        prefs.set(OTHER_PICKS, json!({ "q": "cloud" }));
        assert_eq!(picked(&prefs, "q"), None);
    }

    #[test]
    fn an_account_id_is_its_providers_with_a_slot_past_the_first() {
        for id in [
            "boat",
            "boat-1a2b3c4d",
            "cubicle",
            "cubicle-0000beef",
            "agent37-0000beef",
        ] {
            assert!(is_account_id(id), "{id}");
        }
        for id in ["boat-1A2B3C4D", "cloud", "my-box", "", "b", "7up"] {
            assert!(!is_account_id(id), "{id}");
        }
    }

    #[test]
    fn a_read_asked_for_while_one_is_out_runs_after_it() {
        let mut app = App::with_parts(&[&crate::NewTask]);
        let new = json!([{ "id": "instabox", "provider": "instabox", "account": { "connected": true } }]);
        app.answers(&[("sandbox_accounts", new), ("sandbox_plugins", json!([]))]);
        state(&mut app).owed = 2;
        refresh(&mut app, |_| {});
        refresh(&mut app, |_| {});
        read(&mut app, |_| {});
        assert!(state(&mut app).accounts.is_empty());
        read(&mut app, |_| {});
        assert_eq!(state(&mut app).accounts[0].id, "instabox");
        assert_eq!((state(&mut app).owed, state(&mut app).again), (0, false));
    }

    #[test]
    fn a_task_is_offered_no_machine_that_is_down_or_one_tasks_own() {
        let server = |id: &str, connected, cloud| Server {
            id: id.into(),
            name: id.to_uppercase(),
            connected,
            cloud,
            via: false,
        };
        let m = Machines {
            servers: vec![
                server("up", true, false),
                server("down", false, false),
                server("cloud", true, true),
            ],
            ..Machines::default()
        };
        let offered = |id: &str| m.offered(id);
        assert!(offered(LOCAL) && offered("up"));
        assert!(!offered("down") && !offered("cloud") && !offered("gone"));
        assert_eq!(m.name("up"), "UP");
        assert_eq!(m.name("gone"), "gone");
    }
}

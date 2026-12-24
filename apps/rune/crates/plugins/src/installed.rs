use std::collections::{HashMap, HashSet};

use rune::Tx;
use serde::Deserialize;
use serde_json::{Value, json};
use ui_base::{App, Reply};

use crate::market::call;
use crate::{LOCAL, Market};

type Done = Box<dyn FnOnce(&mut App, &mut Tx) + Send>;

/// What each server has installed and holds a key for: `useSandboxPlugins` and
/// `useProvidersOn` of `lib/byoBoat.ts`. The `cloud` job owns those, and this
/// gives way to it.
#[derive(Default)]
pub struct Installed {
    /// By server, each plugin's id and the marketplace commit it came from:
    /// `None` for one added from a folder or git.
    plugins: HashMap<String, HashMap<String, Option<String>>>,
    keyed: HashMap<String, HashSet<String>>,
    /// Who the read that is out answers, and who the next one does.
    asking: Option<Vec<Done>>,
    waiting: Vec<Done>,
    accounts: Option<Reply>,
    copies: Option<Reply>,
}

impl Installed {
    /// The commit plugin `id` was installed from on `server`. `None` where it isn't.
    pub fn on(&self, server: &str, id: &str) -> Option<Option<&str>> {
        self.plugins.get(server)?.get(id).map(Option::as_deref)
    }

    /// Whether `server` itself holds a key for provider `id`, never another server.
    pub fn connected(&self, server: &str, id: &str) -> bool {
        self.keyed.get(server).is_some_and(|k| k.contains(id))
    }

    /// Sets what `server` has, as a read of it would.
    pub fn set(&mut self, server: &str, plugins: &[(&str, Option<&str>)], keyed: &[&str]) {
        let plugins = plugins.iter().map(|(id, at)| (id.to_string(), at.map(str::to_string)));
        self.plugins.insert(server.into(), plugins.collect());
        self.keyed
            .insert(server.into(), keyed.iter().map(|k| k.to_string()).collect());
    }
}

/// Reads again what is installed and connected, then runs `done`. A caller
/// while one runs gets the one after it, since that one may have asked before
/// the change it came for.
pub fn refresh(app: &mut App, done: impl FnOnce(&mut App, &mut Tx) + Send + 'static) {
    let installed = &mut app.part_mut::<Market>().installed;
    installed.waiting.push(Box::new(done));
    if installed.asking.is_some() {
        return;
    }
    installed.asking = Some(std::mem::take(&mut installed.waiting));
    // Both at once: an account is checked with its provider, which is slow.
    call(app, LOCAL, "sandbox_accounts", json!({}), |app, reply, tx| {
        app.part_mut::<Market>().installed.accounts = Some(reply);
        land(app, tx);
    });
    call(app, LOCAL, "sandbox_plugins", json!({}), |app, reply, tx| {
        app.part_mut::<Market>().installed.copies = Some(reply);
        land(app, tx);
    });
}

fn land(app: &mut App, tx: &mut Tx) {
    let installed = &mut app.part_mut::<Market>().installed;
    if installed.accounts.is_none() || installed.copies.is_none() {
        return;
    }
    // A server from before plugins answers neither, which is none there.
    let accounts: Vec<Account> = rows(installed.accounts.take());
    let copies: Vec<Plugin> = rows(installed.copies.take());
    installed
        .plugins
        .insert(LOCAL.into(), copies.into_iter().map(|p| (p.id, p.listed)).collect());
    installed
        .keyed
        .insert(LOCAL.into(), accounts.into_iter().map(|a| a.provider).collect());
    for done in installed.asking.take().unwrap_or_default() {
        done(app, tx);
    }
    if !app.part_mut::<Market>().installed.waiting.is_empty() {
        refresh(app, |_, _| {});
    }
}

fn rows<T: serde::de::DeserializeOwned>(reply: Option<Reply>) -> Vec<T> {
    let Some(Ok(Value::Array(all))) = reply else {
        return Vec::new();
    };
    all.into_iter().filter_map(|v| serde_json::from_value(v).ok()).collect()
}

#[derive(Deserialize)]
struct Plugin {
    id: String,
    listed: Option<String>,
}

#[derive(Deserialize)]
struct Account {
    provider: String,
}

#[cfg(test)]
mod tests {
    use super::*;

    fn installed(app: &App) -> &Installed {
        &crate::market(app).unwrap().installed
    }

    #[test]
    fn reads_what_is_installed_and_whose_key_is_held() {
        let mut app = App::bare();
        app.answers(&[
            (
                "sandbox_accounts",
                json!([{ "id": "nimbus-1a2b3c4d", "provider": "nimbus", "account": {} }]),
            ),
            (
                "sandbox_plugins",
                json!([{ "id": "nimbus", "listed": "abc" }, { "id": "cubicle", "listed": null }]),
            ),
        ]);
        refresh(&mut app, |_, _| {});
        let now = installed(&app);
        assert_eq!(now.on(LOCAL, "nimbus"), Some(Some("abc")));
        assert_eq!(now.on(LOCAL, "cubicle"), Some(None));
        assert_eq!(now.on(LOCAL, "other"), None);
        assert!(now.connected(LOCAL, "nimbus") && !now.connected(LOCAL, "cubicle"));
        assert_eq!(now.on("vps", "nimbus"), None);
    }

    #[test]
    fn a_server_that_refuses_both_has_none() {
        let mut app = App::bare();
        app.part_mut::<Market>()
            .installed
            .set(LOCAL, &[("nimbus", None)], &["nimbus"]);
        refresh(&mut app, |_, _| {});
        assert_eq!(installed(&app).on(LOCAL, "nimbus"), None);
        assert!(!installed(&app).connected(LOCAL, "nimbus"));
    }

    #[test]
    fn one_who_asks_while_a_read_is_out_gets_the_next() {
        #[derive(Default)]
        struct Ran(Vec<&'static str>);
        let mut app = App::bare();
        app.answers(&[("sandbox_accounts", json!([])), ("sandbox_plugins", json!([]))]);
        refresh(&mut app, |app, _| {
            // Still out while its callers are told, so this one waits its turn.
            app.part_mut::<Market>().installed.asking = Some(Vec::new());
            refresh(app, |app, _| app.part_mut::<Ran>().0.push("second"));
            app.part_mut::<Market>().installed.asking = None;
            app.part_mut::<Ran>().0.push("first");
        });
        assert_eq!(app.part::<Ran>().unwrap().0, ["first", "second"]);
    }
}

//! What each server says of itself while a screen is looking: the org it is
//! linked to at drayhq.com (#874), its remote access, whether it shares the
//! servers it reaches, and who this machine is signed in as.

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::time::Duration;

use dray_core::dray_account::{DrayUser, SignInMethod};
use dray_core::org_link::LinkedOrg;
use dray_core::servers::{LOCAL, ServerInfo, ServerStatus};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use ui_wire::error_text;

use crate::Host;
use crate::host::read;

/// The servers' own recheck interval with drayhq.com. A change made on the site
/// sends no event, so they are asked that often while shown.
const RECHECK: Duration = Duration::from_secs(60);

/// Where the orgs last seen are remembered.
pub const REMEMBERED: &str = "dray.serverOrgs";

/// Read leniently: a remote's version is its own.
#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct LinkState {
    pub linked: Option<Linked>,
    pub pending: Option<PendingLink>,
    /// Why the last link ended without linking.
    pub error: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Linked {
    /// What the org calls this server.
    #[serde(default)]
    pub server_name: String,
    pub org: LinkedOrg,
    /// The site that holds the link.
    #[serde(default)]
    pub site: String,
}

/// A code waiting for approval.
#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PendingLink {
    pub url: String,
    #[serde(default)]
    pub short_url: String,
    pub code: String,
}

/// A server's own address, which a phone or another machine connects to.
#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct RemoteAccess {
    pub on: bool,
    /// Over Tailscale rather than Dray's relay. `None` from a server too old to
    /// offer it.
    pub tailscale: Option<bool>,
    pub address: Option<String>,
    pub error: Option<String>,
    /// What Tailscale still wants on that machine, by its `kind`.
    pub need: Option<Value>,
    /// Whether it was ever on, which a server too old to say reads as yes.
    pub used: Option<bool>,
}

/// Whether what connects to a server reaches the servers it reaches too (#847).
#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(default)]
pub struct Sharing {
    pub on: bool,
    pub machines: Vec<SharedMachine>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct SharedMachine {
    pub id: String,
    pub name: String,
}

/// Who the app on this machine is signed in to drayhq.com as.
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Account {
    pub user: Option<DrayUser>,
    pub signing_in: Option<SignInMethod>,
    pub finishing: bool,
    pub error: Option<String>,
    pub email_off: bool,
}

/// Something a screen keeps read while it shows it.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Watch {
    /// Every connected server's org, for the Servers page.
    Orgs,
    /// One server's link.
    Link(String),
    RemoteAccess(String),
    Sharing(String),
    /// This machine's sign-in.
    Account,
}

#[derive(Default)]
pub struct Links {
    /// By server. Absent until read, and for one too old to answer.
    pub links: HashMap<String, LinkState>,
    pub remote: HashMap<String, RemoteAccess>,
    pub sharing: HashMap<String, Sharing>,
    pub account: Option<Account>,
    /// Why the last thing done to a server's link failed.
    errors: HashMap<String, String>,
    /// The org each server was last seen linked to, so one that is off stays in
    /// its org's card until it answers again.
    remembered: BTreeMap<String, Option<LinkedOrg>>,
    /// How many screens show each.
    watched: BTreeMap<Watch, u32>,
    ticking: bool,
}

impl Links {
    /// Takes what [`REMEMBERED`] held at the last launch.
    pub fn recall(&mut self, kept: Option<&Value>) {
        let kept = kept.and_then(Value::as_object).into_iter().flatten();
        self.remembered = kept
            .filter_map(|(id, org)| Some((id.clone(), serde_json::from_value(org.clone()).ok()?)))
            .collect();
    }

    /// The org a server is in: its live link, else the last one seen.
    pub fn org_of(&self, server: &str) -> Option<&LinkedOrg> {
        match self.links.get(server) {
            Some(link) => link.linked.as_ref().map(|l| &l.org),
            None => self.remembered.get(server)?.as_ref(),
        }
    }

    /// The site that holds the links, for opening its pages.
    pub fn site(&self) -> Option<&str> {
        // This Mac's first: any will do, but the same one every time.
        let here = self.links.get(LOCAL).into_iter();
        let linked = here.chain(self.links.values()).find_map(|l| l.linked.as_ref());
        linked.map(|l| l.site.as_str())
    }

    /// What a server's link row says went wrong.
    pub fn error(&self, server: &str) -> Option<&str> {
        let own = self.links.get(server).and_then(|l| l.error.as_deref());
        self.errors.get(server).map(String::as_str).or(own)
    }

    fn wants_link(&self, server: &str) -> bool {
        self.watched.contains_key(&Watch::Orgs) || self.watched.contains_key(&Watch::Link(server.into()))
    }

    fn shows(&self, server: &str, what: &Watch) -> bool {
        match what {
            Watch::Orgs | Watch::Link(_) => self.wants_link(server),
            _ => self.watched.contains_key(what),
        }
    }

    /// Lets go of what no screen shows, so the next one starts from a fresh read.
    fn prune(&mut self) {
        let watched = &self.watched;
        let orgs = watched.contains_key(&Watch::Orgs);
        self.links
            .retain(|s, _| orgs || watched.contains_key(&Watch::Link(s.clone())));
        self.errors.retain(|s, _| watched.contains_key(&Watch::Link(s.clone())));
        self.remote
            .retain(|s, _| watched.contains_key(&Watch::RemoteAccess(s.clone())));
        self.sharing
            .retain(|s, _| watched.contains_key(&Watch::Sharing(s.clone())));
        if !watched.contains_key(&Watch::Account) {
            self.account = None;
        }
    }
}

/// Keeps `what` read for as long as a screen shows it: now, on its event, on
/// its server's reconnect and, for what the site can change, once a minute.
/// Each call is undone by one [`unwatch`].
pub fn watch<H: Host>(app: &mut H, what: Watch) {
    *app.machines().links.watched.entry(what.clone()).or_default() += 1;
    let servers = match &what {
        Watch::Orgs => listed_servers(app),
        Watch::Account => vec![LOCAL.into()],
        Watch::Link(server) | Watch::RemoteAccess(server) | Watch::Sharing(server) => vec![server.clone()],
    };
    for server in servers {
        if is_connected(app, &server) {
            load(app, &server, &what, false);
        }
    }
    if !std::mem::replace(&mut app.machines().links.ticking, true) {
        app.after(RECHECK, tick);
    }
}

pub fn unwatch<H: Host>(app: &mut H, what: &Watch) {
    let links = &mut app.machines().links;
    if let Some(shown) = links.watched.get_mut(what) {
        *shown -= 1;
        if *shown == 0 {
            links.watched.remove(what);
            links.prune();
        }
    }
}

fn is_connected<H: Host>(app: &mut H, server: &str) -> bool {
    let servers = &app.machines().servers;
    match server {
        // Known down, unlike everywhere else a call would wait on it: this
        // reads what a row shows, and a row for a server that is down shows none.
        LOCAL => servers
            .local
            .as_ref()
            .is_some_and(|s| s.status == ServerStatus::Connected),
        _ => servers.connected(server),
    }
}

/// The connected servers the Servers page lists: no task's machine, and none
/// reached through another.
fn listed_servers<H: Host>(app: &mut H) -> Vec<String> {
    let listed = |s: &&ServerInfo| (!s.cloud || s.cloud_bot) && s.via.is_none();
    let remotes = app.machines().servers.list.iter().filter(listed).map(|s| s.id.clone());
    let mut all = vec![LOCAL.to_string()];
    all.extend(remotes);
    all.retain(|s| is_connected(app, s));
    all
}

fn tick<H: Host>(app: &mut H) {
    let links = &mut app.machines().links;
    links.ticking = !links.watched.is_empty();
    if !links.ticking {
        return;
    }
    let shown = app.machines().links.watched.keys().cloned().collect::<Vec<_>>();
    let mut servers = BTreeSet::new();
    for what in shown {
        match what {
            Watch::Orgs => servers.extend(listed_servers(app)),
            Watch::Link(server) if is_connected(app, &server) => drop(servers.insert(server)),
            _ => {}
        }
    }
    for server in servers {
        load(app, &server, &Watch::Link(server.clone()), true);
    }
    if app.machines().links.watched.contains_key(&Watch::Account) && is_connected(app, LOCAL) {
        load(app, LOCAL, &Watch::Account, true);
    }
    app.after(RECHECK, tick);
}

/// `keep` leaves what was held where the read fails, so a blip in a timed one
/// never blanks a row. The first read's failure is what marks a server too old.
fn load<H: Host>(app: &mut H, server: &str, what: &Watch, keep: bool) {
    let cmd = match what {
        Watch::Orgs | Watch::Link(_) => "org_link_state",
        Watch::RemoteAccess(_) => "get_remote_access",
        Watch::Sharing(_) => "share_machines",
        Watch::Account => "account_state",
    };
    let (id, what) = (server.to_string(), what.clone());
    app.call_on(Some(server), cmd, json!({}), move |app, reply| match reply {
        Ok(answer) => land(app, &id, &what, answer),
        Err(_) if keep => {}
        Err(_) => {
            let links = &mut app.machines().links;
            match what {
                // The page's own reads keep an org that was there.
                Watch::Orgs => {}
                Watch::Link(_) => drop(links.links.remove(&id)),
                Watch::RemoteAccess(_) => drop(links.remote.remove(&id)),
                Watch::Sharing(_) => drop(links.sharing.remove(&id)),
                Watch::Account => links.account = None,
            }
        }
    });
}

fn land<H: Host>(app: &mut H, server: &str, what: &Watch, answer: Value) {
    let links = &mut app.machines().links;
    if !links.shows(server, what) {
        return;
    }
    match what {
        Watch::Orgs | Watch::Link(_) => {
            let Some(state) = read::<LinkState>("a server's link", answer) else {
                return;
            };
            let org = state.linked.as_ref().map(|l| l.org.clone());
            links.links.insert(server.into(), state);
            // Absent and unlinked say the same.
            if links.remembered.get(server).cloned().flatten() != org {
                links.remembered.insert(server.into(), org);
                let all = json!(links.remembered);
                app.remember(REMEMBERED, all);
            }
        }
        Watch::RemoteAccess(_) => {
            if let Some(remote) = read("remote access", answer) {
                links.remote.insert(server.into(), remote);
            }
        }
        Watch::Sharing(_) => {
            if let Some(sharing) = read("a server's sharing", answer) {
                links.sharing.insert(server.into(), sharing);
            }
        }
        Watch::Account => links.account = read("the account", answer).or(links.account.take()),
    }
}

/// `server`'s socket came up, which may have missed a change.
pub(crate) fn connected<H: Host>(app: &mut H, server: &str) {
    let listed = listed_servers(app).iter().any(|s| s == server);
    let mine = |w: &&Watch| match w {
        Watch::Orgs => listed,
        Watch::Account => server == LOCAL,
        Watch::Link(s) | Watch::RemoteAccess(s) | Watch::Sharing(s) => s == server,
    };
    let watched: Vec<Watch> = app.machines().links.watched.keys().filter(mine).cloned().collect();
    for what in watched {
        load(app, server, &what, false);
    }
}

pub(crate) fn heard<H: Host>(app: &mut H, server: &str, name: &str, payload: &Value) {
    let links = &app.machines().links;
    let what = match name {
        "org_link_changed" if links.wants_link(server) => {
            // The link's own row shows nothing over a stale answer; the page's
            // cards keep the org that was there.
            let own = links.watched.contains_key(&Watch::Link(server.into()));
            return load(app, server, &Watch::Link(server.into()), !own);
        }
        "account_changed" if server == LOCAL && links.watched.contains_key(&Watch::Account) => {
            return load(app, server, &Watch::Account, false);
        }
        "remote_access_changed" => Watch::RemoteAccess(server.into()),
        "machines_shared" => Watch::Sharing(server.into()),
        _ => return,
    };
    if links.watched.contains_key(&what) {
        land(app, server, &what, payload.clone());
    }
}

/// Turns a server's remote access on or off. `tailscale` picks the way in along
/// with the switch; `None` keeps it. Drawn at once, ahead of the answer.
pub fn set_remote_access<H: Host>(app: &mut H, server: &str, on: bool, tailscale: Option<bool>) {
    let Some(was) = app.machines().links.remote.get(server).cloned() else {
        return;
    };
    let held = was.tailscale.unwrap_or(false);
    let way = tailscale.unwrap_or(held);
    let next = RemoteAccess {
        on,
        tailscale: Some(way),
        address: was.address.clone().filter(|_| on && way == held),
        error: None,
        need: None,
        used: Some(was.used.unwrap_or(true) || on),
    };
    app.machines().links.remote.insert(server.into(), next);
    let id = server.to_string();
    let mut args = json!({ "on": on });
    if let Some(tailscale) = tailscale {
        args["tailscale"] = tailscale.into();
    }
    app.call_on(Some(server), "set_remote_access", args, move |app, reply| match reply {
        Ok(now) => land(app, &id, &Watch::RemoteAccess(id.clone()), now),
        Err(e) => {
            let error = Some(error_text(&e));
            app.machines().links.remote.insert(id, RemoteAccess { error, ..was });
        }
    });
}

/// Turns sharing on or off. Drawn at once, and put back where it is refused.
pub fn set_sharing<H: Host>(app: &mut H, server: &str, on: bool) {
    let Some(was) = app.machines().links.sharing.get(server).cloned() else {
        return;
    };
    let next = Sharing { on, ..was.clone() };
    app.machines().links.sharing.insert(server.into(), next);
    let id = server.to_string();
    app.call_on(
        Some(server),
        "set_share_machines",
        json!({ "on": on }),
        move |app, reply| match reply {
            Ok(now) => land(app, &id, &Watch::Sharing(id.clone()), now),
            Err(e) => {
                log::warn!("could not change sharing: {}", error_text(&e));
                app.machines().links.sharing.insert(id, was);
            }
        },
    );
}

/// Starts a server's link and opens the approve page with the code in it.
pub fn start_link<H: Host>(app: &mut H, server: &str) {
    app.machines().links.errors.remove(server);
    let id = server.to_string();
    app.call_on(
        Some(server),
        "org_link_start",
        json!({}),
        move |app, reply| match reply {
            Ok(pending) => {
                if let Some(url) = pending["url"].as_str() {
                    app.open_url(url, |app, why| failed(app, id, &why.into()));
                }
            }
            Err(e) => failed(app, id, &e),
        },
    );
}

pub fn cancel_link<H: Host>(app: &mut H, server: &str) {
    let id = server.to_string();
    app.call_on(Some(server), "org_link_cancel", json!({}), move |app, reply| {
        if let Err(e) = reply {
            failed(app, id, &e);
        }
    });
}

pub fn unlink<H: Host>(app: &mut H, server: &str) {
    app.machines().links.errors.remove(server);
    let id = server.to_string();
    app.call_on(Some(server), "org_unlink", json!({}), move |app, reply| match reply {
        // It unlinked here, and the site could not be told.
        Ok(done) => {
            if let Some(warning) = done["warning"].as_str() {
                failed(app, id, &warning.into());
            }
        }
        Err(e) => failed(app, id, &e),
    });
}

fn failed<H: Host>(app: &mut H, server: String, error: &Value) {
    app.machines().links.errors.insert(server, error_text(error));
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fixture::server_json;
    use crate::testing::{Fake, up};

    fn linked(org: &str) -> Value {
        let org = json!({ "id": org, "name": org, "slug": org });
        json!({ "linked": { "serverName": "s", "org": org, "site": "https://www.drayhq.com" }, "pending": null, "error": null })
    }

    /// This Mac's server and `vps`, both up.
    fn app() -> Fake {
        let mut app = Fake::default();
        app.hear(LOCAL, "local_server_changed", server_json(LOCAL, json!({})));
        up(&mut app, "vps", true);
        app.take_sent();
        app
    }

    #[test]
    fn reads_every_connected_servers_org_and_remembers_it_for_when_it_is_off() {
        let mut app = app();
        app.replies.extend([Ok(linked("acme")), Ok(linked("zed"))]);
        watch(&mut app, Watch::Orgs);
        assert_eq!(app.commands(), ["local org_link_state", "vps org_link_state"]);
        assert_eq!(app.machines.links.org_of("vps").unwrap().name, "zed");
        assert_eq!(app.machines.links.site(), Some("https://www.drayhq.com"));
        let (key, kept) = app.remembered.last().unwrap().clone();
        assert_eq!(key, REMEMBERED);

        let mut next = Links::default();
        next.recall(Some(&kept));
        assert_eq!(next.org_of("vps").unwrap().name, "zed");
        // A live answer outranks it, unlinked included.
        next.links.insert("vps".into(), LinkState::default());
        assert_eq!(next.org_of("vps"), None);
    }

    #[test]
    fn reads_again_on_the_event_each_minute_and_on_a_reconnect_while_shown() {
        let mut app = app();
        app.hear("vps", "org_link_changed", Value::Null);
        assert!(app.commands().is_empty(), "nobody is looking");
        watch(&mut app, Watch::Orgs);
        app.take_sent();
        app.hear("vps", "org_link_changed", Value::Null);
        assert_eq!(app.commands(), ["vps org_link_state"]);
        assert_eq!(app.timers[0].0, RECHECK);
        app.tick();
        assert_eq!(app.commands(), ["local org_link_state", "vps org_link_state"]);
        up(&mut app, "vps", false);
        app.tick();
        assert_eq!(app.commands(), ["local org_link_state"]);
        up(&mut app, "vps", true);
        assert_eq!(app.commands(), ["vps org_link_state"]);
        unwatch(&mut app, &Watch::Orgs);
        app.tick();
        assert!(app.commands().is_empty() && app.timers.is_empty());
    }

    #[test]
    fn a_blip_in_a_timed_read_blanks_nothing_and_a_first_refusal_marks_a_server_too_old() {
        let mut app = app();
        app.replies.push_back(Ok(linked("acme")));
        watch(&mut app, Watch::Link("vps".into()));
        app.replies.push_back(Err("lost the connection to vps".into()));
        app.tick();
        assert!(app.machines.links.links.contains_key("vps"));

        let account = json!({ "user": null, "signingIn": null, "finishing": false, "error": null, "emailOff": true });
        app.replies.push_back(Ok(account));
        watch(&mut app, Watch::Account);
        assert!(app.machines.links.account.as_ref().unwrap().email_off);
        app.replies.push_back(Err("unknown command".into()));
        app.hear(LOCAL, "account_changed", Value::Null);
        assert!(app.machines.links.account.is_none());
    }

    #[test]
    fn two_screens_watching_one_thing_each_let_go_of_it() {
        let mut app = app();
        let link = Watch::Link("vps".into());
        watch(&mut app, link.clone());
        watch(&mut app, link.clone());
        unwatch(&mut app, &link);
        app.take_sent();
        app.hear("vps", "org_link_changed", Value::Null);
        assert_eq!(app.commands().len(), 1);
        unwatch(&mut app, &link);
        app.hear("vps", "org_link_changed", Value::Null);
        assert!(app.commands().is_empty());
    }

    fn remote(app: &mut Fake, state: Value) {
        app.replies.push_back(Ok(state));
        watch(app, Watch::RemoteAccess("vps".into()));
        app.take_sent();
        app.slow = true;
    }

    #[test]
    fn turning_remote_access_on_draws_at_once_and_drops_an_address_of_the_other_way_in() {
        let mut app = app();
        let state = json!({ "on": true, "tailscale": false, "address": "wss://a", "error": "old", "used": false });
        remote(&mut app, state);
        set_remote_access(&mut app, "vps", true, Some(true));
        let drawn = app.machines.links.remote["vps"].clone();
        assert_eq!((drawn.address, drawn.error, drawn.used), (None, None, Some(true)));
        assert_eq!(app.sent[0].args, json!({ "on": true, "tailscale": true }));
        app.land_next(Err("no tailscale here".into()));
        let back = &app.machines.links.remote["vps"];
        assert_eq!(back.address.as_deref(), Some("wss://a"));
        assert_eq!(back.error.as_deref(), Some("no tailscale here"));
    }

    #[test]
    fn a_server_from_before_tailscale_is_on_the_relay_and_was_used() {
        let mut app = app();
        remote(&mut app, json!({ "on": true, "address": "wss://a" }));
        assert_eq!(app.machines.links.remote["vps"].tailscale, None);
        set_remote_access(&mut app, "vps", true, None);
        let drawn = &app.machines.links.remote["vps"];
        assert_eq!((drawn.address.as_deref(), drawn.used), (Some("wss://a"), Some(true)));
        assert_eq!(app.sent[0].args, json!({ "on": true }));
        app.hear("vps", "remote_access_changed", json!({ "on": false }));
        assert!(!app.machines.links.remote["vps"].on);
    }

    #[test]
    fn a_refused_change_to_sharing_is_put_back() {
        let mut app = app();
        app.replies
            .push_back(Ok(json!({ "on": false, "machines": [{ "id": "1", "name": "nas" }] })));
        watch(&mut app, Watch::Sharing("vps".into()));
        app.slow = true;
        set_sharing(&mut app, "vps", true);
        assert!(app.machines.links.sharing["vps"].on);
        app.land_next(Err("no".into()));
        assert!(!app.machines.links.sharing["vps"].on);
        // Nothing to turn where the server never said.
        app.take_sent();
        set_sharing(&mut app, "nas", true);
        assert!(app.commands().is_empty());
    }

    #[test]
    fn linking_opens_the_approve_page_and_keeps_what_went_wrong() {
        let mut app = app();
        app.replies
            .push_back(Ok(json!({ "url": "https://www.drayhq.com/link?code=A" })));
        start_link(&mut app, "vps");
        assert_eq!(app.opened, ["https://www.drayhq.com/link?code=A"]);
        app.replies
            .push_back(Ok(json!({ "warning": "The site still lists it." })));
        unlink(&mut app, "vps");
        assert_eq!(app.machines.links.error("vps"), Some("The site still lists it."));
        app.replies.push_back(Ok(json!({ "warning": null })));
        unlink(&mut app, "vps");
        assert_eq!(app.machines.links.error("vps"), None);
        app.replies.push_back(Err("offline".into()));
        cancel_link(&mut app, "vps");
        assert_eq!(app.machines.links.error("vps"), Some("offline"));
    }
}

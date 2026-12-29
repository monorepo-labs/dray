//! What the page holds, and every call it makes of the server.

use std::collections::HashMap;
use std::time::Duration;

use rune::{TextEdit, Tx};
use serde_json::{Value, json};
use ui_base::cloud::{
    BoatHome, BoatSizes, agents_behind, auto_to_utc, dray_behind, offers_home_agents, provider_of, since,
};
use ui_base::dray_core::byo_boat::{AutoRebuild, BoatBase, SignIns};
use ui_base::dray_core::projects::GithubRepo;
use ui_base::{Action, App};
use ui_signin::Failure;

use crate::model::{has_base, older_than, same_repo};
use crate::page::Page;

#[derive(Default)]
pub struct Bases {
    /// By account id, only while its section is on screen.
    pub accounts: HashMap<String, Account>,
    /// The setup page, which stands in for the whole tab.
    pub page: Option<Page>,
    /// The base whose build dialog is up: its account and repo.
    pub watching: Option<(String, String)>,
    /// Numbers each reading timer, log and page. Here and not on an account, which
    /// comes and goes with its section, so an old one never matches a new.
    count: u64,
}

/// One connected account's bases, as last read.
#[derive(Default)]
pub struct Account {
    /// The server holding its key.
    pub server: String,
    /// What that server says it runs. This Mac says none, and is never too old.
    pub release: Option<String>,
    pub signed: Option<SignIns>,
    pub bases: Vec<BoatBase>,
    pub home: Option<BoatHome>,
    /// The newest Dray on the app's channel, which a base's is measured by.
    pub latest: Option<String>,
    pub sizes: Option<BoatSizes>,
    /// The base whose agents were just checked and are all current.
    pub current: Option<String>,
    pub error: Option<Failure>,
    pub picking: Option<Picking>,
    pub log: Option<Log>,
    /// How often it is read again now, and which timer is the live one.
    every: Option<u64>,
    turn: u64,
}

/// The Base from GitHub dialog.
#[derive(Default)]
pub struct Picking {
    pub query: TextEdit,
    pub repos: Option<Vec<GithubRepo>>,
    pub error: Option<Failure>,
    pub picked: Option<String>,
}

/// A failed step's whole output.
pub struct Log {
    pub title: String,
    pub text: Option<String>,
    pub error: Option<Failure>,
    pub copied: bool,
    /// Counts copies, so an earlier one's timer leaves a later one's tick up.
    copies: u32,
    id: u64,
}

impl Bases {
    /// A number no other timer, log or page has.
    pub fn number(&mut self) -> u64 {
        self.count += 1;
        self.count
    }
}

impl Account {
    pub fn base(&self, repo: &str) -> Option<&BoatBase> {
        self.bases.iter().find(|b| same_repo(&b.repo, repo))
    }

    pub fn upkeep(&self) -> bool {
        !older_than(self.release.as_deref(), since::BOAT_UPKEEP)
    }

    pub fn agent_upkeep(&self) -> bool {
        !older_than(self.release.as_deref(), since::AGENT_UPKEEP)
    }

    pub fn dray_behind(&self, base: &BoatBase) -> bool {
        dray_behind(base.dray.as_deref(), self.latest.as_deref())
    }

    /// Whether to offer an update on a base: Dray or an agent there is behind, and it stands idle.
    pub fn offers_update(&self, base: &BoatBase) -> bool {
        use ui_base::dray_core::byo_boat::BaseStatus;
        self.upkeep()
            && has_base(base)
            && base.status != BaseStatus::Building
            && (self.dray_behind(base) || agents_behind(base.agents.as_ref()))
    }

    fn home_behind(&self) -> bool {
        self.home
            .as_ref()
            .is_some_and(|h| h.exists && !h.updating && dray_behind(h.dray.as_deref(), self.latest.as_deref()))
    }

    /// How often to read it again: a build moves on at the provider, and an auto
    /// rebuild starts there unasked.
    fn pace(&self) -> Option<u64> {
        use ui_base::dray_core::byo_boat::BaseStatus;
        if self.bases.iter().any(|b| b.status == BaseStatus::Building) || self.home.as_ref().is_some_and(|h| h.updating)
        {
            return Some(2_000);
        }
        self.bases.iter().any(|b| b.auto.is_some()).then_some(30_000)
    }
}

/// What an account's provider is called, a plugin's id standing in until its name is read.
pub fn label(app: &App, account: &str) -> String {
    app.cloud.provider_label(provider_of(account))
}

pub fn bases(app: &mut App) -> &mut Bases {
    app.part_mut::<Bases>()
}

fn account<'a>(app: &'a mut App, id: &str) -> Option<&'a mut Account> {
    bases(app).accounts.get_mut(id)
}

/// The server holding account `id`'s key, and what it says it runs.
fn holder(app: &App, id: &str) -> (String, Option<String>) {
    let server = app.cloud.boat_key_server(id);
    let release = app.machines.servers.get(&server).and_then(|s| s.release.clone());
    (server, release)
}

/// Names what [`moved`] lines a section up with. The store tells no part when it
/// moves, so the section draws something keyed by this that asks as it mounts.
pub fn shape(app: &App, id: &str) -> String {
    format!("{:?}", holder(app, id))
}

/// Asks the server holding account `id`'s key about it. The first Boat account's
/// calls name no provider, as every app before the others did.
pub fn call(
    app: &mut App,
    id: &str,
    cmd: &str,
    mut args: Value,
    land: impl FnOnce(&mut App, Result<Value, Failure>, &mut Tx) + Send + 'static,
) {
    if id != "boat" {
        args["provider"] = id.into();
    }
    let server = app.cloud.boat_key_server(id);
    let asked = server.clone();
    app.call_to(Some(&server), cmd, args, move |app, reply, tx| {
        land(app, reply.map_err(|e| Failure::newer(&e, &asked)), tx)
    });
}

/// `boat_bases`, leaving out any base a newer server spells in a way unknown here.
pub fn base_list(list: Value) -> Vec<BoatBase> {
    let read = |v| serde_json::from_value(v).map_err(|e| log::warn!("a base did not read: {e}"));
    let all = list.as_array().cloned().unwrap_or_default();
    all.into_iter().filter_map(|v| read(v).ok()).collect()
}

/// A reply as `T`, or `None` where it failed or reads as nothing known.
pub fn parsed<T: serde::de::DeserializeOwned>(reply: Result<Value, Failure>) -> Option<T> {
    serde_json::from_value(reply.ok()?)
        .map_err(|e| log::warn!("a sandbox reply did not read: {e}"))
        .ok()
}

/// Runs `f` after `ms`. Never in a snapshot, which stands still.
pub fn later(app: &App, ms: u64, f: impl FnOnce(&mut App, &mut Tx) + Send + 'static) {
    let Some(handle) = app.handle() else { return };
    std::thread::spawn(move || {
        std::thread::sleep(Duration::from_millis(ms));
        handle.update(f);
    });
}

/// The section came on screen.
pub fn mounted(app: &mut App, id: &str) {
    let (server, release) = holder(app, id);
    let held = bases(app).accounts.entry(id.into()).or_default();
    (held.server, held.release) = (server, release);
    // Names a plugin's provider, and lets the composer's sizes be read again.
    app.cloud.want_sandboxes();
    read_all(app, id);
}

/// Its key is held on another server now, or that one came back on another
/// release: what was read is about neither.
pub fn moved(app: &mut App, id: &str) {
    let now = holder(app, id);
    let Some(held) = account(app, id) else { return };
    if (&held.server, &held.release) == (&now.0, &now.1) {
        return;
    }
    (held.server, held.release) = now;
    read_all(app, id);
}

/// The link is back: what was read while it was down came to nothing, and the
/// timer that would have read it again stopped with it.
pub fn reconnected(app: &mut App) {
    let ids: Vec<String> = bases(app).accounts.keys().cloned().collect();
    for id in ids {
        read_all(app, &id);
    }
    crate::page::reread(app);
}

fn read_all(app: &mut App, id: &str) {
    read(app, id);
    let of = id.to_string();
    let beta = app.prefs.str("ade.updateChannel") == Some("beta");
    app.call("latest_dray", json!({ "beta": beta }), move |app, reply, _| {
        if let Some(a) = account(app, &of) {
            a.latest = reply.ok().and_then(|v| v.as_str().map(str::to_string));
        }
    });
}

/// It left the screen: what was read goes, so the next look starts afresh. The
/// build being watched stays through the setup page, which hands back to it.
pub fn unmounted(app: &mut App, id: &str) {
    let held = bases(app);
    held.accounts.remove(id);
    if held.page.is_none() && held.watching.as_ref().is_some_and(|(of, _)| of == id) {
        held.watching = None;
    }
}

/// Reads everything about an account that is on screen.
pub fn read(app: &mut App, id: &str) {
    if account(app, id).is_none() {
        return;
    }
    let of = id.to_string();
    call(app, id, "boat_sign_ins", json!({}), move |app, reply, _| {
        if let Some(a) = account(app, &of) {
            a.signed = parsed(reply);
        }
    });
    read_bases(app, id, true);
    let of = id.to_string();
    call(app, id, "boat_home", json!({}), move |app, reply, _| {
        if let Some(a) = account(app, &of) {
            a.home = parsed(reply);
            follow(app, &of);
        }
    });
    let of = id.to_string();
    call(app, id, "boat_sizes", json!({}), move |app, reply, _| {
        if let Some(a) = account(app, &of) {
            a.sizes = parsed(reply);
        }
    });
}

/// The bases alone. A failed read empties the list only as part of a whole one.
fn read_bases(app: &mut App, id: &str, whole: bool) {
    let of = id.to_string();
    call(app, id, "boat_bases", json!({}), move |app, reply, _| {
        if whole || reply.is_ok() {
            land_bases(app, &of, reply.map(base_list).unwrap_or_default());
        }
    });
}

fn land_bases(app: &mut App, id: &str, list: Vec<BoatBase>) {
    let held = bases(app);
    let Some(a) = held.accounts.get_mut(id) else { return };
    a.bases = list;
    let watched = held.watching.as_ref().filter(|(of, _)| of == id);
    // A log goes with the build dialog it was opened from.
    if !watched.is_some_and(|(_, repo)| a.base(repo).is_some_and(shows_build)) {
        a.log = None;
    }
    follow(app, id);
}

/// Whether a base being watched has a build dialog to show.
pub fn shows_build(base: &BoatBase) -> bool {
    use ui_base::dray_core::byo_boat::BaseStatus;
    matches!(base.status, BaseStatus::Building | BaseStatus::Failed)
}

/// Keeps the reading timer at the pace the bases now ask for.
fn follow(app: &mut App, id: &str) {
    let held = bases(app);
    let turn = held.number();
    let Some(a) = held.accounts.get_mut(id) else { return };
    let pace = a.pace();
    if a.every == pace {
        return;
    }
    (a.every, a.turn) = (pace, turn);
    tick(app, id);
}

fn tick(app: &mut App, id: &str) {
    let Some(a) = account(app, id) else { return };
    let (Some(ms), turn, of) = (a.every, a.turn, id.to_string()) else {
        return;
    };
    later(app, ms, move |app, tx| {
        if account(app, &of).is_some_and(|a| a.turn == turn) {
            tick(app, &of);
            // The account and sign-ins above the bases with them, as this part reads its own.
            app.act(Action::SandboxChanged(of), tx);
        }
    });
}

/// `boat_bases_changed` from `server`: a build this page did not start is news from it.
pub fn changed(app: &mut App, server: &str) {
    let ids: Vec<String> = bases(app).accounts.keys().cloned().collect();
    for id in ids {
        if app.cloud.boat_key_server(&id) == server {
            read_bases(app, &id, false);
        }
    }
    let open = bases(app).page.as_ref().map(|p| p.account.clone());
    if open.is_some_and(|id| app.cloud.boat_key_server(&id) == server) {
        crate::page::reread(app);
    }
}

/// Sends a change, says why where it failed, and reads the account again either way.
fn act(app: &mut App, id: &str, cmd: &str, args: Value, then: impl FnOnce(&mut App, Value) + Send + 'static) {
    if let Some(a) = account(app, id) {
        a.error = None;
    }
    let of = id.to_string();
    call(app, id, cmd, args, move |app, reply, tx| {
        match reply {
            Ok(v) => then(app, v),
            Err(e) => {
                if let Some(a) = account(app, &of) {
                    a.error = Some(e);
                }
            }
        }
        app.act(Action::SandboxChanged(of), tx);
    });
}

pub fn rebuild(app: &mut App, id: &str, repo: &str) {
    watch(app, id, repo);
    act(
        app,
        id,
        "boat_base_build",
        json!({ "repo": repo, "current": true }),
        |_, _| {},
    );
}

pub fn watch(app: &mut App, id: &str, repo: &str) {
    bases(app).watching = Some((id.into(), repo.into()));
}

pub fn cancel(app: &mut App, id: &str, repo: &str) {
    if let Some(a) = account(app, id) {
        a.error = None;
    }
    let of = id.to_string();
    call(
        app,
        id,
        "boat_base_cancel",
        json!({ "repo": repo }),
        move |app, reply, _| {
            if let (Err(e), Some(a)) = (reply, account(app, &of)) {
                a.error = Some(e);
            }
            read(app, &of);
            // Once it is read again, or the row says Building with its dialog gone.
            let id = of.clone();
            call(app, &of, "boat_bases", json!({}), move |app, reply, _| {
                bases(app).watching = None;
                if let Ok(list) = reply {
                    land_bases(app, &id, base_list(list));
                }
            });
        },
    );
}

pub fn update_base(app: &mut App, id: &str, repo: &str) {
    let Some(a) = account(app, id) else { return };
    let behind = a.base(repo).is_some_and(|b| a.dray_behind(b));
    match a.latest.clone().filter(|_| behind) {
        Some(latest) => {
            let args = json!({ "repo": repo, "channel": channel(app), "atLeast": latest });
            act(app, id, "boat_base_update_dray", args, |_, _| {});
        }
        None => act(app, id, "boat_base_update_agents", json!({ "repo": repo }), |_, _| {}),
    }
}

/// Every base behind, and the sandbox new ones fork from where it is too.
pub fn update_all(app: &mut App, id: &str) {
    let Some(a) = account(app, id) else { return };
    let behind: Vec<String> = a
        .bases
        .iter()
        .filter(|b| a.offers_update(b))
        .map(|b| b.repo.clone())
        .collect();
    let home = a.home_behind().then(|| a.latest.clone()).flatten();
    let agents = offers_home_agents(a.home.as_ref());
    for repo in behind {
        update_base(app, id, &repo);
    }
    let (cmd, args) = match home {
        Some(latest) => (
            "boat_home_update_dray",
            json!({ "channel": channel(app), "atLeast": latest }),
        ),
        None if agents => ("boat_home_update_agents", json!({})),
        None => return,
    };
    let of = id.to_string();
    call(app, id, cmd, args, move |app, reply, tx| {
        if let (Err(e), Some(a)) = (reply, account(app, &of)) {
            a.error = Some(e);
        }
        // The sign-ins above draw this sandbox too.
        app.act(Action::SandboxChanged(of), tx);
    });
}

/// Asked for from the menu: with nothing behind no job starts, so the row says it looked.
pub fn update_agents(app: &mut App, id: &str, repo: &str) {
    let (of, name) = (id.to_string(), repo.to_string());
    let args = json!({ "repo": repo });
    act(app, id, "boat_base_update_agents", args, move |app, base| {
        if base["status"] == "building" {
            return;
        }
        if let Some(a) = account(app, &of) {
            a.current = Some(name.clone());
        }
        later(app, 4_000, move |app, _| {
            if let Some(a) = account(app, &of).filter(|a| a.current.as_deref() == Some(&name)) {
                a.current = None;
            }
        });
    });
}

/// `local` is the reader's own day and time, `None` for off.
pub fn set_auto(app: &mut App, id: &str, repo: &str, local: Option<AutoRebuild>) {
    let auto = local.map(auto_to_utc);
    let Some(a) = account(app, id) else { return };
    for base in a.bases.iter_mut().filter(|b| same_repo(&b.repo, repo)) {
        base.auto = auto;
    }
    act(
        app,
        id,
        "boat_base_set_auto",
        json!({ "repo": repo, "auto": auto }),
        |_, _| {},
    );
}

pub fn set_size(app: &mut App, id: &str, size: &str) {
    let Some(a) = account(app, id) else { return };
    a.error = None;
    if let Some(sizes) = &mut a.sizes {
        sizes.picked = size.into();
    }
    let of = id.to_string();
    call(
        app,
        id,
        "boat_set_size",
        json!({ "size": size }),
        move |app, reply, _| {
            if let Err(e) = reply {
                if let Some(a) = account(app, &of) {
                    a.error = Some(e);
                }
                return;
            }
            // The composer's machine menu reads its own copy.
            let sizes = app.cloud.refresh_boat_sizes(&of);
            app.wait(sizes, |_, (), _| {});
        },
    );
}

fn channel(app: &App) -> &'static str {
    match app.prefs.str("ade.updateChannel") {
        Some("beta") => "beta",
        _ => "stable",
    }
}

/// Opens Base from GitHub, and asks which repos the account's GitHub reaches.
pub fn pick_repo(app: &mut App, id: &str) {
    let Some(a) = account(app, id) else { return };
    a.picking = Some(Picking::default());
    let of = id.to_string();
    call(app, id, "boat_github_repos", json!({}), move |app, reply, _| {
        let Some(picking) = account(app, &of).and_then(|a| a.picking.as_mut()) else {
            return;
        };
        match reply {
            Ok(list) => picking.repos = Some(serde_json::from_value(list).unwrap_or_default()),
            Err(e) => picking.error = Some(e),
        }
    });
}

/// The log that is up: the setup page's own, else the build dialog's.
pub fn log_mut(app: &mut App) -> Option<&mut Log> {
    let held = bases(app);
    match &mut held.page {
        Some(page) => page.log.as_mut(),
        None => held.accounts.values_mut().find_map(|a| a.log.as_mut()),
    }
}

pub fn close_log(app: &mut App) {
    let held = bases(app);
    if let Some(page) = &mut held.page {
        page.log = None;
    }
    held.accounts.values_mut().for_each(|a| a.log = None);
}

/// Opens `step`'s whole output over whatever asked.
pub fn read_log(app: &mut App, id: &str, repo: &str, step: &str, title: String) {
    let held = bases(app);
    let of = held.number();
    let log = Some(Log {
        title,
        text: None,
        error: None,
        copied: false,
        copies: 0,
        id: of,
    });
    match (&mut held.page, held.accounts.get_mut(id)) {
        (Some(page), _) => page.log = log,
        (None, Some(a)) => a.log = log,
        (None, None) => return,
    }
    let args = json!({ "repo": repo, "step": step });
    call(app, id, "boat_base_log", args, move |app, reply, _| {
        let Some(log) = log_mut(app).filter(|l| l.id == of) else {
            return;
        };
        match reply {
            Ok(text) => log.text = Some(text.as_str().unwrap_or_default().into()),
            Err(e) => log.error = Some(e),
        }
    });
}

/// Copies the log, and says so for as long as `useCopied` does.
pub fn copy_log(app: &mut App, tx: &mut Tx) {
    let Some(text) = log_mut(app).and_then(|l| l.text.clone()) else {
        return;
    };
    tx.copy_then(text, |app: &mut App, done, _| {
        let Some(log) = log_mut(app) else { return };
        if let Err(e) = done {
            return log::warn!("failed to copy: {e:?}");
        }
        log.copied = true;
        log.copies += 1;
        let copies = log.copies;
        later(app, 1_600, move |app, _| {
            if let Some(log) = log_mut(app).filter(|l| l.copies == copies) {
                log.copied = false;
            }
        });
    });
}

#[cfg(test)]
mod tests;

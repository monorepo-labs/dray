//! What the tab remembers, and the reads behind it.

use std::collections::{BTreeMap, HashMap};
use std::time::Duration;

use rune::Tx;
use ui_base::cloud::{
    Answer, BoatAccount, BoatHome, Channel, Error, SandboxApi, SignIns, dray_behind, offers_home_agents, since,
};
use ui_base::{Action, App, Value, json};

use crate::acp::AcpSignIn;
use crate::agents::AcpAgent;
use crate::connect::Connect;
use crate::signin::Signing;
use crate::stand_in::choice::Choices;

#[derive(Default)]
pub struct State {
    /// Whether the tab is on screen: nothing is read or polled while it isn't.
    open: bool,
    /// A server picked here for an account, ahead of the one found holding it.
    picked: BTreeMap<String, String>,
    pub overviews: Vec<Overview>,
    /// The newest Dray on the app's channel, which a sandbox's is measured by.
    pub latest: Option<String>,
    pub connect: Option<Connect>,
    pub signing: Option<Signing>,
    pub acp: Option<AcpSignIn>,
    /// The ways in each harness offers, the same on every machine.
    pub choices: HashMap<String, Choices>,
    copied: Option<(&'static str, u64)>,
    made: u64,
}

/// One account's block on the page, or Boat's where none is connected.
#[derive(Default)]
pub struct Overview {
    pub id: String,
    pub server: String,
    release: Option<String>,
    /// `None` while loading, and where it could not be read.
    pub account: Option<BoatAccount>,
    pub sign_ins: Option<SignIns>,
    /// Agents added on the key's server.
    pub acp_agents: Vec<AcpAgent>,
    pub home: Option<BoatHome>,
    pub error: Option<Error>,
    /// The server answered that it predates the provider.
    refused: bool,
    /// The timer that looks again while an update runs.
    polling: Option<u64>,
}

impl Overview {
    pub fn too_old(&self, app: &App) -> bool {
        self.refused || app.cloud.server_older_than(&self.server, needs(&self.id))
    }

    /// Connected, on a server that can be asked about it.
    pub fn ready(&self, app: &App) -> bool {
        !self.too_old(app) && self.account.as_ref().is_some_and(|a| a.connected)
    }

    /// The newer Dray the sign-ins sandbox could take.
    pub fn home_behind<'a>(&self, latest: Option<&'a str>) -> Option<&'a str> {
        let home = self.home.as_ref().filter(|h| h.exists && !h.updating)?;
        latest.filter(|l| dray_behind(home.dray.as_deref(), Some(l)))
    }
}

/// The release a server needs for account `id`: Boat's first, the other
/// providers' since each call took a provider, a second account on one since
/// calls took an account.
pub fn needs(id: &str) -> &'static str {
    match id {
        "boat" => since::BOAT,
        id if id.contains('-') => since::SANDBOX_ACCOUNTS,
        _ => since::SANDBOXES,
    }
}

/// What a server says it runs. This machine's own says none.
pub fn release(app: &App, server: &str) -> Option<String> {
    app.cloud.server(server)?.release
}

/// A failure in the page's own words.
pub fn failed(says: &str) -> Error {
    Error {
        text: says.into(),
        too_old: None,
    }
}

/// A number no earlier dialog, attempt or copy had.
pub fn fresh(app: &mut App) -> u64 {
    let state = app.part_mut::<State>();
    state.made += 1;
    state.made
}

/// Runs `f` on the UI thread after `wait`. Never in a snapshot, whose clock stands still.
pub fn later(app: &App, wait: Duration, f: impl FnOnce(&mut App, &mut Tx) + Send + 'static) {
    let Some(handle) = app.handle() else { return };
    std::thread::spawn(move || {
        std::thread::sleep(wait);
        handle.update(f);
    });
}

pub fn overview<'a>(app: &'a App, id: &str) -> Option<&'a Overview> {
    app.part::<State>()?.overviews.iter().find(|o| o.id == id)
}

/// `id`'s block, while it is still about `server`: an answer from the one
/// before says nothing of this one.
fn held<'a>(app: &'a mut App, id: &str, server: &str) -> Option<&'a mut Overview> {
    let all = &mut app.part_mut::<State>().overviews;
    all.iter_mut().find(|o| o.id == id && o.server == server)
}

/// The update channel the app is on, which its sandboxes' Dray follows.
fn channel(app: &App) -> Channel {
    match app.prefs.str("ade.updateChannel") {
        Some("beta") => Channel::Beta,
        _ => Channel::Stable,
    }
}

/// The tab came on screen.
pub fn open(app: &mut App) {
    app.part_mut::<State>().open = true;
    app.cloud.want_sandboxes();
    app.wait(app.cloud.latest_dray(channel(app)), |app, latest, _| {
        app.part_mut::<State>().latest = latest.filter(|l| !l.is_empty());
    });
    sync(app);
}

/// It left: every read, pick and dialog goes with it, as an unmounted page's do.
pub fn close(app: &mut App) {
    let state = app.part_mut::<State>();
    *state = State {
        choices: std::mem::take(&mut state.choices),
        made: state.made,
        ..State::default()
    };
}

/// The blocks the page has: each account's id, its server and what that runs.
fn wanted(app: &App) -> Vec<(String, String, Option<String>)> {
    let found = app.cloud.sandboxes();
    let mut shown: Vec<&str> = found.iter().map(|a| a.id.as_str()).collect();
    if shown.is_empty() {
        shown.push("boat");
    }
    let block = |id: &str| {
        let server = server_of(app, id);
        let release = release(app, &server);
        (id.to_string(), server, release)
    };
    shown.into_iter().map(block).collect()
}

/// Names what [`sync`] would line the page up with. The store tells no part
/// when it moves, so the page draws something keyed by this that syncs as it mounts.
pub fn shape(app: &App) -> String {
    format!("{:?}", wanted(app))
}

pub fn server_of(app: &App, id: &str) -> String {
    let picked = app.part::<State>().and_then(|s| s.picked.get(id));
    let found = app.cloud.sandboxes();
    picked
        .cloned()
        .or_else(|| found.iter().find(|a| a.id == id).map(|a| a.key.clone()))
        .unwrap_or_else(|| app.cloud.boat_server(id))
}

pub fn pick_server(app: &mut App, id: &str, server: &str) {
    app.part_mut::<State>().picked.insert(id.into(), server.into());
    app.cloud.set_boat_server(id, server);
    sync(app);
}

/// Brings the blocks in line with the accounts found and the servers holding
/// them, and reads what that changed. Safe to call at any time.
pub fn sync(app: &mut App) {
    if !app.part_mut::<State>().open {
        return;
    }
    let wanted = wanted(app);
    let state = app.part_mut::<State>();
    let mut had = std::mem::take(&mut state.overviews);
    let mut stale = Vec::new();
    for (id, server, release) in wanted {
        let same = had.iter().position(|o| o.id == id).map(|i| had.swap_remove(i));
        let mut o = same.unwrap_or_default();
        if o.id.is_empty() || (&o.server, &o.release) != (&server, &release) {
            stale.push(id.clone());
        }
        (o.id, o.server, o.release) = (id, server, release);
        state.overviews.push(o);
    }
    for id in stale {
        read(app, &id);
    }
}

/// Has every part that shows account `id` read it again, this one too. With the
/// tab closed since, nothing here reads, but the composer still lists accounts.
pub fn changed(app: &mut App, id: &str) {
    if overview(app, id).is_none() {
        drop(app.cloud.refresh_sandboxes());
    }
    app.act(Action::SandboxChanged(id.into()), &mut Tx::default());
}

/// The link is back: a read fails while it is down, where React's waits for it.
pub fn reread(app: &mut App) {
    let state = app.part_mut::<State>();
    let shown: Vec<_> = state.overviews.iter().map(|o| o.id.clone()).collect();
    for id in shown {
        read(app, &id);
    }
}

/// Reads account `id` and, where it is connected, all there is to say of it.
pub fn read(app: &mut App, id: &str) {
    let Some(server) = overview(app, id).map(|o| o.server.clone()) else {
        return;
    };
    let api = app.cloud.sandbox_api(id);
    let id = id.to_string();
    app.wait(api.account(&server), move |app, reply, _| {
        // Asked for even with the tab gone since: the composer reads this list too.
        let gone = reply.as_ref().is_ok_and(|a| !a.connected);
        let found = gone.then(|| app.cloud.refresh_sandboxes());
        let Some(o) = held(app, &id, &server) else { return };
        let account = match reply {
            Ok(account) => account,
            Err(e) => {
                o.refused = e.too_old.is_some();
                o.account = None;
                return follow(app, &id);
            }
        };
        o.refused = false;
        let Some(found) = found else {
            o.account = Some(account);
            return read_rest(app, &id, &server);
        };
        // No key here but one on another server: show that one, as the composer
        // starts its tasks there. A removed key leaves the list here too.
        app.wait(found, move |app, found, _| {
            match found.iter().find(|a| a.id == id && a.account.connected) {
                Some(there) if there.key != server => pick_server(app, &id, &there.key),
                _ => {
                    if let Some(o) = held(app, &id, &server) {
                        o.account = Some(account);
                    }
                }
            }
        });
    });
}

/// The rest of what there is to say, one read after another as React has them.
fn read_rest(app: &mut App, id: &str, server: &str) {
    let signed = app.cloud.sandbox_api(id).sign_ins(server);
    take(app, id, server, signed, |o, v| o.sign_ins = v, read_agents);
}

fn read_agents(app: &mut App, id: &str, server: &str) {
    let agents = app.cloud.invoke::<Vec<Value>>(server, "acp_agents", json!({}));
    let note = |o: &mut Overview, all: Option<Vec<Value>>| {
        let read = |v| serde_json::from_value::<AcpAgent>(v).ok();
        let agents = all.unwrap_or_default().into_iter().filter_map(read);
        o.acp_agents = agents.map(AcpAgent::with_icon).collect();
    };
    take(app, id, server, agents, note, read_home);
}

fn read_home(app: &mut App, id: &str, server: &str) {
    let home = app.cloud.sandbox_api(id).home(server);
    take(app, id, server, home, |o, v| o.home = v, |app, id, _| follow(app, id));
}

fn take<T: Send + 'static>(
    app: &mut App,
    id: &str,
    server: &str,
    answer: impl Future<Output = Result<T, Error>> + Send + 'static,
    note: impl FnOnce(&mut Overview, Option<T>) + Send + 'static,
    then: fn(&mut App, &str, &str),
) {
    let (id, server) = (id.to_string(), server.to_string());
    app.wait(answer, move |app, reply, _| {
        let Some(o) = held(app, &id, &server) else { return };
        note(o, reply.ok());
        then(app, &id, &server);
    });
}

/// An update moves on at the provider; its section looks again until it ends.
fn follow(app: &mut App, id: &str) {
    let n = fresh(app);
    let all = &mut app.part_mut::<State>().overviews;
    let Some(o) = all.iter_mut().find(|o| o.id == id) else {
        return;
    };
    let updating = o.home.as_ref().is_some_and(|h| h.updating);
    if !updating || o.polling.is_some() {
        return;
    }
    o.polling = Some(n);
    let id = id.to_string();
    later(app, Duration::from_secs(2), move |app, _| {
        let all = &mut app.part_mut::<State>().overviews;
        // The number is this block's own, not one's from before the tab was left.
        if let Some(o) = all.iter_mut().find(|o| o.id == id && o.polling == Some(n)) {
            o.polling = None;
            read(app, &id);
        }
    });
}

/// Something the reader asked for: a failure is said under the block, and the
/// account is read again either way.
fn act<T: Send + 'static>(app: &mut App, id: &str, ask: impl FnOnce(&SandboxApi, &str) -> Answer<T>) {
    let api = app.cloud.sandbox_api(id);
    let all = &mut app.part_mut::<State>().overviews;
    let Some(o) = all.iter_mut().find(|o| o.id == id) else {
        return;
    };
    o.error = None;
    let (id, server) = (id.to_string(), o.server.clone());
    app.wait(ask(&api, &server), move |app, reply, _| {
        if let (Err(e), Some(o)) = (reply, held(app, &id, &server)) {
            o.error = Some(e);
        }
        changed(app, &id);
    });
}

/// Takes the account's key off its server.
pub fn disconnect(app: &mut App, id: &str) {
    act(app, id, |api, server| api.disconnect(server));
}

/// Updates the sign-ins sandbox where something on it is behind: Dray, else its agents.
pub fn update_home(app: &mut App, id: &str) {
    let latest = app.part::<State>().and_then(|s| s.latest.clone());
    let Some(o) = overview(app, id) else { return };
    let channel = channel(app);
    if let Some(newer) = o.home_behind(latest.as_deref()) {
        act(app, id, |api, server| api.update_home_dray(server, channel, newer));
    } else if offers_home_agents(o.home.as_ref()) {
        act(app, id, |api, server| api.update_home_agents(server));
    }
}

/// Copies `words`, and has `spot` say so for 1600ms.
pub fn copy(tx: &mut Tx, spot: &'static str, words: String) {
    tx.copy_then(words, move |app: &mut App, done, _| {
        if let Err(e) = done {
            log::warn!("failed to copy: {e:?}");
            return;
        }
        let n = fresh(app);
        app.part_mut::<State>().copied = Some((spot, n));
        later(app, Duration::from_millis(1600), move |app, _| {
            let copied = &mut app.part_mut::<State>().copied;
            copied.take_if(|(_, made)| *made == n);
        });
    });
}

pub fn copied(app: &App, spot: &str) -> bool {
    app.part::<State>()
        .and_then(|s| s.copied)
        .is_some_and(|(at, _)| at == spot)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fixture::{answers_by, connected_boat, servers};

    #[test]
    fn a_page_with_no_account_shows_boat() {
        let mut app = App::bare();
        app.answers(&[
            ("sandbox_accounts", json!([])),
            ("boat_account", json!({ "connected": false })),
        ]);
        open(&mut app);
        let o = overview(&app, "boat").unwrap();
        assert!(o.account.as_ref().is_some_and(|a| !a.connected));
        assert!(!o.ready(&app));
    }

    #[test]
    fn a_failed_read_keeps_loading_and_a_refusal_asks_for_an_update() {
        let mut app = App::bare();
        answers_by(&mut app, &[("boat_account", |_| Err(json!("no route")))]);
        open(&mut app);
        let o = overview(&app, "boat").unwrap();
        assert!(o.account.is_none() && !o.too_old(&app));
        answers_by(
            &mut app,
            &[("boat_account", |_| Err(json!("unknown command `boat_account`")))],
        );
        read(&mut app, "boat");
        assert!(overview(&app, "boat").unwrap().too_old(&app));
    }

    #[test]
    fn a_picked_server_is_kept_and_read() {
        let mut app = App::bare();
        connected_boat(&mut app);
        servers(
            &app,
            json!([{ "id": "vps", "name": "vps", "on": true, "status": "connected" }]),
        );
        open(&mut app);
        assert!(overview(&app, "boat").unwrap().ready(&app));
        pick_server(&mut app, "boat", "vps");
        assert_eq!(app.cloud.boat_server("boat"), "vps");
        assert_eq!(overview(&app, "boat").unwrap().server, "vps");
    }

    #[test]
    fn a_failed_action_says_so_and_reads_again() {
        let mut app = App::bare();
        connected_boat(&mut app);
        open(&mut app);
        app.part_mut::<State>().overviews[0].account = None;
        disconnect(&mut app, "boat");
        let o = overview(&app, "boat").unwrap();
        assert!(o.error.is_some());
        assert!(o.ready(&app));
    }

    #[test]
    fn a_change_that_lands_after_the_page_is_left_still_reads_the_accounts() {
        let mut app = App::bare();
        connected_boat(&mut app);
        open(&mut app);
        close(&mut app);
        assert!(!app.cloud.sandboxes().is_empty());
        answers_by(&mut app, &[("sandbox_accounts", |_| Ok(json!([])))]);
        changed(&mut app, "boat");
        assert!(app.cloud.sandboxes().is_empty());
    }

    #[test]
    fn a_link_that_comes_back_reads_the_page_again() {
        let mut app = App::bare();
        answers_by(&mut app, &[("boat_account", |_| Err(json!("not connected")))]);
        open(&mut app);
        assert!(overview(&app, "boat").unwrap().account.is_none());
        answers_by(&mut app, &[("boat_account", |_| Ok(json!({ "connected": true })))]);
        reread(&mut app);
        assert!(overview(&app, "boat").unwrap().ready(&app));
    }

    #[test]
    fn leaving_the_page_forgets_what_it_read() {
        let mut app = App::bare();
        connected_boat(&mut app);
        open(&mut app);
        close(&mut app);
        assert!(overview(&app, "boat").is_none());
        sync(&mut app);
        assert!(overview(&app, "boat").is_none());
    }

    #[test]
    fn a_new_account_or_release_changes_the_pages_shape() {
        let mut app = App::bare();
        app.answers(&[("sandbox_accounts", json!([]))]);
        open(&mut app);
        let before = shape(&app);
        connected_boat(&mut app);
        servers(
            &app,
            json!([{ "id": "vps", "name": "vps", "on": true, "status": "connected", "release": "0.30.0" }]),
        );
        app.cloud.set_boat_server("boat", "vps");
        let found = shape(&app);
        assert_ne!(found, before);
        servers(
            &app,
            json!([{ "id": "vps", "name": "vps", "on": true, "status": "connected", "release": "0.31.0" }]),
        );
        assert_ne!(shape(&app), found);
    }
}

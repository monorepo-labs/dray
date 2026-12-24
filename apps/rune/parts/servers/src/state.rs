//! What the page remembers, what it reads, and everything its controls do.

mod access;
mod acts;

use std::collections::{HashMap, HashSet};
use std::time::Duration;

use rune::{TextEdit, Tx};
use serde::de::DeserializeOwned;
use serde_json::{Value, json};
use ui_base::store::Link;
use ui_base::{Action, App, Reply, ServerAsk, error_text};

use crate::model::{AgentRun, Fix, LOCAL, LinkState, LinkedOrg, MACHINE, Outcome, Remote, ServerInfo, Sharing, Status};
use crate::orgs::{Filter, group_by_org, orgs_of, shows};
use crate::said::{AGENT_UPKEEP, agent_runs_said, older_than, split_connect_line};

pub use access::*;
pub use acts::*;

/// The servers' own recheck interval with drayhq.com: a change made on the
/// site sends no event.
const RECHECK: Duration = Duration::from_secs(60);
/// The org each server was last seen in, so one that is off or unreachable
/// stays in its org's card.
const REMEMBERED: &str = "dray.serverOrgs";
/// Where a link page opens before any server has said which site holds it.
const DEFAULT_SITE: &str = "https://www.drayhq.com";

#[derive(Default)]
pub struct State {
    /// Every remote server, as the app last heard. Kept while the page is shut.
    pub servers: Vec<ServerInfo>,
    /// A `servers_changed` came since the list was asked for, which is newer than its answer.
    heard: bool,
    pub page: PageState,
    /// Counts the page's openings, so an answer to an earlier one is dropped.
    opened: u64,
}

/// Gone when the page closes.
#[derive(Default)]
pub struct PageState {
    pub open: bool,
    pub links: HashMap<String, LinkState>,
    /// What the controls stand on, a press drawn before its answer. Absent until
    /// read, and for a server too old to answer.
    pub remotes: HashMap<String, Remote>,
    /// What each server last said of its own Remote, which the lines are drawn
    /// from. React's lines hear nothing of a press or of why one was refused.
    pub announced: HashMap<String, Remote>,
    pub sharing: HashMap<String, Sharing>,
    pub filter: Filter,
    pub confirming: Option<Confirm>,
    /// Per server, its tasks last seen unfinished. Absent while that is read,
    /// which holds Remove, so the warning cannot land after the machine is gone.
    pub unfinished: HashMap<String, Vec<String>>,
    pub renaming: Option<(String, TextEdit)>,
    pub updates: HashMap<String, Update>,
    /// Why the last link, move or unlink from a row ended badly.
    pub link_errors: HashMap<String, String>,
    /// The orgs Add server was last told of.
    offered: Vec<LinkedOrg>,
    pub rows: HashMap<String, Row>,
    pub qr: Option<Qr>,
    /// What was just copied, by the key of its button, to the press that did it.
    copied: HashMap<String, u64>,
    /// What takes focus as it mounts, and whether with a ring.
    focus: Option<(String, bool)>,
    counter: u64,
}

/// The question a ⋯ item asked, answered in the row.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Confirm {
    Remove(String),
    Unlink(String),
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Update {
    pub checking: bool,
    pub busy: bool,
    pub asking: bool,
    pub said: Option<String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Way {
    Relay,
    Tailscale,
}

impl Way {
    pub const fn label(self) -> &'static str {
        match self {
            Way::Relay => "Dray relay",
            Way::Tailscale => "Tailscale",
        }
    }
}

impl Remote {
    /// While off, the way last served on: the server keeps it for the next on.
    pub fn way(&self) -> Way {
        match self.tailscale {
            Some(true) => Way::Tailscale,
            _ => Way::Relay,
        }
    }
}

/// What one row is in the middle of.
#[derive(Default)]
pub struct Row {
    /// The vault's fields are open under it.
    pub unlocking: bool,
    /// Remote asks before it goes off.
    pub turning_off: bool,
    /// Turning on waits for the way in: a relay address made first is already
    /// public by the time Tailscale is chosen.
    pub picking: bool,
    /// The way a switch asks about, before Remote comes on over it.
    pub switching: Option<Way>,
    /// Set by the reader's own turn-on alone, so the QR opens once the address
    /// lands. Remote back on after a restart leaves it shut.
    show_qr: bool,
    pub address: TextEdit,
    pub address_busy: bool,
    pub address_error: Option<String>,
}

impl Row {
    /// The field left the row, and takes what was typed and said with it.
    fn forget_address(&mut self) {
        (self.address, self.address_busy, self.address_error) = (TextEdit::default(), false, None);
    }
}

/// The pairing code on screen. It carries the token, so it is asked for on open
/// and dropped on close.
pub struct Qr {
    pub server: String,
    ask: u64,
    pub svg: Option<String>,
    pub error: Option<String>,
}

impl PageState {
    /// Remote's own questions go with its chips, which a row's question replaces.
    fn drop_remote_asks(&mut self, id: &str) {
        let row = self.row(id);
        (row.turning_off, row.picking, row.switching, row.show_qr) = (false, false, None, false);
    }

    pub fn row(&mut self, id: &str) -> &mut Row {
        self.rows.entry(id.into()).or_default()
    }

    pub fn update(&mut self, id: &str) -> &mut Update {
        self.updates.entry(id.into()).or_default()
    }

    pub fn copied(&self, key: &str) -> bool {
        self.copied.contains_key(key)
    }

    fn next(&mut self) -> u64 {
        self.counter += 1;
        self.counter
    }
}

/// The page's state for drawing.
pub fn page(app: &App) -> Option<&PageState> {
    app.part::<State>().map(|s| &s.page)
}

pub fn page_mut(app: &mut App) -> &mut PageState {
    &mut app.part_mut::<State>().page
}

pub fn servers(app: &App) -> &[ServerInfo] {
    app.part::<State>().map_or(&[], |s| &s.servers)
}

/// Every row's server, this machine's first.
pub fn ids(app: &App) -> Vec<String> {
    let others = servers(app).iter().filter(|s| s.listed());
    std::iter::once(LOCAL.to_string())
        .chain(others.map(|s| s.id.clone()))
        .collect()
}

/// The orgs those servers are in, in the page's order.
pub fn orgs(app: &App) -> Vec<LinkedOrg> {
    let first = org_of(app, LOCAL).map(|o| o.id);
    orgs_of(ids(app).iter().map(|id| org_of(app, id)), first.as_deref())
}

fn server<'a>(app: &'a App, id: &str) -> Option<&'a ServerInfo> {
    servers(app).iter().find(|s| s.id == id)
}

/// This machine's own server, which is the one this app is attached to.
pub fn local_status(app: &App) -> (Status, Option<String>) {
    match &app.store.link {
        Link::Up => (Status::Connected, None),
        Link::Down(reason) => (
            Status::Disconnected,
            Some(if reason.is_empty() {
                format!("The server on this {MACHINE} is not running.")
            } else {
                reason.clone()
            }),
        ),
        _ => (Status::Connecting, None),
    }
}

fn connected(app: &App, id: &str) -> bool {
    if id == LOCAL {
        app.connected()
    } else {
        server(app, id).is_some_and(ServerInfo::connected)
    }
}

/// The org a server is in: its live link, else the last one seen.
pub fn org_of(app: &App, id: &str) -> Option<LinkedOrg> {
    match page(app).and_then(|p| p.links.get(id)) {
        Some(link) => link.linked.as_ref().map(|l| l.org.clone()),
        None => read(app.prefs.get(REMEMBERED)?.get(id)?),
    }
}

fn site(app: &App) -> String {
    let linked = |p: &PageState| p.links.values().find_map(|l| Some(l.linked.as_ref()?.site.clone()));
    page(app).and_then(linked).unwrap_or_else(|| DEFAULT_SITE.into())
}

fn read<T: DeserializeOwned>(value: &Value) -> Option<T> {
    T::deserialize(value)
        .inspect_err(|e| log::warn!("unreadable answer: {e}"))
        .ok()
}

// ── calls ────────────────────────────────────────────────────────────────────

/// Calls `server` itself. Another server's calls travel as `server_invoke`, the
/// shape React's transport sends them in, until `ui-machines` carries them.
fn call(
    app: &mut App,
    server: &str,
    cmd: &str,
    args: Value,
    land: impl FnOnce(&mut App, Reply, &mut Tx) + Send + 'static,
) {
    if server == LOCAL {
        app.call(cmd, args, land);
    } else {
        app.call(
            "server_invoke",
            json!({ "server": server, "cmd": cmd, "args": args }),
            land,
        );
    }
}

/// A call whose failure React only logs.
fn send(app: &mut App, cmd: &'static str, args: Value) {
    app.call(cmd, args, move |_, reply, _| {
        if let Err(e) = reply {
            log::warn!("{cmd}: {}", error_text(&e));
        }
    });
}

/// Runs `act` on the UI thread after `wait`. Never, in a snapshot.
fn later(app: &App, wait: Duration, act: impl FnOnce(&mut App, &mut Tx) + Send + 'static) {
    app.after(wait, act);
}

/// Wraps an answer so it lands only while the page that asked is still open.
fn here<F>(app: &App, land: F) -> impl FnOnce(&mut App, Reply, &mut Tx) + Send + 'static
where
    F: FnOnce(&mut App, Reply, &mut Tx) + Send + 'static,
{
    let asked = opening(app);
    move |app, reply, tx| {
        if asked.is_some() && opening(app) == asked {
            land(app, reply, tx);
        }
    }
}

/// Which opening of the page is on screen.
pub fn opening(app: &App) -> Option<u64> {
    app.part::<State>().filter(|s| s.page.open).map(|s| s.opened)
}

// ── the page's life ──────────────────────────────────────────────────────────

/// The server list, read as soon as there is somebody to ask.
pub fn connect(app: &mut App) {
    app.part_mut::<State>().heard = false;
    if page(app).is_some_and(|p| p.open) {
        // What the servers said while the link was down went unheard.
        load_all(app);
    }
    app.call("list_servers", json!({}), land_list);
}

/// The list as it was asked for, unless a newer one was heard meanwhile.
pub fn land_list(app: &mut App, reply: Reply, tx: &mut Tx) {
    match reply {
        Ok(_) if app.part_mut::<State>().heard => {}
        Ok(list) => land_servers(app, &list, tx),
        // A server with no list of its own is a list of none.
        Err(e) => log::debug!("list_servers: {}", error_text(&e)),
    }
}

/// Shuts a menu or a pairing code whose button left the page with its server,
/// or it would come back by itself when the server does.
pub fn shut_orphan(app: &mut App) -> bool {
    let orphan = app
        .menu
        .as_ref()
        .and_then(|m| m.id.strip_prefix("servers/")?.rsplit_once('/'))
        .is_some_and(|(id, what)| match what {
            "qr" => !connected(app, id),
            "menu" if id == LOCAL => !app.connected(),
            "menu" => server(app, id).is_none(),
            _ => false,
        });
    if orphan {
        app.menu = None;
    }
    orphan
}

/// The page came on screen. A snapshot calls this first, to set its scene on.
pub fn mount(app: &mut App) {
    let state = app.part_mut::<State>();
    if state.page.open {
        return;
    }
    state.opened += 1;
    state.page = PageState {
        open: true,
        ..PageState::default()
    };
    let opened = state.opened;
    load_all(app);
    recheck(app, opened);
}

/// It went off screen, and the dialogs over it go too.
pub fn unmount(app: &mut App, tx: &mut Tx) {
    app.act(Action::Server(ServerAsk::Leave), tx);
    app.part_mut::<State>().page = PageState::default();
    if app.menu.as_ref().is_some_and(|m| m.id.starts_with("servers/")) {
        app.menu = None;
    }
}

fn recheck(app: &App, opened: u64) {
    later(app, RECHECK, move |app, _| {
        let state = app.part_mut::<State>();
        if !state.page.open || state.opened != opened {
            return;
        }
        for id in connected_ids(app) {
            load_link(app, &id);
        }
        recheck(app, opened);
    });
}

fn connected_ids(app: &App) -> Vec<String> {
    let others = servers(app).iter().filter(|s| s.listed() && s.connected());
    let local = app.connected().then(|| LOCAL.to_string());
    local.into_iter().chain(others.map(|s| s.id.clone())).collect()
}

fn load_all(app: &mut App) {
    for id in connected_ids(app) {
        load(app, &id);
    }
}

/// Everything the page draws of one connected server.
fn load(app: &mut App, id: &str) {
    load_link(app, id);
    let server = id.to_string();
    let land = here(app, move |app, reply, tx| match reply {
        Ok(remote) => land_remote(app, &server, &remote, tx),
        Err(_) => {
            let page = page_mut(app);
            page.remotes.remove(&server);
            page.announced.remove(&server);
        }
    });
    call(app, id, "get_remote_access", json!({}), land);
    let server = id.to_string();
    let land = here(app, move |app, reply, _| match reply {
        Ok(sharing) => land_sharing(app, &server, &sharing),
        Err(_) => drop(page_mut(app).sharing.remove(&server)),
    });
    call(app, id, "share_machines", json!({}), land);
    // A server that was up before this app came has already said this once.
    if ui_vault::vault(app, id).is_none() {
        let server = id.to_string();
        call(app, id, "vault_status", json!({}), move |app, reply, _| {
            if let Ok(status) = reply {
                ui_vault::hear(app, &server, "vault_changed", &status);
            }
        });
    }
}

fn load_link(app: &mut App, id: &str) {
    let server = id.to_string();
    let land = here(app, move |app, reply, tx| {
        // A server too old to link answers `unknown command`, and is linked to nothing.
        let Some(link) = reply.ok().and_then(|r| read::<LinkState>(&r)) else {
            return;
        };
        remember(app, &server, link.linked.as_ref().map(|l| &l.org));
        page_mut(app).links.insert(server, link);
        settle_filter(app);
        offer_orgs(app, tx);
    });
    call(app, id, "org_link_state", json!({}), land);
}

fn remember(app: &mut App, id: &str, org: Option<&LinkedOrg>) {
    let mut all = app.prefs.get(REMEMBERED).cloned().unwrap_or_else(|| json!({}));
    let org = json!(org);
    if all.get(id).unwrap_or(&Value::Null) != &org
        && let Some(map) = all.as_object_mut()
    {
        map.insert(id.into(), org);
        app.prefs.set(REMEMBERED, all);
    }
}

/// A filter left on an org nothing is in any more falls back to every org.
fn settle_filter(app: &mut App) {
    let Some(Filter::Org(id)) = page(app).map(|p| p.filter.clone()) else {
        return;
    };
    if !ids(app).iter().any(|s| org_of(app, s).is_some_and(|o| o.id == id)) {
        page_mut(app).filter = Filter::All;
    }
}

/// Tells an Add server that may be open when the orgs it offers have moved.
fn offer_orgs(app: &mut App, tx: &mut Tx) {
    let orgs = orgs(app);
    let offered = &mut page_mut(app).offered;
    if *offered != orgs {
        offered.clone_from(&orgs);
        app.act(Action::Server(ServerAsk::Orgs(orgs)), tx);
    }
}

/// One event, from the server that sent it.
pub fn hear(app: &mut App, from: &str, name: &str, payload: &Value, tx: &mut Tx) {
    match name {
        // What another server says, as React's transport hears it.
        "server_event" if from == LOCAL => {
            let (Some(server), Some(event)) = (payload["server"].as_str(), payload["event"].as_str()) else {
                return;
            };
            // Until `ui-machines` carries other servers' events, their vaults hear nothing else.
            ui_vault::hear(app, server, event, &payload["payload"]);
            hear(app, server, event, &payload["payload"], tx);
        }
        "servers_changed" if from == LOCAL => {
            app.part_mut::<State>().heard = true;
            land_servers(app, payload, tx);
        }
        _ if !page(app).is_some_and(|p| p.open) => {}
        "org_link_changed" if connected(app, from) => load_link(app, from),
        "remote_access_changed" => land_remote(app, from, payload, tx),
        "machines_shared" => land_sharing(app, from, payload),
        _ => {}
    }
}

fn land_servers(app: &mut App, list: &Value, tx: &mut Tx) {
    // One by one: a server this build cannot read costs its own row, not the list.
    let list: Vec<ServerInfo> = list.as_array().into_iter().flatten().filter_map(read).collect();
    let was: HashSet<String> = connected_ids(app).into_iter().collect();
    app.part_mut::<State>().servers = list;
    if !page(app).is_some_and(|p| p.open) {
        return;
    }
    for id in connected_ids(app).into_iter().filter(|id| !was.contains(id)) {
        load(app, &id);
    }
    let state = app.part_mut::<State>();
    for (id, row) in &mut state.page.rows {
        let asks = state
            .servers
            .iter()
            .any(|s| s.id == *id && s.fix == Some(Fix::NewAddress));
        if !asks {
            row.forget_address();
        }
    }
    settle_filter(app);
    offer_orgs(app, tx);
}

fn land_remote(app: &mut App, id: &str, remote: &Value, tx: &mut Tx) {
    if let Some(remote) = read::<Remote>(remote) {
        page_mut(app).announced.insert(id.into(), remote.clone());
        set_remote(app, id, remote, tx);
    }
}

fn set_remote(app: &mut App, id: &str, remote: Remote, tx: &mut Tx) {
    let page = page_mut(app);
    let reachable = remote.on && remote.address.is_some();
    let on = remote.on;
    page.remotes.insert(id.into(), remote);
    let row = page.row(id);
    if !on {
        row.show_qr = false;
    }
    if reachable && std::mem::take(&mut row.show_qr) {
        // A row the filter hides asks for no code: nothing would drop it again.
        if on_screen(app, id) {
            open_qr(app, id, tx);
        }
    } else if !reachable && app.menu(&qr_menu(id)).is_some() {
        app.menu = None;
    }
}

/// Whether the page's filter lets this server's row show.
fn on_screen(app: &App, id: &str) -> bool {
    let groups = group_by_org([id], |id| org_of(app, id), &orgs(app));
    page(app).is_some_and(|p| groups.iter().any(|g| !g.items.is_empty() && shows(&p.filter, g)))
}

fn land_sharing(app: &mut App, id: &str, sharing: &Value) {
    if let Some(sharing) = read(sharing) {
        page_mut(app).sharing.insert(id.into(), sharing);
    }
}

// ── focus ────────────────────────────────────────────────────────────────────

/// Focuses `key` as it is drawn, with its ring only where the keyboard asked.
/// Not `tx.focus_when_shown`, which the closing menu's own blur calls off.
fn focus(app: &mut App, tx: &Tx, key: impl Into<String>) {
    page_mut(app).focus = Some((key.into(), tx.by_keys()));
}

/// Hands `key` the focus asked for it, if it is the one.
pub fn take_focus(app: &mut App, key: &str, tx: &mut Tx) {
    if let Some((_, ring)) = page_mut(app).focus.take_if(|(k, _)| k == key) {
        tx.focus(key, ring);
    }
}

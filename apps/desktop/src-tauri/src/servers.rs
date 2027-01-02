//! The Dray servers the desktop app is connected to: this Mac's own background
//! server ([`LOCAL`]) and every remote `dray-serve`, each reached over its
//! WebSocket. This module holds the connections so the token never leaves
//! Rust, and the frontend reaches a server through `server_invoke` and hears
//! it through `server_event`. See SERVERS-PLAN.md.
//!
//! The remote list is device-local: `servers.json` holds id, name and address,
//! and each token sits in `credentials.json` under `server:<id>`, never on a
//! struct the frontend is handed.

use crate::machines::{admit_with, credential_name, default_name, normalize, try_admit, BoatLink, Miss, Saved, Socket, Welcome, ADMIT, REFUSED};
use crate::releases::{place, Releases};
use crate::byo_boat::sandbox::Provider;
use crate::{boat, cloud, sink::Sink, ssh, store};
use chrono::{DateTime, Utc};
use futures_util::{SinkExt, StreamExt};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::{
    collections::{HashMap, VecDeque},
    sync::{
        atomic::{AtomicBool, AtomicU64, Ordering},
        Arc, LazyLock, Mutex, OnceLock,
    },
    time::Duration,
};
use tokio::sync::{mpsc, oneshot};
use tokio_tungstenite::tungstenite::Message;
use ts_rs::TS;

use crate::serve::PROTOCOL;

#[cfg(feature = "desktop")]
use crate::{launchd, orchestration::answer_host};

/// The app owns this machine's server: it starts it, updates it and answers
/// its calls. A client built without `desktop` attaches to one it doesn't own.
#[cfg(not(feature = "desktop"))]
mod launchd {
    pub fn as_child() -> bool {
        false
    }
    pub async fn ensure() -> anyhow::Result<()> {
        Ok(())
    }
    pub fn reload_pending() -> bool {
        false
    }
    pub async fn reload_if_pending() -> anyhow::Result<()> {
        Ok(())
    }
}

#[cfg(not(feature = "desktop"))]
async fn answer_host(cmd: &str, _args: Value) -> Result<Value, String> {
    Err(format!("the app does not answer {cmd}"))
}

/// Reconnect backoff ceiling. Agents keep running on a server the app cannot
/// reach, so coming back soon matters more than sparing a refused connect.
const MAX_BACKOFF: Duration = Duration::from_secs(10);

/// A relayed machine's ceiling. Its parent is up, so what failed is the
/// machine behind it — usually a sandbox stopped or gone — and every try has
/// the parent log in to it again. Eight such retrying at 10s kept the app busy.
const MAX_RELAYED_BACKOFF: Duration = Duration::from_secs(60);

/// What a relayed machine's row says while its parent can't be reached.
pub const PARENT_DOWN: &str = "Its server is not connected.";

/// A remote socket can die without closing — the Mac sleeps, the network
/// moves, a tunnel drops it — and then nothing reaches `run`'s retry and a
/// call waits forever. So a remote is pinged, and one silent for `SILENCE`
/// is dropped. The server answers pings from its read loop, which never
/// blocks on a command.
const PING: Duration = if cfg!(test) { Duration::from_millis(100) } else { Duration::from_secs(15) };
const SILENCE: Duration = if cfg!(test) { Duration::from_millis(500) } else { Duration::from_secs(45) };

/// How long a connection has to be heard from once the network has moved under
/// it. The same wait as the relay bridge's probe and the phones'.
const PROBE: Duration = if cfg!(test) { Duration::from_millis(150) } else { Duration::from_secs(5) };
/// [`PROBE`] where only the pong can answer, and it may be waiting behind
/// everything else a machine on a slow uplink is sending.
const PROBE_BLIND: Duration = if cfg!(test) { Duration::from_millis(150) } else { Duration::from_secs(15) };

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize, TS)]
#[ts(export, export_to = "events.ts")]
#[serde(rename_all = "snake_case")]
pub enum ServerStatus {
    Connecting,
    Connected,
    Disconnected,
}

/// Where a boat sandbox is, as far as the reader is concerned.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize, TS)]
#[ts(export, export_to = "events.ts")]
#[serde(rename_all = "snake_case")]
pub enum BoatPhase {
    Running,
    Stopped,
    /// `boat resume` is running, or the server has yet to come up after it.
    Resuming,
}

/// What boat says about a server. Absent from a machine that is no sandbox, and
/// from one with no `boat` CLI or login here, which draws no boat UI at all.
#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[ts(export, export_to = "events.ts")]
#[serde(rename_all = "camelCase")]
pub struct BoatStatus {
    pub phase: BoatPhase,
    /// When it auto-stops. `None` with auto-stop off.
    pub stops_at: Option<String>,
    /// It stops within [`WARN`]: raise the card, offer more time.
    pub warning: bool,
    /// Why the last resume didn't take, in boat's or Dray's words.
    pub note: Option<String>,
}

/// A remote server as the frontend sees it. No token: that stays here.
#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[ts(export, export_to = "events.ts")]
#[serde(rename_all = "camelCase")]
pub struct ServerInfo {
    pub id: String,
    pub name: String,
    /// Whether the reader chose `name`, rather than it being the address's
    /// host — so Rename can open empty instead of on a name nobody picked.
    pub named: bool,
    pub url: String,
    /// `ssh user@host` for a server reached through a login, else `None`.
    pub ssh: Option<String>,
    pub on: bool,
    pub status: ServerStatus,
    /// Which step a connect through SSH is on.
    pub stage: Option<ssh::Stage>,
    /// Why the last connect failed, in the server's words where it gave any.
    pub error: Option<String>,
    /// What the reader can do about `error`.
    pub fix: Option<ssh::Fix>,
    /// The CLI release the server runs, once it has said. `None` from a server
    /// that never connected, predates saying, or is a local build.
    pub release: Option<String>,
    /// The server takes beta releases.
    pub beta: bool,
    /// The newer release out on its channel, while the server is behind it.
    pub latest: Option<String>,
    /// Dray.app's own server on another Mac, updated by that app, not from here.
    pub app: bool,
    /// The server can run a model and manage its own, which Settings ›
    /// Transcription lists it for. Ready or not: a server with no model yet is
    /// where the reader downloads one.
    pub transcription: bool,
    /// An update landed on the server and it restarts onto it once idle.
    pub restarting: bool,
    /// The server opens a second terminal on it rather than joining the first.
    pub terminal_tabs: bool,
    /// Stopped and resuming, for a boat sandbox and a Dray Cloud machine alike.
    pub boat: Option<BoatStatus>,
    /// A Dray Cloud machine (#857): drawn as no row of its own, and read as
    /// "Cloud" wherever a machine is named.
    pub cloud: bool,
    /// A Dray Cloud machine that is a bot's own (#1820), which Settings lists
    /// as a server.
    pub cloud_bot: bool,
    /// The server this machine is reached through (#1660), which lists it:
    /// no row in Settings, since it is that server's to add and remove.
    pub via: Option<String>,
    /// Its id in that server's own list, which a held flag needs to be
    /// written through it (`held_flags::Via`).
    pub via_machine: Option<String>,
    /// What machine it is, for Settings' icon: the live welcome's word, else
    /// the last one saved, else `Server`.
    pub kind: ServerKind,
    /// The provider a task's sandbox is on, where it is one the reader
    /// brought their own account for: named by it wherever a machine is.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub provider: Option<Provider>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export, export_to = "events.ts")]
#[serde(rename_all = "camelCase")]
pub enum ServerKind {
    Mac,
    Linux,
    Windows,
    Boat,
    Cloud,
    /// Never said what it runs on.
    Server,
}

/// [`ServerInfo::kind`]: what the reader made it outranks what it says, since
/// a boat sandbox and a Cloud machine are both Linux underneath.
fn kind_of(saved: &Saved, met: Option<&Welcome>) -> ServerKind {
    match saved.sandbox() {
        Some("cloud") => return ServerKind::Cloud,
        Some(_) => return ServerKind::Boat,
        None => {}
    }
    let os = met.and_then(|w| w.os.as_deref()).or(saved.os.as_deref());
    match os {
        Some("macos") => ServerKind::Mac,
        Some("linux") => ServerKind::Linux,
        Some("windows") => ServerKind::Windows,
        // A Mac older than `os` still says it is Dray.app's.
        _ if met.is_some_and(Welcome::is_mac_app) => ServerKind::Mac,
        _ => ServerKind::Server,
    }
}

type Reply = Result<Value, Value>;

/// What carries one forwarded dev-server port. Dropping it takes the port down.
enum Forward {
    Ssh(ssh::Forward),
    /// A server with no login: see [`forward_over_dray`]. The set holds the
    /// accepting task, and dropping a set aborts what it holds.
    Dray { port: u16, _accepting: tokio::task::JoinSet<()> },
}

impl Forward {
    fn port(&self) -> u16 {
        match self {
            Forward::Ssh(forward) => forward.port,
            Forward::Dray { port, .. } => *port,
        }
    }

    fn alive(&mut self) -> bool {
        match self {
            Forward::Ssh(forward) => forward.alive(),
            Forward::Dray { .. } => true,
        }
    }
}

struct Conn {
    saved: Saved,
    status: ServerStatus,
    stage: Option<ssh::Stage>,
    error: Option<String>,
    fix: Option<ssh::Fix>,
    /// The address and token the open socket was admitted with — for an SSH
    /// server both exist only for the life of one login.
    live: Option<(String, String)>,
    /// Frames to the socket, while one is admitted.
    outgoing: Option<mpsc::UnboundedSender<String>>,
    pending: HashMap<u64, oneshot::Sender<Reply>>,
    task: Option<tokio::task::JoinHandle<()>>,
    /// Dev-server ports forwarded for the Mac's browser, by remote port. They
    /// last as long as the connection does.
    forwards: HashMap<u16, Forward>,
    /// What the server said when last admitted, kept across a drop so the row
    /// still says what it last knew. `None` until it first connects.
    met: Option<Welcome>,
    boat: Option<BoatRow>,
    /// Reached through another server's relay rather than saved here.
    via: Option<Via>,
    /// A relayed copy of a server this app reaches directly, kept off the list.
    twin: bool,
}

/// A machine a remote server relays to this app (#1660): one it shares, or
/// one holding a task of its bots. Never written to `servers.json`, which the
/// Mac's own server reads as its machines, and gone with its parent.
#[derive(Debug, Clone, PartialEq)]
struct Via {
    /// The connection it is reached through.
    parent: String,
    /// Its id in the parent's `servers.json`, which the hello names.
    machine: String,
    /// A Boat task machine the parent made with its key (#1957): drawn as a
    /// task's machine, and woken and dropped by asking the parent.
    byo: bool,
    /// Which provider that task machine is on, as the parent says.
    provider: Option<Provider>,
}

/// The same every run for the pair, so a relayed machine's kept rows and
/// qualified paths survive a restart, and safe as a file name and a path segment.
fn relayed_id(parent: &str, machine: &str) -> String {
    use sha2::{Digest, Sha256};
    let hash = Sha256::digest(format!("dray-relayed\0{parent}\0{machine}"));
    format!("via-{}", hash[..8].iter().map(|b| format!("{b:02x}")).collect::<String>())
}

/// What this run of the app last heard from boat about a server.
struct BoatRow {
    phase: BoatPhase,
    stops_at: Option<DateTime<Utc>>,
    note: Option<String>,
    /// The connection up now reported this sandbox, so its timer is this
    /// machine's. A server reporting another id never gets this set.
    here: bool,
    /// When the timer was last read, which paces the reads.
    read: Option<std::time::Instant>,
    /// boat did not answer last time: no CLI, logged out, offline. The row is
    /// hidden but kept, so the timer is still read and the UI comes back, and
    /// a resume in flight still has somewhere to report.
    lost: bool,
}

impl BoatRow {
    fn new(phase: BoatPhase) -> Self {
        BoatRow { phase, stops_at: None, note: None, here: false, read: None, lost: false }
    }

    fn warning(&self, connected: bool) -> bool {
        connected
            && !self.lost
            && self.here
            && self.phase == BoatPhase::Running
            && self.stops_at.is_some_and(|at| (at - Utc::now()).to_std().is_ok_and(|left| left <= WARN))
    }
}

impl Conn {
    /// A connection to `saved`, running unless it is turned off.
    fn new(saved: Saved) -> Self {
        let status = ServerStatus::Disconnected;
        let mut conn = Conn {
            saved,
            status,
            stage: None,
            error: None,
            fix: None,
            live: None,
            outgoing: None,
            pending: HashMap::new(),
            task: None,
            forwards: HashMap::new(),
            met: None,
            boat: None,
            via: None,
            twin: false,
        };
        conn.restart();
        conn
    }

    /// A connection to machine `machine` of `parent`, through `parent`.
    fn relayed(parent: &str, machine: &str, name: &str, byo: Option<Provider>) -> Self {
        let saved = Saved {
            id: relayed_id(parent, machine),
            name: name.into(),
            url: String::new(),
            ssh: None,
            off: false,
            beta: false,
            ignored: None,
            boat: None,
            cloud: None,
            cloud_bot: false,
            byo: None,
            os: None,
            unknown: Default::default(),
        };
        let mut conn = Conn::new(Saved { off: true, ..saved });
        conn.saved.off = false;
        conn.via = Some(Via { parent: parent.into(), machine: machine.into(), byo: byo.is_some(), provider: byo });
        conn.restart();
        conn
    }

    /// A Dray Cloud machine or a Boat task machine, made here or by the server
    /// it is relayed through: drawn as a task's machine, and its transcripts
    /// kept here. One rule for both, so a machine drawn as one is kept as one.
    fn task_machine(&self) -> bool {
        self.saved.cloud.is_some() || self.saved.byo.is_some() || self.via.as_ref().is_some_and(|v| v.byo)
    }

    /// Whether the frontend hears of it. A relayed one waits for its first
    /// welcome, which is what tells a copy of a server already listed.
    fn shown(&self) -> bool {
        self.via.is_none() || (self.met.is_some() && !self.twin)
    }

    /// Stops the loop and, unless off, starts it again from scratch.
    fn restart(&mut self) {
        if let Some(task) = self.task.take() {
            task.abort();
        }
        for (_, call) in self.pending.drain() {
            let _ = call.send(Err(json!(format!("lost the connection to {}", self.saved.name))));
        }
        self.outgoing = None;
        self.live = None;
        self.forwards.clear();
        self.stage = None;
        self.error = None;
        self.fix = None;
        self.status = ServerStatus::Disconnected;
        if !self.saved.off {
            self.status = ServerStatus::Connecting;
            self.task = Some(tokio::spawn(run(self.saved.id.clone())));
        }
    }
}

/// In `servers.json` order.
static CONNS: LazyLock<Mutex<Vec<Conn>>> = LazyLock::new(Default::default);
static SINK: OnceLock<Sink> = OnceLock::new();
/// Where terminal events go instead of `server_event`. An event reaches the
/// page as a script WebKit evaluates, payload inside it, and a flood's 32KB
/// chunks run through as scripts grew it ~100MB a burst; a channel hands a
/// large one over the IPC protocol.
#[cfg(feature = "desktop")]
static TERMINAL_EVENTS: Mutex<Option<tauri::ipc::Channel<Value>>> = Mutex::new(None);
static NEXT_CALL: AtomicU64 = AtomicU64::new(1);

fn conns() -> std::sync::MutexGuard<'static, Vec<Conn>> {
    CONNS.lock().unwrap_or_else(|e| e.into_inner())
}

fn info(conn: &Conn) -> ServerInfo {
    ServerInfo {
        id: conn.saved.id.clone(),
        name: conn.saved.name.clone(),
        named: conn.saved.name != conn.saved.unnamed(),
        url: conn.saved.url.clone(),
        ssh: conn.saved.ssh.as_ref().map(ssh::Target::line),
        on: !conn.saved.off,
        status: conn.status,
        stage: conn.stage,
        error: conn.error.clone(),
        fix: conn.fix.clone(),
        release: conn.met.as_ref().and_then(|w| w.release.clone()),
        beta: conn.saved.beta,
        // Its own server's reader updates it, not this one.
        latest: conn.via.is_none().then(|| latest(conn)).flatten(),
        app: conn.met.as_ref().is_some_and(Welcome::is_mac_app),
        // A Mac older than #1731 transcribes uploads but says only `dictation`.
        transcription: conn.met.as_ref().is_some_and(|w| w.transcription || w.dictation),
        restarting: conn.met.as_ref().is_some_and(|w| w.stale),
        terminal_tabs: conn.met.as_ref().is_some_and(|w| w.terminal_tabs),
        boat: conn.boat.as_ref().filter(|row| !row.lost).map(|row| BoatStatus {
            phase: row.phase,
            stops_at: row.stops_at.map(|at| at.to_rfc3339()),
            warning: row.warning(conn.status == ServerStatus::Connected),
            note: row.note.clone(),
        }),
        // A Boat task machine is one task's as a Cloud one is, and drawn alike.
        cloud: conn.task_machine(),
        cloud_bot: conn.saved.cloud_bot,
        via: conn.via.as_ref().map(|v| v.parent.clone()),
        via_machine: conn.via.as_ref().map(|v| v.machine.clone()),
        // Another server's Boat machine carries no `byo` of its own here.
        kind: match conn.via.as_ref().is_some_and(|v| v.byo) {
            true => ServerKind::Boat,
            false => kind_of(&conn.saved, conn.met.as_ref()),
        },
        provider: conn
            .saved
            .byo
            .as_deref()
            .map(|mark| Provider::of_byo(mark).0)
            .or_else(|| conn.via.as_ref().filter(|v| v.byo).map(|v| v.provider.unwrap_or(Provider::Boat))),
    }
}

/// The newer release out on a server's channel, unless it is the one the
/// reader ignored or the server is not behind it.
fn latest(conn: &Conn) -> Option<String> {
    let releases = releases();
    let app = conn.met.as_ref().is_some_and(Welcome::is_mac_app);
    let newest = releases.newest(conn.saved.beta, app)?.to_string();
    let behind = conn.met.as_ref().is_some_and(|w| behind(w, conn.saved.beta, &releases));
    (behind && conn.saved.ignored.as_ref() != Some(&newest)).then_some(newest)
}

/// Whether a newer release than the one a server runs is out on its channel.
/// One that says no version predates saying, so anything out is newer; one
/// with a version and no release is a local build and is never offered one.
/// A server ahead of its channel — beta left behind — is not behind, so
/// leaving beta never downgrades. Another Mac's app server has no release
/// and is measured by its app version instead.
fn behind(met: &Welcome, beta: bool, releases: &Releases) -> bool {
    let app = met.is_mac_app();
    let Some(newest) = releases.newest(beta, app) else { return false };
    if met.version.is_none() {
        return true;
    }
    let running = if app { met.version.as_deref() } else { met.release.as_deref() };
    running.and_then(|r| semver::Version::parse(r).ok()).is_some_and(|r| place(&r) < place(newest))
}

/// How long one reading of the releases stands.
const RELEASES_FRESH: Duration = Duration::from_secs(60 * 60);

static RELEASES: Mutex<Option<(std::time::Instant, Releases)>> = Mutex::new(None);

fn releases() -> Releases {
    RELEASES.lock().unwrap_or_else(|e| e.into_inner()).as_ref().map(|(_, r)| r.clone()).unwrap_or_default()
}

/// Reads the releases again where the last reading is older than `fresh`,
/// then redraws the rows. A slot that failed keeps the last reading's, and
/// the failure is said for a caller the reader is waiting on.
async fn refresh_releases(fresh: Duration) -> Result<(), String> {
    // One read at a time: launch and every server connecting ask at once, and
    // the ones behind find the reading fresh.
    static READING: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());
    let _one = READING.lock().await;
    let held =RELEASES.lock().unwrap_or_else(|e| e.into_inner()).as_ref().is_some_and(|(at, _)| at.elapsed() < fresh);
    if held {
        return Ok(());
    }
    let (found, failed) = crate::releases::read().await;
    if found != Releases::default() {
        let mut held = RELEASES.lock().unwrap_or_else(|e| e.into_inner());
        let kept = held.take().map(|(_, r)| r).unwrap_or_default();
        *held = Some((std::time::Instant::now(), found.or(kept)));
    }
    announce();
    match failed {
        None => Ok(()),
        Some(e) => {
            eprintln!("[servers] could not read releases: {e}");
            Err(format!("Couldn't check for updates: {e}"))
        }
    }
}

/// "This Mac": the background server launchd runs from this app's own
/// binary, held here like any remote one so the frontend reaches both the
/// same way. Never saved and never on the Servers page's list. Its id is
/// `transport.ts`'s `LOCAL`. See MAC-SERVER-PLAN.md.
pub const LOCAL: &str = "local";

/// The remote servers, in `servers.json` order.
fn snapshot() -> Vec<ServerInfo> {
    conns().iter().filter(|c| c.saved.id != LOCAL && c.shown()).map(info).collect()
}

/// Every change — status, add, remove — goes out as the whole list, so the
/// frontend replaces rather than reconciles. This Mac rides its own event.
///
/// A list the same as the last one sent is not sent: each lands as a new array
/// the whole of `App` draws again for, and a relayed machine not shown yet
/// flips status unseen on every retry.
fn announce() {
    static SENT: Mutex<(Value, Value)> = Mutex::new((Value::Null, Value::Null));
    if let Some(sink) = SINK.get() {
        let (list, local) = (json!(snapshot()), json!(local_server()));
        let mut sent = SENT.lock().unwrap_or_else(|e| e.into_inner());
        if sent.0 != list {
            sent.0 = list.clone();
            let _ = sink.emit("servers_changed", list);
        }
        if sent.1 != local {
            sent.1 = local.clone();
            let _ = sink.emit("local_server_changed", local);
        }
    }
    tell_island();
}

/// A machine this app is connected to, and how Dray Island opens a socket of its
/// own over the same link. The island is the app's companion, so it follows this
/// list rather than holding one (#784).
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct IslandLink {
    id: String,
    name: String,
    url: String,
    token: String,
}

/// The server's `island_links`, asked by the island over its local listener.
pub fn island_links() -> Vec<IslandLink> {
    conns()
        .iter()
        // A relayed one's address is its parent's, which the island would reach instead.
        .filter(|c| c.saved.id != LOCAL && c.via.is_none() && c.status == ServerStatus::Connected)
        .filter_map(|c| {
            let (url, token) = c.live.clone()?;
            Some(IslandLink { id: c.saved.id.clone(), name: c.saved.name.clone(), url, token })
        })
        .collect()
}

/// Pings the island when the list moved, which most status changes do not: one
/// server connecting is several of them.
fn tell_island() {
    static TOLD: Mutex<Vec<IslandLink>> = Mutex::new(Vec::new());
    let links = island_links();
    {
        let mut told = TOLD.lock().unwrap_or_else(|e| e.into_inner());
        if *told == links {
            return;
        }
        *told = links;
    }
    tokio::spawn(async {
        let _ = tokio::process::Command::new("notifyutil").args(["-p", "com.yogesh.dray.island.links"]).output().await;
    });
}

/// This Mac's server, as the remote ones are drawn.
#[cfg_attr(feature = "desktop", tauri::command)]
pub fn local_server() -> Option<ServerInfo> {
    conns().iter().find(|c| c.saved.id == LOCAL).map(info)
}

/// Where this Mac's server is listening and its token, both read again each
/// connect since a restart may pick a new port — and whether it runs a binary
/// older than this one's, per the stamp it wrote under the port.
async fn local_address() -> Result<(String, String, bool), String> {
    let home = store::get_home_app_dir().await.map_err(|e| e.to_string())?;
    let port_file = tokio::fs::read_to_string(home.join(crate::serve::PORT_FILE)).await.unwrap_or_default();
    let mut lines = port_file.lines();
    let port: u16 = lines.next().and_then(|p| p.trim().parse().ok()).ok_or_else(|| format!("The server on {} is starting.", crate::ssh::HERE_MID))?;
    let stale = crate::serve::exe_stamp().is_some_and(|now| lines.next().map(str::trim) != Some(now.as_str()));
    let token = tokio::fs::read_to_string(home.join("serve-token")).await.map_err(|_| format!("The server on {} is starting.", crate::ssh::HERE_MID))?;
    Ok((format!("ws://127.0.0.1:{port}"), token.trim().to_string(), stale))
}

/// Whether the server met on this Mac runs older code than it should. The
/// app's own server is this binary, so `stamp_moved` says it; a `dray-serve`
/// already serving this home never matches that stamp and speaks for itself.
fn outdated(stamp_moved: bool, met: &Welcome) -> bool {
    match met.app {
        Some(false) => met.stale,
        _ => stamp_moved,
    }
}

/// Held while the connections and `servers.json` are brought in line, either
/// way, so a save and a reload never compare with each other's half.
static FILE: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

/// `servers.json` as this app last read or wrote it. What a connection differs
/// in from here is an edit of this app's own, still to be saved.
static SEEN: Mutex<Vec<Saved>> = Mutex::new(Vec::new());

/// Puts what changed here on `servers.json` as it is now, which another app on
/// this home may have written since (#2643), and takes its changes in.
async fn save() -> Result<(), String> {
    let _one = FILE.lock().await;
    let mut taken = Taken::default();
    let written = crate::machines::save(|file| {
        taken = match file {
            Some(file) => take(file),
            None => Taken { list: own_rows(&conns()), ..Taken::default() },
        };
        taken.list.clone()
    })
    .await;
    if let Ok(list) = &written {
        *SEEN.lock().unwrap_or_else(|e| e.into_inner()) = list.clone();
    }
    if !taken.dropped.is_empty() {
        retry_twins(&mut conns());
    }
    taken.forget().await;
    written.map(drop)
}

/// The rows of `servers.json` among the connections.
fn own_rows(list: &[Conn]) -> Vec<Saved> {
    list.iter().filter(|c| c.saved.id != LOCAL && c.via.is_none()).map(|c| c.saved.clone()).collect()
}

/// What [`take`] made of the file.
#[derive(Default)]
struct Taken {
    /// The file with this app's edits on it.
    list: Vec<Saved>,
    /// Connections dropped, whose kept rows go too.
    dropped: Vec<String>,
    /// Those of them another app gave a row of its own, so whose token nobody
    /// else forgets.
    doubled: Vec<String>,
}

impl Taken {
    async fn forget(self) {
        for id in self.doubled {
            let _ = crate::issues::set_credential(&credential_name(&id), None).await;
        }
        for id in self.dropped {
            forget_cache(&id).await;
        }
        announce();
    }
}

/// Brings the connections in line with `file`, keeping the edits made here that
/// it has not been given yet.
fn take(file: Vec<Saved>) -> Taken {
    let mut list = conns();
    let mut seen = SEEN.lock().unwrap_or_else(|e| e.into_inner());
    let saved = crate::machines::merged(&seen, &own_rows(&list), &file);
    let (mut dropped, mut doubled) = (Vec::new(), Vec::new());
    list.retain_mut(|conn| {
        let id = &conn.saved.id;
        let kept = id == LOCAL || conn.via.is_some() || saved.iter().any(|s| s.id == *id);
        if !kept {
            if let Some(task) = conn.task.take() {
                task.abort();
            }
            dropped.push(id.clone());
            if !seen.iter().any(|s| s.id == *id) {
                doubled.push(id.clone());
            }
        }
        kept
    });
    for saved in &saved {
        match list.iter_mut().find(|c| c.saved.id == saved.id) {
            Some(conn) => {
                let moved = conn.saved.url != saved.url || conn.saved.ssh != saved.ssh || conn.saved.off != saved.off;
                conn.saved = saved.clone();
                if moved {
                    conn.restart();
                }
            }
            None => list.push(Conn::new(saved.clone())),
        }
    }
    dropped.extend(prune(&mut list));
    *seen = file;
    Taken { list: saved, dropped, doubled }
}

/// Has every twin try again: a server gone since may have been what it stood
/// aside for.
fn retry_twins(list: &mut [Conn]) {
    for conn in list.iter_mut().filter(|c| c.twin) {
        conn.twin = false;
        conn.restart();
    }
}

/// Brings the connections in line with `servers.json`, which the Mac's server
/// writes itself while this app is not connected to it (#760). Its server
/// asks for this as the app connects, and after any write landing meanwhile.
pub async fn reload() {
    let _one = FILE.lock().await;
    // A file that fails to read is no list at all, not an empty one: taken as
    // empty it would drop every connection and its kept rows.
    let saved = match crate::machines::try_load().await {
        Ok(saved) => saved,
        Err(e) => {
            eprintln!("[servers reload err] {e:#}");
            return;
        }
    };
    let taken = take(saved);
    retry_twins(&mut conns());
    taken.forget().await;
}

/// Drops the relayed machines whose parent left the list or was turned off,
/// answering their ids.
fn prune(list: &mut Vec<Conn>) -> Vec<String> {
    let parents: Vec<String> = list.iter().filter(|c| c.via.is_none() && !c.saved.off).map(|c| c.saved.id.clone()).collect();
    let mut dropped = Vec::new();
    list.retain_mut(|conn| {
        let kept = conn.via.as_ref().is_none_or(|v| parents.contains(&v.parent));
        if !kept {
            if let Some(task) = conn.task.take() {
                task.abort();
            }
            dropped.push(conn.saved.id.clone());
        }
        kept
    });
    dropped
}

/// Brings `parent`'s relayed machines in line with what it lists (#1660), as
/// `share_machines` answers and `machines_shared` carries: `{on, machines:
/// [{id, name}]}`. A machine the list no longer names goes, kept rows and all.
/// The provider a shared task machine is on: none where the list marks no
/// `byo`, Boat where a server from before the others names no provider.
fn relayed_provider(machine: &Value) -> Option<Provider> {
    machine["byo"].as_bool().unwrap_or(false).then(|| machine["provider"].as_str().and_then(Provider::named).unwrap_or(Provider::Boat))
}

fn follow(parent: &str, sharing: &Value) {
    let listed: Vec<(&str, &str, Option<Provider>)> = sharing["machines"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|m| Some((m["id"].as_str()?, m["name"].as_str().unwrap_or_default(), relayed_provider(m))))
        .collect();
    let mut dropped = Vec::new();
    {
        let mut list = conns();
        list.retain_mut(|conn| {
            let gone = conn.via.as_ref().is_some_and(|v| v.parent == parent && !listed.iter().any(|(m, ..)| *m == v.machine));
            if gone {
                if let Some(task) = conn.task.take() {
                    task.abort();
                }
                dropped.push(conn.saved.id.clone());
            }
            !gone
        });
        for (machine, name, byo) in listed {
            let id = relayed_id(parent, machine);
            match list.iter_mut().find(|c| c.saved.id == id) {
                Some(conn) => {
                    conn.saved.name = name.to_string();
                    if let Some(via) = conn.via.as_mut() {
                        via.byo = byo.is_some();
                        via.provider = byo;
                    }
                }
                None => list.push(Conn::relayed(parent, machine, name, byo)),
            }
        }
    }
    tokio::spawn(async move {
        for id in dropped {
            forget_cache(&id).await;
        }
    });
    announce();
}

/// Asks a remote server what it relays, once its socket is up.
async fn read_shares(parent: String) {
    // A server from before sharing answers `unknown command`, and relays
    // nothing; a dropped call is no news, and the next connect asks again.
    if let Ok(sharing) = server_invoke(parent.clone(), "share_machines".into(), json!({}), None).await {
        follow(&parent, &sharing);
    }
}

/// Reads `servers.json` and opens a connection to each. Called once, at setup.
pub async fn start(sink: Sink) {
    crate::network::start(sink.clone());
    let _ = SINK.set(sink);
    let saved = crate::machines::load().await;
    {
        let mut list = conns();
        let this_mac = Saved {
            id: LOCAL.into(),
            name: crate::ssh::HERE.into(),
            url: String::new(),
            ssh: None,
            off: false,
            beta: false,
            ignored: None,
            boat: None,
            cloud: None,
            cloud_bot: false,
            byo: None,
            os: None,
            unknown: Default::default(),
        };
        list.push(Conn::new(this_mac));
        SEEN.lock().unwrap_or_else(|e| e.into_inner()).clone_from(&saved);
        list.extend(saved.into_iter().map(Conn::new));
    }
    let relayed = relayed_at_start().await;
    {
        // Pushed under the lock they are made in: a relayed connection's loop
        // ends at once where its id is not on the list yet.
        let mut list = conns();
        for met in relayed {
            if list.iter().any(|c| c.saved.id == relayed_id(&met.parent, &met.machine)) {
                continue;
            }
            let mut conn = Conn::relayed(&met.parent, &met.machine, &met.name, met.byo.then(|| met.provider.unwrap_or(Provider::Boat)));
            conn.met = Some(met.welcome);
            list.push(conn);
        }
    }
    announce();
    tokio::spawn(watch_boats());
    tokio::spawn(watch_cloud());
    tokio::spawn(crate::presence::run());
    // Hourly, for an app left open for days on a connection that never drops.
    tokio::spawn(async {
        loop {
            if conns().iter().any(|c| c.saved.id != LOCAL) {
                let _ = refresh_releases(RELEASES_FRESH).await;
            }
            tokio::time::sleep(RELEASES_FRESH).await;
        }
    });
}

/// Connects and says hello. Answers the admitted socket, or why not.
async fn admit(url: &str, token: &str) -> Result<(Socket, Welcome), String> {
    // `counts`: this app reports the sessions it starts there, so the server
    // must not. A build with no key reports nothing, so it leaves them, and the
    // counts that server holds, to an app that can. This Mac's own server is
    // reached through `admit_as_host` instead and counts its sessions itself.
    // `deflate`: a remote link can be slow enough that a transcript's bytes
    // are most of the wait. Loopback below leaves it off, as pure CPU.
    // `client`: the kind alone, which the server splits its own usage counts by.
    admit_with(url, json!({ "v": PROTOCOL, "token": token, "counts": crate::analytics::reports(), "deflate": true, "client": "desktop" })).await
}

/// This Mac's own server, which may call back into the app: browser steps go
/// to the app's Chromium where this build has one.
/// Without `desktop` nothing here can answer those calls, so it is no host.
async fn admit_as_host(url: &str, token: &str) -> Result<(Socket, Welcome), String> {
    let mut hello = json!({ "v": PROTOCOL, "token": token, "client": "desktop" });
    if cfg!(feature = "desktop") {
        hello["host"] = json!({ "browser": cfg!(feature = "cef") });
    }
    admit_with(url, hello).await
}

fn set_status(id: &str, status: ServerStatus, error: Option<String>) {
    set(id, status, None, error, None);
}

fn set(id: &str, status: ServerStatus, stage: Option<ssh::Stage>, error: Option<String>, fix: Option<ssh::Fix>) {
    {
        let mut list = conns();
        let Some(conn) = list.iter_mut().find(|c| c.saved.id == id) else {
            return;
        };
        conn.status = status;
        conn.stage = stage;
        conn.error = error;
        conn.fix = fix;
        // A remote that failed may be this machine's network, not the server.
        if status == ServerStatus::Disconnected && conn.saved.id != LOCAL && conn.error.is_some() {
            crate::network::suspect();
        }
        if status != ServerStatus::Connected {
            conn.outgoing = None;
            conn.live = None;
            conn.forwards.clear();
            // A call in flight on a dropped socket has no answer coming.
            for (_, call) in conn.pending.drain() {
                let _ = call.send(Err(json!(format!("lost the connection to {}", conn.saved.name))));
            }
        }
    }
    announce();
}

/// One server's connection, for as long as it is on the list: connect, serve,
/// and on any drop retry with backoff.
///
/// An SSH server opens a fresh login each time round, which also reads the
/// token, so a cut pipe is this same loop plus one `ssh`. A failure retrying
/// cannot fix — a refused key, an unknown host — parks the row instead, unless
/// a tunnel address is saved: then only that is retried, [`wait_for_address`].
async fn run(id: String) {
    let mut backoff = Duration::from_secs(1);
    let mut back = crate::network::back();
    let via = conns().iter().find(|c| c.saved.id == id).and_then(|c| c.via.clone());
    if let Some(via) = via {
        return run_relayed(id, via).await;
    }
    loop {
        let Some(saved) = conns().iter().find(|c| c.saved.id == id).map(|c| c.saved.clone()) else {
            return;
        };
        set(&id, ServerStatus::Connecting, saved.ssh.as_ref().map(|_| ssh::Stage::Connecting), None, None);
        if id == LOCAL {
            match local_address().await {
                Ok((url, token, stale)) => match admit_as_host(&url, &token).await {
                    Ok((mut ws, welcome)) => {
                        // Only the app brings this server back once it exits.
                        if cfg!(feature = "desktop") && (outdated(stale, &welcome) || launchd::reload_pending()) {
                            // The reply has no waiter and is dropped.
                            let restart = json!({ "id": 0, "cmd": "restart_when_idle", "args": {} });
                            let _ = ws.send(Message::text(restart.to_string())).await;
                        }
                        if let Some(conn) = conns().iter_mut().find(|c| c.saved.id == id) {
                            conn.live = Some((url, token));
                        }
                        serve(&id, ws).await;
                        set_status(&id, ServerStatus::Disconnected, Some(format!("The server on {} restarted.", crate::ssh::HERE_MID)));
                        if let Err(e) = launchd::reload_if_pending().await {
                            eprintln!("[launchd] could not load the new agent: {e:#}");
                        }
                    }
                    Err(e) => set_status(&id, ServerStatus::Disconnected, Some(e)),
                },
                Err(e) => set_status(&id, ServerStatus::Disconnected, Some(e)),
            }
            // launchd brings it back within seconds; a dev build, or one off
            // a Mac, has to ask.
            if launchd::as_child() {
                let _ = launchd::ensure().await;
            }
            tokio::time::sleep(Duration::from_millis(500)).await;
            continue;
        }
        // A stopped cloud machine has nothing to answer. The cloud sync restarts
        // this loop once the control plane says it runs again.
        let cloud = saved.cloud.is_some();
        if cloud && cloud_parked(&id) {
            set(&id, ServerStatus::Disconnected, None, Some("Stopped".into()), None);
            return;
        }
        // A Boat task machine this Mac's server stopped for idleness: parked
        // until a send wakes it, rather than retried against a closed port.
        if let Some(sandbox) = saved.byo.as_deref().filter(|_| !boat_waking(&id)) {
            if crate::byo_boat::stopped(sandbox).await == Some(true) {
                update_boat(&id, |row| row.get_or_insert_with(|| BoatRow::new(BoatPhase::Stopped)).phase = BoatPhase::Stopped);
                set(&id, ServerStatus::Disconnected, None, Some("Stopped".into()), None);
                return;
            }
        }
        let kept_token = crate::issues::credential(&credential_name(&id)).await.unwrap_or_default();
        // `admitted` is a socket the SSH fallback already opened, kept rather
        // than thrown away and opened a second time.
        let (url, token, tunnel, admitted) = match &saved.ssh {
            Some(target) => match ssh::open(target, |stage| set(&id, ServerStatus::Connecting, Some(stage), None, None)).await {
                Ok(tunnel) => {
                    remember_boat(&id, tunnel.boat.as_deref(), target).await;
                    remember_address(&id, tunnel.address.as_deref(), tunnel.address_coming, &tunnel.token).await;
                    (format!("ws://127.0.0.1:{}", tunnel.port), tunnel.token.clone(), Some(tunnel), None)
                }
                Err(mut failure) => {
                    match boat_step(&id, saved.boat.as_ref(), saved.ssh.as_ref(), failure.permanent).await {
                        BoatStep::Asleep => {
                            park_asleep(&id, saved.boat.as_ref()).await;
                            continue;
                        }
                        BoatStep::Moved => continue,
                        BoatStep::Stuck(why) => failure.message = why,
                        BoatStep::Unknown => {}
                    }
                    // A sandbox coming back refuses in every way there is, for
                    // a few seconds each, and none of them is settled yet.
                    if boat_waking(&id) {
                        failure.permanent = false;
                    }
                    // No login, but the server's tunnel address from the last
                    // one that worked, with the token it read.
                    let fallback =
                        if saved.url.is_empty() { None } else { admit(&saved.url, &kept_token).await.ok() };
                    if let Some(ws) = fallback {
                        (saved.url, kept_token, None, Some(ws))
                    } else if failure.permanent && !saved.url.is_empty() {
                        // The warning stays up throughout. The key is never
                        // accepted here; only the reader can settle that.
                        let waiting = format!("Waiting for its tunnel address to answer. {}", failure.message);
                        set(&id, ServerStatus::Disconnected, None, Some(waiting), failure.fix);
                        let ws = wait_for_address(&saved.url, &kept_token, &mut backoff, &mut back).await;
                        (saved.url, kept_token, None, Some(ws))
                    } else {
                        set(&id, ServerStatus::Disconnected, None, Some(failure.message), failure.fix);
                        if failure.permanent {
                            return;
                        }
                        pause(MAX_BACKOFF, &mut backoff, &mut back).await;
                        continue;
                    }
                }
            },
            None => (saved.url, kept_token, None, None),
        };
        // Through a tunnel, a refused admit is usually ssh refusing the forward,
        // and ssh's own sentence says that better than a closed socket does.
        let said = |fallback: String| tunnel.as_ref().and_then(ssh::Tunnel::said).unwrap_or(fallback);
        let admitted = match admitted {
            Some(ws) => Ok(ws),
            None => admit(&url, &token).await,
        };
        match admitted {
            Ok((mut ws, welcome)) => {
                backoff = Duration::from_secs(1);
                // Once a day per route, so it reads as servers in use rather
                // than as reconnects. Tags alone: never the address or name.
                let via = if tunnel.is_some() { "ssh" } else { "address" };
                crate::analytics::track_daily(
                    "feature_used",
                    format!("server_connected:{via}"),
                    json!({ "feature": "server_connected", "via": via }),
                );
                // This Mac's rule: a server running older code than its own
                // binary restarts once idle. Covers a `dray update` run by
                // hand there too.
                if welcome.stale {
                    let restart = json!({ "id": 0, "cmd": "restart_when_idle", "args": {} });
                    let _ = ws.send(Message::text(restart.to_string())).await;
                }
                let os = welcome.os.clone();
                let moved = conns().iter_mut().find(|c| c.saved.id == id).is_some_and(|conn| {
                    conn.live = Some((url.clone(), token.clone()));
                    conn.met = Some(welcome);
                    let moved = os.is_some() && conn.saved.os != os;
                    if moved {
                        conn.saved.os = os;
                    }
                    moved
                });
                // Kept for when it is off or down; a server says it once, so
                // this writes the list once per server, not per connect.
                if moved {
                    let _ = save().await;
                }
                // The hourly read skips a launch with no servers, so a server
                // added since would wait an hour for its row to say anything.
                tokio::spawn(refresh_releases(RELEASES_FRESH));
                serve(&id, ws).await;
                set_status(&id, ServerStatus::Disconnected, Some("connection lost".into()));
            }
            Err(_) if tunnel.is_none() && saved.ssh.is_none() && tunnel_gone(&url).await => {
                // Retrying an address Cloudflare has let go of fixes nothing.
                set(
                    &id,
                    ServerStatus::Disconnected,
                    None,
                    Some("The server's tunnel has a new address. Paste it here: dray service status on the server prints it.".into()),
                    Some(ssh::Fix::NewAddress),
                );
                return;
            }
            Err(e) => {
                set_status(&id, ServerStatus::Disconnected, Some(said(e)));
                // It may have stopped, or moved under a fork.
                if cloud {
                    tokio::spawn(sync_cloud_soon());
                }
            }
        }
        drop(tunnel);
        pause(MAX_BACKOFF, &mut backoff, &mut back).await;
    }
}

/// Waits out `backoff` and doubles it up to `max`, or ends at once with it reset when the
/// network comes back meanwhile — including during the attempt just failed,
/// since `back` keeps an unseen tick.
async fn pause(max: Duration, backoff: &mut Duration, back: &mut tokio::sync::watch::Receiver<u64>) {
    tokio::select! {
        _ = tokio::time::sleep(*backoff) => *backoff = (*backoff * 2).min(max),
        _ = back.changed() => *backoff = Duration::from_secs(1),
    }
}

/// A relayed machine's connection: its parent's address and token, the hello
/// naming the machine. The relay lives inside the parent's server, so while
/// the parent is down this waits for it rather than retrying.
async fn run_relayed(id: String, via: Via) {
    let mut backoff = Duration::from_secs(1);
    let mut back = crate::network::back();
    loop {
        let parent = {
            let list = conns();
            if !list.iter().any(|c| c.saved.id == id) {
                return;
            }
            list.iter().find(|c| c.saved.id == via.parent).and_then(|c| c.live.clone())
        };
        let Some((url, token)) = parent else {
            if conns().iter().any(|c| c.saved.id == id && c.error.as_deref() != Some(PARENT_DOWN)) {
                set_status(&id, ServerStatus::Disconnected, Some(PARENT_DOWN.into()));
            }
            tokio::time::sleep(Duration::from_secs(1)).await;
            continue;
        };
        set(&id, ServerStatus::Connecting, None, None, None);
        let hello = json!({ "v": PROTOCOL, "token": token, "counts": crate::analytics::reports(), "deflate": true, "via": via.machine, "client": "desktop" });
        match try_admit(&url, hello).await {
            Ok((ws, welcome)) => {
                if is_twin(&welcome).await {
                    drop(ws);
                    forget_cache(&id).await;
                    if let Some(conn) = conns().iter_mut().find(|c| c.saved.id == id) {
                        conn.twin = true;
                        conn.met = Some(welcome);
                        conn.task = None;
                    }
                    set_status(&id, ServerStatus::Disconnected, None);
                    return;
                }
                backoff = Duration::from_secs(1);
                remember_relayed(&id, &welcome).await;
                if let Some(conn) = conns().iter_mut().find(|c| c.saved.id == id) {
                    conn.live = Some((url, token));
                    conn.met = Some(welcome);
                }
                serve(&id, ws).await;
                set_status(&id, ServerStatus::Disconnected, Some("connection lost".into()));
            }
            Err(miss) => {
                let why = match miss {
                    // The parent's own row says why it can't be reached.
                    Miss::Unopened(_) => PARENT_DOWN.into(),
                    Miss::Silent => "It did not answer in time.".into(),
                    Miss::Said(e) => e,
                };
                set_status(&id, ServerStatus::Disconnected, Some(why));
            }
        }
        pause(MAX_RELAYED_BACKOFF, &mut backoff, &mut back).await;
    }
}

/// Whether `welcome` is from a server this app reaches directly too — This
/// Mac included — told by the hash of the token each was admitted with.
async fn is_twin(welcome: &Welcome) -> bool {
    let Some(identity) = welcome.identity.as_deref() else { return false };
    let direct: Vec<(String, Option<String>, Option<String>)> = conns()
        .iter()
        .filter(|c| c.via.is_none())
        .map(|c| {
            let met = c.met.as_ref().and_then(|w| w.identity.clone());
            (c.saved.id.clone(), met, c.live.as_ref().map(|(_, token)| token.clone()))
        })
        .collect();
    for (id, met, live) in direct {
        // A server not connected yet still has the token it was saved with.
        let kept = match id == LOCAL {
            true => local_address().await.ok().map(|(_, token, _)| token),
            false => crate::issues::credential(&credential_name(&id)).await,
        };
        let hashed = [live, kept].into_iter().flatten().map(|t| crate::serve::server_id(&t));
        if met.into_iter().chain(hashed).any(|i| i == identity) {
            return true;
        }
    }
    false
}

/// Puts away the relayed copies of a server just added directly with `token`.
/// `run_relayed` asks [`is_twin`] only as it connects, so one already shown
/// would stay beside its twin, every task listed twice, until its socket dropped.
fn retire_twins(list: &mut [Conn], token: &str) {
    let identity = crate::serve::server_id(token);
    let copies = list
        .iter_mut()
        .filter(|c| c.via.is_some() && c.met.as_ref().and_then(|w| w.identity.as_deref()) == Some(identity.as_str()));
    for conn in copies {
        if let Some(task) = conn.task.take() {
            task.abort();
        }
        for (_, call) in conn.pending.drain() {
            let _ = call.send(Err(json!(format!("lost the connection to {}", conn.saved.name))));
        }
        conn.outgoing = None;
        conn.live = None;
        conn.status = ServerStatus::Disconnected;
        conn.twin = true;
    }
}

/// What boat's word on a row that cannot connect leaves `run` to do.
enum BoatStep {
    /// Not a sandbox, or boat cannot say. Carry on as for any other server.
    Unknown,
    /// Stopped. There is nothing to connect to until it resumes.
    Asleep,
    /// The login was pointed at where the sandbox now is, so try again now.
    Moved,
    /// Running, and the login could not be pointed at it. Says why.
    Stuck(String),
}

/// Asks boat about a saved sandbox that did not connect. `refused` is SSH saying
/// no in a way a new key could cure, which reaches for boat's API even with the
/// address unchanged. A key already what boat says answers `Unknown`, so a
/// refusal boat cannot explain still reaches the reader as a warning.
async fn boat_step(id: &str, link: Option<&BoatLink>, target: Option<&ssh::Target>, refused: bool) -> BoatStep {
    let Some(link) = link else { return BoatStep::Unknown };
    let Some(sandbox) = boat::info(&link.id).await else {
        lose_boat(id);
        return BoatStep::Unknown;
    };
    update_boat(id, |row| {
        let row = row.get_or_insert_with(|| BoatRow::new(BoatPhase::Running));
        row.lost = false;
        if row.phase != BoatPhase::Resuming {
            row.phase = if sandbox.stopped { BoatPhase::Stopped } else { BoatPhase::Running };
        }
        row.stops_at = sandbox.stops_at;
        row.here = false;
    });
    if sandbox.stopped {
        return BoatStep::Asleep;
    }
    let Some(target) = target else { return BoatStep::Unknown };
    if !refused && sandbox.endpoint == link.endpoint {
        return BoatStep::Unknown;
    }
    match repoint_login(id, link, target).await {
        Ok(true) => BoatStep::Moved,
        Ok(false) => BoatStep::Unknown,
        Err(why) => BoatStep::Stuck(why),
    }
}

/// Points a sandbox's login at where boat says it is, and saves what moved.
async fn repoint_login(id: &str, link: &BoatLink, target: &ssh::Target) -> Result<bool, String> {
    let (link, next, moved) = boat::repoint(link, target).await.map_err(|why| why.sentence(target.host()))?;
    {
        let mut list = conns();
        let Some(conn) = list.iter_mut().find(|c| c.saved.id == id) else { return Ok(false) };
        conn.saved.boat = Some(link);
        conn.saved.ssh = Some(next);
    }
    let _ = save().await;
    Ok(moved)
}

/// A stopped sandbox's row, until it stops being stopped. boat is asked rather
/// than `ssh` tried: there is no machine to answer, and it may yet be resumed
/// from a terminal or the dashboard. Resume ends this by aborting the task.
async fn park_asleep(id: &str, link: Option<&BoatLink>) {
    let Some(link) = link else { return };
    set(id, ServerStatus::Disconnected, None, Some("Stopped".into()), None);
    loop {
        tokio::time::sleep(BOAT_ASLEEP_READ).await;
        if !boat::info(&link.id).await.is_some_and(|sandbox| sandbox.stopped) {
            return;
        }
    }
}

/// Whether a resume is waiting on this row to come up.
fn boat_waking(id: &str) -> bool {
    conns().iter().any(|c| c.saved.id == id && c.boat.as_ref().is_some_and(|row| row.phase == BoatPhase::Resuming))
}

/// boat stopped answering for this row: hide its UI, keep what was learned.
fn lose_boat(id: &str) {
    update_boat(id, |row| {
        if let Some(row) = row {
            row.lost = true;
        }
    });
}

fn update_boat(id: &str, change: impl FnOnce(&mut Option<BoatRow>)) {
    if let Some(conn) = conns().iter_mut().find(|c| c.saved.id == id) {
        change(&mut conn.boat);
    }
    announce();
}

/// Learns which sandbox a machine is from what it reported on connect. Its own
/// say-so, so it only ever sets the link once, and only where boat agrees that
/// sandbox is at the address the login just reached: a server cannot point Dray
/// at another sandbox, whatever it reports later.
async fn remember_boat(id: &str, reported: Option<&str>, target: &ssh::Target) {
    let known = conns().iter().find(|c| c.saved.id == id).and_then(|c| c.saved.boat.clone());
    let reported = reported.filter(|r| boat::valid_id(r));
    if known.as_ref().is_some_and(|link| reported != Some(link.id.as_str())) {
        if let (Some(link), Some(other)) = (&known, reported) {
            eprintln!("[boat] {id} reports {other}, but it is {}. Ignoring it.", link.id);
        }
        update_boat(id, |row| *row = None);
        return;
    }
    let Some(reported) = reported else { return };
    let Some(sandbox) = boat::info(reported).await else {
        lose_boat(id);
        // Still this sandbox, so the timer is read again once boat answers.
        if known.is_some() {
            if let Some(conn) = conns().iter_mut().find(|c| c.saved.id == id) {
                let row = conn.boat.get_or_insert_with(|| BoatRow { lost: true, ..BoatRow::new(BoatPhase::Running) });
                row.here = true;
                // It just let a login in, so it is not stopped, whatever was last seen.
                if row.phase == BoatPhase::Stopped {
                    row.phase = BoatPhase::Running;
                }
            }
        }
        return;
    };
    let reached = ssh::resolve(target).await.ok().map(|r| format!("{}:{}", r.hostname, r.port));
    let here = reached.is_some() && reached == sandbox.endpoint;
    if known.is_none() && !here {
        return;
    }
    let link = BoatLink {
        id: reported.to_string(),
        endpoint: if here { reached } else { known.as_ref().and_then(|l| l.endpoint.clone()) },
    };
    let changed = known.as_ref() != Some(&link);
    if let Some(conn) = conns().iter_mut().find(|c| c.saved.id == id) {
        conn.saved.boat = Some(link);
        // Up, so stopped no longer holds. A resume is `wake_boat`'s to close.
        let (phase, note) = match conn.boat.take() {
            Some(row) if row.phase == BoatPhase::Resuming => (BoatPhase::Resuming, row.note),
            _ => (BoatPhase::Running, None),
        };
        conn.boat = Some(BoatRow { stops_at: sandbox.stops_at, note, here: true, read: Some(std::time::Instant::now()), ..BoatRow::new(phase) });
    }
    if changed {
        let _ = save().await;
    }
    announce();
}

/// Off while readers find them noisy; `true` brings the island's warning back.
/// Its twin of the same name in `lib/boat.ts` gates the sidebar card.
const BOAT_STOP_WARNINGS: bool = false;
/// How long before auto-stop the reader hears about it.
const WARN: Duration = Duration::from_secs(10 * 60);
/// How often a running sandbox's timer is read. `archiveAfter` moves under a
/// running boat prompt and under a `boat extend` from anywhere, so it is read
/// again rather than counted down. Faster once the warning is close.
const BOAT_READ: Duration = Duration::from_secs(5 * 60);
const BOAT_READ_NEAR: Duration = Duration::from_secs(60);
const BOAT_ASLEEP_READ: Duration = Duration::from_secs(30);
/// The server and its tunnel take 1 to 3 minutes after `boat resume` returns.
const BOAT_WAKE: Duration = Duration::from_secs(6 * 60);
/// A new cloud machine's server answers ~30s after create, measured.
const CLOUD_FRESH: Duration = Duration::from_secs(2 * 60);

/// Reads the timer of every sandbox connected now, redraws what moved, and tells
/// the island. A stop seen here beats waiting for the socket to go silent.
async fn watch_boats() {
    let mut told = Value::Null;
    loop {
        tokio::time::sleep(Duration::from_secs(30)).await;
        let due: Vec<(String, String)> = conns()
            .iter()
            .filter(|c| c.status == ServerStatus::Connected)
            .filter_map(|c| {
                let (row, link) = (c.boat.as_ref()?, c.saved.boat.as_ref()?);
                let near = row.stops_at.is_some_and(|at| (at - Utc::now()).to_std().map_or(true, |left| left <= WARN * 2));
                let pace = if near { BOAT_READ_NEAR } else { BOAT_READ };
                (row.here && row.read.is_none_or(|at| at.elapsed() >= pace)).then(|| (c.saved.id.clone(), link.id.clone()))
            })
            .collect();
        for (id, sandbox) in due {
            let Some(read) = boat::info(&sandbox).await else {
                lose_boat(&id);
                update_boat(&id, |row| {
                    if let Some(row) = row {
                        row.read = Some(std::time::Instant::now());
                    }
                });
                continue;
            };
            if read.stopped {
                if let Some(conn) = conns().iter_mut().find(|c| c.saved.id == id) {
                    conn.restart();
                }
            }
            update_boat(&id, |row| {
                if let Some(row) = row {
                    row.stops_at = read.stops_at;
                    row.read = Some(std::time::Instant::now());
                    row.lost = false;
                    if read.stopped {
                        row.phase = BoatPhase::Stopped;
                    } else if row.phase == BoatPhase::Stopped {
                        row.phase = BoatPhase::Running;
                    }
                }
            });
        }
        // A warning also starts by the clock alone, with nothing read.
        announce();
        let alerts = boat_alerts();
        if alerts != told || !alerts.as_array().is_none_or(Vec::is_empty) {
            let sent = server_invoke(LOCAL.into(), "boat_alerts".into(), json!({ "alerts": alerts }), None).await;
            if sent.is_ok() {
                told = alerts;
            }
        }
    }
}

/// The sandboxes about to stop, in the shape the island reads off the server.
fn boat_alerts() -> Value {
    if !BOAT_STOP_WARNINGS {
        return json!([]);
    }
    let alerts: Vec<Value> = conns()
        .iter()
        .filter_map(|c| {
            let row = c.boat.as_ref()?;
            row.warning(c.status == ServerStatus::Connected).then(|| {
                json!({ "server": c.saved.id, "name": c.saved.name, "stopsAt": row.stops_at.map(|at| at.to_rfc3339()) })
            })
        })
        .collect();
    json!(alerts)
}

/// What brings a stopped machine back: `boat resume` for a sandbox added by
/// hand, the control plane for a Dray Cloud one.
#[derive(Clone)]
enum Sleeper {
    Boat(BoatLink),
    /// `started` is a machine the control plane already set going, as adding
    /// room does, so there is nothing to ask for, only a wait.
    Cloud { sandbox: String, started: bool },
    /// A task machine on the reader's own Boat account (#1861), resumed with
    /// the key this machine's server holds, by that server.
    Byo,
    /// One another server made with the key it holds (#1957), which that
    /// server resumes: `parent` and the machine's id there.
    RelayedByo { parent: String, machine: String },
}

/// Resumes a stopped sandbox or cloud machine and returns once the server on
/// it is connected, so a send can simply wait on this. Already connected
/// answers at once. Several callers share one resume: pressing Resume and
/// sending, or sending twice, must not resume twice.
#[cfg_attr(feature = "desktop", tauri::command)]
pub async fn resume_boat(id: String) -> Result<(), String> {
    wake(id, false).await
}

async fn wake(id: String, started: bool) -> Result<(), String> {
    let (start, turned_on) = {
        let mut list = conns();
        let conn = list.iter_mut().find(|c| c.saved.id == id).ok_or("no such server")?;
        if conn.status == ServerStatus::Connected {
            return Ok(());
        }
        let sleeper = match (&conn.saved.boat, &conn.saved.cloud, &conn.saved.byo, &conn.via) {
            (_, Some(sandbox), ..) => Sleeper::Cloud { sandbox: sandbox.clone(), started },
            (_, None, Some(_), _) => Sleeper::Byo,
            (Some(link), None, None, _) => Sleeper::Boat(link.clone()),
            (None, None, None, Some(via)) if via.byo => Sleeper::RelayedByo { parent: via.parent.clone(), machine: via.machine.clone() },
            (None, None, None, _) => return Err("This server is not a boat sandbox.".into()),
        };
        // Asking for the sandbox back is asking to reach it: a connection left
        // off would never come up, and a send waiting on it would time out.
        let turned_on = std::mem::take(&mut conn.saved.off);
        let row = conn.boat.get_or_insert_with(|| BoatRow::new(BoatPhase::Stopped));
        row.note = None;
        let start = match row.phase {
            BoatPhase::Resuming => None,
            _ => {
                row.phase = BoatPhase::Resuming;
                if let Some(task) = conn.task.take() {
                    task.abort();
                }
                conn.status = ServerStatus::Connecting;
                conn.error = None;
                conn.fix = None;
                Some(sleeper)
            }
        };
        (start, turned_on)
    };
    announce();
    if let Some(sleeper) = start {
        let feature = if matches!(sleeper, Sleeper::Boat(_)) { "boat_resumed" } else { "cloud_resumed" };
        crate::analytics::track("feature_used", json!({ "feature": feature }));
        tokio::spawn(wake_boat(id.clone(), sleeper));
    }
    // After the wake is under way: a file that won't write must not strand a
    // row marked resuming with nothing behind it. The connection is on in
    // memory either way; only the next launch would see it off.
    if turned_on {
        if let Err(e) = save().await {
            eprintln!("[boat] could not save {id} turned back on: {e}");
        }
    }
    // `boat resume`'s own cap and then the wake, so a waiter never outlives both.
    let deadline = tokio::time::Instant::now() + boat::RESUMING.max(cloud::START) + BOAT_WAKE;
    loop {
        tokio::time::sleep(Duration::from_millis(250)).await;
        let list = conns();
        let conn = list.iter().find(|c| c.saved.id == id).ok_or("The server was removed while it was resuming.")?;
        if conn.status == ServerStatus::Connected {
            return Ok(());
        }
        if tokio::time::Instant::now() > deadline {
            return Err(format!("{} didn't come back in time.", conn.saved.name));
        }
        let Some(row) = conn.boat.as_ref().filter(|row| row.phase != BoatPhase::Resuming) else { continue };
        return Err(row.note.clone().unwrap_or_else(|| format!("{} did not come back.", conn.saved.name)));
    }
}

/// `boat resume` and the login pointed at the new machine, or the control
/// plane's resume, then `run` again, which keeps retrying while
/// [`boat_waking`] holds.
async fn wake_boat(id: String, sleeper: Sleeper) {
    let settle = |phase: BoatPhase, note: Option<String>, restart: bool| {
        if let Some(conn) = conns().iter_mut().find(|c| c.saved.id == id) {
            let row = conn.boat.get_or_insert_with(|| BoatRow::new(phase));
            row.phase = phase;
            row.note = note;
            if restart {
                conn.restart();
            }
        }
        announce();
    };
    match &sleeper {
        Sleeper::Boat(link) => {
            if let Err(why) = boat::resume(&link.id).await {
                settle(BoatPhase::Stopped, Some(why), true);
                return;
            }
            let target = conns().iter().find(|c| c.saved.id == id).and_then(|c| c.saved.ssh.clone());
            if let Some(target) = target {
                if let Err(why) = repoint_login(&id, link, &target).await {
                    settle(BoatPhase::Running, Some(why), true);
                    return;
                }
            }
        }
        // Woken by the server that made it, which runs the `watch` that
        // could stop it again mid-wake: a wake held here, it can't see.
        Sleeper::Byo => {
            if let Err(why) = server_invoke(LOCAL.into(), "boat_wake".into(), json!({ "id": id }), None).await {
                settle(BoatPhase::Stopped, Some(why.as_str().map_or_else(|| why.to_string(), str::to_string)), true);
                return;
            }
        }
        Sleeper::RelayedByo { parent, machine } => {
            if let Err(why) = server_invoke(parent.clone(), "boat_wake".into(), json!({ "id": machine }), None).await {
                settle(BoatPhase::Stopped, Some(why.as_str().map_or_else(|| why.to_string(), str::to_string)), true);
                return;
            }
        }
        Sleeper::Cloud { started: true, .. } => {}
        Sleeper::Cloud { sandbox, started: false } => {
            let resumed = cloud::resume(sandbox).await.map_err(|e| cloud_sentence(&e));
            match resumed {
                Ok(machine) => cloud_moved(&id, machine.url.as_deref()).await,
                Err(why) => {
                    settle(BoatPhase::Stopped, Some(why), true);
                    return;
                }
            }
        }
    }
    settle(BoatPhase::Resuming, None, true);
    let wait = if matches!(sleeper, Sleeper::Cloud { started: true, .. }) { CLOUD_FRESH } else { BOAT_WAKE };
    let deadline = tokio::time::Instant::now() + wait;
    let mut last = None;
    while tokio::time::Instant::now() < deadline {
        tokio::time::sleep(Duration::from_secs(1)).await;
        let Some((status, error)) =
            conns().iter().find(|c| c.saved.id == id).map(|c| (c.status, c.error.clone()))
        else {
            return;
        };
        if status == ServerStatus::Connected {
            settle(BoatPhase::Running, None, false);
            return;
        }
        // The server answered and said no: a wrong token or protocol. Waiting
        // out the deadline only hid that sentence from the reader for minutes.
        if let Some(refused) = error.as_deref().filter(|e| e.starts_with(REFUSED)) {
            settle(BoatPhase::Running, Some(refused.to_string()), false);
            return;
        }
        last = error.or(last);
    }
    let name = conns().iter().find(|c| c.saved.id == id).map(|c| c.saved.name.clone()).unwrap_or_default();
    let why = last.map(|e| format!(" Last try: {e}")).unwrap_or_default();
    settle(BoatPhase::Running, Some(format!("{name} is running, but Dray hasn't answered on it yet.{why}")), false);
}

/// More time on a sandbox's auto-stop: `minutes` from now, and on each later resume.
#[cfg_attr(feature = "desktop", tauri::command)]
pub async fn extend_boat(id: String, minutes: u32) -> Result<(), String> {
    let sandbox = {
        let list = conns();
        let conn = list.iter().find(|c| c.saved.id == id).ok_or("no such server")?;
        conn.saved.boat.as_ref().ok_or("This server is not a boat sandbox.")?.id.clone()
    };
    boat::extend(&sandbox, minutes).await?;
    crate::analytics::track("feature_used", json!({ "feature": "boat_extended", "minutes": minutes }));
    let read = boat::info(&sandbox).await;
    update_boat(&id, |row| {
        if let (Some(row), Some(read)) = (row.as_mut(), read) {
            row.stops_at = read.stops_at;
            row.read = Some(std::time::Instant::now());
            row.lost = false;
        }
    });
    // Before answering, so the island's pill is gone by the time its Extend
    // returns rather than on `watch_boats`' next tick, up to 30s later.
    let _ = server_invoke(LOCAL.into(), "boat_alerts".into(), json!({ "alerts": boat_alerts() }), None).await;
    Ok(())
}

/// Whether Dray Cloud can be used here. The machines themselves ride
/// `servers_changed`, each a server marked `cloud`.
#[derive(Debug, Clone, Serialize, TS)]
#[ts(export, export_to = "events.ts")]
#[serde(rename_all = "camelCase")]
pub struct CloudInfo {
    /// Signed in to a Dray account, whose machines these are (#1820).
    pub on: bool,
    /// The account's machines have been listed since it signed in, so one
    /// without a row does not exist.
    pub listed: bool,
    /// Why the last listing failed.
    pub error: Option<String>,
}

/// The last listing found someone signed in.
static CLOUD_SIGNED_IN: AtomicBool = AtomicBool::new(false);
/// A listing has been applied for whoever is signed in. One that fails later
/// keeps it, its rows being kept too.
static CLOUD_KNOWN: AtomicBool = AtomicBool::new(false);

static CLOUD_ERROR: Mutex<Option<String>> = Mutex::new(None);
/// When the control plane was last listed, which paces the listings a failed
/// connect asks for.
static CLOUD_LISTED: Mutex<Option<std::time::Instant>> = Mutex::new(None);
/// One listing applied at a time, or two at once mint two rows for one machine.
static CLOUD_SYNC: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());
/// Moved, under [`CLOUD_SYNC`], by everything that changes what a listing
/// would be applied to: the key, the switch, and every listing applied.
static CLOUD_GENERATION: AtomicU64 = AtomicU64::new(0);
/// Sandboxes this app deleted. Boat deletes in the background, so one can stay
/// listed a while, and a listing must not bring its row back.
static CLOUD_DROPPED: Mutex<Vec<String>> = Mutex::new(Vec::new());

/// Matched word for word by `scriptErrors.ts`, which reports no error for it.
const NO_SIGN_IN: &str = "Sign in to Dray to run tasks on Cloud.";

/// A refusal as the reader reads it: signed out names the cure.
fn cloud_sentence(e: &str) -> String {
    if e == cloud::SIGNED_OUT { NO_SIGN_IN.into() } else { e.to_string() }
}

/// How often the machines are listed while Dray Cloud is on. A stopped one is
/// noticed resuming from elsewhere within this, as a parked boat row is.
const CLOUD_READ: Duration = Duration::from_secs(30);
const CLOUD_RETRY_GAP: Duration = Duration::from_secs(10);

#[cfg_attr(feature = "desktop", tauri::command)]
pub async fn cloud_info() -> CloudInfo {
    CloudInfo {
        on: CLOUD_SIGNED_IN.load(Ordering::SeqCst),
        listed: CLOUD_KNOWN.load(Ordering::SeqCst),
        error: CLOUD_ERROR.lock().unwrap_or_else(|e| e.into_inner()).clone(),
    }
}

async fn announce_cloud() {
    let info = cloud_info().await;
    if let Some(sink) = SINK.get() {
        let _ = sink.emit("cloud_changed", info);
    }
}

/// A cloud machine the control plane last said is stopped: `run` parks it
/// rather than knocking on an address nothing answers.
fn cloud_parked(id: &str) -> bool {
    conns().iter().any(|c| c.saved.id == id && c.boat.as_ref().is_some_and(|row| row.phase == BoatPhase::Stopped))
}

/// A resume may answer a new address. It survives a resume today, but the
/// contract does not promise it, and a stale one would only ever fail.
async fn cloud_moved(id: &str, url: Option<&str>) {
    let Some(Ok(url)) = url.map(normalize) else { return };
    let moved = match conns().iter_mut().find(|c| c.saved.id == id) {
        Some(conn) if conn.saved.url != url => {
            conn.saved.url = url;
            true
        }
        _ => false,
    };
    if moved {
        let _ = save().await;
    }
}

/// Where a machine's row goes on a listing. A resume in flight is
/// `wake_boat`'s to close: the list can lag it, and a row flipped early would
/// fail the send waiting on it.
fn cloud_phase(was: Option<BoatPhase>, state: cloud::State) -> BoatPhase {
    use cloud::State::*;
    match (was, state) {
        (Some(BoatPhase::Resuming), _) => BoatPhase::Resuming,
        (_, Running | Starting) => BoatPhase::Running,
        (_, Stopping | Stopped | Error) => BoatPhase::Stopped,
        (was, Unknown) => was.unwrap_or(BoatPhase::Running),
    }
}

/// A sandbox id goes into a URL path, so only one that cannot step out of it.
fn valid_sandbox(id: &str) -> bool {
    !id.is_empty() && id.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-')
}

/// Lists the machines and brings the cloud connections in line: a row per
/// machine, parked while it is stopped, gone once the control plane drops it.
async fn sync_cloud() -> Result<(), String> {
    *CLOUD_LISTED.lock().unwrap_or_else(|e| e.into_inner()) = Some(std::time::Instant::now());
    // Listed outside the lock, since a list can take seconds and the switch
    // waits on the lock. So an answer may be stale by the time it lands: a
    // key changed or cleared, the switch turned off, or a newer listing
    // applied. Any of those moved the generation, and the list is read again.
    for _ in 0..3 {
        let generation = CLOUD_GENERATION.load(Ordering::SeqCst);
        let listed = cloud::list().await;
        let _one = CLOUD_SYNC.lock().await;
        if CLOUD_GENERATION.load(Ordering::SeqCst) != generation {
            continue;
        }
        // Signed out is no error, and keeps every row: signing back in finds them.
        let signed_out = listed.as_ref().err().is_some_and(|e| e == cloud::SIGNED_OUT);
        let error = listed.as_ref().err().filter(|_| !signed_out).cloned();
        // Applied before `cloud_info` says listed: a machine with no row then
        // reads as none, which Settings answers by making one.
        let done = match listed {
            Ok(listing) => {
                apply_listing(listing).await;
                Ok(())
            }
            Err(e) => Err(cloud_sentence(&e)),
        };
        let was_in = CLOUD_SIGNED_IN.swap(!signed_out, Ordering::SeqCst);
        let was_known = CLOUD_KNOWN.load(Ordering::SeqCst);
        let known = !signed_out && (was_known || done.is_ok());
        CLOUD_KNOWN.store(known, Ordering::SeqCst);
        let changed = std::mem::replace(&mut *CLOUD_ERROR.lock().unwrap_or_else(|e| e.into_inner()), error.clone()) != error;
        if changed || was_in == signed_out || known != was_known {
            announce_cloud().await;
        }
        return done;
    }
    Ok(())
}

/// A listing a failed connect asked for, at most one per [`CLOUD_RETRY_GAP`],
/// since `run` retries every few seconds.
async fn sync_cloud_soon() {
    let recent = CLOUD_LISTED.lock().unwrap_or_else(|e| e.into_inner()).is_some_and(|at| at.elapsed() < CLOUD_RETRY_GAP);
    if !recent {
        let _ = sync_cloud().await;
    }
}

/// Called under [`CLOUD_SYNC`].
async fn apply_listing(listing: cloud::Listing) {
    CLOUD_GENERATION.fetch_add(1, Ordering::SeqCst);
    // Every machine listed keeps its row, but a new one the provider has given
    // no address yet gets none until it has one. A row already here keeps its
    // last address while its task is archived with no machine under it.
    let dropped = CLOUD_DROPPED.lock().unwrap_or_else(|e| e.into_inner()).clone();
    let listed: Vec<String> =
        listing.machines.iter().map(|m| m.id.clone()).filter(|id| !dropped.contains(id)).collect();
    let rows = || -> HashMap<String, String> {
        conns().iter().filter_map(|c| Some((c.saved.cloud.clone()?, c.saved.id.clone()))).collect()
    };
    let mut known = rows();
    // One about to get a row may have one already, from another app on this home.
    if listing.machines.iter().any(|m| m.url.is_some() && listed.contains(&m.id) && !known.contains_key(&m.id)) {
        reload().await;
        known = rows();
    }
    let urls: HashMap<String, String> = conns().iter().map(|c| (c.saved.id.clone(), c.saved.url.clone())).collect();
    let machines: Vec<(cloud::Machine, String, String)> = listing
        .machines
        .into_iter()
        .filter(|m| valid_sandbox(&m.id) && listed.contains(&m.id))
        .filter_map(|m| {
            let id = known.get(&m.id).cloned();
            let url = match m.url.as_deref().map(normalize) {
                Some(Ok(url)) => url,
                _ => urls.get(id.as_ref()?).filter(|u| !u.is_empty())?.clone(),
            };
            let id = id.unwrap_or_else(|| uuid::Uuid::new_v4().simple().to_string()[..8].to_string());
            Some((m, url, id))
        })
        .collect();
    // Before any row exists: `run` reads the token the moment one does.
    let mut rekeyed = Vec::new();
    for (m, _, id) in &machines {
        let Some(token) = m.token.as_deref() else { continue };
        if crate::issues::credential(&credential_name(id)).await.as_deref() != Some(token) {
            let _ = crate::issues::set_credential(&credential_name(id), Some(token)).await;
            rekeyed.push(id.clone());
        }
    }
    let (gone, saved) = {
        let mut list = conns();
        let mut gone = Vec::new();
        let mut saved = false;
        list.retain_mut(|conn| {
            let listed = conn.saved.cloud.as_ref().is_none_or(|s| listed.contains(s));
            if !listed {
                if let Some(task) = conn.task.take() {
                    task.abort();
                }
                gone.push(conn.saved.id.clone());
            }
            listed
        });
        for (machine, url, id) in machines {
            match list.iter_mut().find(|c| c.saved.id == id) {
                Some(conn) => {
                    let was = conn.boat.as_ref().map(|row| row.phase);
                    let phase = cloud_phase(was, machine.state);
                    saved |= conn.saved.url != url;
                    let moved = conn.saved.url != url || rekeyed.contains(&id);
                    conn.saved.url = url;
                    let row = conn.boat.get_or_insert_with(|| BoatRow::new(phase));
                    row.phase = phase;
                    // Set, never cleared: a failed connect asks for a listing at
                    // once, which otherwise wiped the reason `wake_boat` had just
                    // left for its waiter. `wake` clears it on the next try.
                    if machine.state == cloud::State::Error {
                        row.note = Some("Dray Cloud reports an error on it.".into());
                    }
                    let woke = was == Some(BoatPhase::Stopped) && phase == BoatPhase::Running;
                    let slept = was != Some(BoatPhase::Stopped) && phase == BoatPhase::Stopped;
                    if moved || woke || slept {
                        conn.restart();
                    }
                }
                None => {
                    let short: String = machine.id.chars().take(8).collect();
                    // One machine holds all the user's bots, so it is named
                    // for none of them.
                    let name = if machine.is_bot() { "Cloud".to_string() } else { format!("cloud-{short}") };
                    let cloud_bot = machine.is_bot();
                    let added = Saved {
                        id,
                        name,
                        url,
                        ssh: None,
                        off: false,
                        beta: false,
                        ignored: None,
                        boat: None,
                        cloud: Some(machine.id),
                        cloud_bot,
                        byo: None,
                        os: None,
                        unknown: Default::default(),
                    };
                    // Under the lock, so `run` reads the phase before it connects.
                    let mut conn = Conn::new(added);
                    conn.boat = Some(BoatRow::new(cloud_phase(None, machine.state)));
                    list.push(conn);
                    saved = true;
                }
            }
        }
        let saved = saved || !gone.is_empty();
        (gone, saved)
    };
    for id in &gone {
        let _ = crate::issues::set_credential(&credential_name(id), None).await;
        forget_cache(id).await;
    }
    // Only on a change: the list is read every 30s, and each write tells the
    // Mac's server to read the file again.
    if saved {
        let _ = save().await;
    }
    announce();
}

/// Lists the machines every [`CLOUD_READ`] while Dray Cloud is on.
async fn watch_cloud() {
    loop {
        let _ = sync_cloud().await;
        tokio::time::sleep(CLOUD_READ).await;
    }
}

/// The size ids a Cloud task may be given, read off their spec as
/// `lib/plans.ts` mints them. The site says which of them an org may start.
pub const CLOUD_SIZES: &[&str] = &["2cpu-4gb", "4cpu-8gb", "8cpu-16gb", "16cpu-32gb"];

/// The size a Cloud task gets when its start names none, set in Settings ›
/// Cloud. `None` is the site's default, 4 vCPU and 8 GB.
#[cfg_attr(feature = "desktop", tauri::command)]
pub async fn cloud_bot_size() -> Option<String> {
    crate::settings::read().await.cloud_bot_size
}

/// Saves [`cloud_bot_size`]: a size Cloud doesn't offer is refused, `None`
/// goes back to the site's default.
#[cfg_attr(feature = "desktop", tauri::command)]
pub async fn set_cloud_bot_size(size: Option<String>) -> Result<(), String> {
    if let Some(size) = size.as_deref().filter(|s| !CLOUD_SIZES.contains(s)) {
        return Err(format!("{size} isn't a Cloud machine size"));
    }
    crate::settings::update(|s| s.cloud_bot_size = size).await.map(drop).map_err(|e| format!("{e:#}"))
}

/// A new machine for one task in `repo` (`owner/name`), billed to the repo's
/// org (`org` where the reader picked one of two) at `size`. Answers its
/// server id once it is connected, so the task can clone onto it straight away.
#[cfg_attr(feature = "desktop", tauri::command)]
/// With `kind` `bot` it is a bot's own machine, `task` the bot's name, with
/// no repo: its tokens are asked per repo.
pub async fn start_cloud_machine(
    repo: Option<String>,
    org: Option<String>,
    size: Option<String>,
    kind: Option<String>,
    task: Option<String>,
) -> Result<String, String> {
    let machine = cloud::start(repo.as_deref(), org.as_deref(), size.as_deref(), kind.as_deref(), task.as_deref())
        .await
        .map_err(|e| cloud_sentence(&e))?;
    crate::analytics::track("feature_used", json!({ "feature": "cloud_machine_started" }));
    let reached = reach_new_machine(&machine.id).await;
    // Started but never reached: kept, it would run on unseen, and every
    // Retry would start another beside it. Never the bots' machine, which the
    // site hands back already made and which holds every cloud bot.
    let bots = kind.as_deref() == Some("bot");
    if reached.is_err() && !bots && cloud::delete(&machine.id).await.is_ok() {
        let row = conns().iter().find(|c| c.saved.cloud.as_deref() == Some(machine.id.as_str())).map(|c| c.saved.id.clone());
        let _ = forget_cloud_machine(row, machine.id).await;
    }
    reached
}

/// The new machine's server id once it is connected. A create can answer
/// before boat gives it an address, and a machine without one draws no row,
/// so the list is read until it has one.
async fn reach_new_machine(sandbox: &str) -> Result<String, String> {
    let deadline = tokio::time::Instant::now() + cloud::START;
    let id = loop {
        sync_cloud().await?;
        let found = conns().iter().find(|c| c.saved.cloud.as_deref() == Some(sandbox)).map(|c| c.saved.id.clone());
        match found {
            Some(id) => break id,
            None if tokio::time::Instant::now() < deadline => tokio::time::sleep(Duration::from_secs(2)).await,
            None => return Err("Dray Cloud started a machine but never gave it an address.".into()),
        }
    };
    wake(id.clone(), true).await?;
    Ok(id)
}

/// Deletes a task's machine once nothing on it is wanted, and forgets it here:
/// its row, token, kept lists and kept transcripts.
#[cfg_attr(feature = "desktop", tauri::command)]
pub async fn drop_cloud_machine(id: String) -> Result<(), String> {
    // Every cloud bot shares one machine, and it goes only with the plan. A
    // settle leaves it holding no live session just as it does a task's, which
    // read as done and deleted it with every agent's sign-in on it.
    if conns().iter().any(|c| c.saved.id == id && c.saved.cloud_bot) {
        return Ok(());
    }
    // Another server's Boat machine is that server's to delete; its share list
    // then drops this connection.
    let relayed = conns().iter().find(|c| c.saved.id == id).and_then(|c| c.via.clone()).filter(|v| v.byo);
    if let Some(via) = relayed {
        server_invoke(via.parent, "boat_drop".into(), json!({ "id": via.machine }), None)
            .await
            .map_err(|e| e.as_str().map_or_else(|| e.to_string(), str::to_string))?;
        return Ok(());
    }
    let byo = conns().iter().find(|c| c.saved.id == id).and_then(|c| c.saved.byo.clone());
    if let Some(sandbox) = byo {
        crate::byo_boat::delete(&sandbox).await?;
        let provider = crate::byo_boat::sandbox::Provider::of_byo(&sandbox).0.metric();
        crate::analytics::track("feature_used", json!({ "feature": "byo_boat_machine_dropped", "provider": provider }));
        return forget_cloud_machine(Some(id), sandbox).await;
    }
    let sandbox = conns()
        .iter()
        .find(|c| c.saved.id == id)
        .and_then(|c| c.saved.cloud.clone())
        .ok_or("That is not a Dray Cloud machine.")?;
    cloud::delete(&sandbox).await.map_err(|e| cloud_sentence(&e))?;
    crate::analytics::track("feature_used", json!({ "feature": "cloud_machine_dropped" }));
    forget_cloud_machine(Some(id), sandbox).await
}

/// Forgets a deleted machine, and keeps a listing that still names it from
/// bringing its row back.
async fn forget_cloud_machine(id: Option<String>, sandbox: String) -> Result<(), String> {
    {
        let _one = CLOUD_SYNC.lock().await;
        CLOUD_GENERATION.fetch_add(1, Ordering::SeqCst);
        CLOUD_DROPPED.lock().unwrap_or_else(|e| e.into_inner()).push(sandbox);
    }
    let Some(id) = id else { return Ok(()) };
    forget_transcripts(&id).await;
    remove_server(id).await
}

/// Where a cloud task's transcript is kept, so it opens while its machine is
/// stopped. `None` for an id that could not be a file name.
async fn transcript_path(server: &str, session: &str) -> Option<std::path::PathBuf> {
    file_safe(session).then_some(())?;
    Some(transcripts_dir(server).await?.join(format!("{session}.json")))
}

async fn transcripts_dir(server: &str) -> Option<std::path::PathBuf> {
    (file_safe(server) && server != LOCAL).then_some(())?;
    Some(store::app_subdir("cloud-transcripts").await.ok()?.join(server))
}

fn file_safe(name: &str) -> bool {
    !name.is_empty() && name.chars().all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
}

async fn forget_transcripts(server: &str) {
    if let Some(dir) = transcripts_dir(server).await {
        let _ = tokio::fs::remove_dir_all(dir).await;
    }
}

/// Keeps a cloud or Boat task's transcript as last seen. Refused for any other
/// server, whose transcripts its own disk holds.
#[cfg_attr(feature = "desktop", tauri::command)]
pub async fn save_cloud_transcript(server: String, session_id: String, snapshot: Value) -> Result<(), String> {
    if !conns().iter().any(|c| c.saved.id == server && c.task_machine()) {
        return Err(format!("{server} is not a task's machine"));
    }
    let path = transcript_path(&server, &session_id).await.ok_or("no transcript file for that session")?;
    if let Some(dir) = path.parent() {
        tokio::fs::create_dir_all(dir).await.map_err(|e| e.to_string())?;
    }
    store::write_atomic(&path, snapshot.to_string()).await.map_err(|e| e.to_string())
}

/// A cloud task's kept transcript, or `None` where none was kept.
#[cfg_attr(feature = "desktop", tauri::command)]
pub async fn cloud_transcript(server: String, session_id: String) -> Option<Value> {
    let path = transcript_path(&server, &session_id).await?;
    serde_json::from_str(&tokio::fs::read_to_string(path).await.ok()?).ok()
}

/// Retries a saved tunnel address until it answers, with `ssh` left alone: a
/// refused key tried every few seconds is what fail2ban bans. A server coming
/// back attaches its tunnel well after it starts — measured at 7s from a clean
/// stop, 66s to 183s where the old machine vanished with its session open —
/// so one failed try says little.
async fn wait_for_address(
    url: &str,
    token: &str,
    backoff: &mut Duration,
    back: &mut tokio::sync::watch::Receiver<u64>,
) -> (Socket, Welcome) {
    loop {
        pause(MAX_BACKOFF, backoff, back).await;
        if let Ok(admitted) = admit(url, token).await {
            return admitted;
        }
    }
}

/// Keeps an SSH server's tunnel address beside its login, with the token the
/// login read, so the next connect can go by tunnel where SSH cannot. No
/// tunnel up there forgets both: a stale address would only ever fail. One
/// still attaching forgets neither, or a login landing just after a restart
/// leaves nothing to fall back on when the host key next changes (#781).
async fn remember_address(id: &str, address: Option<&str>, coming: bool, token: &str) {
    let (url, moved) = {
        let mut list = conns();
        let Some(conn) = list.iter_mut().find(|c| c.saved.id == id) else { return };
        let url = address_to_keep(&conn.saved.url, address, coming);
        let moved = conn.saved.url != url;
        conn.saved.url = url.clone();
        (url, moved)
    };
    let stored = (!url.is_empty()).then_some(token);
    if crate::issues::credential(&credential_name(id)).await.as_deref() != stored {
        let _ = crate::issues::set_credential(&credential_name(id), stored).await;
    }
    if moved {
        let _ = save().await;
    }
}

/// The address to save after a login: what it read, or `saved` while the
/// tunnel it found no address for is still attaching.
fn address_to_keep(saved: &str, address: Option<&str>, coming: bool) -> String {
    match address {
        None if coming => saved.to_string(),
        _ => address.and_then(|a| normalize(a).ok()).unwrap_or_default(),
    }
}

/// Whether a Cloudflare quick tunnel's address is one Cloudflare no longer
/// serves — rather than this Mac being offline, or the server behind a live
/// address being down. Servers tunnelled that way before #518, which come back
/// under an OpenTunnel address once updated. Measured: a stopped tunnel's
/// host answers 530 while its DNS lingers, then stops resolving at all; a live
/// tunnel with nothing behind it answers 502.
async fn tunnel_gone(url: &str) -> bool {
    // The host alone, or a port or a trailing slash fails the suffix check.
    let host = reqwest::Url::parse(url).ok().filter(|u| u.scheme() == "wss").and_then(|u| u.host_str().map(str::to_owned));
    let Some(host) = host.filter(|h| h.ends_with(".trycloudflare.com")) else {
        return false;
    };
    let probe = crate::http().get(format!("https://{host}/")).timeout(ADMIT).send().await;
    match probe {
        Ok(answer) => answer.status().as_u16() == 530,
        // Unresolvable, while Cloudflare's own name resolves: the address,
        // not the network.
        Err(e) if e.is_connect() => {
            tokio::net::lookup_host((host.as_str(), 443)).await.is_err()
                && tokio::net::lookup_host(("trycloudflare.com", 443)).await.is_ok()
        }
        Err(_) => false,
    }
}

/// A wait counted in steps, each timed from when the last was seen to end. A
/// process frozen or starved for all of one has spent a step, not the wait, and
/// what arrived meanwhile is still there to read.
struct Patience {
    step: Duration,
    left: u32,
    until: tokio::time::Instant,
}

impl Patience {
    const STEPS: u32 = 5;

    fn of(whole: Duration) -> Self {
        let step = whole / Self::STEPS;
        Self { step, left: Self::STEPS, until: tokio::time::Instant::now() + step }
    }

    /// Ends a step, answering whether it was the last.
    fn spent(&mut self) -> bool {
        self.left -= 1;
        self.until = tokio::time::Instant::now() + self.step;
        self.left == 0
    }
}

/// Why [`serve`] let a connection go.
#[derive(Debug, PartialEq)]
enum Ended {
    /// By either end, or by an error on the way.
    Closed,
    /// Nothing heard for [`SILENCE`].
    Silent,
    /// Dead under a network that moved.
    Moved,
}

async fn serve(id: &str, ws: Socket) -> Ended {
    let mut back = crate::network::back();
    let line = ws.get_ref().get_ref().line();
    let poke = std::sync::Arc::new(tokio::sync::Notify::new());
    let (mut write, mut read) = ws.split();
    let (outgoing, mut frames) = mpsc::unbounded_channel::<String>();
    {
        let mut list = conns();
        let Some(conn) = list.iter_mut().find(|c| c.saved.id == id) else {
            return Ended::Closed;
        };
        conn.outgoing = Some(outgoing.clone());
        conn.status = ServerStatus::Connected;
        conn.stage = None;
        conn.error = None;
        conn.fix = None;
    }
    // Any other client on the core says this over its own calls.
    #[cfg(feature = "desktop")]
    crate::page_batch::connected(id, &outgoing);
    announce();
    // This Mac's server relays the list this app already connects to, and a
    // relayed machine's own list is two hops away.
    let follows = id != LOCAL && conns().iter().any(|c| c.saved.id == id && c.via.is_none());
    if follows {
        tokio::spawn(read_shares(id.to_string()));
    }
    // This Mac's server is loopback, which cannot die silently.
    let remote = id != LOCAL;
    if remote {
        tokio::spawn(collect_held(id.to_string(), outgoing.downgrade()));
    }
    drop(outgoing);
    let poked = poke.clone();
    let writer = tokio::spawn(async move {
        let mut ping = tokio::time::interval(PING);
        loop {
            let message = tokio::select! {
                frame = frames.recv() => match frame {
                    Some(frame) => Message::text(frame),
                    None => break,
                },
                _ = ping.tick(), if remote => Message::Ping(Default::default()),
                _ = poked.notified() => Message::Ping(Default::default()),
            };
            if write.send(message).await.is_err() {
                break;
            }
        }
        write.close().await.ok();
    });
    let mut silence = Patience::of(SILENCE);
    // How long is left to hear from it, and what had been when it was asked.
    let mut probe: Option<(Patience, u64)> = None;
    let ended = loop {
        let message = tokio::select! {
            // Read first: an answer already here counts, however late the look.
            biased;
            message = read.next() => match message {
                Some(Ok(message)) => message,
                _ => break Ended::Closed,
            },
            // Not while a probe is out, which asks the same and sooner.
            _ = tokio::time::sleep_until(silence.until), if remote && probe.is_none() => {
                if silence.spent() {
                    break Ended::Silent;
                }
                continue;
            }
            // The network moved, or the machine woke, and the connection may
            // have died of it without a word. A healthy one only gets a ping.
            Ok(()) = back.changed(), if remote => {
                if line.severed() {
                    break Ended::Moved;
                }
                // One still unanswered keeps its deadline, or a network moving
                // every few seconds would put it off for good.
                let so_far = line.heard();
                if probe.as_ref().is_none_or(|(_, before)| *before != so_far) {
                    let wait = if line.sees_acks() { PROBE } else { PROBE_BLIND };
                    probe = Some((Patience::of(wait), so_far));
                }
                poke.notify_one();
                continue;
            }
            _ = crate::relay::sleep_until_some(probe.as_ref().map(|(wait, _)| wait.until)) => {
                match &mut probe {
                    Some((wait, before)) if line.heard() == *before => {
                        if wait.spent() {
                            break Ended::Moved;
                        }
                    }
                    _ => probe = None,
                }
                continue;
            }
        };
        silence = Patience::of(SILENCE);
        if matches!(message, Message::Close(_)) {
            break Ended::Closed;
        }
        let binary = matches!(message, Message::Binary(_));
        let Some(text) = crate::serve::frame_in(message) else {
            // A frame that will not inflate within the cap is a broken or
            // hostile server, not one to keep reading from.
            if binary {
                break Ended::Closed;
            }
            continue;
        };
        // An app that isn't Tauri's hears its own machine's tasks on a line of its own,
        // and dropped each of these once read: hundreds a second with a bot at work.
        #[cfg(not(feature = "desktop"))]
        if id == LOCAL && text.starts_with(r#"{"event":"agent_event","#) {
            continue;
        }
        let Ok(mut frame) = serde_json::from_str::<Value>(&text) else {
            continue;
        };
        // The server calling back into the app, which only its own may.
        if let (Some(call), true) = (frame.get("call").and_then(Value::as_u64), id == LOCAL) {
            let outgoing = conns().iter().find(|c| c.saved.id == id).and_then(|c| c.outgoing.clone());
            let (cmd, args) = (frame["cmd"].as_str().unwrap_or_default().to_string(), frame["args"].clone());
            tokio::spawn(async move {
                let reply = match answer_host(&cmd, args).await {
                    Ok(ok) => json!({ "reply": call, "ok": ok }),
                    Err(err) => json!({ "reply": call, "err": err }),
                };
                if let Some(outgoing) = outgoing {
                    let _ = outgoing.send(reply.to_string());
                }
            });
        } else if let Some(call) = frame.get("id").and_then(Value::as_u64) {
            let reply = match frame.get("err") {
                Some(err) => Err(err.clone()),
                None => Ok(frame.get("ok").cloned().unwrap_or(Value::Null)),
            };
            let waiter = conns()
                .iter_mut()
                .find(|c| c.saved.id == id)
                .and_then(|c| c.pending.remove(&call));
            if let Some(waiter) = waiter {
                let _ = waiter.send(reply);
            }
        } else if let (Some(Value::String(event)), Some(sink)) = (frame.get_mut("event").map(Value::take), SINK.get()) {
            // Heard as any client, since the `reload_servers` call reaches the
            // host alone and this app may not be it (#1629).
            if id == LOCAL && event == crate::machines::SERVERS_WRITTEN {
                tokio::spawn(reload());
            }
            // Listed at once rather than within `CLOUD_READ`: Settings reads
            // the plan on a sign-in, and a plan whose machine isn't listed yet
            // reads as one never made.
            if id == LOCAL && event == crate::dray_account::CHANGED {
                tokio::spawn(sync_cloud());
            }
            let payload = frame["payload"].take();
            if follows && event == "machines_shared" {
                follow(id, &payload);
            }
            #[cfg(feature = "desktop")]
            {
                let channel = event.starts_with("terminal_").then(|| TERMINAL_EVENTS.lock().unwrap().clone()).flatten();
                match channel {
                    Some(channel) => drop(channel.send(json!({ "server": id, "event": event, "payload": payload }))),
                    None => crate::page_batch::send(sink, id, &event, payload),
                }
            }
            #[cfg(not(feature = "desktop"))]
            let _ = sink.emit("server_event", json!({ "server": id, "event": event, "payload": payload }));
        }
    };
    writer.abort();
    ended
}

/// Every other machine's server connected now, by id, with the channel its
/// socket's frames go down. A new socket is a new channel.
pub(crate) fn connected_remotes() -> Vec<(String, mpsc::UnboundedSender<String>)> {
    connected().into_iter().filter(|(id, _)| id != LOCAL).collect()
}

/// The same with This Mac's own server among them.
pub(crate) fn connected() -> Vec<(String, mpsc::UnboundedSender<String>)> {
    conns().iter().filter_map(|c| Some((c.saved.id.clone(), c.outgoing.clone()?))).collect()
}

/// A call no one waits on: its reply finds no pending entry and is dropped.
pub(crate) fn unanswered_call(cmd: &str, args: Value) -> String {
    json!({ "id": NEXT_CALL.fetch_add(1, Ordering::Relaxed), "cmd": cmd, "args": args }).to_string()
}

#[cfg_attr(feature = "desktop", tauri::command)]
pub fn list_servers() -> Vec<ServerInfo> {
    snapshot()
}

/// The adds a Cancel can still reach, by the ticket their dialog minted.
/// Keyed rather than one signal for them all: `dray machine add` runs these
/// same functions, and a Cancel in Settings must not stop an add it never
/// started. An add with no ticket is in here under no name and cannot be woken.
static ADDING: LazyLock<Mutex<HashMap<String, Arc<tokio::sync::Notify>>>> = LazyLock::new(Default::default);

/// One add's place in [`ADDING`], held for as long as the add runs.
struct Cancellable {
    ticket: Option<String>,
    woken: Arc<tokio::sync::Notify>,
}

impl Cancellable {
    fn new(ticket: Option<String>) -> Self {
        let woken = Arc::new(tokio::sync::Notify::new());
        if let Some(ticket) = &ticket {
            ADDING.lock().unwrap_or_else(|e| e.into_inner()).insert(ticket.clone(), woken.clone());
        }
        Self { ticket, woken }
    }
}

impl Drop for Cancellable {
    fn drop(&mut self) {
        if let Some(ticket) = &self.ticket {
            ADDING.lock().unwrap_or_else(|e| e.into_inner()).remove(ticket);
        }
    }
}

/// What a cancelled add answers. The dialog that asked is gone by then, so
/// nobody reads it; it only has to be an error, so nothing is saved.
const CANCELLED: &str = "cancelled";

/// Stops an Add server that is still connecting: the login, the server start
/// and the admit are dropped where they stand, which kills the `ssh` they ran
/// over. Closing the dialog used to leave all of it running, so the server
/// turned up in the list a minute later, or its failure opened the install
/// dialog over whatever the reader had moved on to. Past the connect there is
/// nothing left to wait on, so a cancel landing after it finds the server added.
///
/// `notify_one`, which keeps the wake for an add that has not started waiting
/// yet: a Cancel pressed in the same moment as Add is still a Cancel.
#[cfg_attr(feature = "desktop", tauri::command)]
pub fn cancel_add_server(ticket: String) {
    if let Some(woken) = ADDING.lock().unwrap_or_else(|e| e.into_inner()).get(&ticket) {
        woken.notify_one();
    }
}

/// Adds a server once it has admitted the token, so a typo is refused here
/// rather than saved as a row that never connects. An address already on the
/// list is updated in place, which is how a reader reconnects after rotating
/// the server's token.
#[cfg_attr(feature = "desktop", tauri::command)]
pub async fn add_server(url: String, token: String, name: Option<String>, ticket: Option<String>) -> Result<ServerInfo, String> {
    let cancel = Cancellable::new(ticket);
    let url = normalize(&url)?;
    let token = token.trim().to_string();
    if token.is_empty() {
        return Err("a token is required — it is in the server's serve-token file".into());
    }
    let existing = conns().iter().find(|c| c.saved.url == url).map(|c| c.saved.id.clone());
    // A re-add is how a token is rotated, and its name field is usually left
    // blank: the row keeps the name it has rather than falling back to the
    // host, which `dray --machine <name>` would then stop finding.
    let kept = conns().iter().find(|c| c.saved.url == url).map(|c| c.saved.name.clone());
    let name = name
        .map(|n| n.trim().to_string())
        .filter(|n| !n.is_empty())
        .or(kept)
        .unwrap_or_else(|| default_name(&url));
    refuse_taken(&conns(), &name, existing.as_deref())?;
    tokio::select! {
        admitted = admit(&url, &token) => {
            admitted?.0.close(None).await.ok();
        }
        _ = cancel.woken.notified() => return Err(CANCELLED.into()),
    }

    let id = existing.clone().unwrap_or_else(|| uuid::Uuid::new_v4().simple().to_string()[..8].to_string());
    crate::issues::set_credential(&credential_name(&id), Some(&token)).await?;

    let placed = {
        let mut list = conns();
        // Again under the lock: the admit above awaits, and another add may
        // have taken the name, or saved this address, meanwhile.
        let raced = existing.is_none() && list.iter().any(|c| c.saved.url == url);
        let free = match raced {
            true => Err(format!("{url} was added while this was connecting")),
            false => refuse_taken(&list, &name, Some(&id)),
        };
        free.map(|()| {
            if let Some(conn) = list.iter_mut().find(|c| c.saved.id == id) {
                conn.saved.name = name;
                conn.restart();
            } else {
                list.push(Conn::new(Saved { id: id.clone(), name, url, ssh: None, off: false, beta: false, ignored: None, boat: None, cloud: None, cloud_bot: false, byo: None, os: None, unknown: Default::default() }));
            }
            retire_twins(&mut list, &token);
        })
    };
    if let Err(e) = placed {
        // A new machine's token has no row to be removed from, so it goes now.
        if existing.is_none() {
            crate::issues::set_credential(&credential_name(&id), None).await.ok();
        }
        return Err(e);
    }
    save().await?;
    announce();
    crate::analytics::track("feature_used", json!({ "feature": "server_added", "via": "address" }));
    let added = conns().iter().find(|c| c.saved.id == id).map(info);
    added.ok_or_else(|| "the server was removed while it was being added".into())
}

/// Points a server added by address at a new one, keeping its token: what a
/// quick tunnel restarting asks of the reader. Admitted before it is saved,
/// like an add.
#[cfg_attr(feature = "desktop", tauri::command)]
pub async fn set_server_address(id: String, url: String) -> Result<(), String> {
    let url = normalize(&url)?;
    let token = crate::issues::credential(&credential_name(&id)).await.unwrap_or_default();
    admit(&url, &token).await?.0.close(None).await.ok();
    // [`save`] leaves a task machine's address as the file has it.
    let byo = conns().iter().find(|c| c.saved.id == id).and_then(|c| c.saved.byo.clone());
    if let Some(mark) = byo {
        crate::machines::move_byo(&mark, &url).await?;
    }
    {
        let mut list = conns();
        let conn = list.iter_mut().find(|c| c.saved.id == id).ok_or("no such server")?;
        let was_default = conn.saved.name == conn.saved.unnamed();
        conn.saved.url = url;
        // A name nobody picked was the old address's host; it follows.
        if was_default {
            conn.saved.name = conn.saved.unnamed();
        }
        conn.saved.off = false;
        conn.restart();
    }
    announce();
    save().await
}

/// A name is how `dray --machine <name>` picks one server, so two may not
/// share it. `except` is the server being renamed or re-added, which may keep
/// its own.
fn refuse_taken(list: &[Conn], name: &str, except: Option<&str>) -> Result<(), String> {
    // A relayed machine is named by its own server, and drawn in no list here.
    let taken = |c: &Conn| c.saved.id != LOCAL && c.via.is_none() && Some(c.saved.id.as_str()) != except && c.saved.name == name;
    match list.iter().any(taken) {
        true => Err(format!("another server is already named {name} — pick another name")),
        false => Ok(()),
    }
}

/// Forgets a server and its token. Its agents keep running there; only this
/// app stops listening.
#[cfg_attr(feature = "desktop", tauri::command)]
pub async fn remove_server(id: String) -> Result<(), String> {
    let (removed, relayed) = {
        let mut list = conns();
        let at = list.iter().position(|c| c.saved.id == id && c.via.is_none());
        let removed = at.map(|at| list.remove(at));
        (removed, prune(&mut list))
    };
    let Some(conn) = removed else {
        return Ok(());
    };
    if let Some(task) = conn.task {
        task.abort();
    }
    save().await?;
    crate::issues::set_credential(&credential_name(&id), None).await?;
    for gone in std::iter::once(id.clone()).chain(relayed) {
        forget_cache(&gone).await;
    }
    announce();
    Ok(())
}

/// Titles of a server's tasks that still look unfinished, for Remove's
/// confirm: what `dray machine rm` warns about, from the same kept list.
#[cfg_attr(feature = "desktop", tauri::command)]
pub async fn server_unfinished(id: String) -> Vec<String> {
    crate::machines::unfinished(&id).await
}

/// Where a remote's last known sessions and projects are kept, so its rows
/// outlive the app while it cannot be reached (#871). The frontend owns the
/// shape; this only files it. `None` for an id that could not be a file name.
async fn cache_path(id: &str) -> Option<std::path::PathBuf> {
    let safe = !id.is_empty() && id != LOCAL && id.chars().all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_');
    let dir = store::app_subdir("server-cache").await.ok()?;
    safe.then(|| dir.join(format!("{id}.json")))
}

/// Every path that drops a server or a relayed machine comes through here, so
/// a relayed one is forgotten (`relayed.json`) along with its rows, and a
/// task's machine with its kept transcripts: a Boat machine another server
/// made goes when that server stops listing it.
async fn forget_cache(id: &str) {
    if let Some(path) = cache_path(id).await {
        let _ = tokio::fs::remove_file(path).await;
    }
    forget_transcripts(id).await;
    if id.starts_with("via-") {
        edit_met_relayed(|list| list.retain(|m| relayed_id(&m.parent, &m.machine) != id)).await;
    }
}

/// A relayed machine that welcomed this app as itself, not a twin (#1942). A
/// relayed connection is otherwise rebuilt only from its parent's share list
/// and hidden until it welcomes us, so one down at launch drew no rows at all,
/// and `server_caches` deleted the rows it had kept. Kept per home, beside
/// `server-cache`; the parent's share list still decides when it goes.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
struct MetRelayed {
    parent: String,
    machine: String,
    name: String,
    welcome: Welcome,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    byo: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    provider: Option<Provider>,
}

static MET_RELAYED: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

async fn met_relayed_path() -> Option<std::path::PathBuf> {
    store::get_home_app_dir().await.ok().map(|dir| dir.join("relayed.json"))
}

async fn met_relayed() -> Vec<MetRelayed> {
    let Some(path) = met_relayed_path().await else { return Vec::new() };
    store::read_json(&path).await.unwrap_or_default()
}

/// Rewrites `relayed.json` through `change`, only where it moved.
async fn edit_met_relayed(change: impl FnOnce(&mut Vec<MetRelayed>)) {
    let _guard = MET_RELAYED.lock().await;
    let Some(path) = met_relayed_path().await else { return };
    let mut list: Vec<MetRelayed> = store::read_json(&path).await.unwrap_or_default();
    let before = list.clone();
    change(&mut list);
    if list == before {
        return;
    }
    let written = async { store::write_atomic(&path, serde_json::to_string_pretty(&list)?).await };
    if let Err(e) = written.await {
        eprintln!("[relayed write err] {e:#}");
    }
}

/// Notes that relayed machine `id` welcomed this app as `welcome`.
async fn remember_relayed(id: &str, welcome: &Welcome) {
    let Some((via, name)) = conns().iter().find(|c| c.saved.id == id).and_then(|c| Some((c.via.clone()?, c.saved.name.clone()))) else {
        return;
    };
    let met = MetRelayed { parent: via.parent, machine: via.machine, name, welcome: welcome.clone(), byo: via.byo, provider: via.provider };
    edit_met_relayed(|list| {
        list.retain(|m| relayed_id(&m.parent, &m.machine) != id);
        list.push(met);
    })
    .await;
}

/// The relayed machines met before, to open at launch: each shown at once
/// from what it last said, so its kept rows stand in while it or its parent is
/// down. A parent no longer listed, or a machine since added directly (a
/// twin), is skipped.
async fn relayed_at_start() -> Vec<MetRelayed> {
    let parents: Vec<String> = conns().iter().filter(|c| c.via.is_none() && !c.saved.off).map(|c| c.saved.id.clone()).collect();
    let mut out = Vec::new();
    for met in met_relayed().await {
        if parents.contains(&met.parent) && !is_twin(&met.welcome).await {
            out.push(met);
        }
    }
    out
}

/// Keeps `cache` as `server`'s last known lists. A server no longer on the
/// list is refused, or a write racing its removal would bring the file back.
#[cfg_attr(feature = "desktop", tauri::command)]
pub async fn save_server_cache(server: String, cache: Value) -> Result<(), String> {
    if !conns().iter().any(|c| c.saved.id == server) {
        return Err(format!("no server named {server}"));
    }
    let path = cache_path(&server).await.ok_or("no cache for that server")?;
    store::write_atomic(&path, cache.to_string()).await.map_err(|e| e.to_string())
}

/// Every saved remote's kept lists, by id. A file whose server is gone is
/// deleted on the way, which covers one removed by the CLI while the app was
/// closed, or a write that lost the race with `remove_server`.
///
/// Listed means `servers.json`, not the connections: the webview asks at
/// mount, which can beat `start` filling them, and judged against an empty
/// list every cache would go.
#[cfg_attr(feature = "desktop", tauri::command)]
pub async fn server_caches() -> HashMap<String, Value> {
    // A file that failed to read must not count as "all removed".
    let read = crate::machines::try_load().await;
    let prune = read.is_ok();
    let mut listed: Vec<String> = read.unwrap_or_default().into_iter().map(|s| s.id).collect();
    // A relayed machine is in no `servers.json`; its parent being there is
    // what keeps its rows (#1942).
    let relayed = met_relayed().await.into_iter().filter(|m| listed.contains(&m.parent));
    let relayed: Vec<String> = relayed.map(|m| relayed_id(&m.parent, &m.machine)).collect();
    listed.extend(relayed);
    let mut out = HashMap::new();
    let Ok(dir) = store::app_subdir("server-cache").await else { return out };
    let Ok(mut entries) = tokio::fs::read_dir(&dir).await else { return out };
    while let Ok(Some(entry)) = entries.next_entry().await {
        let path = entry.path();
        let Some(id) = path.file_name().and_then(|n| n.to_str()).and_then(|n| n.strip_suffix(".json")) else {
            continue;
        };
        if prune && !listed.iter().any(|l| l == id) {
            let _ = tokio::fs::remove_file(&path).await;
            continue;
        }
        if let Ok(body) = tokio::fs::read_to_string(&path).await {
            if let Ok(value) = serde_json::from_str::<Value>(&body) {
                out.insert(id.to_string(), value);
            }
        }
    }
    out
}

/// Adds a server from the line the reader logs in with. One whole connect runs
/// first — login, start the server if stopped, token, admit — and only a
/// server that admitted us is saved, the token form's own rule. Each step goes
/// out as `server_adding` so the dialog can say where it is.
#[cfg_attr(feature = "desktop", tauri::command)]
pub async fn add_ssh_server(line: String, name: Option<String>, ticket: Option<String>) -> Result<ServerInfo, ssh::Failure> {
    let cancel = Cancellable::new(ticket);
    let failed = |message: String| ssh::Failure { message, fix: None, permanent: true };
    let target = ssh::parse(&line).map_err(failed)?;
    // Kept on a re-add with the field blank, as the token form keeps it.
    let kept = conns().iter().find(|c| c.saved.ssh.as_ref() == Some(&target)).map(|c| c.saved.name.clone());
    let name = name
        .map(|n| n.trim().to_string())
        .filter(|n| !n.is_empty())
        .or(kept)
        .unwrap_or_else(|| target.host().to_string());
    let existing = conns().iter().find(|c| c.saved.ssh.as_ref() == Some(&target)).map(|c| c.saved.id.clone());
    refuse_taken(&conns(), &name, existing.as_deref()).map_err(failed)?;
    let connect = async {
        let tunnel = ssh::open(&target, |stage| {
            if let Some(sink) = SINK.get() {
                let _ = sink.emit("server_adding", stage);
            }
        })
        .await?;
        let url = format!("ws://127.0.0.1:{}", tunnel.port);
        match admit(&url, &tunnel.token).await {
            Ok((mut ws, _)) => drop(ws.close(None).await),
            Err(e) => return Err(failed(tunnel.said().unwrap_or(e))),
        }
        Ok(tunnel.token.clone())
    };
    let token = tokio::select! {
        connected = connect => connected?,
        _ = cancel.woken.notified() => return Err(failed(CANCELLED.into())),
    };

    let id = {
        let mut list = conns();
        // Again under the lock, for the token form's reason.
        let existing = list.iter().find(|c| c.saved.ssh.as_ref() == Some(&target)).map(|c| c.saved.id.clone());
        refuse_taken(&list, &name, existing.as_deref()).map_err(failed)?;
        let id = if let Some(conn) = list.iter_mut().find(|c| c.saved.ssh.as_ref() == Some(&target)) {
            conn.saved.name = name;
            conn.saved.off = false;
            conn.restart();
            conn.saved.id.clone()
        } else {
            let id = uuid::Uuid::new_v4().simple().to_string()[..8].to_string();
            list.push(Conn::new(Saved { id: id.clone(), name, url: String::new(), ssh: Some(target), off: false, beta: false, ignored: None, boat: None, cloud: None, cloud_bot: false, byo: None, os: None, unknown: Default::default() }));
            id
        };
        retire_twins(&mut list, &token);
        id
    };
    save().await.map_err(failed)?;
    announce();
    crate::analytics::track("feature_used", json!({ "feature": "server_added", "via": "ssh" }));
    let added = conns().iter().find(|c| c.saved.id == id).map(info);
    added.ok_or_else(|| failed("the server was removed while it was being added".into()))
}

/// What a server with no Dray on it already has, for the install dialog.
#[cfg_attr(feature = "desktop", tauri::command)]
pub async fn survey_server(line: String) -> Result<ssh::Survey, ssh::Failure> {
    let target = ssh::parse(&line).map_err(|message| ssh::Failure { message, fix: None, permanent: true })?;
    ssh::survey(&target).await
}

/// Installs Dray and the picked tools on a server and starts it there. Its
/// output streams as `server_installing`, keyed by the line, so a dialog
/// closed meanwhile simply stops listening.
#[cfg_attr(feature = "desktop", tauri::command)]
pub async fn install_on_server(line: String, picks: Vec<String>) -> Result<(), ssh::Failure> {
    let target = ssh::parse(&line).map_err(|message| ssh::Failure { message, fix: None, permanent: true })?;
    ssh::install(&target, &picks, |text| {
        if let Some(sink) = SINK.get() {
            let _ = sink.emit("server_installing", json!({ "line": line, "text": text }));
        }
    })
    .await
}

/// Renames a server; an empty name puts back the default, its host. The id is
/// what everything keys on, so nothing else moves.
#[cfg_attr(feature = "desktop", tauri::command)]
pub async fn rename_server(id: String, name: String) -> Result<(), String> {
    {
        let mut list = conns();
        let saved = &list.iter().find(|c| c.saved.id == id).ok_or("no such server")?.saved;
        let name = Some(name.trim()).filter(|n| !n.is_empty()).map(str::to_string).unwrap_or_else(|| saved.unnamed());
        refuse_taken(&list, &name, Some(&id))?;
        list.iter_mut().find(|c| c.saved.id == id).expect("found above").saved.name = name;
    }
    save().await?;
    announce();
    Ok(())
}

/// Turns a server's connection off or back on. Off keeps the row, its name and
/// its token; the app simply stops connecting. On, for a server already on, is
/// Try again: a parked row reconnects, a backoff is skipped.
#[cfg_attr(feature = "desktop", tauri::command)]
pub async fn set_server_on(id: String, on: bool) -> Result<(), String> {
    {
        let mut list = conns();
        let conn = list.iter_mut().find(|c| c.saved.id == id && (on || c.via.is_none())).ok_or("no such server")?;
        conn.saved.off = !on;
        conn.restart();
        // Its server's to list and turn off: here it is only tried again.
        if conn.via.is_some() {
            drop(list);
            announce();
            return Ok(());
        }
        // Turned back on, it lists its machines again once connected.
        prune(&mut list);
    }
    // The row moves now; the file can follow.
    announce();
    save().await
}

/// The reader said yes to `fingerprint` in the host-key dialog. `line` is the
/// SSH line, from the Add dialog or the row.
#[cfg_attr(feature = "desktop", tauri::command)]
pub async fn trust_host_key(line: String, fingerprint: String) -> Result<(), String> {
    ssh::trust(&ssh::parse(&line)?, &fingerprint).await
}

/// Sign in on a server: Terminal, already logged in to it, running the
/// agent's login. Same closed set `run_agent_login` takes, so nothing typed in
/// the webview reaches a shell. No `auth` is the composer's logged-out notice,
/// which names a harness alone and runs the login line it shows.
#[cfg_attr(feature = "desktop", tauri::command)]
pub async fn run_server_login(
    server: String,
    harness: crate::harness::Harness,
    provider: Option<String>,
    auth: Option<String>,
) -> Result<(), String> {
    let command = crate::accounts::login_command(harness, provider, auth.as_deref(), true)?;
    run_on_server(&server, &command).await
}

/// Sign `gh` in, on this Mac (`None`) or on a server, in Terminal the way
/// [`run_server_login`] signs in an agent. Takes no command: `gh` is not a
/// harness, and the line is fixed here.
#[cfg_attr(feature = "desktop", tauri::command)]
pub async fn run_gh_login(server: Option<String>) -> Result<(), String> {
    match server {
        Some(server) => run_on_server(&server, GH_LOGIN).await,
        None => crate::apps::run_in_terminal(GH_LOGIN, "").await,
    }
}

/// HTTPS and the browser flow named up front, so the only questions left are
/// the device code and whether git should use the token, which agents pushing
/// from a server want. A headless server cannot open the browser itself; gh
/// says so and prints the URL, which Terminal on this Mac makes clickable.
/// `workflow` beyond gh's defaults, or GitHub refuses an agent's push to CI
/// files.
const GH_LOGIN: &str = "gh auth login --hostname github.com --git-protocol https --web --scopes workflow";

async fn run_on_server(server: &str, command: &str) -> Result<(), String> {
    let target = conns()
        .iter()
        .find(|c| c.saved.id == server)
        .ok_or("no such server")?
        .saved
        .ssh
        .clone()
        .ok_or("This server was added by address, so there is no login to open. Run the command on it yourself.")?;
    crate::apps::run_in_terminal(&ssh::terminal_line(&target, command), "").await
}

/// Reopens every connection, so each server sends a fresh `live_state`. The
/// frontend calls this once its listeners exist: connections opened at setup
/// sent theirs to a webview that was not listening yet, and open cards ride
/// that frame alone.
///
/// This Mac's server is asked for the frame instead: the webview's first
/// reads are already waiting on that connection, and dropping it would fail
/// every one of them.
#[cfg_attr(feature = "desktop", tauri::command)]
pub fn reconnect_servers() {
    for conn in conns().iter_mut().filter(|c| c.saved.id != LOCAL) {
        conn.restart();
    }
    announce();
    tokio::spawn(async {
        let Ok(mut state) = server_invoke(LOCAL.into(), "live_state".into(), Value::Null, None).await else {
            return;
        };
        // Tells the webview this frame is the reply, which events can overtake,
        // and not a reconnect's own first frame, which nothing can.
        if let Some(state) = state.as_object_mut() {
            state.insert("reply".into(), Value::Bool(true));
        }
        if let Some(sink) = SINK.get() {
            let _ = sink.emit("server_event", json!({ "server": LOCAL, "event": "live_state", "payload": state }));
        }
        // The webview drops its previews on any `live_state`.
        #[cfg(feature = "desktop")]
        if let Some((_, socket)) = connected().into_iter().find(|(id, _)| id == LOCAL) {
            crate::page_batch::again(LOCAL, &socket);
        }
    });
}

/// Calls a cancel can reach, by the webview's ticket: server and call id.
static TICKETS: LazyLock<Mutex<HashMap<String, (String, u64)>>> = LazyLock::new(Default::default);

/// Cancels that arrived before their call. Capped, since a cancel for a call
/// already answered lands here too and nothing would ever take it out.
static EARLY_CANCELS: LazyLock<Mutex<std::collections::HashSet<String>>> = LazyLock::new(Default::default);

/// A call's place in [`TICKETS`], for as long as it is out.
struct Ticket(String);

impl Ticket {
    /// Registers the call, or answers `None` where its cancel came first. One
    /// lock over both, so a cancel lands either here or on the ticket, never
    /// between them. Taken before the frame goes out, so a cancel finding the
    /// ticket always finds the call's waiter too.
    fn claim(ticket: String, server: &str, call: u64) -> Option<Self> {
        let mut tickets = TICKETS.lock().unwrap_or_else(|e| e.into_inner());
        if EARLY_CANCELS.lock().unwrap_or_else(|e| e.into_inner()).remove(&ticket) {
            return None;
        }
        tickets.insert(ticket.clone(), (server.into(), call));
        Some(Self(ticket))
    }
}

impl Drop for Ticket {
    fn drop(&mut self) {
        TICKETS.lock().unwrap_or_else(|e| e.into_inner()).remove(&self.0);
    }
}

/// Takes every server's terminal events from here on, in place of the page's
/// last channel.
#[cfg(feature = "desktop")]
#[tauri::command]
pub fn terminal_events(channel: tauri::ipc::Channel<Value>) {
    *TERMINAL_EVENTS.lock().unwrap() = Some(channel);
}

/// Drops a `server_invoke` still out: its caller is answered `cancelled` now,
/// and the server is told to stop, which it does for reads alone (`CANCELLABLE`
/// in serve.rs). A hover's prefetch is the caller — a transcript the reader
/// moved away from is not worth the rest of its transfer. An unknown ticket
/// was answered already, or never sent, and is ignored.
#[cfg_attr(feature = "desktop", tauri::command)]
pub fn server_cancel(ticket: String) {
    let found = {
        let mut tickets = TICKETS.lock().unwrap_or_else(|e| e.into_inner());
        let found = tickets.remove(&ticket);
        if found.is_none() {
            // Two IPC calls are not ordered, so a cancel can beat its own
            // call here; `Ticket::claim` refuses that call when it lands.
            let mut early = EARLY_CANCELS.lock().unwrap_or_else(|e| e.into_inner());
            if early.len() >= 64 {
                early.clear();
            }
            early.insert(ticket);
        }
        found
    };
    let Some((server, call)) = found else {
        return;
    };
    let mut list = conns();
    let Some(conn) = list.iter_mut().find(|c| c.saved.id == server) else {
        return;
    };
    if let Some(waiter) = conn.pending.remove(&call) {
        let _ = waiter.send(Err(json!("cancelled")));
        if let Some(outgoing) = &conn.outgoing {
            let _ = outgoing.send(json!({ "cancel": call }).to_string());
        }
    }
}

/// Whether `url` carries a call in plain text across a network: `ws://` to a
/// host that is neither this machine nor a Tailscale peer, whose WireGuard
/// link is encrypted. An SSH tunnel's address is loopback.
fn in_the_clear(url: &str) -> bool {
    let Some(rest) = url.strip_prefix("ws://") else { return false };
    let authority = rest.split(['/', '?']).next().unwrap_or("");
    let host = match authority.strip_prefix('[') {
        Some(v6) => v6.split(']').next().unwrap_or(""),
        None => authority.rsplit_once(':').map_or(authority, |(host, _)| host),
    };
    if host.eq_ignore_ascii_case("localhost") || host.ends_with(".ts.net") {
        return false;
    }
    match host.parse::<std::net::IpAddr>() {
        Ok(std::net::IpAddr::V4(ip)) => !(ip.is_loopback() || (ip.octets()[0] == 100 && ip.octets()[1] & 0xC0 == 64)),
        Ok(std::net::IpAddr::V6(ip)) => !(ip.is_loopback() || ip.segments()[..3] == [0xfd7a, 0x115c, 0xa1e0]),
        Err(_) => true,
    }
}

/// `invoke` on a remote server: the same command, the same arguments, and the
/// answer or rejection as the server gave it.
#[cfg_attr(feature = "desktop", tauri::command)]
///
/// `ticket` names the call for [`server_cancel`].
pub async fn server_invoke(server: String, cmd: String, args: Value, ticket: Option<String>) -> Result<Value, Value> {
    // This Mac's server is down only while it starts or restarts — seconds —
    // and every screen reads it at launch, so a call waits for it rather
    // than failing into an error the reader sees for nothing.
    // ponytail: polled; a Notify on connect if the 100ms ever shows.
    if server == LOCAL {
        let deadline = tokio::time::Instant::now() + Duration::from_secs(20);
        while !conns().iter().any(|c| c.saved.id == LOCAL && c.outgoing.is_some())
            && tokio::time::Instant::now() < deadline
        {
            tokio::time::sleep(Duration::from_millis(100)).await;
        }
    }
    let counts = server != LOCAL && cmd == "send_msg";
    // The server skips both for this app, which reports them instead. Only
    // the webview reaches this command, so a send here is somebody pressing it.
    let created = (counts && args["isNewSession"] == true).then(|| args["sessionId"].as_str().map(str::to_string)).flatten();
    if counts {
        crate::analytics::active_day_from(Some(crate::analytics::Client::Desktop));
    }
    let counted = (server != LOCAL && matches!(cmd.as_str(), "send_msg" | "start_bot" | "boat_connect" | "sandbox_add" | "boat_disconnect"))
        .then(|| (cmd.clone(), args["cwd"].as_str().map(str::to_string)));
    let provider = crate::byo_boat::sandbox::Account::from_arg(args["provider"].as_str().map(str::to_string)).map(|a| a.provider).unwrap_or(Provider::Boat);
    let call = NEXT_CALL.fetch_add(1, Ordering::Relaxed);
    let (reply, answer) = oneshot::channel();
    let ticket = {
        let mut list = conns();
        let Some(conn) = list.iter_mut().find(|c| c.saved.id == server) else {
            return Err(json!(format!("no server named {server}")));
        };
        let Some(outgoing) = &conn.outgoing else {
            return Err(json!(format!("{} is not connected", conn.saved.name)));
        };
        if !args["passphrase"].is_null() && conn.live.as_ref().is_some_and(|(url, _)| in_the_clear(url)) {
            return Err(json!(format!(
                "{} is reached over an unencrypted address, so its vault passphrase can't be sent. Connect over SSH, Tailscale or Remote access.",
                conn.saved.name
            )));
        }
        let ticket = match ticket {
            Some(ticket) => match Ticket::claim(ticket, &server, call) {
                Some(claimed) => Some(claimed),
                None => return Err(json!("cancelled")),
            },
            None => None,
        };
        let frame = json!({ "id": call, "cmd": cmd, "args": args }).to_string();
        if outgoing.send(frame).is_err() {
            return Err(json!(format!("{} is not connected", conn.saved.name)));
        }
        conn.pending.insert(call, reply);
        ticket
    };
    let answer = answer
        .await
        .unwrap_or_else(|_| Err(json!("the connection closed before the server answered")));
    drop(ticket);
    if let Some((cmd, cwd)) = counted {
        crate::spawn(count_remote(server, cmd, cwd, provider, answer.clone(), created));
    }
    answer
}

/// How often a connected server is asked for the errors it held.
const HELD_EVERY: Duration = Duration::from_secs(10 * 60);

/// Takes the errors an external server held for want of a key of its own
/// and reports them under this install (#2240): on connect, then every
/// [`HELD_EVERY`] while this connection lasts. A server too old to hold any
/// answers `unknown command`, which is nothing to report.
async fn collect_held(id: String, outgoing: mpsc::WeakUnboundedSender<String>) {
    loop {
        let current = |weak: &mpsc::WeakUnboundedSender<String>| {
            let Some(ours) = weak.upgrade() else { return false };
            conns().iter().any(|c| c.saved.id == id && c.outgoing.as_ref().is_some_and(|o| o.same_channel(&ours)))
        };
        if !current(&outgoing) {
            return;
        }
        let machine = || {
            conns()
                .iter()
                .find(|c| c.saved.id == id)
                .map(|c| (c.met.as_ref().and_then(|met| met.os.clone()), c.saved.sandbox()))
                .unwrap_or_default()
        };
        if let Ok(Value::Array(held)) = server_invoke(id.clone(), "analytics_take_held".into(), json!({}), None).await {
            let (os, sandbox) = machine();
            crate::analytics::remote_errors(held, crate::analytics::Remote { os: os.as_deref(), sandbox });
        }
        // Usage it counted for want of a key, the same way: the sessions its
        // own clients and bots started, turns, and the days it was used.
        if let Ok(Value::Array(counted)) = server_invoke(id.clone(), "analytics_take_usage".into(), json!({}), None).await {
            let (os, sandbox) = machine();
            crate::analytics::remote_usage(counted, crate::analytics::Remote { os: os.as_deref(), sandbox });
        }
        // A day the app stays open past still goes out with no new turn to
        // carry it.
        crate::analytics::flush_remote_turns().await;
        tokio::time::sleep(HELD_EVERY).await;
    }
}

/// Counts what a call this app made to an external server did there, since
/// that server skips it for this app. Spawned: telling a bot's chat apart is
/// another round trip, and the webview waits on the answer, not on this.
///
/// A created session answers with its snapshot, `null` otherwise. One the
/// server wrote in a shape this build cannot read goes uncounted.
async fn count_remote(server: String, cmd: String, cwd: Option<String>, provider: Provider, answer: Result<Value, Value>, created: Option<String>) {
    let machine = || {
        conns()
            .iter()
            .find(|c| c.saved.id == server)
            .map(|c| (c.met.as_ref().and_then(|met| met.os.clone()), c.saved.sandbox()))
            .unwrap_or_default()
    };
    let started = |item: &store::SessionIndexItem, bot: bool| {
        let (os, sandbox) = machine();
        crate::analytics::remote_session_started(
            item,
            crate::analytics::Remote { os: os.as_deref(), sandbox },
            bot,
            false,
            Some(crate::analytics::Client::Desktop),
        );
    };
    if matches!(cmd.as_str(), "boat_connect" | "sandbox_add" | "boat_disconnect") {
        crate::byo_boat::count_connection(&cmd, provider, answer.as_ref().map(drop).map_err(|e| e.as_str().unwrap_or_default()));
        return;
    }
    if cmd == "start_bot" {
        if let Some(item) = answer.ok().and_then(|ok| store::SessionIndexItem::deserialize(&ok).ok()) {
            crate::analytics::bot_created(Some(item.harness), "app");
            started(&item, true);
        }
        return;
    }
    let to_bot = match &cwd {
        Some(cwd) => runs_in_bot_folder(&server, cwd).await,
        None => false,
    };
    if to_bot && answer.is_ok() {
        crate::analytics::feature_used("bot_message");
    }
    let Some(id) = created else { return };
    let item = match &answer {
        Ok(ok) => store::SessionIndexItem::deserialize(&ok["snapshot"]).ok(),
        // The row is written before the spawn, so a create failing after
        // it still started a session — the rule the local count follows.
        Err(_) => invoke_from_spawn(server.clone(), "session_index_item", json!({ "sessionId": id }))
            .await
            .ok()
            .and_then(|row| store::SessionIndexItem::deserialize(&row).ok()),
    };
    if let Some(item) = item {
        started(&item, to_bot);
    }
}

/// [`server_invoke`] typed as `Send` outright: [`count_remote`] is spawned
/// from inside it, and the compiler cannot prove a future `Send` through that
/// cycle.
fn invoke_from_spawn(
    server: String,
    cmd: &str,
    args: Value,
) -> std::pin::Pin<Box<dyn std::future::Future<Output = Result<Value, Value>> + Send>> {
    Box::pin(server_invoke(server, cmd.into(), args, None))
}

/// Whether `cwd` is one of `server`'s bot folders. A server too old to have
/// bots answers `unknown command`, which reads as no.
async fn runs_in_bot_folder(server: &str, cwd: &str) -> bool {
    let Ok(bots) = invoke_from_spawn(server.into(), "list_bots", json!({})).await else {
        return false;
    };
    bots.as_array()
        .is_some_and(|bots| bots.iter().any(|b| b["path"].as_str().is_some_and(|p| crate::bots::same_folder(p, cwd))))
}

/// Asks `server` to update itself on its own channel. Answers `"restarting"` —
/// marked on the row at once, since nothing else will say so until the
/// restart — or `"current"`, where the channel had nothing newer.
#[cfg_attr(feature = "desktop", tauri::command)]
pub async fn update_server(server: String) -> Result<String, String> {
    let beta = conns().iter().find(|c| c.saved.id == server).is_some_and(|c| c.saved.beta);
    let channel = if beta { "beta" } else { "stable" };
    let reply = server_invoke(server.clone(), "update_server".into(), json!({ "channel": channel }), None).await;
    let answer = match reply {
        Ok(answer) => answer.as_str().unwrap_or_default().to_string(),
        Err(err) => {
            let err = err.as_str().map_or_else(|| err.to_string(), str::to_owned);
            return Err(if err.starts_with("unknown command") {
                "This server is too old to update from the app. Update it once on the server: dray update, then restart it.".into()
            } else {
                err
            });
        }
    };
    if answer == "restarting" {
        if let Some(met) = conns().iter_mut().find(|c| c.saved.id == server).and_then(|c| c.met.as_mut()) {
            met.stale = true;
        }
        announce();
    }
    Ok(answer)
}

/// Restarts `server` now, stopping every turn running there.
#[cfg_attr(feature = "desktop", tauri::command)]
pub async fn restart_server_now(server: String) -> Result<(), String> {
    match server_invoke(server, "restart_now".into(), Value::Null, None).await {
        Ok(_) => Ok(()),
        Err(err) => Err(err.as_str().map_or_else(|| err.to_string(), str::to_owned)),
    }
}

/// The connected servers an app update offers to update beside itself: behind
/// on their own channel, and on beta where the app is, since a beta app's
/// release says nothing about the stable channel. Releases are read again
/// first, as the app's own release is usually what just came out. One from
/// before `update_server` is left to its row, which says how.
#[cfg_attr(feature = "desktop", tauri::command)]
pub async fn servers_behind(beta: bool) -> Vec<String> {
    // A failed read leaves the last one, which still answers.
    let _ = refresh_releases(Duration::from_secs(60)).await;
    conns()
        .iter()
        .filter(|c| c.saved.id != LOCAL && c.via.is_none() && c.status == ServerStatus::Connected && (c.saved.beta || !beta))
        .filter(|c| c.met.as_ref().is_some_and(|w| w.version.is_some() && !w.is_mac_app()) && latest(c).is_some())
        .map(|c| c.saved.id.clone())
        .collect()
}

/// Stops offering `version` on a server's row and in an app update.
#[cfg_attr(feature = "desktop", tauri::command)]
pub async fn ignore_server_update(id: String, version: String) -> Result<(), String> {
    {
        let mut list = conns();
        let conn = list.iter_mut().find(|c| c.saved.id == id).ok_or("no such server")?;
        conn.saved.ignored = Some(version);
    }
    announce();
    save().await
}

/// Reads the releases again now and answers the newer one out, or `None` for
/// up to date. Asked for by the reader, so an ignored release is offered again.
#[cfg_attr(feature = "desktop", tauri::command)]
pub async fn check_server_update(id: String) -> Result<Option<String>, String> {
    let unignored = {
        let mut list = conns();
        let conn = list.iter_mut().find(|c| c.saved.id == id).ok_or("no such server")?;
        conn.saved.ignored.take().is_some()
    };
    if unignored {
        save().await?;
    }
    announce();
    let read = refresh_releases(Duration::ZERO).await;
    let list = conns();
    let conn = list.iter().find(|c| c.saved.id == id);
    // A channel still unknown after a failed read is no answer, not "up to date".
    let app = conn.and_then(|c| c.met.as_ref()).is_some_and(Welcome::is_mac_app);
    if releases().newest(conn.is_some_and(|c| c.saved.beta), app).is_none() {
        read?;
    }
    Ok(conn.and_then(latest))
}

/// The newest Dray CLI release on a channel, read as a server row's is: what
/// Settings › Sandboxes measures a Boat base's Dray against.
#[cfg_attr(feature = "desktop", tauri::command)]
pub async fn latest_dray(beta: bool) -> Option<String> {
    let _ = refresh_releases(RELEASES_FRESH).await;
    releases().newest(beta, false).map(ToString::to_string)
}

/// Puts a server on beta or back on stable. Leaving beta keeps the build it
/// has until a stable release passes it.
#[cfg_attr(feature = "desktop", tauri::command)]
pub async fn set_server_beta(id: String, beta: bool) -> Result<(), String> {
    {
        let mut list = conns();
        let conn = list.iter_mut().find(|c| c.saved.id == id).ok_or("no such server")?;
        conn.saved.beta = beta;
    }
    announce();
    save().await
}

/// A local port carrying dev-server `port` on `server`, for the Mac's own
/// browser to open. One per port for the life of the connection, so clicking
/// the row again reuses it.
#[cfg_attr(feature = "desktop", tauri::command)]
pub async fn forward_port(server: String, port: u16) -> Result<u16, String> {
    let (target, live, name) = {
        let mut list = conns();
        let conn = list.iter_mut().find(|c| c.saved.id == server).ok_or("that server is no longer on the list")?;
        if let Some(open) = live_forward(conn, port) {
            return Ok(open);
        }
        if conn.status != ServerStatus::Connected {
            return Err(format!("{} is not connected", conn.saved.name));
        }
        // A pipe is opened on the server it reaches, which is the parent.
        if conn.via.is_some() {
            return Err(format!("{} is reached through another server, so its dev servers don't open here yet.", conn.saved.name));
        }
        (conn.saved.ssh.clone(), conn.live.clone(), conn.saved.name.clone())
    };
    let forward = match (target, live.clone()) {
        (Some(target), _) => Forward::Ssh(ssh::forward(&target, port).await?),
        (None, Some((url, token))) => forward_over_dray(url, token, &name, port).await?,
        (None, None) => return Err(format!("{name} is not connected")),
    };
    let mut list = conns();
    // A server moved meanwhile answers elsewhere now, and a forward kept here
    // would show the old machine's pages for as long as the new one is up.
    let conn = list
        .iter_mut()
        .find(|c| c.saved.id == server && c.status == ServerStatus::Connected && (c.saved.ssh.is_some() || c.live == live))
        .ok_or("lost the connection to the server")?;
    // Two clicks racing: the first forward to land wins, so a page already
    // open on it keeps working.
    if let Some(open) = live_forward(conn, port) {
        return Ok(open);
    }
    let local = forward.port();
    conn.forwards.insert(port, forward);
    Ok(local)
}

/// The local port of a forward still running; one whose `ssh` died is
/// replaced.
fn live_forward(conn: &mut Conn, port: u16) -> Option<u16> {
    let forward = conn.forwards.get_mut(&port)?;
    forward.alive().then(|| forward.port())
}

/// A free local port for a server with no SSH login, which a Mac never has.
/// Each connection to it opens a socket of its own to the server, admitted by
/// the token, and is piped to `remote` there.
// ponytail: a full TLS handshake per browser connection, about a second through
// the relay. Multiplex over one socket if pages feel slow to load.
async fn forward_over_dray(url: String, token: String, name: &str, remote: u16) -> Result<Forward, String> {
    // Once before the port opens, so a stopped dev server or an old Dray is a
    // sentence rather than a blank page.
    open_pipe(&url, &token, name, remote).await?.close(None).await.ok();
    let listener = tokio::net::TcpListener::bind(("127.0.0.1", 0)).await.map_err(|e| format!("no free local port: {e}"))?;
    let port = listener.local_addr().map_err(|e| format!("no free local port: {e}"))?.port();
    let name = name.to_string();
    let mut accepting = tokio::task::JoinSet::new();
    accepting.spawn(accept_forwards(listener, url, token, name, remote));
    Ok(Forward::Dray { port, _accepting: accepting })
}

/// Pipes each connection to `listener` to `remote` on the server.
async fn accept_forwards(listener: tokio::net::TcpListener, url: String, token: String, name: String, remote: u16) {
    let mut pipes = tokio::task::JoinSet::new();
    loop {
        let accepted = tokio::select! {
            accepted = listener.accept() => accepted,
            // Reaps finished pipes, so the set holds live ones alone.
            Some(_) = pipes.join_next() => continue,
        };
        let tcp = match accepted {
            Ok((tcp, _)) => tcp,
            Err(e) => {
                crate::serve::accept_failed("forward", &e).await;
                continue;
            }
        };
        let (url, token, name) = (url.clone(), token.clone(), name.clone());
        pipes.spawn(async move {
            match open_pipe(&url, &token, &name, remote).await {
                Ok(ws) => {
                    let (write, read) = ws.split();
                    crate::serve::pipe(write, read, tcp).await;
                }
                Err(e) => eprintln!("[forward {remote}] {e}"),
            }
        });
    }
}

/// A socket the server has joined to `remote` on its own machine.
async fn open_pipe(url: &str, token: &str, name: &str, remote: u16) -> Result<Socket, String> {
    let (ws, welcome) = admit_with(url, json!({ "v": PROTOCOL, "token": token, "forward": remote })).await?;
    if !welcome.forwarding {
        return Err(format!("Update Dray on {name} to open its dev servers here."));
    }
    Ok(ws)
}

/// A file on a remote server — an attachment, a recording — fetched through
/// its `/file` route with the token in a header, for the webview's
/// `drayserver://` scheme. The token stays out of every URL the page holds.
/// Attachments are kept in [`FILES`], since a transcript drawn again asks
/// for every picture in it again and the webview keeps none of a custom
/// scheme's answers.
pub async fn fetch_file(server: &str, path: &str) -> Result<(String, Vec<u8>), String> {
    let key = (server.to_string(), path.to_string());
    let keep = is_attachment(path);
    if keep {
        if let Some(hit) = FILES.lock().unwrap().get(&key) {
            return Ok(hit);
        }
    }
    let fetched = download_file(server, path, None).await?;
    let (kind, body) = (fetched.kind, fetched.body);
    if keep {
        FILES.lock().unwrap().put(key, kind.clone(), body.clone());
    }
    Ok((kind, body))
}

/// One span of a remote file, for the webview's `<video>`, read through
/// [`BLOCKS`]. WebKit walks a custom scheme's MP4 box by box — `bytes=0-7`,
/// `bytes=28-35`, each waiting on the last — so passing each ask through cost
/// a round trip per box header, ~0.5s through a tunnel, and a recording's
/// metadata took minutes to arrive (#823). A miss fetches whole aligned
/// blocks, and the rest of the walk answers from memory.
pub async fn fetch_range(server: &str, path: &str, range: &str) -> Result<FetchedFile, String> {
    let Some((first, last)) = open_span(range) else {
        return download_file(server, path, Some(range)).await;
    };
    let file = (server.to_string(), path.to_string());
    // The scheme cannot stream, so an open `bytes=0-` would wait on the whole
    // file; a shorter 206 is legal and the player asks again where it ended.
    let last = last.unwrap_or(u64::MAX).min(first.saturating_add(SPAN_LIMIT - 1));
    let (from, to) = (first / BLOCK, last / BLOCK);
    let missing = {
        let mut blocks = BLOCKS.lock().unwrap();
        blocks.first_missing(&file, from, to).map(|start| {
            // Reading on from a held block is playback, which crosses a block
            // a second at a recording's bitrate; one round trip a block only
            // just kept up through a tunnel. A first read or a seek stays one
            // block, so its frame comes sooner.
            let playing = start > 0 && blocks.fresh(&file, start - 1).is_some();
            (start, if playing { to.max(start + READ_AHEAD - 1) } else { to })
        })
    };
    if let Some((start, to)) = missing {
        let ask = format!("bytes={}-{}", start * BLOCK, to.saturating_add(1).saturating_mul(BLOCK) - 1);
        let fetched = download_file(server, path, Some(&ask)).await?;
        let (at, len) = match fetched.content_range.as_deref().and_then(content_range) {
            Some((at, len)) => (at, len),
            // A server answering the whole file: every block is in it.
            None => (0, fetched.body.len() as u64),
        };
        BLOCKS.lock().unwrap().put(&file, at, len, &fetched.kind, &fetched.body);
    }
    let hit = BLOCKS.lock().unwrap().read(&file, first, last);
    match hit {
        Some(hit) => Ok(hit),
        // `first`'s block went while the fetch waited — aged out, or pushed
        // out by another file's reads — so the span is asked for itself.
        None => download_file(server, path, Some(&format!("bytes={first}-{last}"))).await,
    }
}

/// Bytes per cached block. A whole MP4 header fits in the first one.
const BLOCK: u64 = 1 << 20;
/// Most bytes one answer carries: a frame's worth sooner, rather than the
/// whole file late.
const SPAN_LIMIT: u64 = 4 * BLOCK;
/// Blocks one miss fetches during playback.
const READ_AHEAD: u64 = 4;
/// Blocks held across every file, least recently used going first.
const BLOCKS_HELD: usize = 64;
/// How long a block is trusted. A recording is rewritten under the same name
/// and nothing on the wire says it changed, so a block outliving its viewing
/// would play the old take.
const BLOCK_TTL: Duration = Duration::from_secs(120);

static BLOCKS: LazyLock<Mutex<Blocks>> = LazyLock::new(Default::default);

/// `(server, path)`.
type FileKey = (String, String);

struct Block {
    file: FileKey,
    index: u64,
    fetched: std::time::Instant,
    /// The whole file's length and type, carried on every block so any one
    /// answers for them.
    len: u64,
    kind: String,
    bytes: std::sync::Arc<[u8]>,
}

// ponytail: linear scan, fine at 64 entries.
#[derive(Default)]
struct Blocks {
    held: VecDeque<Block>,
}

impl Blocks {
    fn fresh(&mut self, file: &FileKey, index: u64) -> Option<&Block> {
        self.held.retain(|b| b.fetched.elapsed() < BLOCK_TTL);
        self.held.iter().find(|b| b.index == index && b.file == *file)
    }

    /// The first block in `from..=to` not held, stopping at the file's end
    /// where a held block says where that is.
    fn first_missing(&mut self, file: &FileKey, from: u64, to: u64) -> Option<u64> {
        for index in from..=to {
            match self.fresh(file, index) {
                Some(b) if index.saturating_add(1).saturating_mul(BLOCK) >= b.len => return None,
                Some(_) => {}
                None => return Some(index),
            }
        }
        None
    }

    /// Files `body`, which starts `at` bytes into a file `len` long. `at` is
    /// block-aligned, since every ask this makes is.
    fn put(&mut self, file: &FileKey, at: u64, len: u64, kind: &str, body: &[u8]) {
        for (n, chunk) in body.chunks(BLOCK as usize).enumerate() {
            let index = at / BLOCK + n as u64;
            // A short block is only whole at the file's end.
            if chunk.len() as u64 != BLOCK && index * BLOCK + chunk.len() as u64 != len {
                break;
            }
            self.held.retain(|b| !(b.index == index && b.file == *file));
            self.held.push_back(Block {
                file: file.clone(),
                index,
                fetched: std::time::Instant::now(),
                len,
                kind: kind.to_string(),
                bytes: chunk.into(),
            });
        }
        while self.held.len() > BLOCKS_HELD {
            self.held.pop_front();
        }
    }

    /// Bytes `first..=last` as a 206, cut short where a block is missing or
    /// the file ends; `None` where not even `first` is held.
    fn read(&mut self, file: &FileKey, first: u64, last: u64) -> Option<FetchedFile> {
        let (len, kind) = {
            let b = self.fresh(file, first / BLOCK)?;
            (b.len, b.kind.clone())
        };
        let last = last.min(len.checked_sub(1)?);
        if first > last {
            return None;
        }
        let mut body = Vec::with_capacity((last - first + 1) as usize);
        for index in first / BLOCK..=last / BLOCK {
            let Some(at) = self.held.iter().position(|b| b.index == index && b.file == *file) else { break };
            // Touched, so the block being played is the last one dropped.
            let block = self.held.remove(at)?;
            let start = (first.max(index * BLOCK) - index * BLOCK) as usize;
            let end = ((last + 1).min(index * BLOCK + block.bytes.len() as u64) - index * BLOCK) as usize;
            body.extend_from_slice(&block.bytes[start..end]);
            self.held.push_back(block);
        }
        let end = first + body.len() as u64 - 1;
        Some(FetchedFile { status: 206, kind, content_range: Some(format!("bytes {first}-{end}/{len}")), body })
    }
}

/// `bytes=a-` or `bytes=a-b`, the spans a player asks; `None` for a suffix
/// or several ranges, which pass through uncached.
fn open_span(range: &str) -> Option<(u64, Option<u64>)> {
    let (first, last) = range.strip_prefix("bytes=")?.split_once('-')?;
    let first = first.trim().parse().ok()?;
    match last.trim() {
        "" => Some((first, None)),
        last => last.parse().ok().filter(|&l| l >= first).map(|l| (first, Some(l))),
    }
}

/// `bytes a-b/len` → `(a, len)`.
fn content_range(header: &str) -> Option<(u64, u64)> {
    let (span, len) = header.strip_prefix("bytes ")?.split_once('/')?;
    Some((span.split_once('-')?.0.parse().ok()?, len.parse().ok()?))
}

/// Written once under a fresh uuid (`attachments/<session>/<uuid>.<ext>`)
/// and never rewritten, so a copy can't go stale. Recordings are kept by a
/// name a re-recording overwrites, so they are always fetched. The uuid is
/// what tells Dray's own from a project's `attachments` folder, which the
/// Files view also reads through `/file` and whose files do change.
fn is_attachment(path: &str) -> bool {
    let path = std::path::Path::new(path);
    let named_by_dray = path
        .file_stem()
        .and_then(|s| s.to_str())
        .is_some_and(|s| uuid::Uuid::parse_str(s).is_ok());
    named_by_dray
        && path
            .components()
            .rev()
            .nth(2)
            .is_some_and(|c| c.as_os_str() == "attachments")
}

/// Most bytes [`FILES`] holds; a screenshot is 0.1–1.5MB.
const FILES_BUDGET: usize = 64 << 20;

static FILES: LazyLock<Mutex<FileCache>> = LazyLock::new(Default::default);

/// Least recently used goes first. In memory only, so a relaunch fetches
/// each picture once more.
// ponytail: linear scan, fine at a few hundred entries.
#[derive(Default)]
struct FileCache {
    entries: VecDeque<((String, String), String, Vec<u8>)>,
    bytes: usize,
}

impl FileCache {
    fn get(&mut self, key: &(String, String)) -> Option<(String, Vec<u8>)> {
        let at = self.entries.iter().position(|(k, ..)| k == key)?;
        let entry = self.entries.remove(at)?;
        let hit = (entry.1.clone(), entry.2.clone());
        self.entries.push_back(entry);
        Some(hit)
    }

    fn put(&mut self, key: (String, String), kind: String, body: Vec<u8>) {
        if body.len() > FILES_BUDGET / 4 || self.entries.iter().any(|(k, ..)| *k == key) {
            return;
        }
        self.bytes += body.len();
        self.entries.push_back((key, kind, body));
        while self.bytes > FILES_BUDGET {
            let Some((_, _, old)) = self.entries.pop_front() else { break };
            self.bytes -= old.len();
        }
    }
}

/// What a remote server's `/file` answered.
pub struct FetchedFile {
    pub status: u16,
    pub kind: String,
    pub content_range: Option<String>,
    pub body: Vec<u8>,
}

async fn download_file(server: &str, path: &str, range: Option<&str>) -> Result<FetchedFile, String> {
    let (base, token, via) = http_base(server)?;
    let mut request = crate::http().get(format!("{base}/file")).query(&[("path", path)]).query(&via).bearer_auth(token);
    if let Some(range) = range {
        request = request.header(reqwest::header::RANGE, range);
    }
    let response = request.send().await.map_err(|e| e.to_string())?;
    if !response.status().is_success() {
        return Err(response.status().to_string());
    }
    let status = response.status().as_u16();
    let header = |name| response.headers().get(name).and_then(|v: &reqwest::header::HeaderValue| v.to_str().ok()).map(str::to_string);
    let kind = header(reqwest::header::CONTENT_TYPE).unwrap_or_else(|| "application/octet-stream".to_string());
    let content_range = header(reqwest::header::CONTENT_RANGE);
    let body = response.bytes().await.map_err(|e| e.to_string())?;
    Ok(FetchedFile { status, kind, content_range, body: body.to_vec() })
}

/// The `http(s)://` address and token of a connected server, for the routes
/// it serves beside its socket.
/// Where `server` serves `/file` and `/upload`, its token, and the `via` query
/// a relayed machine's parent passes them on by.
pub fn http_base(server: &str) -> Result<(String, String, Vec<(&'static str, String)>), String> {
    let list = conns();
    let conn = list.iter().find(|c| c.saved.id == server).ok_or("no such server")?;
    let (url, token) = conn.live.clone().ok_or("the server is not connected")?;
    let via = conn.via.iter().map(|v| ("via", v.machine.clone())).collect();
    let base = match url.strip_prefix("wss://") {
        Some(rest) => format!("https://{rest}"),
        None => url.replacen("ws://", "http://", 1),
    };
    Ok((base, token, via))
}

/// Copies a file on this Mac to `server` and answers where it landed there —
/// what a send names in its place, since the server cannot read a path on this
/// Mac. Streamed, with `upload_progress` `{id, sent, total}` per chunk read, so
/// the composer's tile can say how far it has got.
#[cfg_attr(feature = "desktop", tauri::command)]
pub async fn upload_attachment(server: String, path: String, id: String) -> Result<String, String> {
    use tokio::io::AsyncReadExt;

    let name = std::path::Path::new(&path)
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_else(|| path.clone());
    let unreadable = |e: std::io::Error| format!("Could not read {name}: {e}");
    let file = tokio::fs::File::open(&path).await.map_err(unreadable)?;
    let total = file.metadata().await.map_err(unreadable)?.len();
    if total > crate::attachments::MAX_UPLOAD_BYTES {
        return Err(format!("{name} is over 100MB, the most a remote server takes."));
    }
    let (base, token, via) = http_base(&server)?;

    let chunks = futures_util::stream::unfold((file, 0u64), move |(mut file, sent)| {
        let id = id.clone();
        async move {
            let mut buf = vec![0; 256 * 1024];
            let n = match file.read(&mut buf).await {
                Ok(0) => return None,
                Ok(n) => n,
                Err(e) => return Some((Err(e), (file, sent))),
            };
            buf.truncate(n);
            let sent = sent + n as u64;
            if let Some(sink) = SINK.get() {
                let _ = sink.emit("upload_progress", json!({ "id": id, "sent": sent, "total": total }));
            }
            Some((Ok(buf), (file, sent)))
        }
    });
    let failed = |e: reqwest::Error| format!("Could not upload {name}: {e}");
    let response = crate::http()
        .post(format!("{base}/upload"))
        .query(&[("name", name.as_str())])
        .query(&via)
        .bearer_auth(&token)
        // The route reads exactly this many bytes and refuses a chunked body.
        .header(reqwest::header::CONTENT_LENGTH, total)
        .body(reqwest::Body::wrap_stream(chunks))
        .send()
        .await
        .map_err(failed)?;
    // A server older than this route reads the request as a socket handshake
    // and refuses it, which is the one cure worth naming.
    if !response.status().is_success() {
        return Err(format!(
            "Could not upload {name} ({}). Update Dray on the server if it is older than this app.",
            response.status()
        ));
    }
    response.text().await.map_err(failed)
}

/// Carries a packed bot from server `from`, where [`export_bot`] left it at
/// `path`, to server `to`, and answers where it landed there for
/// `import_bot`. Streamed through this app, which reaches both: Dray Cloud
/// cannot reach This Mac, nor This Mac a server behind its own NAT.
///
/// [`export_bot`]: crate::bots::transfer::export_bot
#[cfg_attr(feature = "desktop", tauri::command)]
pub async fn carry_bot(from: String, to: String, path: String) -> Result<String, String> {
    use futures_util::TryStreamExt;

    let (base, token, via) = http_base(&from)?;
    let failed = |e: reqwest::Error| format!("Could not copy the bot: {e}");
    let source = crate::http()
        .get(format!("{base}/file"))
        .query(&[("path", path.as_str())])
        .query(&via)
        .bearer_auth(&token)
        .send()
        .await
        .map_err(failed)?;
    if !source.status().is_success() {
        return Err(format!("Could not copy the bot ({}).", source.status()));
    }
    let total = source.content_length().ok_or("Could not copy the bot: no size.")?;
    if total > crate::attachments::MAX_UPLOAD_BYTES {
        return Err("This bot is over 100MB, the most a server takes in one move.".into());
    }
    let (base, token, via) = http_base(&to)?;
    let landed = crate::http()
        .post(format!("{base}/upload"))
        .query(&[("name", "bot.tar.gz")])
        .query(&via)
        .bearer_auth(&token)
        .header(reqwest::header::CONTENT_LENGTH, total)
        .body(reqwest::Body::wrap_stream(source.bytes_stream().map_err(std::io::Error::other)))
        .send()
        .await
        .map_err(failed)?;
    if !landed.status().is_success() {
        return Err(format!("Could not copy the bot ({}). Update Dray on the server if it is older than this app.", landed.status()));
    }
    landed.text().await.map_err(failed)
}

#[cfg(test)]
mod tests {
    #[test]
    fn a_passphrase_never_crosses_a_network_in_plain_text() {
        use super::in_the_clear;
        assert!(in_the_clear("ws://192.168.1.20:7317"));
        assert!(in_the_clear("ws://example.com:7317/"));
        for safe in [
            "ws://127.0.0.1:7317",
            "ws://localhost:7317",
            "ws://[::1]:7317",
            "ws://100.101.2.3:7317",
            "ws://box.tail1234.ts.net:7317",
            "ws://[fd7a:115c:a1e0::1]:7317",
            "wss://x.relay.drayhq.com",
        ] {
            assert!(!in_the_clear(safe), "{safe}");
        }
    }

    use super::*;

    /// Settings' gh sign-in asks for `workflow`, or an agent's push to CI
    /// files is refused.
    #[test]
    fn the_gh_sign_in_asks_for_workflow() {
        assert!(GH_LOGIN.starts_with("gh auth login "));
        assert!(GH_LOGIN.contains(" --web --scopes workflow"), "{GH_LOGIN}");
    }

    /// A relayed machine's id keys its kept rows on disk and its paths as
    /// `dray://<id>/…`, so it must be the same every run and safe in both.
    #[test]
    fn a_relayed_id_is_stable_and_safe_as_a_file_and_path() {
        let id = relayed_id("4f2a", "3c749e49");
        assert_eq!(id, relayed_id("4f2a", "3c749e49"));
        assert_ne!(id, relayed_id("4f2b", "3c749e49"));
        assert!(file_safe(&id) && !id.contains('/'));
    }

    /// A relayed machine is drawn in no list here, so it must not refuse a
    /// name; and once its server is added directly, the copy goes at once.
    #[tokio::test]
    async fn a_relayed_machine_takes_no_name_and_gives_way_to_its_direct_twin() {
        let mut relayed = Conn::relayed("parent", "machine", "vps", None);
        relayed.met = Some(Welcome { identity: Some(crate::serve::server_id("its-token")), ..Default::default() });
        relayed.status = ServerStatus::Connected;
        let mut list = vec![relayed];
        assert!(refuse_taken(&list, "vps", None).is_ok());
        retire_twins(&mut list, "another-token");
        assert!(list[0].shown());
        retire_twins(&mut list, "its-token");
        assert!(!list[0].shown());
        assert_eq!(list[0].status, ServerStatus::Disconnected);
    }

    /// A Boat machine another server made is a task's machine here too, so its
    /// transcript is kept while it sleeps; a machine merely shared is not.
    #[tokio::test]
    async fn a_relayed_boat_machine_keeps_its_transcripts() {
        assert!(Conn::relayed("parent", "machine", "boat-bx_1", Some(Provider::Boat)).task_machine());
        assert!(!Conn::relayed("parent", "machine", "vps", None).task_machine());
    }

    /// Try again on a machine behind another server tries it. Turning it off
    /// is that server's to do.
    #[tokio::test]
    async fn a_relayed_machine_can_be_tried_again_but_not_turned_off() {
        let mut relayed = Conn::relayed("no-parent", "tried-again", "boat", Some(Provider::Boat));
        relayed.task.take().unwrap().abort();
        let id = relayed.saved.id.clone();
        conns().push(relayed);
        let trying = || conns().iter().any(|c| c.saved.id == id && c.task.is_some());
        assert!(set_server_on(id.clone(), false).await.is_err());
        assert!(!trying());
        assert!(set_server_on(id.clone(), true).await.is_ok());
        assert!(trying());
        conns().retain(|c| c.saved.id != id);
    }

    /// A listing parks and wakes rows, but never closes a resume: the waiter on
    /// it reads any other phase as the resume having failed.
    #[test]
    fn a_cloud_listing_moves_rows_but_not_a_resume() {
        use cloud::State;
        assert_eq!(cloud_phase(None, State::Starting), BoatPhase::Running);
        assert_eq!(cloud_phase(Some(BoatPhase::Running), State::Stopping), BoatPhase::Stopped);
        assert_eq!(cloud_phase(Some(BoatPhase::Stopped), State::Running), BoatPhase::Running);
        assert_eq!(cloud_phase(Some(BoatPhase::Running), State::Error), BoatPhase::Stopped);
        assert_eq!(cloud_phase(Some(BoatPhase::Resuming), State::Stopped), BoatPhase::Resuming);
        assert_eq!(cloud_phase(Some(BoatPhase::Resuming), State::Running), BoatPhase::Resuming);
        assert_eq!(cloud_phase(Some(BoatPhase::Stopped), State::Unknown), BoatPhase::Stopped);
        assert_eq!(cloud_phase(None, State::Unknown), BoatPhase::Running);
    }

    #[test]
    fn a_sandbox_id_cannot_leave_its_path() {
        assert!(valid_sandbox("bx_ab23cdef"));
        assert!(!valid_sandbox("../stop"));
        assert!(!valid_sandbox("a/b"));
        assert!(!valid_sandbox(""));
    }

    /// An older build carries the mark back untouched, and one without it
    /// writes nothing new.
    #[test]
    fn the_cloud_mark_round_trips() {
        let saved: Saved = serde_json::from_value(json!({ "id": "a", "name": "cloud-x", "url": "wss://x", "cloud": "bx_x" })).unwrap();
        assert_eq!(saved.cloud.as_deref(), Some("bx_x"));
        let plain: Saved = serde_json::from_value(json!({ "id": "b", "name": "vps", "url": "ws://y" })).unwrap();
        assert!(!serde_json::to_string(&plain).unwrap().contains("cloud"));
    }

    /// WebKit's box walk: after one block lands, every small ask is answered
    /// from it, and an answer never runs past the file's end.
    #[test]
    fn a_video_is_read_in_blocks() {
        let file = ("s".to_string(), "/v.mp4".to_string());
        let len = BLOCK * 2 + 10;
        let body: Vec<u8> = (0..len).map(|i| (i % 251) as u8).collect();
        let mut blocks = Blocks::default();
        assert_eq!(blocks.first_missing(&file, 0, 0), Some(0));

        blocks.put(&file, 0, len, "video/mp4", &body[..(BLOCK * 2) as usize]);
        assert_eq!(blocks.first_missing(&file, 0, 1), None);
        let box_header = blocks.read(&file, 28, 35).unwrap();
        assert_eq!(box_header.body, body[28..36]);
        assert_eq!(box_header.content_range.as_deref(), Some(&*format!("bytes 28-35/{len}")));

        // Across a block edge, and cut short where the next block is missing.
        let across = blocks.read(&file, BLOCK - 4, BLOCK * 3).unwrap();
        assert_eq!(across.body, body[(BLOCK - 4) as usize..(BLOCK * 2) as usize]);
        assert_eq!(blocks.first_missing(&file, 2, 3), Some(2));

        // The short last block is whole, and nothing is asked past it.
        blocks.put(&file, BLOCK * 2, len, "video/mp4", &body[(BLOCK * 2) as usize..]);
        assert_eq!(blocks.first_missing(&file, 2, 5), None);
        let tail = blocks.read(&file, BLOCK * 2, u64::MAX).unwrap();
        assert_eq!(tail.body, body[(BLOCK * 2) as usize..]);
        assert!(blocks.read(&file, len, len + 5).is_none());
    }

    /// A body cut off mid-block files the whole blocks before it alone, or a
    /// short block would answer as though the file ended there.
    #[test]
    fn a_short_block_mid_file_is_not_kept() {
        let file = ("s".to_string(), "/v.mp4".to_string());
        let mut blocks = Blocks::default();
        blocks.put(&file, 0, BLOCK * 4, "video/mp4", &vec![0; (BLOCK + 5) as usize]);
        assert_eq!(blocks.first_missing(&file, 0, 1), Some(1));
    }

    #[test]
    fn reads_the_spans_a_player_asks() {
        assert_eq!(open_span("bytes=0-"), Some((0, None)));
        assert_eq!(open_span("bytes=28-35"), Some((28, Some(35))));
        assert_eq!(open_span("bytes=-500"), None, "a suffix passes through");
        assert_eq!(open_span("bytes=0-1,5-6"), None, "several pass through");
        assert_eq!(open_span("bytes=9-3"), None);
        assert_eq!(content_range("bytes 1048576-2097151/29806920"), Some((1048576, 29806920)));
    }

    #[test]
    fn keeps_attachments_alone_within_budget() {
        assert!(is_attachment(
            "/home/u/.dray/attachments/s1/019a2b3c-4d5e-7f60-8a9b-0c1d2e3f4a5b.png"
        ));
        assert!(!is_attachment("/repo/attachments/demo/clip.mp4"));
        assert!(!is_attachment("/home/u/.dray/browser/recordings/s1/flow.mp4"));
        assert!(!is_attachment("/home/u/attachments/flow.mp4"));

        let key = |n: usize| ("srv".to_string(), format!("/a/{n}"));
        let mut cache = FileCache::default();
        let chunk = FILES_BUDGET / 8;
        for n in 0..8 {
            cache.put(key(n), "image/png".into(), vec![0; chunk]);
        }
        assert!(cache.get(&key(0)).is_some(), "touched, so newest");
        cache.put(key(8), "image/png".into(), vec![0; chunk]);
        assert!(cache.get(&key(1)).is_none(), "oldest untouched goes");
        assert!(cache.get(&key(0)).is_some());
        assert!(cache.bytes <= FILES_BUDGET);

        cache.put(key(9), "image/png".into(), vec![0; FILES_BUDGET]);
        assert!(cache.get(&key(9)).is_none(), "one file can't empty it");
    }

    #[test]
    fn tells_a_server_behind_its_channel() {
        let out = Releases::from_tags(
            ["v0.29.0", "cli-v0.12.0-beta.2", "cli-v0.11.1", "cli-v0.12.0-beta.10", "cli-v0.9.0", "nonsense"].into_iter(),
        );
        assert_eq!(out.stable.as_ref().map(ToString::to_string).as_deref(), Some("0.11.1"));
        assert_eq!(out.beta.as_ref().map(ToString::to_string).as_deref(), Some("0.12.0-beta.10"), "numeric, not lexical");

        let on = |release: &str| Welcome { version: Some("0.28.0".into()), release: Some(release.into()), stale: false, ..Default::default() };
        assert!(behind(&on("0.11.0"), false, &out));
        assert!(!behind(&on("0.11.1"), false, &out));
        assert!(!behind(&on("0.11.1"), false, &Releases::default()), "nothing out is nothing to update to");
        assert!(behind(&on("0.11.1"), true, &out), "beta takes betas");
        assert!(behind(&on("0.12.0-beta.2"), true, &out));
        assert!(!behind(&on("0.12.0-beta.10"), false, &out), "leaving beta never downgrades");

        let released = Releases::from_tags(["cli-v0.12.0", "cli-v0.12.0-beta.10"].into_iter());
        assert!(behind(&on("0.12.0-beta.10"), true, &released), "a beta sorts below its own release");

        let old = Welcome::default();
        assert!(behind(&old, false, &out), "a server that says nothing predates saying");
        let local = Welcome { version: Some("0.28.0".into()), release: None, stale: false, ..Default::default() };
        assert!(!behind(&local, true, &out), "a local build is never offered one");

        let mac = |version: &str, dev: bool| Welcome { version: Some(version.into()), dictation: true, dev, ..Default::default() };
        assert!(behind(&mac("0.28.9", false), false, &out), "another Mac's app is measured on app releases");
        assert!(!behind(&mac("0.29.0", false), false, &out));
        assert!(!behind(&mac("0.28.9", true), false, &out), "a dev build is never offered one");
    }

    /// A `dray-serve` found running as This Mac was asked to restart on every
    /// connect, since its binary is never the app's.
    #[test]
    fn a_dray_serve_is_not_judged_by_the_apps_own_binary() {
        let met = |app: Option<bool>, stale: bool| Welcome { app, stale, ..Default::default() };
        assert!(!outdated(true, &met(Some(false), false)));
        assert!(outdated(false, &met(Some(false), true)), "its own binary moved under it");
        assert!(outdated(true, &met(Some(true), false)), "the app's own server after an update");
        assert!(!outdated(false, &met(Some(true), false)));
        assert!(outdated(true, &met(None, false)), "a server too old to say is judged as before");
    }

    /// Against GitHub itself, which refuses a request with no User-Agent.
    #[tokio::test]
    #[ignore]
    async fn reads_the_live_releases() {
        refresh_releases(Duration::ZERO).await.unwrap();
        let found = releases();
        assert!(found.stable.is_some(), "{found:?}");
        eprintln!("{found:?}");
    }

    #[test]
    fn normalizes_what_a_reader_types() {
        assert_eq!(normalize("127.0.0.1:7317").unwrap(), "ws://127.0.0.1:7317");
        assert_eq!(normalize("http://box:7317/").unwrap(), "ws://box:7317");
        assert_eq!(normalize(" ws://box:7317 ").unwrap(), "ws://box:7317");
        assert_eq!(normalize("https://a-b.trycloudflare.com/").unwrap(), "wss://a-b.trycloudflare.com");
        assert_eq!(normalize("wss://a-b.trycloudflare.com").unwrap(), "wss://a-b.trycloudflare.com");
        assert!(normalize("").is_err());
    }

    /// A name picks one server for `--machine`, so a second one may not take
    /// it — but the server already holding it may, which is a rename to itself
    /// or a re-add after rotating a token. This Mac's row is no name to route to.
    #[test]
    fn a_name_belongs_to_one_server() {
        let saved = |id: &str, name: &str| Saved { id: id.into(), name: name.into(), url: String::new(), ssh: None, off: true, beta: false, ignored: None, boat: None, cloud: None, cloud_bot: false, byo: None, os: None, unknown: Default::default() };
        let list = vec![Conn::new(saved("a", "vps")), Conn::new(saved(LOCAL, "This Mac"))];
        assert!(refuse_taken(&list, "vps", None).is_err());
        assert!(refuse_taken(&list, "vps", Some("b")).is_err());
        assert!(refuse_taken(&list, "vps", Some("a")).is_ok());
        assert!(refuse_taken(&list, "This Mac", None).is_ok());
    }

    /// Turning a server off must answer the calls already sent to it: no run
    /// loop is left to drain them, so they would wait for ever.
    #[test]
    fn turning_off_answers_calls_in_flight() {
        let saved = Saved { id: "s".into(), name: "box".into(), url: String::new(), ssh: None, off: true, beta: false, ignored: None, boat: None, cloud: None, cloud_bot: false, byo: None, os: None, unknown: Default::default() };
        let mut conn = Conn::new(saved);
        let (reply, mut answer) = oneshot::channel();
        conn.pending.insert(1, reply);
        conn.restart();
        assert!(answer.try_recv().unwrap().is_err());
    }

    /// A cancel answers its caller at once and tells the server which call to
    /// stop; a cancel beating its call refuses that call when it lands.
    #[tokio::test]
    async fn a_cancel_answers_the_call_and_tells_the_server() {
        // Off, so no run loop of its own fails to connect and clears `outgoing`.
        let saved = Saved { id: "cancel-test".into(), name: "box".into(), url: String::new(), ssh: None, off: true, beta: false, ignored: None, boat: None, cloud: None, cloud_bot: false, byo: None, os: None, unknown: Default::default() };
        let mut conn = Conn::new(saved);
        let (tx, mut frames) = mpsc::unbounded_channel();
        conn.outgoing = Some(tx);
        conns().push(conn);

        let call = tokio::spawn(server_invoke("cancel-test".into(), "get_session_by_id".into(), json!({}), Some("t1".into())));
        let sent: Value = serde_json::from_str(&frames.recv().await.unwrap()).unwrap();
        server_cancel("t1".into());
        assert_eq!(call.await.unwrap(), Err(json!("cancelled")));
        assert_eq!(serde_json::from_str::<Value>(&frames.recv().await.unwrap()).unwrap(), json!({ "cancel": sent["id"] }));
        assert!(!TICKETS.lock().unwrap().contains_key("t1"), "the ticket outlived its call");

        server_cancel("t2".into());
        let late = server_invoke("cancel-test".into(), "get_session_by_id".into(), json!({}), Some("t2".into())).await;
        assert_eq!(late, Err(json!("cancelled")));
        assert!(frames.try_recv().is_err(), "a call cancelled early was still sent");
        conns().retain(|c| c.saved.id != "cancel-test");
    }

    /// Opening a dev server while its machine's address changes must not leave
    /// the old address behind the port on the new connection.
    #[tokio::test]
    async fn a_forward_opened_to_the_old_address_is_not_kept() {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let old = format!("ws://{}", listener.local_addr().unwrap());
        let saved = Saved { id: "moved-test".into(), name: "box".into(), url: old.clone(), ssh: None, off: true, beta: false, ignored: None, boat: None, cloud: None, cloud_bot: false, byo: None, os: None, unknown: Default::default() };
        let mut conn = Conn::new(saved);
        conn.status = ServerStatus::Connected;
        conn.live = Some((old, "t".into()));
        conns().push(conn);

        let opening = tokio::spawn(forward_port("moved-test".into(), 5173));
        let (tcp, _) = listener.accept().await.unwrap();
        let mut ws = tokio_tungstenite::accept_async(tcp).await.unwrap();
        ws.next().await;
        set_status("moved-test", ServerStatus::Connecting, None);
        set_status("moved-test", ServerStatus::Connected, None);
        if let Some(conn) = conns().iter_mut().find(|c| c.saved.id == "moved-test") {
            conn.live = Some(("ws://127.0.0.1:1".into(), "t".into()));
        }
        ws.send(Message::text(json!({ "v": PROTOCOL, "forwarding": true }).to_string())).await.unwrap();

        assert_eq!(opening.await.unwrap(), Err("lost the connection to the server".into()));
        assert!(conns().iter().find(|c| c.saved.id == "moved-test").unwrap().forwards.is_empty());
        conns().retain(|c| c.saved.id != "moved-test");
    }

    /// A server that admits, then either reads (so tungstenite answers our
    /// pings) or goes quiet the way a dead tunnel does.
    async fn fake_server(answers: bool) -> String {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let url = format!("ws://{}", listener.local_addr().unwrap());
        tokio::spawn(async move {
            let (tcp, _) = listener.accept().await.unwrap();
            let mut ws = tokio_tungstenite::accept_async(tcp).await.unwrap();
            ws.next().await;
            ws.send(Message::text(json!({ "v": PROTOCOL }).to_string())).await.unwrap();
            if answers {
                while ws.next().await.is_some() {}
            } else {
                std::future::pending::<()>().await;
            }
        });
        url
    }

    #[test]
    fn a_tunnel_still_attaching_keeps_the_address() {
        let saved = "wss://kept.example";
        assert_eq!(address_to_keep(saved, None, true), saved, "still attaching");
        assert_eq!(address_to_keep(saved, None, false), "", "turned off");
        assert_eq!(address_to_keep(saved, Some("https://new.example"), false), "wss://new.example", "moved");
        assert_eq!(address_to_keep("", None, true), "", "none yet to keep");
    }

    #[tokio::test]
    async fn network_back_cuts_the_backoff_short() {
        let mut back = crate::network::back();
        let mut backoff = Duration::from_secs(60);
        // Ticked before the wait, as when it lands mid-attempt.
        crate::network::came_back();
        tokio::time::timeout(Duration::from_secs(1), pause(MAX_BACKOFF, &mut backoff, &mut back)).await.unwrap();
        assert_eq!(backoff, Duration::from_secs(1));
    }

    #[tokio::test]
    async fn waits_for_a_tunnel_address_to_come_back() {
        let (free, addr) = crate::wire::unheard();
        let mut backoff = Duration::from_millis(5);
        let waiting = tokio::spawn(async move {
            let mut back = crate::network::back();
            let admitted = wait_for_address(&format!("ws://{addr}"), "t", &mut backoff, &mut back).await;
            (admitted.1.version, backoff)
        });
        tokio::time::sleep(Duration::from_millis(60)).await;
        assert!(!waiting.is_finished(), "nothing is listening yet");

        let listener = free.listen(8).unwrap();
        tokio::spawn(async move {
            let (tcp, _) = listener.accept().await.unwrap();
            let mut ws = tokio_tungstenite::accept_async(tcp).await.unwrap();
            ws.next().await;
            ws.send(Message::text(json!({ "v": PROTOCOL, "version": "back" }).to_string())).await.unwrap();
            std::future::pending::<()>().await;
        });
        let (version, backoff) = tokio::time::timeout(Duration::from_secs(5), waiting).await.unwrap().unwrap();
        assert_eq!(version.as_deref(), Some("back"));
        assert!(backoff > Duration::from_millis(5), "the wait backs off");
    }

    /// A real server, token "t", and what it can reach: a TCP service that
    /// answers each read with the same bytes, then ends on "bye".
    async fn forwarding_server() -> (String, u16) {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let url = format!("ws://{}", listener.local_addr().unwrap());
        let file = std::env::temp_dir().join("dray-no-tunnel-url");
        tokio::spawn(crate::serve::listen(
            listener,
            Default::default(),
            Sink::new(|_, _| {}),
            "t".into(),
            file.into(),
            false,
        ));
        let service = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = service.local_addr().unwrap().port();
        tokio::spawn(async move {
            while let Ok((mut tcp, _)) = service.accept().await {
                tokio::spawn(async move {
                    let mut chunk = vec![0; 64 * 1024];
                    while let Ok(n) = tcp.read(&mut chunk).await {
                        if n == 0 || &chunk[..n] == b"bye" {
                            break;
                        }
                        tcp.write_all(&chunk[..n]).await.unwrap();
                    }
                });
            }
        });
        (url, port)
    }

    #[cfg(unix)]
    #[test]
    fn a_forward_outlives_a_failed_accept() {
        crate::test_accept::outlives_failed_accepts(|fd| {
            let listener = tokio::net::TcpListener::from_std(fd.into()).unwrap();
            accept_forwards(listener, String::new(), String::new(), String::new(), 1)
        });
    }

    #[tokio::test]
    async fn a_port_is_forwarded_without_ssh() {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        let (url, remote) = forwarding_server().await;
        // A row with no login, the way a Mac added by address is one.
        let id = "forward-no-ssh";
        let saved = Saved { id: id.into(), name: "box".into(), url: url.clone(), ssh: None, off: true, beta: false, ignored: None, boat: None, cloud: None, cloud_bot: false, byo: None, os: None, unknown: Default::default() };
        let mut conn = Conn::new(saved);
        conn.status = ServerStatus::Connected;
        conn.live = Some((url, "t".into()));
        conns().push(conn);
        let local = forward_port(id.into(), remote).await.unwrap();
        assert_eq!(forward_port(id.into(), remote).await.unwrap(), local, "a second click reuses the port");

        // Far past one frame, and past what the socket buffers hold, so a pipe
        // that stops reading while it writes would stall here.
        let sent: Vec<u8> = (0..8 << 20).map(|i: u32| (i % 251) as u8).collect();
        let tcp = tokio::net::TcpStream::connect(("127.0.0.1", local)).await.unwrap();
        let (mut reader, mut writer) = tcp.into_split();
        let writing = {
            let sent = sent.clone();
            tokio::spawn(async move {
                writer.write_all(&sent).await.unwrap();
                writer
            })
        };
        let mut got = vec![0; sent.len()];
        tokio::time::timeout(Duration::from_secs(30), reader.read_exact(&mut got)).await.unwrap().unwrap();
        assert!(got == sent, "the bytes came back changed");

        // The service hanging up reaches the local connection, and the port
        // stays open for the next one.
        let mut writer = writing.await.unwrap();
        writer.write_all(b"bye").await.unwrap();
        let ended = tokio::time::timeout(Duration::from_secs(5), reader.read(&mut got)).await.unwrap();
        assert_eq!(ended.unwrap(), 0);
        let mut again = tokio::net::TcpStream::connect(("127.0.0.1", local)).await.unwrap();
        again.write_all(b"hi").await.unwrap();
        let mut two = [0; 2];
        tokio::time::timeout(Duration::from_secs(5), again.read_exact(&mut two)).await.unwrap().unwrap();
        assert_eq!(&two, b"hi");
        // `CONNS` is shared, and the live tests read it from row 0.
        conns().retain(|c| c.saved.id != id);
    }

    #[tokio::test]
    async fn a_forward_that_cannot_work_says_why() {
        let (url, remote) = forwarding_server().await;
        let refused = |f: Result<Forward, String>| f.err().expect("should have refused");
        let wrong = refused(forward_over_dray(url.clone(), "nope".into(), "box", remote).await);
        assert!(wrong.contains("wrong token"), "{wrong}");

        let (_unheard, dead) = crate::wire::unheard();
        let dead = dead.port();
        let stopped = refused(forward_over_dray(url, "t".into(), "box", dead).await);
        assert!(stopped.contains(&format!("nothing is listening on port {dead}")), "{stopped}");

        // A server from before reads the hello as a client's and welcomes it.
        let old = refused(forward_over_dray(fake_server(true).await, "t".into(), "box", remote).await);
        assert!(old.contains("Update Dray on box"), "{old}");
    }

    /// A settled bot chat leaves the bots' machine holding nothing live, which
    /// is a task machine's cue to go; this one stays, row and all, and the
    /// control plane is never asked to delete it.
    #[tokio::test]
    async fn the_bots_machine_is_never_dropped_by_a_settle() {
        let saved = Saved { id: "bots-machine".into(), name: "Cloud".into(), url: String::new(), ssh: None, off: true, beta: false, ignored: None, boat: None, cloud: Some("ib_bots".into()), cloud_bot: true, byo: None, os: None, unknown: Default::default() };
        conns().push(Conn::new(saved));
        let dropped = drop_cloud_machine("bots-machine".into()).await;
        let kept = conns().iter().any(|c| c.saved.id == "bots-machine");
        conns().retain(|c| c.saved.id != "bots-machine");
        assert_eq!(dropped, Ok(()));
        assert!(kept);
    }

    async fn served_for(id: &str, answers: bool) -> Option<Ended> {
        let saved = Saved { id: id.into(), name: id.into(), url: String::new(), ssh: None, off: true, beta: false, ignored: None, boat: None, cloud: None, cloud_bot: false, byo: None, os: None, unknown: Default::default() };
        conns().push(Conn::new(saved));
        let (ws, _) = admit(&fake_server(answers).await, "t").await.unwrap();
        let served = tokio::time::timeout(SILENCE * 3, serve(id, ws)).await.ok();
        // `CONNS` is shared, and the live tests read it from row 0.
        conns().retain(|c| c.saved.id != id);
        served
    }

    /// A listener that takes the connection and never speaks is a connect
    /// with nothing to end it but its own timeout — or the reader's Cancel.
    #[tokio::test]
    async fn cancel_stops_an_add_that_is_still_connecting() {
        let silent = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let url = format!("ws://{}", silent.local_addr().unwrap());
        let mut adding = tokio::spawn(add_server(url, "t".into(), Some("cancel-me".into()), Some("mine".into())));
        let (_held, _) = silent.accept().await.unwrap();

        // Another dialog's Cancel, or one from before this add: not this add's.
        cancel_add_server("someone-elses".into());
        assert!(
            tokio::time::timeout(Duration::from_millis(200), &mut adding).await.is_err(),
            "a cancel for another add stopped this one"
        );

        cancel_add_server("mine".into());
        let said = tokio::time::timeout(Duration::from_secs(2), adding).await.expect("the cancel ended it").unwrap();
        assert_eq!(said.err().as_deref(), Some(CANCELLED));
        assert!(!conns().iter().any(|c| c.saved.name == "cancel-me"), "nothing was saved");
    }

    #[tokio::test]
    async fn drops_a_server_gone_silent() {
        // `Moved` where another test's network does.
        assert!(served_for("silent", false).await.is_some(), "a silent server is dropped");
        assert_eq!(served_for("alive", true).await, None, "a server answering pings is kept");
    }

    /// Why [`serve`] let go of a connection to `url` with the network moving
    /// under it every 50ms, or `None` still holding it after `long`.
    async fn held_through_moves(id: &str, url: &str, long: Duration) -> Option<Ended> {
        held_through(id, url, long, Duration::ZERO).await
    }

    /// [`held_through_moves`], this thread frozen for `freeze` after each move,
    /// once it has been noticed and before the other end can answer.
    async fn held_through(id: &str, url: &str, long: Duration, freeze: Duration) -> Option<Ended> {
        let saved = Saved { id: id.into(), name: id.into(), url: String::new(), ssh: None, off: true, beta: false, ignored: None, boat: None, cloud: None, cloud_bot: false, byo: None, os: None, unknown: Default::default() };
        conns().push(Conn::new(saved));
        let (ws, _) = admit(url, "t").await.unwrap();
        let moving = async {
            loop {
                tokio::time::sleep(Duration::from_millis(50)).await;
                crate::network::came_back();
                tokio::task::yield_now().await;
                tokio::task::yield_now().await;
                std::thread::sleep(freeze);
            }
        };
        let ended = tokio::select! {
            ended = serve(id, ws) => Some(ended),
            () = moving => None,
            _ = tokio::time::sleep(long) => None,
        };
        conns().retain(|c| c.saved.id != id);
        ended
    }

    #[tokio::test]
    async fn a_moved_network_drops_a_dead_connection_at_once_and_no_other() {
        let dead = held_through_moves("moved-dead", &fake_server(false).await, Duration::from_secs(20)).await;
        assert_eq!(dead, Some(Ended::Moved), "found by the probe, not the silence");
        let alive = held_through_moves("moved-alive", &fake_server(true).await, SILENCE * 2).await;
        assert_eq!(alive, None, "a healthy one is kept");
    }

    /// Frozen past the whole of a probe as soon as one is asked, over and over:
    /// the time this process did not run is none the other end had to answer in.
    #[tokio::test]
    async fn a_healthy_connection_outlives_this_process_freezing() {
        let url = fake_server(true).await;
        assert_eq!(held_through("moved-frozen", &url, SILENCE * 6, PROBE * 2).await, None);
    }

    /// A long reply on a slow link is one frame, the pong queued behind it.
    #[tokio::test]
    async fn a_moved_network_keeps_a_connection_mid_frame() {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let url = format!("ws://{}", listener.local_addr().unwrap());
        tokio::spawn(async move {
            use tokio::io::AsyncWriteExt;
            let (tcp, _) = listener.accept().await.unwrap();
            let mut ws = tokio_tungstenite::accept_async(tcp).await.unwrap();
            ws.next().await;
            ws.send(Message::text(json!({ "v": PROTOCOL }).to_string())).await.unwrap();
            // A text frame of 10,000 bytes, never finished.
            let tcp = ws.get_mut();
            tcp.write_all(&[0x81, 126, 0x27, 0x10]).await.unwrap();
            while tcp.write_all(b" ").await.is_ok() {
                tokio::time::sleep(Duration::from_millis(20)).await;
            }
        });
        let long = PROBE_BLIND * 5 / 2;
        assert!(long < SILENCE);
        assert_eq!(held_through_moves("moved-slow", &url, long).await, None);
    }

    #[test]
    fn names_a_server_by_its_host() {
        assert_eq!(default_name("ws://dray-vps:7317"), "dray-vps");
    }

    async fn next_event(rx: &mut mpsc::UnboundedReceiver<(String, Value)>, want: impl Fn(&str, &Value) -> bool) -> Value {
        tokio::time::timeout(Duration::from_secs(10), async {
            loop {
                let (event, payload) = rx.recv().await.expect("sink closed");
                if want(&event, &payload) {
                    return payload;
                }
            }
        })
        .await
        .expect("no such event in time")
    }

    /// A real dev server behind a running `dray-serve`, usually through the
    /// relay: its page, and the hot-reload socket a page keeps open.
    ///
    /// ```text
    /// DRAY_TEST_SERVER=wss://… DRAY_TEST_TOKEN=$(cat …/serve-token) DRAY_TEST_PORT=5173 \
    ///   cargo test servers::tests::forwards_a_real_vite_server -- --ignored --nocapture
    /// ```
    #[tokio::test(flavor = "multi_thread")]
    #[ignore]
    async fn forwards_a_real_vite_server() {
        let url = std::env::var("DRAY_TEST_SERVER").expect("DRAY_TEST_SERVER");
        let token = std::env::var("DRAY_TEST_TOKEN").expect("DRAY_TEST_TOKEN");
        let remote: u16 = std::env::var("DRAY_TEST_PORT").expect("DRAY_TEST_PORT").parse().unwrap();

        let started = std::time::Instant::now();
        let forward = forward_over_dray(url, token, "box", remote).await.unwrap();
        println!("forward up in {:?}", started.elapsed());
        let local = forward.port();

        let started = std::time::Instant::now();
        let page = crate::http().get(format!("http://localhost:{local}/")).send().await.unwrap();
        assert!(page.status().is_success(), "{}", page.status());
        let page = page.text().await.unwrap();
        assert!(page.contains("/@vite/client"), "{page}");
        println!("page in {:?}", started.elapsed());
        let script = crate::http().get(format!("http://localhost:{local}/@vite/client")).send().await.unwrap();
        println!("/@vite/client: {} bytes", script.text().await.unwrap().len());

        use tokio_tungstenite::tungstenite::client::IntoClientRequest;
        let mut hmr = format!("ws://localhost:{local}/").into_client_request().unwrap();
        hmr.headers_mut().insert("sec-websocket-protocol", "vite-hmr".parse().unwrap());
        let (mut hmr, _) = tokio_tungstenite::connect_async(hmr).await.unwrap();
        let first = tokio::time::timeout(Duration::from_secs(10), hmr.next()).await.unwrap().unwrap().unwrap();
        assert!(first.to_text().unwrap().contains("connected"), "{first}");
        println!("hot reload connected: {first}");
    }

    /// Against a running `dray-serve`, in a throwaway `DRAY_HOME`:
    ///
    /// ```text
    /// DRAY_TEST_SERVER=127.0.0.1:7318 DRAY_TEST_TOKEN=$(cat …/serve-token) \
    ///   cargo test servers::tests::talks_to_a_live_server -- --ignored
    /// ```
    #[tokio::test(flavor = "multi_thread")]
    #[ignore]
    async fn talks_to_a_live_server() {
        let url = std::env::var("DRAY_TEST_SERVER").expect("DRAY_TEST_SERVER");
        let token = std::env::var("DRAY_TEST_TOKEN").expect("DRAY_TEST_TOKEN");
        let home = std::env::temp_dir().join(format!("dray-servers-test-{}", uuid::Uuid::new_v4().simple()));
        std::fs::create_dir_all(&home).unwrap();
        std::env::set_var("DRAY_HOME", &home);

        let (tx, mut rx) = mpsc::unbounded_channel();
        start(Sink::new(move |event, payload| {
            let _ = tx.send((event.to_string(), payload));
        }))
        .await;

        let refused = add_server(url.clone(), "wrong".into(), None, None).await.unwrap_err();
        assert!(refused.contains("wrong token"), "{refused}");
        assert!(list_servers().is_empty(), "a refused token is not saved");

        let added = add_server(url, token.clone(), Some("vps".into()), None).await.unwrap();
        next_event(&mut rx, |e, p| e == "servers_changed" && p[0]["status"] == "connected").await;
        // Every connect opens with `live_state`, and it arrives tagged.
        let live = next_event(&mut rx, |e, p| e == "server_event" && p["event"] == "live_state").await;
        assert_eq!(live["server"], added.id.as_str());

        // Idle past `SILENCE`: the server's pongs keep the connection.
        tokio::time::sleep(SILENCE * 3).await;
        let projects = server_invoke(added.id.clone(), "list_projects".into(), json!({}), None).await.unwrap();
        assert!(projects.is_array());
        let unknown = server_invoke(added.id.clone(), "open_in_app".into(), json!({}), None).await.unwrap_err();
        assert!(unknown.as_str().unwrap().contains("unknown command"));

        // The token sits in credentials.json, never beside the address.
        let saved = std::fs::read_to_string(home.join("servers.json")).unwrap();
        assert!(!saved.contains(&token));
        assert_eq!(crate::issues::credential(&credential_name(&added.id)).await.as_deref(), Some(token.as_str()));

        reconnect_servers();
        next_event(&mut rx, |e, p| e == "server_event" && p["event"] == "live_state").await;

        remove_server(added.id.clone()).await.unwrap();
        assert!(list_servers().is_empty());
        assert_eq!(crate::issues::credential(&credential_name(&added.id)).await, None);
        let gone = server_invoke(added.id, "list_projects".into(), json!({}), None).await.unwrap_err();
        assert!(gone.as_str().unwrap().contains("no server"));
    }

    /// Against a server running `dray server tunnel on`, reached over SSH only
    /// to restart it. A server added by its tunnel address comes back at the
    /// same address after a restart, with nothing asked of the reader; an SSH
    /// server records the address and connects by it when the login fails.
    ///
    /// ```text
    /// DRAY_TEST_SSH="ssh root@host" cargo test servers::tests::keeps_the_tunnels_address -- --ignored --nocapture
    /// ```
    #[tokio::test(flavor = "multi_thread")]
    #[ignore]
    async fn keeps_the_tunnels_address() {
        let line = std::env::var("DRAY_TEST_SSH").expect("DRAY_TEST_SSH");
        let target = ssh::parse(&line).unwrap();
        let on_server = |cmd: &str| {
            let out = std::process::Command::new("ssh").args(["-o", "BatchMode=yes", "--", &target.dest, cmd]).output().unwrap();
            String::from_utf8_lossy(&out.stdout).trim().to_string()
        };
        let address = || on_server("cat ~/.dray/tunnel-url");
        let connected = |what: &str| {
            let t0 = std::time::Instant::now();
            while list_servers()[0].status != ServerStatus::Connected {
                assert!(t0.elapsed() < Duration::from_secs(90), "never connected {what}: {:?}", list_servers()[0].error);
                std::thread::sleep(Duration::from_millis(200));
            }
            eprintln!("connected {what} in {:?}", t0.elapsed());
        };
        let home = std::env::temp_dir().join(format!("dray-tunnel-test-{}", uuid::Uuid::new_v4().simple()));
        std::fs::create_dir_all(&home).unwrap();
        std::env::set_var("DRAY_HOME", &home);
        start(Sink::new(|_, _| {})).await;
        let token = on_server("cat ~/.dray/serve-token");
        let first = address();
        assert!(first.contains(".relay.drayhq.com"), "is the tunnel on? {first}");

        // By address alone, as another Mac with no SSH would add it.
        let added = add_server(first.clone(), token.clone(), Some("tunnel".into()), None).await.unwrap();
        connected("by address");
        assert!(server_invoke(added.id.clone(), "list_projects".into(), json!({}), None).await.is_ok());

        // A restart: the same address, and the row reconnects on its own.
        on_server("systemctl --user restart dray");
        let t0 = std::time::Instant::now();
        while address() != first {
            assert!(t0.elapsed() < Duration::from_secs(60), "the address moved or never came back: {}", address());
            std::thread::sleep(Duration::from_millis(500));
        }
        eprintln!("same address after a restart, in {:?}", t0.elapsed());
        // No Try again: a call fails on the dead socket until the row has
        // found its own way back.
        let t0 = std::time::Instant::now();
        let call = || tokio::time::timeout(Duration::from_secs(5), server_invoke(added.id.clone(), "list_projects".into(), json!({}), None));
        while !matches!(call().await, Ok(Ok(_))) {
            assert!(t0.elapsed() < Duration::from_secs(90), "never came back: {:?}", list_servers()[0].error);
            tokio::time::sleep(Duration::from_millis(500)).await;
        }
        eprintln!("answered after the restart in {:?}", t0.elapsed());
        assert!(list_servers()[0].fix.is_none(), "asked the reader for something");
        remove_server(added.id).await.unwrap();

        // Over SSH: the address rides the login.
        let added = add_ssh_server(line, Some("vps".into()), None).await.map_err(|f| f.message).unwrap();
        connected("by SSH");
        assert_eq!(list_servers()[0].url, first.replacen("https://", "wss://", 1));
        assert!(!std::fs::read_to_string(home.join("servers.json")).unwrap().contains(&token));

        // No login: a destination that answers nothing, and the tunnel instead.
        conns().iter_mut().find(|c| c.saved.id == added.id).unwrap().saved.ssh =
            Some(ssh::Target { dest: "root@192.0.2.1".into(), port: None });
        set_server_on(added.id.clone(), true).await.unwrap();
        connected("by tunnel, the login failing");
        let live = conns().iter().find(|c| c.saved.id == added.id).unwrap().live.clone();
        assert!(live.is_some_and(|l| l.0.starts_with("wss://")), "connected by tunnel");
        remove_server(added.id).await.unwrap();
    }

    /// Through a real SSH login, in a throwaway `DRAY_HOME`. Kills the `ssh`
    /// process mid-connection and waits for the loop to log in again.
    ///
    /// ```text
    /// DRAY_TEST_SSH="ssh root@host" cargo test servers::tests::reconnects_through_ssh -- --ignored
    /// ```
    #[tokio::test(flavor = "multi_thread")]
    #[ignore]
    async fn reconnects_through_ssh() {
        let line = std::env::var("DRAY_TEST_SSH").expect("DRAY_TEST_SSH");
        let home = std::env::temp_dir().join(format!("dray-ssh-test-{}", uuid::Uuid::new_v4().simple()));
        std::fs::create_dir_all(&home).unwrap();
        std::env::set_var("DRAY_HOME", &home);
        let (tx, mut rx) = mpsc::unbounded_channel();
        start(Sink::new(move |event, payload| {
            let _ = tx.send((event.to_string(), payload));
        }))
        .await;

        let added = add_ssh_server(line, Some("vps".into()), None).await.map_err(|f| f.message).unwrap();
        next_event(&mut rx, |e, p| e == "servers_changed" && p[0]["status"] == "connected").await;
        let saved = std::fs::read_to_string(home.join("servers.json")).unwrap();
        assert!(saved.contains("\"dest\""), "{saved}");
        // Stored only beside a tunnel address, for connecting without a login.
        let stored = crate::issues::credential(&credential_name(&added.id)).await;
        assert_eq!(stored.is_some(), !list_servers()[0].url.is_empty(), "a token only beside a tunnel");
        assert!(server_invoke(added.id.clone(), "list_projects".into(), json!({}), None).await.is_ok());

        let port = conns()[0].live.clone().unwrap().0.rsplit(':').next().unwrap().to_string();
        let killed = std::process::Command::new("pkill")
            .args(["-f", &format!("127.0.0.1:{port}:127.0.0.1:7317")])
            .status()
            .unwrap();
        assert!(killed.success(), "no ssh to kill");
        next_event(&mut rx, |e, p| e == "servers_changed" && p[0]["status"] == "disconnected").await;
        next_event(&mut rx, |e, p| e == "servers_changed" && p[0]["stage"] == "finding").await;
        next_event(&mut rx, |e, p| e == "servers_changed" && p[0]["status"] == "connected").await;
        assert!(server_invoke(added.id.clone(), "list_projects".into(), json!({}), None).await.is_ok());

        rename_server(added.id.clone(), " box ".into()).await.unwrap();
        assert_eq!(list_servers()[0].name, "box");
        assert!(std::fs::read_to_string(home.join("servers.json")).unwrap().contains("\"box\""));
        assert!(list_servers()[0].named);
        rename_server(added.id.clone(), "  ".into()).await.unwrap();
        assert!(!list_servers()[0].named, "empty puts the host back");

        set_server_on(added.id.clone(), false).await.unwrap();
        assert!(!list_servers()[0].on);
        assert!(server_invoke(added.id.clone(), "list_projects".into(), json!({}), None).await.is_err());
        set_server_on(added.id.clone(), true).await.unwrap();
        next_event(&mut rx, |e, p| e == "servers_changed" && p[0]["status"] == "connected").await;
        remove_server(added.id).await.unwrap();
    }

    /// One of the two apps of the test below, in a process of its own.
    #[tokio::test]
    #[ignore = "run by two_apps_writing_at_once_lose_nothing"]
    async fn one_of_two_apps() {
        let (Ok(me), Ok(home)) = (std::env::var("DRAY_TEST_APP"), std::env::var("DRAY_HOME")) else { return };
        let home = std::path::PathBuf::from(home);
        let wait = |name: String| {
            let mark = home.join(name);
            async move {
                for _ in 0..3000 {
                    if mark.exists() {
                        return;
                    }
                    tokio::time::sleep(Duration::from_millis(10)).await;
                }
                panic!("{} never came", mark.display());
            }
        };
        let saved = crate::machines::load().await;
        *SEEN.lock().unwrap() = saved.clone();
        conns().extend(saved.into_iter().map(Conn::new));
        std::fs::write(home.join(format!("ready-{me}")), "").unwrap();
        wait("go".into()).await;
        for i in 0..25 {
            conns().push(Conn::new(test_row(&format!("{me}-new-{i}"))));
            save().await.unwrap();
            conns().retain(|c| c.saved.id != format!("{me}-old-{i}"));
            save().await.unwrap();
            {
                let mut list = conns();
                let shared = list.iter_mut().find(|c| c.saved.id == "shared").unwrap();
                match me.as_str() {
                    "a" => shared.saved.name = format!("name-{i}"),
                    _ => shared.saved.ignored = Some(format!("1.0.{i}")),
                }
            }
            save().await.unwrap();
        }
        std::fs::write(home.join(format!("done-{me}")), "").unwrap();
        wait(format!("done-{}", if me == "a" { "b" } else { "a" })).await;
        save().await.unwrap();
        let mut mine = own_rows(&conns());
        let mut file = crate::machines::try_load().await.unwrap();
        mine.sort_by(|a, b| a.id.cmp(&b.id));
        file.sort_by(|a, b| a.id.cmp(&b.id));
        assert_eq!(mine, file, "the app shows what the file says");
    }

    /// Off, so nothing is dialed.
    fn test_row(id: &str) -> Saved {
        serde_json::from_value(json!({ "id": id, "name": id, "url": format!("ws://{id}"), "off": true })).unwrap()
    }

    #[test]
    fn two_apps_writing_at_once_lose_nothing() {
        let home = std::env::temp_dir().join(format!("dray-two-apps-{}", uuid::Uuid::new_v4().simple()));
        std::fs::create_dir_all(&home).unwrap();
        let old = ["a", "b"].iter().flat_map(|app| (0..25).map(move |i| test_row(&format!("{app}-old-{i}"))));
        let start: Vec<Saved> = std::iter::once(test_row("shared")).chain(old).collect();
        std::fs::write(home.join("servers.json"), serde_json::to_string(&start).unwrap()).unwrap();
        let apps = ["a", "b"].map(|app| {
            std::process::Command::new(std::env::current_exe().unwrap())
                .args(["servers::tests::one_of_two_apps", "--exact", "--ignored", "--nocapture"])
                .env("DRAY_HOME", &home)
                .env("DRAY_TEST_APP", app)
                .stdout(std::process::Stdio::piped())
                .stderr(std::process::Stdio::piped())
                .spawn()
                .unwrap()
        });
        let ready = || ["ready-a", "ready-b"].iter().all(|mark| home.join(mark).exists());
        let until = std::time::Instant::now() + Duration::from_secs(20);
        while !ready() && std::time::Instant::now() < until {
            std::thread::sleep(Duration::from_millis(10));
        }
        std::fs::write(home.join("go"), "").unwrap();
        for app in apps {
            let out = app.wait_with_output().unwrap();
            let said = [out.stdout, out.stderr].map(|o| String::from_utf8_lossy(&o).into_owned()).concat();
            assert!(out.status.success() && said.contains("1 passed"), "{said}");
        }
        let list: Vec<Saved> = serde_json::from_str(&std::fs::read_to_string(home.join("servers.json")).unwrap()).unwrap();
        let mut ids: Vec<&str> = list.iter().map(|s| s.id.as_str()).collect();
        ids.sort();
        let new = ["a", "b"].iter().flat_map(|app| (0..25).map(move |i| format!("{app}-new-{i}")));
        let mut want: Vec<String> = std::iter::once("shared".to_string()).chain(new).collect();
        want.sort();
        assert_eq!(ids, want);
        let shared = list.iter().find(|s| s.id == "shared").unwrap();
        assert_eq!((shared.name.as_str(), shared.ignored.as_deref()), ("name-24", Some("1.0.24")));
        std::fs::remove_dir_all(home).ok();
    }
}

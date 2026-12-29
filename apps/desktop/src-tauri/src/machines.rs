//! Other machines a Dray server reaches for `dray --machine`, in every server
//! — a Linux `dray-serve`, a headless Mac, the Mac app's own background one
//! (#760). The list is `servers.json` beside this server's sessions, tokens in
//! `credentials.json` under `server:<id>`. Trust is per token: a machine
//! reaches whatever it was handed a token for, in either direction.
//!
//! A link is made per call and kept a few seconds after it ([`PARKED`]), so the
//! next call of one errand skips the connect; nothing here reconnects. An SSH
//! machine's login is the slow part and is kept while `ssh` lives. The Mac app
//! holds live connections of its own over the same file for its screens
//! ([`crate::servers`]); on a Mac the file has one writer at a time, the app
//! while it is open.

use crate::{ssh, store};
use futures_util::{SinkExt, Stream, StreamExt};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::{
    collections::{HashMap, HashSet},
    future::Future,
    sync::{LazyLock, Mutex},
    time::{Duration, Instant},
};
use tokio_tungstenite::tungstenite::{client::IntoClientRequest, Message};

/// How long a probe or a reconnect may take to be admitted.
pub const ADMIT: Duration = Duration::from_secs(5);

/// A forwarded `dray session new` makes a worktree and spawns an agent before
/// it answers.
const CALL: Duration = Duration::from_secs(120);

/// What asking every machine at once gives each: a cold SSH login included,
/// so a typo'd session id or a dead machine costs this and no more.
pub const SWEEP: Duration = Duration::from_secs(15);

/// What a machine that lately let a whole wait run out gets to connect in,
/// when every machine is asked at once ([`swept`]).
const QUICK: Duration = Duration::from_secs(1);

/// How long one run-out wait counts against a machine.
const SILENT_FOR: Duration = Duration::from_secs(120);

/// How long a connection is kept for the next call. Under the collectors' 10s,
/// or a machine they ask would stream its events here for good.
const PARK: Duration = Duration::from_secs(5);

/// How long a kept connection is trusted without asking the machine first.
const TRUSTED: Duration = Duration::from_secs(1);

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Saved {
    pub id: String,
    pub name: String,
    /// Empty for an SSH server, whose address is a port forwarded per connect.
    /// Always written: a build from before SSH requires it, and one entry it
    /// cannot parse is the whole list gone.
    #[serde(default)]
    pub url: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ssh: Option<ssh::Target>,
    /// The reader turned the connection off; the row stays.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub off: bool,
    /// The server takes beta releases, which also means stable ones. Its own,
    /// never the app's. A bool rather than a channel enum: a value an older
    /// build cannot spell fails the line, and one line is the whole list.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub beta: bool,
    /// A release the reader chose to ignore. Only that one: a newer release
    /// is offered again.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ignored: Option<String>,
    /// The boat sandbox this machine is, once it has said and boat agreed.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub boat: Option<BoatLink>,
    /// The Dray Cloud machine this is, by its sandbox id (#857). Listed by the
    /// control plane, never added by hand, and drawn as no row of its own.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cloud: Option<String>,
    /// A Dray Cloud machine that is a bot's own, not one task's (#1820): it
    /// gets a row in Settings like any server, and only ever pauses.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub cloud_bot: bool,
    /// The sandbox on the reader's own Boat account this task machine is
    /// (#1861), made by this server and drawn, like a Cloud one, as no row.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub byo: Option<String>,
    /// The `os` its last welcome said, so Settings draws the right machine
    /// while it is off or unreachable.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub os: Option<String>,
    /// Fields a newer build wrote, carried back untouched — the index's own
    /// `unknown` bargain, since this file is rewritten whole too.
    #[serde(flatten)]
    pub unknown: serde_json::Map<String, Value>,
}

/// Which boat sandbox a saved machine is, and where its login last reached it.
/// The address is how an alias is known to still be this sandbox's: one that no
/// longer points there has been aimed elsewhere and is left alone.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct BoatLink {
    pub id: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub endpoint: Option<String>,
}

impl Saved {
    /// What a reader typed to add it: the SSH line, else the address.
    pub fn address(&self) -> String {
        self.ssh.as_ref().map(ssh::Target::line).unwrap_or_else(|| self.url.clone())
    }

    /// The sandbox provider that made it, as analytics names it: `cloud` for
    /// Dray Cloud, `boat` for a boat sandbox or one on the reader's own Boat,
    /// `plugin` for any plugin's. `None` for a kept machine.
    pub fn sandbox(&self) -> Option<&'static str> {
        if self.cloud.is_some() {
            Some("cloud")
        } else if let Some(mark) = &self.byo {
            Some(crate::byo_boat::sandbox::Provider::of_byo(mark).0.metric())
        } else if self.boat.is_some() {
            Some("boat")
        } else {
            None
        }
    }

    /// A task machine whose start never finished: [`add_unfinished_byo`]'s row.
    pub fn unfinished_byo(&self) -> bool {
        self.byo.is_some() && self.url.is_empty()
    }

    /// The name it gets when the reader gives none.
    pub fn unnamed(&self) -> String {
        match &self.ssh {
            Some(target) => target.host().to_string(),
            None => default_name(&self.url),
        }
    }
}

pub fn credential_name(id: &str) -> String {
    format!("server:{id}")
}

async fn path() -> anyhow::Result<std::path::PathBuf> {
    Ok(store::get_home_app_dir().await?.join("servers.json"))
}

type Writing = (tokio::sync::MutexGuard<'static, ()>, Option<std::fs::File>);

/// Serializes `servers.json` rewrites, like every other whole-file write here,
/// and against the Mac app's own process or its server's. Held from the read a
/// write is based on.
async fn writing() -> Writing {
    static SAVE: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());
    let one = SAVE.lock().await;
    (one, store::lock_across_processes("servers.json").await)
}

/// The saved list, read fresh: the Mac app may have changed it since.
pub async fn load() -> Vec<Saved> {
    try_load().await.unwrap_or_else(|e| {
        eprintln!("[servers read err] {e:#}");
        Vec::new()
    })
}

/// [`load`], telling a file that failed to read from one that lists none.
pub async fn try_load() -> anyhow::Result<Vec<Saved>> {
    store::read_json(&path().await?).await
}

/// An app's save: `merge` is given the file as it is now, or `None` where there
/// is none to read, and answers the list to write. Held under the lock from
/// that read on, so nobody's write lands in between. Answers what the file holds.
pub async fn save(merge: impl FnOnce(Option<Vec<Saved>>) -> Vec<Saved>) -> Result<Vec<Saved>, String> {
    let guard = writing().await;
    // A missing file reads as an empty list, which would say every server was
    // removed by somebody else.
    let there = match path().await {
        Ok(path) => tokio::fs::try_exists(path).await.unwrap_or(false),
        Err(_) => false,
    };
    let file = if there { try_load().await.ok() } else { None };
    let list = merge(file.clone());
    if file.as_ref() != Some(&list) {
        write(&list, guard).await?;
    }
    Ok(list)
}

/// An app's list `mine` put on the `file`'s. `base` is the file as that app
/// last knew it, so a difference from it is the app's own edit, and all the
/// rest is what the file says: another app on this home (#2643) and the Mac's
/// server, which makes the task machines, both write it too.
pub fn merged(base: &[Saved], mine: &[Saved], file: &[Saved]) -> Vec<Saved> {
    fn of<'a>(list: &'a [Saved], id: &str) -> Option<&'a Saved> {
        list.iter().find(|s| s.id == id)
    }
    let mut out = Vec::new();
    for theirs in file {
        match (of(base, &theirs.id), of(mine, &theirs.id)) {
            (base, Some(mine)) => out.push(edited(base.unwrap_or(theirs), mine, theirs)),
            (None, None) => out.push(theirs.clone()),
            // Removed in this app.
            (Some(_), None) => {}
        }
    }
    let added = mine.iter().filter(|s| of(base, &s.id).is_none() && of(file, &s.id).is_none());
    // Every app lists the account's Cloud machines for itself, so another one
    // may have given this machine its row first.
    let twice = |s: &Saved| s.cloud.is_some() && file.iter().any(|f| f.cloud == s.cloud);
    out.extend(added.filter(|s| !twice(s)).cloned());
    out
}

/// `theirs` with each field that `mine` moved off `base`.
fn edited(base: &Saved, mine: &Saved, theirs: &Saved) -> Saved {
    let fields = |s: &Saved| match serde_json::to_value(s) {
        Ok(Value::Object(fields)) => fields,
        _ => Default::default(),
    };
    let (base, ours, mut out) = (fields(base), fields(mine), fields(theirs));
    for key in base.keys().chain(ours.keys()).filter(|key| base.get(*key) != ours.get(*key)) {
        match ours.get(key) {
            Some(value) => out.insert(key.clone(), value.clone()),
            None => out.remove(key),
        };
    }
    let mut out = serde_json::from_value(Value::Object(out)).unwrap_or_else(|_| mine.clone());
    // The server moves a task machine, and the app's word on one is whether it
    // is on, once it has seen it finished.
    if mine.byo.is_some() {
        out.url = theirs.url.clone();
        if mine.unfinished_byo() {
            out.off = theirs.off;
        }
    }
    out
}

/// What every client hears after this server rewrites `servers.json` itself.
/// The Mac app reloads its list on it from its own server.
pub const SERVERS_WRITTEN: &str = "servers_written";

/// The server's own write, made only while no app is connected to it. One
/// that connected meanwhile read its list before this landed, so it is told
/// to read again; [`crate::serve`] tells every app that connects the same.
async fn write(list: &[Saved], guard: Writing) -> Result<(), String> {
    let path = path().await.map_err(|e| e.to_string())?;
    let body = serde_json::to_string_pretty(list).map_err(|e| e.to_string())?;
    store::write_durable(&path, body, guard).await.map_err(|e| format!("{e:#}"))?;
    tokio::spawn(crate::serve::host_call("reload_servers", Value::Null));
    // Broadcast too: an app still connected but not answering as host — one
    // whose host turn was taken by a connection now gone — hears this alone.
    crate::serve::HUB.publish(SERVERS_WRITTEN, &Value::Null);
    tokio::spawn(announce_sharing());
    Ok(())
}

/// What `share_machines` answers and `machines_shared` carries: whether this
/// server shares its machines (#847), and which a client holding its token
/// reaches through it, by id and name. Off, those are the machines holding a
/// task of one of this server's bots (#1660), and the Boat task machines this
/// server made with its key (#1957): either the bot reaches them already, or
/// the client asked for the machine itself, so its reader gains no reach, and
/// a client following this list is how it finds a task one hop further away.
/// `byo` marks a Boat task machine, which the client wakes and drops here.
pub async fn sharing() -> Value {
    let on = crate::settings::read().await.share_machines;
    let machines: Vec<Value> = relayed(on)
        .await
        .iter()
        .map(|s| match &s.byo {
            Some(mark) => {
                let provider = crate::byo_boat::sandbox::Provider::of_byo(mark).0.id();
                json!({ "id": s.id, "name": s.name, "byo": true, "provider": provider })
            }
            None => json!({ "id": s.id, "name": s.name }),
        })
        .collect();
    json!({ "on": on, "machines": machines })
}

/// The machines a client reaches through this server, with sharing `on` or off.
async fn relayed(on: bool) -> Vec<Saved> {
    let tasks = match on {
        true => Default::default(),
        false => crate::remote_reports::tracked_machines().await,
    };
    relayable(load().await, on, &tasks)
}

/// [`relayed`]'s rule on a list in hand: every machine on with sharing on,
/// else the ones in `tasks` and the Boat task machines, and never one turned off.
fn relayable(list: Vec<Saved>, on: bool, tasks: &std::collections::HashSet<String>) -> Vec<Saved> {
    list.into_iter().filter(|s| !s.off && (on || s.byo.is_some() || tasks.contains(&s.id))).collect()
}

/// The switch on Settings → Servers and `dray machine share`.
pub async fn set_sharing(on: bool) -> Result<Value, String> {
    crate::settings::update(|s| s.share_machines = on).await.map_err(|e| format!("{e:#}"))?;
    announce_sharing().await;
    Ok(sharing().await)
}

/// Tells every client what is shared now: after the switch, a list write, or a
/// bot's task landing on a machine or leaving its last one. The Mac app's own
/// list writes have no hub to tell, so a phone catches those up on its next connect.
pub async fn announce_sharing() {
    crate::serve::HUB.publish("machines_shared", &sharing().await);
    SHARING_MOVED.notify_waiters();
}

/// Woken on every change to what is shared, so a live relay can stop at once.
pub static SHARING_MOVED: tokio::sync::Notify = tokio::sync::Notify::const_new();

/// Whether `id` is shared still: [`sharing`] lists it.
pub async fn still_shared(id: &str) -> bool {
    shared(id).await.is_ok()
}

/// A machine [`sharing`] lists, by id.
async fn shared(id: &str) -> Result<Saved, String> {
    let on = crate::settings::read().await.share_machines;
    relayed(on).await.into_iter().find(|s| s.id == id).ok_or_else(|| match on {
        true => "this server shares no such machine".into(),
        false => "this server does not share its machines".into(),
    })
}

/// A socket to shared machine `id` that has said `hello` under that machine's
/// token and read nothing back, so its welcome or refusal reaches the client
/// the relay is for.
pub async fn relay(id: &str, mut hello: Value) -> Result<Socket, String> {
    let saved = shared(id).await?;
    let (url, token) = reach(&saved).await?;
    hello["token"] = token.into();
    let attempt = async {
        let mut ws = crate::wire::open(&url).await.map_err(|e| format!("could not reach {}: {e}", saved.name))?;
        ws.send(Message::text(hello.to_string())).await.map_err(|e| e.to_string())?;
        Ok(ws)
    };
    let opened = tokio::time::timeout(ADMIT, attempt).await.unwrap_or_else(|_| Err(format!("{} did not answer in time", saved.name)));
    if opened.is_err() {
        drop_login(&saved.id, &url);
    }
    opened
}

/// Where shared machine `id` serves `/file` and `/upload`, and its token.
pub async fn relay_http(id: &str) -> Result<(String, String), String> {
    http_reach(&shared(id).await?).await
}

/// Where `saved` serves `/file` and `/upload`, and its token.
pub async fn http_reach(saved: &Saved) -> Result<(String, String), String> {
    let (url, token) = reach(saved).await?;
    let base = match url.strip_prefix("wss://") {
        Some(rest) => format!("https://{rest}"),
        None => url.replacen("ws://", "http://", 1),
    };
    Ok((base, token))
}

/// Spelled the way a reader types it — `host:port`, `http://…`, `ws://…`, or
/// a tunnel's `https://…`/`wss://…` — and answered as the URL the socket opens.
pub fn normalize(url: &str) -> Result<String, String> {
    let url = url.trim().trim_end_matches('/');
    let url = if let Some(rest) = url.strip_prefix("http://") {
        format!("ws://{rest}")
    } else if let Some(rest) = url.strip_prefix("https://") {
        format!("wss://{rest}")
    } else if url.starts_with("ws://") || url.starts_with("wss://") {
        url.to_string()
    } else {
        format!("ws://{url}")
    };
    let request = url.as_str().into_client_request().map_err(|e| format!("not an address: {e}"))?;
    if request.uri().host().is_none() {
        return Err("not an address: no host".into());
    }
    Ok(url)
}

/// The host, which is what a reader would call it if asked.
pub fn default_name(url: &str) -> String {
    url.into_client_request()
        .ok()
        .and_then(|r| r.uri().host().map(str::to_string))
        .unwrap_or_else(|| url.to_string())
}

pub type Socket = tokio_tungstenite::WebSocketStream<tokio_tungstenite::MaybeTlsStream<crate::wire::Wire>>;

/// The server's first frame once admitted: its core version, the CLI release
/// it shipped in, and whether an update already landed on disk that it is not
/// running yet. A server from before sends none of them.
#[derive(Debug, Default, Clone, PartialEq, Serialize, Deserialize)]
pub struct Welcome {
    #[serde(default)]
    pub version: Option<String>,
    #[serde(default)]
    pub release: Option<String>,
    #[serde(default)]
    pub stale: bool,
    /// `std::env::consts::OS` on the server.
    #[serde(default)]
    pub os: Option<String>,
    /// The server took a hello's `forward`. One from before reads that hello as
    /// an ordinary client's and says nothing of it.
    #[serde(default)]
    pub forwarding: bool,
    /// The server takes a phone's dictation now. Always true from Dray.app's
    /// own server; from a `dray-serve`, only once a model is ready (#1731).
    #[serde(default)]
    pub dictation: bool,
    /// The server runs a model and answers the transcription commands, model
    /// or not. Absent from a server older than #1731.
    #[serde(default)]
    pub transcription: bool,
    /// Dray.app's own server, said outright. Absent from one older than
    /// #1731, which [`Welcome::is_mac_app`] reads off `dictation` instead.
    #[serde(default)]
    pub app: Option<bool>,
    #[serde(default)]
    pub dev: bool,
    /// The server numbers terminals, so a row can hold several on it (#2206).
    #[serde(default)]
    pub terminal_tabs: bool,
    /// [`crate::serve::server_id`] of the token that admitted it, the same
    /// through a relay as reached directly.
    #[serde(default)]
    pub identity: Option<String>,
}

impl Welcome {
    /// Dray.app's server on another Mac: it follows that app's updater, so it
    /// is measured against app releases and has no `update_server`.
    ///
    /// `dictation` alone said so until a `dray-serve` could transcribe too;
    /// it still answers for a server that does not say `app`.
    pub fn is_mac_app(&self) -> bool {
        self.app.unwrap_or(self.dictation) && self.release.is_none() && !self.dev
    }
}

/// The TLS setup every `wss://` connect shares. Left to tokio-tungstenite, each
/// connect reads the system's roots afresh, which on a Mac parses every
/// certificate's trust settings plist: ~75ms of CPU per connect, which relayed
/// machines retrying made most of the app's idle CPU (#2314). Read once, so a
/// root added to the keychain later needs a relaunch.
pub fn tls() -> Option<tokio_tungstenite::Connector> {
    static CONFIG: LazyLock<std::sync::Arc<rustls::ClientConfig>> = LazyLock::new(|| {
        // `main` installs it first, but a test reaching a `ws://` socket does not.
        crate::install_tls();
        let mut roots = rustls::RootCertStore::empty();
        let found = rustls_native_certs::load_native_certs();
        if !found.errors.is_empty() {
            eprintln!("[tls] some system roots did not load: {:?}", found.errors);
        }
        roots.add_parsable_certificates(found.certs);
        std::sync::Arc::new(rustls::ClientConfig::builder().with_root_certificates(roots).with_no_client_auth())
    });
    Some(tokio_tungstenite::Connector::Rustls(CONFIG.clone()))
}

/// How `admit_with` opens a refusal: the server answered, so retrying cannot help.
pub const REFUSED: &str = "the server refused: ";

/// How long a relay may take to answer for the machine behind it. The relay's
/// own wait is an SSH login and then [`ADMIT`], so a client giving up at
/// `ADMIT` too never heard why the machine did not answer (#2316).
const RELAYED: Duration = if cfg!(test) { Duration::from_secs(6) } else { Duration::from_secs(15) };

/// Why a hello was not admitted.
#[derive(Debug, PartialEq)]
pub enum Miss {
    /// No socket opened, so nothing at the address answered.
    Unopened(String),
    /// The socket opened and nothing answered the hello. Through a relay that
    /// is the machine behind it, the relay itself having answered.
    Silent,
    /// The server's own words, or the socket's.
    Said(String),
}

/// Connects and says `hello`. Answers the admitted socket, or why not.
pub async fn admit_with(url: &str, hello: Value) -> Result<(Socket, Welcome), String> {
    let relayed = names_a_machine(&hello);
    let why = match try_admit(url, hello).await {
        Ok(admitted) => return Ok(admitted),
        Err(Miss::Said(e)) => return Err(e),
        Err(Miss::Silent) if relayed => return Err("the machine behind it did not answer in time".into()),
        Err(Miss::Silent) => format!("{url} did not answer in time"),
        Err(Miss::Unopened(why)) => why,
    };
    match tailnet_host(url) {
        Some(host) => Err(unreached(crate::tailscale::reach(host).await).into()),
        None => Err(why),
    }
}

fn names_a_machine(hello: &Value) -> bool {
    hello.get("via").is_some_and(|via| !via.is_null())
}

/// [`admit_with`], telling a server never reached from one that stayed silent.
pub async fn try_admit(url: &str, hello: Value) -> Result<(Socket, Welcome), Miss> {
    let relayed = names_a_machine(&hello);
    let open = crate::wire::open(url);
    let started = tokio::time::Instant::now();
    let mut ws = tokio::time::timeout(ADMIT, open)
        .await
        .map_err(|_| Miss::Unopened(format!("{url} did not answer in time")))?
        .map_err(|e| Miss::Unopened(format!("could not reach {url}: {e}")))?;
    let answer = async {
        ws.send(Message::text(hello.to_string())).await.map_err(|e| Miss::Said(e.to_string()))?;
        loop {
            match ws.next().await {
                Some(Ok(Message::Text(text))) => {
                    let frame: Value = serde_json::from_str(&text).unwrap_or_default();
                    return match frame.get("err").and_then(Value::as_str) {
                        Some(err) if relayed && !refuses(err) => Err(Miss::Said(err.to_string())),
                        Some(err) => Err(Miss::Said(format!("{REFUSED}{err}"))),
                        None => Ok((ws, serde_json::from_value(frame).unwrap_or_default())),
                    };
                }
                Some(Ok(Message::Ping(_) | Message::Pong(_))) => continue,
                Some(Err(e)) => return Err(Miss::Said(e.to_string())),
                _ => return Err(Miss::Said("the server closed the connection".to_string())),
            }
        }
    };
    let until = if relayed { tokio::time::Instant::now() + RELAYED } else { started + ADMIT };
    tokio::time::timeout_at(until, answer).await.unwrap_or(Err(Miss::Silent))
}

/// Whether `err`, answered through a relay, is a server refusing the hello
/// rather than the relay saying it could not reach the machine, which
/// retrying can cure. Told by the words, since a relay of any age sends both
/// in one shape.
fn refuses(err: &str) -> bool {
    err == crate::serve::WRONG_TOKEN || err.contains("speaks serve protocol")
}

/// The `*.ts.net` name `url` points at. Such an address answers nobody off
/// the tailnet, and its server has no other way in by choice (#1712).
fn tailnet_host(url: &str) -> Option<&str> {
    let host = url.split("://").nth(1).unwrap_or(url).split(['/', ':']).next().unwrap_or_default();
    host.ends_with(".ts.net").then_some(host)
}

/// Why a tailnet machine did not answer, blaming Tailscale here only when it is off.
fn unreached(reach: crate::tailscale::Reach) -> &'static str {
    use crate::tailscale::Reach;
    match reach {
        Reach::Off => "Only reachable over Tailscale, and Tailscale isn't on here. Turn it on to reach it.",
        Reach::Offline => "Offline on Tailscale. It may be asleep, or have Tailscale off.",
        Reach::Online => "Online on Tailscale, but Dray isn't answering there.",
        Reach::Unseen => "Tailscale here can't see this machine.",
    }
}

/// SSH logins kept up between calls, by machine id. Dropping one kills `ssh`.
static TUNNELS: LazyLock<Mutex<HashMap<String, ssh::Tunnel>>> = LazyLock::new(Default::default);

/// Held across a login, per machine, so two calls at once share one rather
/// than the second replacing — and killing — the tunnel the first is using.
/// Per machine, or asking every machine at once logs into them in turn.
static OPENING: LazyLock<Mutex<HashMap<String, std::sync::Arc<tokio::sync::Mutex<()>>>>> =
    LazyLock::new(Default::default);

fn tunnels() -> std::sync::MutexGuard<'static, HashMap<String, ssh::Tunnel>> {
    TUNNELS.lock().unwrap_or_else(|e| e.into_inner())
}

fn opening(id: &str) -> std::sync::Arc<tokio::sync::Mutex<()>> {
    OPENING.lock().unwrap_or_else(|e| e.into_inner()).entry(id.to_string()).or_default().clone()
}

/// Drops `id`'s kept login, after any login still opening for it, so one
/// finishing late cannot put itself back.
async fn forget(id: &str) {
    let opening = opening(id);
    let _opening = opening.lock().await;
    tunnels().remove(id);
    parked().remove(id);
    silent().remove(id);
}

/// A live tunnel's address and token.
fn kept(id: &str) -> Option<(String, String)> {
    let mut tunnels = tunnels();
    let tunnel = tunnels.get_mut(id)?;
    match tunnel.alive() {
        true => Some((format!("ws://127.0.0.1:{}", tunnel.port), tunnel.token.clone())),
        false => {
            tunnels.remove(id);
            None
        }
    }
}

/// Where `saved` answers and the token it takes, logging in first for an SSH
/// machine. One whose login fails still answers at the Remote access address
/// its last login read, where it had one.
async fn reach(saved: &Saved) -> Result<(String, String), String> {
    let token = crate::issues::credential(&credential_name(&saved.id)).await.unwrap_or_default();
    let Some(target) = &saved.ssh else {
        // Read again: a wake may have moved it since the caller read its row.
        let now = match saved.byo {
            Some(_) => load().await.into_iter().find(|s| s.id == saved.id && !s.url.is_empty()),
            None => None,
        };
        return Ok((now.map_or_else(|| saved.url.clone(), |s| s.url), token));
    };
    let opening = opening(&saved.id);
    let _opening = opening.lock().await;
    if let Some(reach) = kept(&saved.id) {
        return Ok(reach);
    }
    match ssh::open(target, |_| {}).await {
        Ok(tunnel) => {
            let reach = (format!("ws://127.0.0.1:{}", tunnel.port), tunnel.token.clone());
            // Removed or turned off while this logged in: used once, not kept.
            if load().await.iter().any(|s| s.id == saved.id && !s.off) {
                tunnels().insert(saved.id.clone(), tunnel);
            } else {
                tokio::spawn(async move {
                    tokio::time::sleep(CALL).await;
                    drop(tunnel);
                });
            }
            Ok(reach)
        }
        Err(_) if !saved.url.is_empty() => Ok((saved.url.clone(), token)),
        Err(failure) => Err(explain(failure, &target.line())),
    }
}

/// A failed login as words, since nothing here draws a fix as a control.
/// Trusting a host key stays a person's decision, made in their own `ssh`,
/// never on an agent's say-so.
pub fn explain(failure: ssh::Failure, login: &str) -> String {
    let message = failure.message;
    match failure.fix {
        Some(ssh::Fix::Copy { command }) => format!("{message}\n  {command}"),
        Some(ssh::Fix::TrustHost { key_type, fingerprint, .. }) => format!(
            "{message} Its {key_type} key is {fingerprint}. If that is right, run `{login}` once in a \
             terminal to trust it, then add it again."
        ),
        Some(ssh::Fix::Install) if cfg!(feature = "desktop") => {
            format!("{message} Add it from the app's Settings → Servers, which can install it.")
        }
        Some(ssh::Fix::Install) => {
            format!("{message} Install it there first: curl -fsSL https://www.drayhq.com/install.sh | sh")
        }
        // A reconnect's fix, never an add's; the sentence already says it.
        Some(ssh::Fix::NewAddress) | None => message,
    }
}

/// `counts`: a server that reports claims the sessions it starts on another
/// machine, so that one must not count them too. One with no key leaves them
/// to that machine, which may have one.
fn hello(token: &str) -> Value {
    // No streamed words: this reads its own reply and drops every event.
    json!({ "v": crate::serve::PROTOCOL, "token": token, "counts": crate::analytics::reports(), "deltas": false })
}

async fn admit(url: &str, token: &str, via: Option<&str>) -> Result<(Socket, Welcome), String> {
    let mut hello = hello(token);
    if let Some(machine) = via {
        hello["via"] = machine.into();
    }
    admit_with(url, hello).await
}

/// Machines whose last wait to connect ran out, by id: when, and what was said
/// of it.
static SILENT: LazyLock<Mutex<HashMap<String, (Instant, String)>>> = LazyLock::new(Default::default);

fn silent() -> std::sync::MutexGuard<'static, HashMap<String, (Instant, String)>> {
    SILENT.lock().unwrap_or_else(|e| e.into_inner())
}

/// What was said of `id` when it lately stayed silent.
fn lately_silent(id: &str) -> Option<String> {
    let silent = silent();
    silent.get(id).filter(|(at, _)| at.elapsed() < SILENT_FOR).map(|(_, why)| why.clone())
}

/// Notes how connecting to `id` went. Only a wait that ran its length counts:
/// a machine that refused at once costs nothing to ask again.
fn note_met<T>(id: &str, started: Instant, met: &Result<T, String>) {
    match met {
        Err(why) if started.elapsed() >= ADMIT => silent().insert(id.to_string(), (Instant::now(), why.clone())),
        _ => silent().remove(id),
    };
}

/// A connection kept after its call, still read so a close is seen and events
/// don't pile up. Dropping it closes the socket.
struct Parked {
    key: String,
    welcome: Welcome,
    since: Instant,
    take: tokio::sync::oneshot::Sender<()>,
    socket: tokio::task::JoinHandle<Option<Socket>>,
}

/// One kept connection a machine, by machine id. Two calls at once each have
/// their own, and the last to finish is the one kept.
static PARKED: LazyLock<Mutex<HashMap<String, Parked>>> = LazyLock::new(Default::default);

fn parked() -> std::sync::MutexGuard<'static, HashMap<String, Parked>> {
    PARKED.lock().unwrap_or_else(|e| e.into_inner())
}

fn park(id: &str, line: Line) {
    let Line { mut ws, welcome, key, .. } = line;
    let (take, mut taken) = tokio::sync::oneshot::channel();
    let socket = tokio::spawn(async move {
        let until = tokio::time::sleep(PARK);
        tokio::pin!(until);
        loop {
            tokio::select! {
                // A close already here beats the call come to take it, which
                // would be sent, lost, and never safe to send again.
                biased;
                frame = ws.next() => if !matches!(frame, Some(Ok(frame)) if !frame.is_close()) { return None },
                // Also resolves when the entry is dropped, which is a close.
                taken = &mut taken => match taken {
                    Ok(()) => return Some(ws),
                    Err(_) => break,
                },
                () = &mut until => break,
            }
        }
        ws.close(None).await.ok();
        None
    });
    parked().insert(id.to_string(), Parked { key, welcome, since: Instant::now(), take, socket });
}

/// `id`'s kept connection, where it is still open and was made with `key`.
async fn unpark(id: &str, key: &str) -> Option<Line> {
    let kept = parked().remove(id).filter(|p| p.key == key)?;
    kept.take.send(()).ok()?;
    let mut ws = kept.socket.await.ok()??;
    // A machine gone to sleep closes nothing, and a call into it would wait
    // out its whole budget.
    if kept.since.elapsed() > TRUSTED {
        let pong = async {
            ws.send(Message::Ping(Default::default())).await.ok()?;
            while let Some(Ok(frame)) = ws.next().await {
                if frame.is_pong() {
                    return Some(());
                }
            }
            None
        };
        tokio::time::timeout(QUICK, pong).await.ok()??;
    }
    Some(Line { ws, welcome: kept.welcome, key: kept.key, kept: true })
}

/// Whether something is finding out if silent machine `id` is back.
static CHECKING: LazyLock<Mutex<HashSet<String>>> = LazyLock::new(Default::default);

/// Gives silent machine `saved` a whole wait behind the caller's back, so one
/// too slow for [`QUICK`] — a login over SSH — is still found once it is back.
fn check_back(saved: &Saved) {
    let checking = || CHECKING.lock().unwrap_or_else(|e| e.into_inner());
    if !checking().insert(saved.id.clone()) {
        return;
    }
    let saved = saved.clone();
    tokio::spawn(async move {
        if let Ok(mut ws) = connect(&saved).await {
            ws.close(None).await.ok();
        }
        checking().remove(&saved.id);
    });
}

/// `connecting` to `saved` as one of every machine asked at once: one lately
/// silent gets [`QUICK`] of it, and what was said of it then as the reason.
async fn met_quickly<T>(saved: &Saved, connecting: impl Future<Output = Result<T, String>>) -> Result<T, String> {
    let Some(why) = lately_silent(&saved.id) else { return connecting.await };
    match tokio::time::timeout(QUICK, connecting).await {
        Ok(met) => met,
        Err(_) => {
            check_back(saved);
            Err(why)
        }
    }
}

/// An admitted socket to `saved`. A kept login the server refuses — its token
/// moved, its forward died with a dropped link or a restart there — is dropped
/// and logged into afresh at once: failing the call instead made every machine
/// read as holding nothing to a bare id's sweep after a laptop woke.
async fn connect(saved: &Saved) -> Result<Socket, String> {
    connect_met(saved).await.map(|line| line.ws)
}

/// An admitted connection to a machine.
struct Line {
    ws: Socket,
    welcome: Welcome,
    /// The address and hello it was admitted with: another token or address is
    /// another connection.
    key: String,
    /// Kept from an earlier call rather than opened for this one.
    kept: bool,
}

impl Line {
    fn key(url: &str, token: &str) -> String {
        format!("{url} {}", hello(token))
    }

    /// Runs `cmd` and keeps the connection for the next call. A kept one that
    /// broke before taking the command is replaced once.
    async fn ask(mut self, saved: &Saved, cmd: &str, args: Value) -> Result<Value, Lost> {
        let mut answer = ask(&mut self.ws, &saved.name, cmd, args.clone()).await;
        if self.kept && matches!(answer, Err(Lost { sent: false, .. })) {
            self = connect_met(saved).await.map_err(|e| Lost::unsent(format!("{}: {e}", saved.name)))?;
            answer = ask(&mut self.ws, &saved.name, cmd, args).await;
        }
        let answer = answer?;
        park(&saved.id, self);
        answer.map_err(Lost::unsent)
    }
}

/// The connection the last call to `saved` left, or a new one.
async fn open(saved: &Saved) -> Result<Line, String> {
    if parked().contains_key(&saved.id) {
        let (url, token) = reach(saved).await?;
        if let Some(line) = unpark(&saved.id, &Line::key(&url, &token)).await {
            return Ok(line);
        }
    }
    connect_met(saved).await
}

/// [`connect`], with what the server said on admitting it.
async fn connect_met(saved: &Saved) -> Result<Line, String> {
    let started = Instant::now();
    let met = connect_via(saved, None).await;
    note_met(&saved.id, started, &met);
    met
}

/// [`connect_met`], or with `via` its machine of that id, through its relay.
async fn connect_via(saved: &Saved, via: Option<&str>) -> Result<Line, String> {
    let was_kept = saved.ssh.is_some() && kept(&saved.id).is_some();
    let (url, token) = reach(saved).await?;
    let line = |url: &str, token: &str, (ws, welcome)| Line { ws, welcome, key: Line::key(url, token), kept: false };
    match admit(&url, &token, via).await {
        Ok(admitted) => Ok(line(&url, &token, admitted)),
        Err(e) => {
            drop_login(&saved.id, &url);
            if !was_kept {
                return Err(e);
            }
            let (url, token) = reach(saved).await?;
            let admitted = admit(&url, &token, via).await.inspect_err(|_| drop_login(&saved.id, &url))?;
            Ok(line(&url, &token, admitted))
        }
    }
}

/// Drops `id`'s kept login if it is the one at `url` — only the login that
/// failed, since a retry may have replaced it with a working one meanwhile.
fn drop_login(id: &str, url: &str) {
    let mut tunnels = tunnels();
    if tunnels.get(id).is_some_and(|t| format!("ws://127.0.0.1:{}", t.port) == url) {
        tunnels.remove(id);
    }
}

/// [`call`], refused where the link would carry `args` in the clear: a
/// `ws://` address off this host. Loopback covers an SSH login's forward.
pub async fn call_private(saved: &Saved, cmd: &str, args: Value) -> Result<Value, String> {
    let (url, _) = reach(saved).await?;
    if !private_url(&url) {
        return Err(format!(
            "{} is reached over unencrypted {url}, so no secret goes there. Reach it over SSH or a wss:// address.",
            saved.name
        ));
    }
    call(saved, cmd, args).await
}

/// `wss://`, or `ws://` to this host alone.
pub(crate) fn private_url(url: &str) -> bool {
    if url.starts_with("wss://") {
        return true;
    }
    let Some(rest) = url.strip_prefix("ws://") else { return false };
    let host = rest.split('/').next().unwrap_or_default();
    let host = host.rsplit_once(':').map_or(host, |(h, _)| h);
    matches!(host, "127.0.0.1" | "localhost" | "[::1]")
}

/// Runs serve command `cmd` on `saved`, over the connection the last call left
/// where there is one.
pub async fn call(saved: &Saved, cmd: &str, args: Value) -> Result<Value, String> {
    call_met(saved, cmd, args).await.map(|(answer, _)| answer)
}

/// [`call`], with the server's welcome beside its answer.
pub async fn call_met(saved: &Saved, cmd: &str, args: Value) -> Result<(Value, Welcome), String> {
    let line = open(saved).await.map_err(|e| format!("{}: {e}", saved.name))?;
    let met = line.welcome.clone();
    line.ask(saved, cmd, args).await.map(|answer| (answer, met)).map_err(|lost| lost.why)
}

/// [`call`], telling a command that may have run there from one that did not.
pub async fn call_once(saved: &Saved, cmd: &str, args: Value) -> Result<Value, Lost> {
    let line = open(saved).await.map_err(|e| Lost::unsent(format!("{}: {e}", saved.name)))?;
    line.ask(saved, cmd, args).await
}

/// [`call`] as one of every machine asked at once, in [`SWEEP`] in all. A
/// machine that lately let a whole wait run out gets [`QUICK`] to connect in.
/// A stopped sandbox is named as stopped and never woken.
pub async fn swept(saved: &Saved, cmd: &str, args: Value) -> Result<Value, String> {
    let started = Instant::now();
    let until = tokio::time::Instant::now() + SWEEP;
    let late = || Err("did not answer in time".to_string());
    let opened = tokio::time::timeout_at(until, met_quickly(saved, open(saved))).await.unwrap_or_else(|_| {
        note_met::<Line>(&saved.id, started, &late());
        late()
    });
    let line = match opened {
        Ok(line) => line,
        Err(e) => {
            let stopped = tokio::time::timeout_at(until, stopped(saved)).await.unwrap_or(false);
            return Err(format!("{}: {}", saved.name, if stopped { "its sandbox is stopped" } else { &e }));
        }
    };
    tokio::time::timeout_at(until, line.ask(saved, cmd, args))
        .await
        .map_or_else(|_| Err(format!("{} did not answer in time", saved.name)), |answer| answer.map_err(|lost| lost.why))
}

/// Whether `saved` is a task machine its provider says is stopped.
async fn stopped(saved: &Saved) -> bool {
    match &saved.byo {
        Some(mark) => crate::byo_boat::stopped(mark).await == Some(true),
        None => false,
    }
}

/// Asks every machine turned on at once, answering each as it comes with its
/// place in the list. Each is asked on a task of its own, so a caller that has
/// what it came for leaves without cutting off a login the next call wants.
pub async fn sweep(cmd: &'static str, args: Value) -> impl Stream<Item = (usize, Saved, Result<Value, String>)> + Unpin {
    let asks = futures_util::stream::FuturesUnordered::new();
    for (at, saved) in load().await.into_iter().filter(|m| !m.off).enumerate() {
        let args = args.clone();
        asks.push(tokio::spawn(async move {
            let answer = swept(&saved, cmd, args).await;
            (at, saved, answer)
        }));
    }
    asks.filter_map(|asked| std::future::ready(asked.ok()))
}

/// [`call_met`], keeping the welcome when the command itself fails: Err only
/// where nothing admitted us, so who refused is known beside the refusal. For
/// the collectors, whose next call is past [`PARK`], so nothing is kept.
pub async fn call_answered(saved: &Saved, cmd: &str, args: Value) -> Result<(Result<Value, String>, Welcome), String> {
    let mut line = connect_met(saved).await.map_err(|e| format!("{}: {e}", saved.name))?;
    let answer = ask(&mut line.ws, &saved.name, cmd, args).await;
    line.ws.close(None).await.ok();
    Ok((answer.unwrap_or_else(|lost| Err(lost.why)), line.welcome))
}

/// Whether a server answering for a machine, by its welcome's `identity`,
/// is the one that held what `held_by` recorded: any, before one has been
/// recorded, or where it is too old to say. A stopped sandbox's address can
/// reach another sandbox made from the same base, its host key and login the
/// same, whose server holds none of it and would call all of it gone (#2278).
pub fn same_server<'a>(held_by: impl IntoIterator<Item = Option<&'a str>>, identity: Option<&str>) -> bool {
    let Some(identity) = identity else { return true };
    held_by.into_iter().all(|s| s.is_none_or(|s| s == identity))
}

/// What a collector says of a round [`same_server`] refused: down, not gone.
pub fn answered_elsewhere(saved: &Saved) -> String {
    format!("another server answers at {}'s address and holds none of what it was asked for", saved.name)
}

/// [`call`] on machine `machine` of `parent`, through `parent`'s relay (#1660):
/// one this server holds no token for, only a server that reaches it.
pub async fn call_via(parent: &Saved, machine: &str, cmd: &str, args: Value) -> Result<Value, String> {
    let mut line = connect_via(parent, Some(machine)).await.map_err(|e| format!("{}: {e}", parent.name))?;
    let answer = ask(&mut line.ws, &parent.name, cmd, args).await;
    line.ws.close(None).await.ok();
    answer.unwrap_or_else(|lost| Err(lost.why))
}

/// A call with no answer to use.
pub struct Lost {
    pub why: String,
    /// It went and no reply came, so the command may have run there and is
    /// never sent twice.
    pub sent: bool,
}

impl Lost {
    fn unsent(why: String) -> Lost {
        Lost { why, sent: false }
    }
}

/// Sends `cmd` on an admitted socket and answers its reply.
async fn ask(ws: &mut Socket, name: &str, cmd: &str, args: Value) -> Result<Result<Value, String>, Lost> {
    ws.send(Message::text(json!({ "id": 1, "cmd": cmd, "args": args }).to_string()))
        .await
        .map_err(|e| Lost::unsent(e.to_string()))?;
    // Events and the opening `live_state` frame come first and are not ours.
    let answer = async {
        while let Some(message) = ws.next().await {
            let Some(text) = crate::serve::frame_in(message.map_err(|e| e.to_string())?) else { continue };
            let Ok(frame) = serde_json::from_str::<Value>(&text) else { continue };
            if frame.get("id") != Some(&json!(1)) {
                continue;
            }
            return Ok(match frame.get("err") {
                Some(err) => Err(err.as_str().map(str::to_string).unwrap_or_else(|| err.to_string())),
                None => Ok(frame.get("ok").cloned().unwrap_or(Value::Null)),
            });
        }
        Err(format!("{name} closed the connection before it answered"))
    };
    tokio::time::timeout(CALL, answer)
        .await
        .unwrap_or_else(|_| Err(format!("{name} did not answer in time")))
        .map_err(|why| Lost { why, sent: true })
}

/// By name, or by id where two machines share one. An id wins outright, or a
/// machine renamed to another's id would make the cure ambiguous too.
pub fn find(list: &[Saved], name: &str) -> Result<Saved, String> {
    if let Some(saved) = list.iter().find(|s| s.id == name) {
        return Ok(saved.clone());
    }
    let matches: Vec<_> = list.iter().filter(|s| s.name == name).collect();
    match matches.as_slice() {
        [] => Err(format!("no machine named {name} — `dray machine ls` lists them")),
        [one] => Ok((*one).clone()),
        many => Err(format!(
            "{} machines are named {name} — name one by id: {}",
            many.len(),
            many.iter().map(|s| s.id.as_str()).collect::<Vec<_>>().join(", ")
        )),
    }
}

/// A machine to send a request to, refusing one turned off.
pub async fn on(name: &str) -> Result<Saved, String> {
    let saved = find(&load().await, name)?;
    match saved.off {
        true => Err(format!("{} is turned off — `dray machine connect {}` turns it on", saved.name, saved.name)),
        false => Ok(saved),
    }
}

/// A machine as `dray machine` answers it.
pub struct Row {
    pub saved: Saved,
    /// `connected`, `disconnected` or `off`, the app's own words, or `stopped`
    /// for a sandbox at rest.
    pub status: &'static str,
    pub error: Option<String>,
}

/// Whether `saved` answers now: "connected" means it admitted us just now,
/// never that an earlier connection is still kept.
async fn probe(saved: Saved, sweeping: bool) -> Row {
    if saved.off {
        return Row { saved, status: "off", error: None };
    }
    let met = match sweeping {
        true => met_quickly(&saved, connect(&saved)).await,
        false => connect(&saved).await,
    };
    match met {
        Ok(mut ws) => {
            ws.close(None).await.ok();
            Row { saved, status: "connected", error: None }
        }
        Err(_) if sweeping && tokio::time::timeout(ADMIT, stopped(&saved)).await.unwrap_or(false) => {
            Row { saved, status: "stopped", error: None }
        }
        Err(e) => Row { saved, status: "disconnected", error: Some(e) },
    }
}

/// Every machine, each asked at once whether it answers.
pub async fn list() -> Vec<Row> {
    futures_util::future::join_all(load().await.into_iter().map(|saved| probe(saved, true))).await
}

/// Sessions this server can message on other machines, for the `&` picker of a
/// session running here. Ids rather than machines, since this server and the
/// app each have their own name and id for one machine. One that fails to
/// answer reaches nothing: a tag on it would fail too.
pub async fn reachable_sessions() -> Vec<String> {
    let list: Vec<_> = load().await.into_iter().filter(|m| !m.off).collect();
    let asks = list.iter().map(|m| swept(m, "list_session_index_items", json!({ "archived": false })));
    futures_util::future::join_all(asks)
        .await
        .into_iter()
        .filter_map(Result::ok)
        .flat_map(session_ids)
        .collect()
}

fn session_ids(rows: Value) -> Vec<String> {
    let Value::Array(rows) = rows else { return Vec::new() };
    rows.iter().filter_map(|row| Some(row["sessionId"].as_str()?.to_string())).collect()
}

/// A name is how `--machine` picks one, so two may not share it. `except` is
/// the machine being renamed or re-added, which may keep its own.
fn refuse_taken(list: &[Saved], name: &str, except: Option<&str>) -> Result<(), String> {
    match list.iter().any(|s| Some(s.id.as_str()) != except && s.name == name) {
        true => Err(format!("another machine is already named {name} — pick another name")),
        false => Ok(()),
    }
}

/// Adds a machine by address and token, or by SSH login where `token` is
/// `None`. It must admit us first; only a machine that did is saved.
pub async fn add(name: String, address: String, token: Option<String>) -> Result<Row, String> {
    let name = Some(name.trim().to_string()).filter(|n| !n.is_empty());
    // A fresh login, which replaces any kept one once the row is saved.
    let mut fresh = None;
    let (mut saved, token) = match token {
        Some(token) => {
            let url = normalize(&address)?;
            let token = token.trim().to_string();
            if token.is_empty() {
                return Err("a token is required — it is in the server's serve-token file".into());
            }
            admit(&url, &token, None).await?.0.close(None).await.ok();
            let saved = Saved {
                id: String::new(),
                name: String::new(),
                url,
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
            (saved, Some(token))
        }
        None => {
            let target = ssh::parse(&address)?;
            let tunnel = ssh::open(&target, |_| {}).await.map_err(|f| explain(f, &target.line()))?;
            let url = format!("ws://127.0.0.1:{}", tunnel.port);
            if let Err(e) = admit(&url, &tunnel.token, None).await.map(|(ws, _)| drop(ws)) {
                return Err(tunnel.said().unwrap_or(e));
            }
            // The Remote access address, with the token, is the way in when a
            // later login fails; without one there is nothing to keep.
            let url = tunnel.address.as_deref().and_then(|a| normalize(a).ok()).unwrap_or_default();
            let token = (!url.is_empty()).then(|| tunnel.token.clone());
            fresh = Some(tunnel);
            let saved = Saved {
                id: String::new(),
                name: String::new(),
                url,
                ssh: Some(target),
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
            (saved, token)
        }
    };
    let guard = writing().await;
    let mut list = load().await;
    let same = |s: &Saved| match &saved.ssh {
        Some(target) => s.ssh.as_ref() == Some(target),
        None => s.ssh.is_none() && s.url == saved.url,
    };
    let existing = list.iter().position(same);
    saved.name = name.unwrap_or_else(|| saved.unnamed());
    refuse_taken(&list, &saved.name, existing.map(|at| list[at].id.as_str()))?;
    match existing {
        Some(at) => {
            saved.id = list[at].id.clone();
            saved.beta = list[at].beta;
            // Kept as the app's own re-add keeps it: without the link a stopped
            // sandbox has no Resume until some later login relearns it.
            saved.boat = saved.boat.take().or(list[at].boat.take());
            saved.ignored = list[at].ignored.take();
            saved.unknown = std::mem::take(&mut list[at].unknown);
            list[at] = saved.clone();
        }
        None => {
            saved.id = uuid::Uuid::new_v4().simple().to_string()[..8].to_string();
            list.push(saved.clone());
        }
    }
    crate::issues::set_credential(&credential_name(&saved.id), token.as_deref()).await?;
    write(&list, guard).await?;
    forget(&saved.id).await;
    if let Some(tunnel) = fresh {
        tunnels().insert(saved.id.clone(), tunnel);
    }
    Ok(Row { saved, status: "connected", error: None })
}

/// Saves a task machine this server made on the reader's own sandbox account
/// (#1861): the sandbox `mark` names, answering at `url` with `token`. Not
/// admitted first, since its server is still starting; the caller waits on it.
pub async fn add_byo(mark: &str, provider: &str, url: &str, token: &str) -> Result<Saved, String> {
    normalize(url)?;
    let saved = add_unfinished_byo(mark, provider, token).await?;
    finish_byo(&saved.id, url).await
}

/// Saves a task machine whose start is still under way, the moment its
/// sandbox exists: off and with no address, so nothing connects to it, but a
/// row all the same, so a start that fails or is cut off leaves something
/// `byo_boat::watch` finds and deletes rather than a sandbox billing forever.
pub async fn add_unfinished_byo(mark: &str, provider: &str, token: &str) -> Result<Saved, String> {
    let guard = writing().await;
    let mut list = load().await;
    let saved = Saved {
        id: uuid::Uuid::new_v4().simple().to_string()[..8].to_string(),
        // The sandbox's id is a name no other machine has, and the app reads
        // the row as its provider wherever a machine is named.
        name: format!("{provider}-{}", mark.rsplit(':').next().unwrap_or(mark)),
        url: String::new(),
        ssh: None,
        off: true,
        beta: false,
        ignored: None,
        boat: None,
        cloud: None,
        cloud_bot: false,
        byo: Some(mark.to_string()),
        os: Some("linux".into()),
        unknown: Default::default(),
    };
    refuse_taken(&list, &saved.name, None)?;
    crate::issues::set_credential(&credential_name(&saved.id), Some(token)).await?;
    list.push(saved.clone());
    write(&list, guard).await?;
    Ok(saved)
}

/// Gives an unfinished task machine its address and turns it on, once its
/// server has answered there.
pub async fn finish_byo(id: &str, url: &str) -> Result<Saved, String> {
    let url = normalize(url)?;
    let guard = writing().await;
    let mut list = load().await;
    let at = list.iter().position(|s| s.id == id).ok_or("The task machine was removed while it started.")?;
    list[at].url = url;
    list[at].off = false;
    write(&list, guard).await?;
    Ok(list.swap_remove(at))
}

/// Saves the address a wake brought task machine `mark` back at, where it moved.
pub async fn move_byo(mark: &str, url: &str) -> Result<(), String> {
    let url = normalize(url)?;
    let guard = writing().await;
    let mut list = load().await;
    let Some(at) = list.iter().position(|s| s.byo.as_deref() == Some(mark)) else { return Ok(()) };
    if list[at].unfinished_byo() || list[at].url == url {
        return Ok(());
    }
    list[at].url = url;
    write(&list, guard).await
}

/// Takes the token and any open login with it.
pub async fn remove(name: &str) -> Result<Row, String> {
    let guard = writing().await;
    let mut list = load().await;
    let saved = find(&list, name)?;
    list.retain(|s| s.id != saved.id);
    write(&list, guard).await?;
    crate::issues::set_credential(&credential_name(&saved.id), None).await?;
    forget(&saved.id).await;
    Ok(Row { saved, status: "off", error: None })
}

/// Titles of `id`'s tasks that still look unfinished, for a warning before it
/// is removed. Read off the list the app keeps of it (`server-cache/<id>.json`,
/// #871), never the machine itself: the one being removed is usually stopped.
/// None where nothing was kept, a `dray-serve` with no app beside it.
pub async fn unfinished(id: &str) -> Vec<String> {
    let safe = !id.is_empty() && id.chars().all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_');
    let Ok(dir) = store::app_subdir("server-cache").await else { return Vec::new() };
    if !safe {
        return Vec::new();
    }
    let Ok(body) = tokio::fs::read_to_string(dir.join(format!("{id}.json"))).await else { return Vec::new() };
    serde_json::from_str::<Value>(&body).map(|cache| unfinished_in(&cache)).unwrap_or_default()
}

/// Settled tasks are done. Of the rest, one mid-turn — a card waiting on the
/// reader holds the turn open too — one carrying a need line, or one whose PR
/// was last seen open (`prOpen`, which the app adds to each kept row). Read
/// field by field, since the frontend owns the shape.
fn unfinished_in(cache: &Value) -> Vec<String> {
    let rows = cache.get("sessions").and_then(Value::as_array).map(Vec::as_slice).unwrap_or_default();
    rows.iter()
        .filter(|row| row.get("archived").and_then(Value::as_bool) != Some(true))
        .filter(|row| {
            row.get("status").and_then(Value::as_str) == Some("in_progress")
                || row.get("need").is_some_and(|n| !n.is_null())
                || row.get("prOpen").and_then(Value::as_bool) == Some(true)
        })
        .map(|row| row.get("title").and_then(Value::as_str).filter(|t| !t.is_empty()).unwrap_or("Untitled").to_string())
        .collect()
}

/// An empty name puts back the default, its host.
pub async fn rename(name: &str, new_name: &str) -> Result<Row, String> {
    let saved = {
        let guard = writing().await;
        let mut list = load().await;
        let id = find(&list, name)?.id;
        let at = list.iter().position(|s| s.id == id).expect("found above");
        let new_name =
            Some(new_name.trim()).filter(|n| !n.is_empty()).map(str::to_string).unwrap_or_else(|| list[at].unnamed());
        refuse_taken(&list, &new_name, Some(&id))?;
        list[at].name = new_name;
        write(&list, guard).await?;
        list.swap_remove(at)
    };
    Ok(probe(saved, false).await)
}

/// Off keeps the row, its name and its token; requests to it are refused. On
/// answers whether it answers now.
pub async fn set_on(name: &str, on: bool) -> Result<Row, String> {
    let saved = {
        let guard = writing().await;
        let mut list = load().await;
        let id = find(&list, name)?.id;
        let at = list.iter().position(|s| s.id == id).expect("found above");
        list[at].off = !on;
        write(&list, guard).await?;
        list.swap_remove(at)
    };
    if !on {
        forget(&saved.id).await;
    }
    Ok(probe(saved, false).await)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tls_reads_the_system_roots_once() {
        let config = || match tls() {
            Some(tokio_tungstenite::Connector::Rustls(config)) => config,
            _ => panic!("no rustls connector"),
        };
        assert!(std::sync::Arc::ptr_eq(&config(), &config()));
    }

    /// A `dray-serve` with a model says `dictation` too now, which alone used
    /// to mean Dray.app — and a local build of one carries no `release`. Its
    /// `app: false` is what keeps it from being updated as a Mac.
    #[test]
    fn a_transcribing_server_is_not_read_as_the_mac_app() {
        let welcome = |json: serde_json::Value| serde_json::from_value::<Welcome>(json).unwrap();

        assert!(!welcome(serde_json::json!({ "dictation": true, "transcription": true, "app": false })).is_mac_app());
        assert!(welcome(serde_json::json!({ "dictation": true, "transcription": true, "app": true })).is_mac_app());
        // A Mac from before `app`, and a `dray-serve` from before transcription.
        assert!(welcome(serde_json::json!({ "dictation": true })).is_mac_app());
        assert!(!welcome(serde_json::json!({ "dictation": false, "release": "0.20.7" })).is_mac_app());
    }

    #[test]
    fn a_tailnet_address_is_known_by_its_host() {
        assert_eq!(tailnet_host("wss://box.tail1a2b.ts.net"), Some("box.tail1a2b.ts.net"));
        assert_eq!(tailnet_host("wss://box.tail1a2b.ts.net:443/"), Some("box.tail1a2b.ts.net"));
        assert_eq!(tailnet_host("wss://a.relay.drayhq.com:4433"), None);
    }

    /// Only Tailscale being off here tells the reader to turn it on (#2367).
    #[test]
    fn blames_tailscale_here_only_when_it_is_off() {
        use crate::tailscale::Reach;
        assert!(unreached(Reach::Off).contains("Turn it on"));
        for reach in [Reach::Offline, Reach::Online, Reach::Unseen] {
            assert!(!unreached(reach).contains("Turn"), "{reach:?}");
        }
    }

    /// A relay that opens its socket and then answers `answer`, or nothing.
    async fn relay_answering(answer: Option<&'static str>) -> String {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let url = format!("ws://{}", listener.local_addr().unwrap());
        tokio::spawn(async move {
            let (tcp, _) = listener.accept().await.unwrap();
            let mut ws = tokio_tungstenite::accept_async(tcp).await.unwrap();
            ws.next().await;
            if let Some(err) = answer {
                ws.send(Message::text(json!({ "err": err }).to_string())).await.unwrap();
            }
            std::future::pending::<()>().await;
        });
        url
    }

    /// The relay answered, so a machine silent behind it is what is down, and
    /// it is given longer than the relay's own wait (#2316).
    #[tokio::test]
    async fn a_silent_relayed_machine_is_not_the_relay_unreached() {
        let started = std::time::Instant::now();
        let miss = try_admit(&relay_answering(None).await, json!({ "via": "box" })).await.err();
        assert_eq!(miss, Some(Miss::Silent));
        assert!(started.elapsed() > ADMIT, "gave up before the relay could say why");

        let (_unheard, gone) = crate::wire::unheard();
        let url = format!("ws://{gone}");
        let miss = try_admit(&url, json!({ "via": "box" })).await.err();
        assert!(matches!(miss, Some(Miss::Unopened(_))), "{miss:?}");
    }

    /// Only a server's own no opens with [`REFUSED`], which ends a wake.
    #[tokio::test]
    async fn a_relay_that_cannot_reach_the_machine_refuses_nothing() {
        let said = "could not reach box: HTTP error: 502 Bad Gateway";
        let miss = try_admit(&relay_answering(Some(said)).await, json!({ "via": "box" })).await.err();
        assert_eq!(miss, Some(Miss::Said(said.into())));

        let wrong = crate::serve::WRONG_TOKEN;
        for hello in [json!({ "via": "box" }), json!({})] {
            let miss = try_admit(&relay_answering(Some(wrong)).await, hello).await.err();
            assert_eq!(miss, Some(Miss::Said(format!("{REFUSED}{wrong}"))));
        }
    }

    /// Sharing off still relays a machine holding a bot's task (#1660), or
    /// that bot's Tasks tab reads empty on every client one hop away.
    #[test]
    fn sharing_off_relays_bot_task_and_boat_machines_alone() {
        let saved = |id: &str, off: bool| Saved {
            id: id.into(),
            name: id.into(),
            url: String::new(),
            ssh: None,
            off,
            beta: false,
            ignored: None,
            boat: None,
            cloud: None,
            cloud_bot: false,
            byo: None,
            os: None,
            unknown: Default::default(),
        };
        let boat = Saved { byo: Some("sbx".into()), ..saved("boat", false) };
        let list = || vec![saved("task", false), saved("idle", false), saved("off-task", true), boat.clone()];
        let tasks = ["task".to_string(), "off-task".to_string()].into_iter().collect();
        let ids = |l: Vec<Saved>| l.into_iter().map(|s| s.id).collect::<Vec<_>>();
        assert_eq!(ids(relayable(list(), false, &tasks)), ["task", "boat"]);
        assert_eq!(ids(relayable(list(), true, &Default::default())), ["task", "idle", "boat"]);
    }

    /// A kept login whose forward went dead — a dropped link, a restart there —
    /// heals inside the call that finds it, rather than failing that call and
    /// so reading to a bare id's sweep as a machine holding nothing.
    #[tokio::test]
    async fn a_kept_login_gone_stale_logs_in_again_within_the_call() {
        let (_unheard, dead) = crate::wire::unheard();
        let dead_port = dead.port();
        let live = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let url = format!("ws://{}", live.local_addr().unwrap());
        tokio::spawn(async move {
            let (tcp, _) = live.accept().await.unwrap();
            let mut ws = tokio_tungstenite::accept_async(tcp).await.unwrap();
            ws.next().await;
            ws.send(Message::text(json!({ "v": crate::serve::PROTOCOL }).to_string())).await.unwrap();
            while ws.next().await.is_some() {}
        });
        // The fresh login fails at once (nothing on port 1), and so falls back
        // to the Remote access address its last login read: the live server.
        let saved = Saved {
            id: format!("stale-{}", uuid::Uuid::new_v4().simple()),
            name: "vps".into(),
            url,
            ssh: Some(ssh::Target { dest: "nobody@127.0.0.1".into(), port: Some(1) }),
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
        tunnels().insert(saved.id.clone(), ssh::Tunnel::standing_in(dead_port));

        let ws = connect(&saved).await;
        assert!(ws.is_ok(), "{:?}", ws.err());
        assert!(kept(&saved.id).is_none(), "the stale login is gone");
    }

    fn machine(name: &str, url: String) -> Saved {
        let row = json!({ "id": format!("{name}-{}", uuid::Uuid::new_v4().simple()), "name": name, "url": url });
        serde_json::from_value(row).unwrap()
    }

    /// A server answering every command with how many connections it has
    /// taken, hanging up after `calls` of them, and silent while `asleep`.
    async fn counting_server(calls: usize, asleep: std::sync::Arc<std::sync::atomic::AtomicBool>) -> String {
        use std::sync::atomic::Ordering::Relaxed;
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let url = format!("ws://{}", listener.local_addr().unwrap());
        tokio::spawn(async move {
            let mut taken = 0;
            while let Ok((tcp, _)) = listener.accept().await {
                taken += 1;
                let asleep = asleep.clone();
                tokio::spawn(async move {
                    if asleep.load(Relaxed) {
                        std::future::pending::<()>().await;
                    }
                    let mut ws = tokio_tungstenite::accept_async(tcp).await.unwrap();
                    let hello = ws.next().await.unwrap().unwrap().into_text().unwrap();
                    assert!(hello.contains(r#""deltas":false"#), "{hello}");
                    ws.send(Message::text(json!({ "v": crate::serve::PROTOCOL }).to_string())).await.unwrap();
                    for _ in 0..calls {
                        loop {
                            match ws.next().await {
                                Some(Ok(Message::Text(_))) => break,
                                Some(Ok(_)) => {}
                                _ => return,
                            }
                        }
                        ws.send(Message::text(json!({ "event": "x" }).to_string())).await.unwrap();
                        ws.send(Message::text(json!({ "id": 1, "ok": taken }).to_string())).await.unwrap();
                    }
                });
            }
        });
        url
    }

    /// A server that takes one command and hangs up, or refuses it.
    async fn hangs_up(refuses: bool) -> String {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let url = format!("ws://{}", listener.local_addr().unwrap());
        tokio::spawn(async move {
            while let Ok((tcp, _)) = listener.accept().await {
                let mut ws = tokio_tungstenite::accept_async(tcp).await.unwrap();
                ws.next().await;
                ws.send(Message::text(json!({ "v": crate::serve::PROTOCOL }).to_string())).await.unwrap();
                ws.next().await;
                if refuses {
                    ws.send(Message::text(json!({ "id": 1, "err": "No." }).to_string())).await.unwrap();
                }
            }
        });
        url
    }

    /// `dray --machine vps issue new` whose reply is lost says it may be there.
    /// A refusal, and a machine never reached, keep their own words.
    #[cfg(any(feature = "serve", feature = "desktop"))]
    #[tokio::test]
    async fn an_issue_sent_to_a_machine_that_hung_up_may_be_there() {
        use crate::orchestration::elsewhere::{forward_to, unanswered};
        use dray_proto::{encode_line, Envelope, IssueCreate, Request, Response, TrackerRequest};
        let forward = |verb| crate::orchestration::Forward { line: encode_line(&Envelope::new(Request::Tracker(verb))).unwrap(), ..Default::default() };
        let create = forward(TrackerRequest::Create(IssueCreate::default()));
        let unsure = unanswered(&create.line).unwrap();

        let answer = forward_to(&machine("vps", hangs_up(false).await), &create).await.unwrap();
        assert!(matches!(&answer, Response::Error { message } if message == unsure), "{answer:?}");

        let list = forward(TrackerRequest::Trackers);
        for (url, forward) in [(hangs_up(true).await, &create), ("ws://127.0.0.1:1".into(), &create), (hangs_up(false).await, &list)] {
            let said = forward_to(&machine("vps", url), forward).await.unwrap_err().to_string();
            assert!(!said.contains("may have been"), "{said}");
        }
    }

    /// One errand's calls share a connection, and one the server closed in
    /// between is replaced rather than failing the call.
    #[tokio::test]
    async fn calls_in_a_row_share_a_connection() {
        let saved = machine("box", counting_server(2, Default::default()).await);
        let ask = || async { call(&saved, "list", json!({})).await.unwrap() };
        // The server's hang-up seen, however long it takes to arrive.
        let hung_up = || async {
            while parked().get(&saved.id).is_some_and(|p| !p.socket.is_finished()) {
                tokio::time::sleep(Duration::from_millis(1)).await;
            }
        };
        assert_eq!((ask().await, ask().await), (json!(1), json!(1)));
        hung_up().await;
        assert_eq!((ask().await, ask().await), (json!(2), json!(2)));
        hung_up().await;

        // Past the point it is taken on trust, a machine that answers a ping keeps it.
        assert_eq!(ask().await, json!(3));
        tokio::time::sleep(TRUSTED + Duration::from_millis(100)).await;
        assert_eq!(ask().await, json!(3));
        hung_up().await;

        // Turned off or removed, nothing of it is kept.
        assert_eq!(ask().await, json!(4));
        forget(&saved.id).await;
        assert_eq!(ask().await, json!(5));
    }

    /// A close seen in the same look as the call come for the connection is
    /// read first: the call would be sent, lost, and never safe to send again.
    #[cfg(unix)]
    #[tokio::test]
    async fn a_kept_connection_already_closed_is_never_handed_on() {
        let hang_up = std::sync::Arc::new(tokio::sync::Notify::new());
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let saved = machine("box", format!("ws://{}", listener.local_addr().unwrap()));
        let told = hang_up.clone();
        tokio::spawn(async move {
            while let Ok((tcp, _)) = listener.accept().await {
                let mut ws = tokio_tungstenite::accept_async(tcp).await.unwrap();
                ws.next().await;
                ws.send(Message::text(json!({ "v": crate::serve::PROTOCOL }).to_string())).await.unwrap();
                told.notified().await;
            }
        });
        for _ in 0..20 {
            let line = connect_met(&saved).await.unwrap();
            let key = line.key.clone();
            let tokio_tungstenite::MaybeTlsStream::Plain(wire) = line.ws.get_ref() else { unreachable!() };
            let arrived = wire.handle();
            park(&saved.id, line);
            tokio::time::sleep(Duration::from_millis(5)).await;
            // The server hangs up, then this test's one thread is held until
            // that is here and past the sleep below: the next look finds both.
            hang_up.notify_one();
            tokio::spawn(async move {
                std::thread::sleep(Duration::from_millis(10));
                while arrived.peek(&mut [0]).is_err_and(|e| e.kind() == std::io::ErrorKind::WouldBlock) {
                    std::thread::sleep(Duration::from_millis(1));
                }
            });
            tokio::time::sleep(Duration::from_millis(5)).await;
            assert!(unpark(&saved.id, &key).await.is_none(), "handed on closed");
        }
    }

    /// A machine whose last wait ran out is given a second and no more, in
    /// words said then, and answers again as soon as it is back.
    #[tokio::test]
    async fn a_silent_machine_costs_a_sweep_a_second_until_it_is_back() {
        let asleep = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(true));
        let saved = machine("box", counting_server(9, asleep.clone()).await);
        silent().insert(saved.id.clone(), (Instant::now(), "it is asleep".into()));

        let started = Instant::now();
        let why = swept(&saved, "list", json!({})).await.unwrap_err();
        assert_eq!(why, "box: it is asleep");
        assert!((QUICK..ADMIT).contains(&started.elapsed()), "{:?}", started.elapsed());

        asleep.store(false, std::sync::atomic::Ordering::Relaxed);
        assert!(swept(&saved, "list", json!({})).await.is_ok());
        assert_eq!(lately_silent(&saved.id), None);
    }

    /// Only a wait that ran out counts: a refused connection costs nothing to
    /// ask again, and may be a server restarting.
    #[test]
    fn a_quick_refusal_is_not_silence() {
        let id = "refused-quickly";
        let failed = || Err::<(), _>("no".to_string());
        note_met(id, Instant::now() - ADMIT, &failed());
        assert_eq!(lately_silent(id).as_deref(), Some("no"));
        note_met(id, Instant::now(), &failed());
        assert_eq!(lately_silent(id), None);
    }

    /// A stopped machine's tasks can't be settled, so unsettled alone says
    /// nothing; only running, waiting or an open PR counts.
    #[test]
    fn unfinished_is_running_waiting_or_an_open_pr() {
        let cache = json!({ "sessions": [
            { "title": "Idle, PR merged", "status": "idle", "archived": false, "prOpen": false },
            { "title": "Done, unread", "status": "completed", "archived": false },
            { "title": "Running", "status": "in_progress", "archived": false },
            { "title": "Needs you", "status": "idle", "need": { "text": "Pick one", "at": "x" } },
            { "title": "PR open", "status": "idle", "prOpen": true },
            { "title": "Settled mid-turn", "status": "in_progress", "archived": true },
            { "title": "", "status": "in_progress" },
        ], "archived": [{ "title": "Other side", "status": "in_progress" }] });
        assert_eq!(unfinished_in(&cache), ["Running", "Needs you", "PR open", "Untitled"]);
        assert!(unfinished_in(&json!({})).is_empty());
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

    #[test]
    fn a_name_finds_one_machine_and_an_id_wins() {
        let saved = |id: &str, name: &str| Saved {
            id: id.into(),
            name: name.into(),
            url: format!("ws://{name}:7317"),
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
        let list = [saved("a1", "vps"), saved("b2", "box"), saved("c3", "box"), saved("d4", "a1")];
        assert_eq!(find(&list, "vps").unwrap().id, "a1");
        assert_eq!(find(&list, "a1").unwrap().name, "vps");
        assert!(find(&list, "box").unwrap_err().contains("b2, c3"));
        assert!(find(&list, "nope").is_err());
    }

    #[test]
    fn reachable_ids_tolerate_a_shape_they_cannot_read() {
        let rows = json!([{ "sessionId": "a" }, { "title": "no id" }, { "sessionId": "b" }]);
        assert_eq!(session_ids(rows), ["a", "b"]);
        assert!(session_ids(json!({ "err": "nope" })).is_empty());
    }

    #[test]
    fn trust_advice_names_the_whole_login() {
        let fix = ssh::Fix::TrustHost { host: "box".into(), key_type: "ED25519".into(), fingerprint: "SHA256:x".into() };
        let said = explain(ssh::Failure { message: "Never met box.".into(), fix: Some(fix), permanent: true }, "ssh -p 2222 me@box");
        assert!(said.contains("run `ssh -p 2222 me@box` once"), "{said}");
    }

    /// A server added by its address.
    fn server(id: &str, name: &str) -> Saved {
        serde_json::from_value(json!({ "id": id, "name": name, "url": format!("ws://{id}") })).unwrap()
    }

    fn ids(list: &[Saved]) -> Vec<&str> {
        list.iter().map(|s| s.id.as_str()).collect()
    }

    #[test]
    fn a_save_keeps_what_another_app_added_and_leaves_out_what_it_removed() {
        let base = [server("both", "Both"), server("theirs-gone", "T"), server("mine-gone", "M")];
        let mine = [server("both", "Both"), server("theirs-gone", "T"), server("mine-new", "N")];
        let file = [server("both", "Both"), server("mine-gone", "M"), server("theirs-new", "W")];
        assert_eq!(ids(&merged(&base, &mine, &file)), ["both", "theirs-new", "mine-new"]);
        // An edit made here to one the other removed does not bring it back.
        let mine = [server("theirs-gone", "Renamed")];
        assert!(merged(&base[1..2], &mine, &[]).is_empty());
    }

    #[test]
    fn two_apps_edits_to_one_server_both_stay() {
        let base = server("box", "Box");
        let mine = Saved { name: "Mine".into(), ..base.clone() };
        let mut theirs = Saved { beta: true, off: true, ..base.clone() };
        theirs.unknown.insert("newer".into(), json!(1));
        let both = merged(&[base.clone()], &[mine], &[theirs.clone()]);
        assert_eq!(both, [Saved { name: "Mine".into(), ..theirs.clone() }]);
        // Nothing moved here: the row is the file's.
        assert_eq!(merged(&[base.clone()], &[base.clone()], &[theirs.clone()]), [theirs]);
        // A field taken off here goes, one put on there stays.
        let ignoring = Saved { ignored: Some("1.0".into()), ..base.clone() };
        let there = Saved { os: Some("linux".into()), ..ignoring.clone() };
        let out = merged(&[ignoring], &[base], &[there]);
        assert_eq!((out[0].ignored.as_deref(), out[0].os.as_deref()), (None, Some("linux")));
    }

    #[test]
    fn a_task_machine_is_as_its_server_wrote_it_bar_the_switch() {
        let started = Saved { byo: Some("boat:1".into()), url: String::new(), off: true, ..server("t", "boat-1") };
        let done = Saved { url: "ws://there".into(), off: false, ..started.clone() };
        let one = |base: &Saved, mine: &Saved, file: &Saved| merged(&[base.clone()], &[mine.clone()], &[file.clone()]).remove(0);
        assert_eq!(one(&started, &started, &done), done);
        // Not seen finished, so the app's switch says nothing of it.
        assert_eq!(one(&done, &started, &done), done);
        let off = Saved { off: true, ..done.clone() };
        let moved = Saved { url: "ws://elsewhere".into(), ..done.clone() };
        assert_eq!(one(&done, &off, &moved), Saved { off: true, ..moved.clone() });
        let old = Saved { url: "ws://old".into(), ..done.clone() };
        assert_eq!(one(&done, &old, &moved), moved);
        // One made since the app last read is kept, one gone since stays gone.
        assert_eq!(merged(&[], &[], &[done.clone()]), [done.clone()]);
        assert!(merged(&[done.clone()], &[done], &[]).is_empty());
    }

    #[test]
    fn two_apps_listing_one_cloud_machine_give_it_one_row() {
        let cloud = |id: &str| Saved { cloud: Some("sandbox".into()), ..server(id, "cloud-sandbox") };
        assert_eq!(ids(&merged(&[], &[cloud("mine")], &[cloud("theirs")])), ["theirs"]);
        assert_eq!(ids(&merged(&[], &[cloud("mine"), server("box", "Box")], &[])), ["mine", "box"]);
    }
}

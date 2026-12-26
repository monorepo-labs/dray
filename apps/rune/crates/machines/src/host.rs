use std::time::Duration;

use dray_core::servers::{LOCAL, ServerInfo, ServerStatus};
use serde::de::DeserializeOwned;
use serde_json::{Value, json};
use ui_wire::{Reply, Wire};

use crate::flags::Flags;
use crate::held::Held;
use crate::kept::Kept;
use crate::links::Links;
use crate::servers::Servers;
use crate::watches::Watches;
use crate::{flags, held, links, watches};

/// Whoever holds [`Machines`] and can make a call: the app, or a test. Every
/// closure runs where the state lives, never on the connection's threads.
pub trait Host: Sized + 'static {
    fn machines(&mut self) -> &mut Machines;

    fn wire(&self) -> &Wire;

    /// `invoke`: to `server`, or where the arguments say for `None`.
    fn call_on(
        &mut self,
        server: Option<&str>,
        cmd: &str,
        args: Value,
        land: impl FnOnce(&mut Self, Reply) + Send + 'static,
    );

    fn after(&mut self, wait: Duration, then: impl FnOnce(&mut Self) + Send + 'static);

    /// Handles a message as if `server` had just sent it.
    fn hear(&mut self, server: &str, name: &str, payload: Value);

    /// Opens `url` in the reader's own browser, or says why it did not.
    fn open_url(&mut self, url: &str, failed: impl FnOnce(&mut Self, String) + Send + 'static);

    /// Wakes `server` where it is a stopped sandbox, and says once it is up or
    /// why it is not.
    fn wake(&mut self, server: &str, done: impl FnOnce(&mut Self, Result<(), String>) + Send + 'static);

    /// Files `value` under a preference's key, to be there at the next launch.
    fn remember(&mut self, key: &str, value: Value);
}

/// What the app knows of the servers it talks to.
#[derive(Default)]
pub struct Machines {
    pub servers: Servers,
    /// Set aside, pinned or settled on a server that is down.
    pub flags: Flags,
    /// The servers' orgs, remote access and sharing.
    pub links: Links,
    /// Each remote's lists as last read, for while it is down.
    pub kept: Kept,
    pub(crate) held: Held,
    pub(crate) watches: Watches,
    from: String,
    /// This Mac's own socket has been up once.
    met: bool,
}

impl Machines {
    /// The server that sent the event being handled now.
    pub fn from(&self) -> &str {
        if self.from.is_empty() { LOCAL } else { &self.from }
    }

    /// The event being handled now was raised by this machine, not by a server.
    pub fn raised_here(&mut self) {
        self.from = LOCAL.into();
    }
}

/// Said by a server whose socket just came up, This Mac's included: a new
/// socket holds nothing the old one was told.
pub const SERVER_CONNECTED: &str = "server_connected";

/// Said once something about the servers was read rather than announced.
pub const MACHINES_READ: &str = "machines_read";

/// Reads what the connection already knows. Once, at launch, after events are
/// being heard, so a change landing during a read is not lost under it.
pub fn start<H: Host>(app: &mut H) {
    app.call_on(Some(LOCAL), "local_server", json!({}), |app, reply| {
        // Null until the connection has been made.
        let now = read::<Option<ServerInfo>>("this machine's server", reply.unwrap_or_default()).flatten();
        let local = &mut app.machines().servers.local;
        *local = local.take().or(now);
        app.hear(LOCAL, MACHINES_READ, Value::Null);
    });
    app.call_on(Some(LOCAL), "network_offline", json!({}), |app, reply| {
        if let Ok(Value::Bool(offline)) = reply {
            app.machines().servers.offline = offline;
            app.hear(LOCAL, MACHINES_READ, Value::Null);
        }
    });
    app.call_on(Some(LOCAL), "list_servers", json!({}), |app, reply| {
        let servers = &mut app.machines().servers;
        // Once a change has landed, this older answer is not wanted at all.
        if servers.listed {
            return;
        }
        if let Some(list) = reply.ok().and_then(|list| read("the servers", list)) {
            servers.list = list;
            servers.listed = true;
            app.hear(LOCAL, MACHINES_READ, Value::Null);
        }
    });
    flags::read(app);
}

/// Folds a message in, and takes out of it what this app knows better.
/// Called with every one, before anything else sees it.
pub fn heard<H: Host>(app: &mut H, server: &str, name: &str, payload: &mut Value) {
    fold(app, server, name, payload);
    // Last, since folding one in can make others be heard.
    app.machines().from = server.into();
}

/// The sessions a message shows to be on the server that sent it, beyond the
/// ones the wire notes itself: This Mac's own word clears an older note.
fn note_sessions(wire: &Wire, server: &str, name: &str, payload: &Value) {
    let note = |of: &Value| {
        if let Some(session) = of["sessionId"].as_str() {
            wire.note_session(session, server);
        }
    };
    match name {
        "live_state" => {
            let lists = ["asks", "tasks", "secrets", "queued"].map(|list| payload[list].as_array());
            lists.into_iter().flatten().flatten().for_each(note);
        }
        "session_created" | "session_changed" | "session_model_changed" => note(payload),
        _ => {}
    }
}

fn fold<H: Host>(app: &mut H, server: &str, name: &str, payload: &mut Value) {
    note_sessions(app.wire(), server, name, payload);
    let machines = app.machines();
    match name {
        "servers_changed" if server == LOCAL => {
            let Some(list) = read::<Vec<ServerInfo>>("the servers", payload.clone()) else {
                return;
            };
            let servers = &mut machines.servers;
            servers.listed = true;
            let was = std::mem::replace(&mut servers.list, list);
            let up = |s: &&ServerInfo| s.status == ServerStatus::Connected;
            let back: Vec<String> = servers
                .list
                .iter()
                .filter(up)
                .filter(|s| !was.iter().filter(up).any(|w| w.id == s.id))
                .map(|s| s.id.clone())
                .collect();
            for id in back {
                connected(app, &id);
            }
        }
        "local_server_changed" if server == LOCAL => {
            let now = read::<Option<ServerInfo>>("this machine's server", payload.clone()).flatten();
            let up = |s: &Option<ServerInfo>| s.as_ref().map(|s| s.status == ServerStatus::Connected);
            let is = up(&now);
            let was = up(&std::mem::replace(&mut machines.servers.local, now));
            if is == Some(true) && was == Some(false) {
                connected(app, LOCAL);
            }
        }
        "network_changed" if server == LOCAL => machines.servers.offline = *payload == true,
        "held_flags_changed" if server == LOCAL => flags::changed(app, payload),
        "live_state" => {
            // A card answered while this server was down stays closed until
            // that answer lands.
            for list in ["asks", "secrets"] {
                if let Some(cards) = payload[list].as_array_mut() {
                    cards.retain(|c| {
                        let request = c["payload"]["requestId"].as_str();
                        !request.is_some_and(|r| machines.held.holds(r))
                    });
                }
            }
            if server == LOCAL {
                // This Mac's server restarting dropped whatever it announced
                // meanwhile, and a stale hold would sit over a row its server
                // has long since written.
                flags::read(app);
            } else {
                flags::flush(app, server);
            }
        }
        _ => links::heard(app, server, name, payload),
    }
}

/// The app's socket to This Mac's server came up. It may drop while the
/// connections' own stays, and the terminals and watches were asked for on it.
pub fn local_up<H: Host>(app: &mut H) {
    if std::mem::replace(&mut app.machines().met, true) {
        connected(app, LOCAL);
    }
}

/// A server that restarted lost every watch it held, and nothing on screen
/// changed to arm them again.
fn connected<H: Host>(app: &mut H, server: &str) {
    held::flush(app, server);
    links::connected(app, server);
    watches::rearm(app, server);
    app.hear(server, SERVER_CONNECTED, Value::Null);
}

pub(crate) fn read<T: DeserializeOwned>(what: &str, value: Value) -> Option<T> {
    serde_json::from_value(value)
        .map_err(|e| log::warn!("could not read {what}: {e}"))
        .ok()
}

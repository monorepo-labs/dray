//! The servers this app holds a connection to besides This Mac's.
//!
//! What `crates/machines` will own (PARTS.md): there is no second connection in
//! this app yet, so the list stays empty outside a snapshot. Everything here
//! speaks the React app's own commands, `list_servers` and `server_invoke`.

use rune::Tx;
use serde::Deserialize;
use ui_base::{App, Value, error_text, json};

/// `ServerId`: This Mac is `None`.
pub type On<'a> = Option<&'a str>;

/// The fields of `ServerInfo` this tab reads.
#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Machine {
    pub id: String,
    pub name: String,
    pub on: bool,
    pub status: String,
    pub release: Option<String>,
    /// The machine the reader's cloud bots share.
    pub cloud_bot: bool,
    pub boat: Option<Boat>,
}

#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(default)]
pub struct Boat {
    pub phase: String,
}

impl Machine {
    pub fn connected(&self) -> bool {
        self.status == "connected"
    }

    /// Stopped, on its way back, or just not answering: the listing that would
    /// say stopped can be 30s behind.
    pub fn asleep(&self) -> bool {
        self.boat.as_ref().is_some_and(|b| b.phase != "running") || !self.connected()
    }
}

/// What a reader calls the machine this app runs on.
pub const HERE: &str = if cfg!(target_os = "macos") {
    "This Mac"
} else {
    "This machine"
};

type Reply = Result<Value, String>;

/// Runs `cmd` on `server`, as React's `invoke(cmd, args, server)` does.
pub fn call_on(
    app: &mut App,
    server: On,
    cmd: &str,
    args: Value,
    land: impl FnOnce(&mut App, Reply, &mut Tx) + Send + 'static,
) {
    let land = |app: &mut App, reply: ui_base::Reply, tx: &mut Tx| land(app, reply.map_err(|e| error_text(&e)), tx);
    match server {
        None => app.call(cmd, args, land),
        Some(id) => app.call(
            "server_invoke",
            json!({ "server": id, "cmd": cmd, "args": args, "ticket": null }),
            land,
        ),
    }
}

/// [`call_on`] for a command older servers lack, whose `unknown command` reads
/// as an update to take. `name` is what the reader calls that server.
pub fn call_newer(
    app: &mut App,
    server: On,
    name: &str,
    cmd: &str,
    args: Value,
    land: impl FnOnce(&mut App, Reply, &mut Tx) + Send + 'static,
) {
    let name = name.to_string();
    call_on(app, server, cmd, args, move |app, reply, tx| {
        let reply = reply.map_err(|e| match e.contains("unknown command") {
            true => format!("{name} needs an update"),
            false => e,
        });
        land(app, reply, tx);
    });
}

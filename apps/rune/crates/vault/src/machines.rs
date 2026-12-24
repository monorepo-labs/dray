//! A stand-in for `crates/machines`, which will hold the servers beside this
//! one and carry calls to them. Until it does, [`Machines`] is empty in the
//! app and only fixtures fill it.

use std::collections::HashMap;

use serde_json::{Value, json};
use ui_base::rune::Tx;
use ui_base::{App, Reply};

/// This machine's own server.
pub const LOCAL: &str = "local";

/// The servers beside this one, and which of them a task lives on.
#[derive(Default)]
pub struct Machines {
    pub servers: Vec<Machine>,
    /// Absent for a session of this machine's.
    pub sessions: HashMap<String, String>,
}

pub struct Machine {
    pub id: String,
    pub name: String,
    pub connected: bool,
    /// Dray Cloud's, which the reader never picks one by one.
    pub cloud: bool,
    /// A Boat sandbox, which Settings draws as a boat.
    pub boat: bool,
}

/// What the reader calls a server.
pub fn machine_name(app: &App, server: &str) -> String {
    if server == LOCAL {
        return if cfg!(target_os = "macos") {
            "This Mac"
        } else {
            "This machine"
        }
        .into();
    }
    let held = app.part::<Machines>().into_iter().flat_map(|m| &m.servers);
    let named = held.into_iter().find(|m| m.id == server);
    named.map_or(server, |m| &m.name).into()
}

/// The server a session lives on.
pub fn server_of_session<'a>(app: &'a App, session: &str) -> &'a str {
    app.part::<Machines>()
        .and_then(|m| m.sessions.get(session))
        .map_or(LOCAL, String::as_str)
}

/// This machine, then every other connected one the reader could pick.
pub fn reachable(app: &App) -> impl Iterator<Item = &str> {
    let others = app.part::<Machines>().into_iter().flat_map(|m| &m.servers);
    std::iter::once(LOCAL).chain(others.filter(|m| m.connected && !m.cloud).map(|m| m.id.as_str()))
}

/// [`App::call`] to any server, in the shape React's app calls another one.
pub fn call(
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

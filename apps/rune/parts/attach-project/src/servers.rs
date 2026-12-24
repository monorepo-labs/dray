//! Which machines a project can be attached on, and how one is asked.

use rune::Tx;
use ui_base::servers::servers::MACHINE as HERE;
use ui_base::servers::{LOCAL, ServerInfo};
use ui_base::{App, Reply, Value};

/// This machine, or a remote server's id.
pub type Server = Option<String>;

pub const MACHINE: &str = HERE;

/// The connected servers. Never a cloud machine: those are reached through placement.
pub fn remotes(app: &App) -> impl Iterator<Item = &ServerInfo> {
    let servers = &app.machines.servers;
    servers.list.iter().filter(|s| servers.connected(&s.id) && !s.cloud)
}

pub fn remote<'a>(app: &'a App, server: &Server) -> Option<&'a ServerInfo> {
    app.machines.servers.get(server.as_deref()?)
}

/// `server`, by the id every call and event names it with.
pub fn id(server: &Server) -> &str {
    server.as_deref().unwrap_or(LOCAL)
}

/// What the reader calls it: its own name, or "This Mac".
pub fn name(app: &App, server: &Server) -> String {
    app.machines.servers.name(id(server))
}

/// The same inside a sentence: "a folder already on this Mac".
pub fn place(app: &App, server: &Server) -> String {
    match server {
        None => format!("this {MACHINE}"),
        Some(_) => name(app, server),
    }
}

/// `invoke(cmd, args, server)`.
pub fn ask(
    app: &mut App,
    server: &Server,
    cmd: &str,
    args: Value,
    land: impl FnOnce(&mut App, Reply, &mut Tx) + Send + 'static,
) {
    app.call_to(Some(id(server)), cmd, args, land);
}

//! What a vault asks of `ui_machines`: which servers there are, what they are
//! called and which of them a task lives on.

use serde_json::Value;
use ui_base::rune::Tx;
use ui_base::{App, Reply};

pub use ui_base::servers::LOCAL;

/// What the reader calls a server.
pub fn machine_name(app: &App, server: &str) -> String {
    app.machines.servers.name(server)
}

/// The server a session lives on.
pub fn server_of_session(app: &App, session: &str) -> String {
    app.wire().server_of_session(session)
}

/// This machine, then every other connected one the reader could pick.
pub fn reachable(app: &App) -> impl Iterator<Item = &str> {
    let servers = &app.machines.servers;
    let others = servers.list.iter().filter(|s| servers.connected(&s.id) && !s.cloud);
    std::iter::once(LOCAL).chain(others.map(|s| s.id.as_str()))
}

/// [`App::call`] to any server.
pub fn call(
    app: &mut App,
    server: &str,
    cmd: &str,
    args: Value,
    land: impl FnOnce(&mut App, Reply, &mut Tx) + Send + 'static,
) {
    app.call_to(Some(server), cmd, args, land);
}

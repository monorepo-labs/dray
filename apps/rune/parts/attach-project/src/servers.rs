//! Which machines a project can be attached on, and how one is asked.
//!
//! Remote servers are the `machines` job. Until its crate holds connections
//! [`Remotes`] stays empty, so the dialog offers this machine alone and
//! [`ask`] has one place to send. Both change together, and so does the attach's
//! answer, which is one server's projects and not every one's.

use rune::Tx;
use ui_base::{App, Reply, Value};

/// This machine, or a remote server's id.
pub type Server = Option<String>;

pub const MACHINE: &str = if cfg!(target_os = "macos") { "Mac" } else { "machine" };

/// A connected server, never a cloud machine: those are reached through placement.
#[derive(Clone, Debug, Default)]
pub struct Remote {
    pub id: String,
    pub name: String,
    /// `mac`, `windows`, or anything Linux underneath.
    pub kind: String,
}

#[derive(Default)]
pub struct Remotes(pub Vec<Remote>);

pub fn remotes(app: &App) -> &[Remote] {
    app.part::<Remotes>().map_or(&[], |r| &r.0)
}

pub fn remote<'a>(app: &'a App, server: &Server) -> Option<&'a Remote> {
    let id = server.as_deref()?;
    remotes(app).iter().find(|r| r.id == id)
}

/// What the reader calls it: its own name, or "This Mac".
pub fn name(app: &App, server: &Server) -> String {
    match server {
        None => format!("This {MACHINE}"),
        Some(id) => remote(app, server).map_or_else(|| id.clone(), |r| r.name.clone()),
    }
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
    _server: &Server,
    cmd: &str,
    args: Value,
    land: impl FnOnce(&mut App, Reply, &mut Tx) + Send + 'static,
) {
    app.call(cmd, args, land);
}

//! The machines a bot can live on, and asking one for something.
//!
//! The app is on one connection today, This Mac's. `ui_machines` is where the
//! others will come from (PARTS.md, "machines"): it fills [`State::servers`]
//! and [`call`] sends down the right one.

use rune::Tx;
use serde::Deserialize;
use serde_json::{Value, json};
use ui_base::{App, Reply, error_text};

use crate::State;

pub const LOCAL: &str = "local";
/// New bot's Cloud pick: no server yet, since the bot's machine is made on Create.
pub const CLOUD: &str = "cloud:";

/// One remote as `list_servers` describes it, bar what no dialog here reads.
#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Server {
    pub id: String,
    pub name: String,
    pub on: bool,
    pub status: String,
    /// A Dray Cloud machine, the reader's or a task's.
    pub cloud: bool,
    /// The one Cloud machine the reader's bots share.
    pub cloud_bot: bool,
}

impl Server {
    pub fn connected(&self) -> bool {
        self.status == "connected"
    }
}

/// The server a path lives on: a remote's reads `dray://<server>/abs/path`.
pub fn server_of(path: &str) -> &str {
    path.strip_prefix("dray://")
        .map_or(LOCAL, |rest| rest.split('/').next().unwrap_or(rest))
}

fn servers(app: &App) -> &[Server] {
    app.part::<State>().map_or(&[], |s| &s.servers)
}

/// The remotes a bot can be put on. Every Cloud machine is under Cloud: a
/// task's is no place for a bot, and the bots' own is the Cloud entry.
pub fn remotes(app: &App) -> impl Iterator<Item = &Server> {
    servers(app).iter().filter(|s| s.on && !s.cloud)
}

/// Whether `id` is the Cloud machine the reader's bots share.
pub fn is_cloud_bots(app: &App, id: &str) -> bool {
    servers(app).iter().any(|s| s.id == id && s.cloud_bot)
}

/// What the reader calls it.
pub fn name(app: &App, id: &str) -> String {
    if id == CLOUD {
        return "Cloud".into();
    }
    if id == LOCAL {
        return if cfg!(target_os = "macos") {
            "This Mac"
        } else {
            "This machine"
        }
        .into();
    }
    match servers(app).iter().find(|s| s.id == id) {
        Some(s) if s.cloud && !s.cloud_bot => "Cloud".into(),
        Some(s) => s.name.clone(),
        None => id.into(),
    }
}

/// Why something failed, as the dialog says it.
#[derive(Clone, Debug, PartialEq)]
pub enum Failure {
    Said(String),
    /// The server predates the command.
    TooOld(String),
}

impl Failure {
    pub fn line(&self, app: &App) -> String {
        match self {
            Failure::Said(text) => text.clone(),
            Failure::TooOld(server) => format!("{} needs an update", name(app, server)),
        }
    }
}

impl From<Value> for Failure {
    fn from(err: Value) -> Failure {
        Failure::Said(error_text(&err))
    }
}

/// What runs once a step is done, or has failed.
pub type Then<T> = Box<dyn FnOnce(&mut App, Result<T, Failure>, &mut Tx) + Send>;

/// Asks `server` for `cmd`.
pub fn call(
    app: &mut App,
    server: &str,
    cmd: &str,
    args: Value,
    tx: &mut Tx,
    land: impl FnOnce(&mut App, Reply, &mut Tx) + Send + 'static,
) {
    // With no server at all, as in a snapshot, one set of answers stands for every one.
    if server == LOCAL || app.handle().is_none() {
        return app.call(cmd, args, land);
    }
    let said = format!("{} is not connected", name(app, server));
    land(app, Err(Value::String(said)), tx);
}

/// [`call`] for a command older servers lack, whose answer then says so.
pub fn call_newer(
    app: &mut App,
    server: &str,
    cmd: &str,
    args: Value,
    tx: &mut Tx,
    land: impl FnOnce(&mut App, Result<Value, Failure>, &mut Tx) + Send + 'static,
) {
    let at = server.to_string();
    call(app, server, cmd, args, tx, move |app, reply, tx| {
        let reply = reply.map_err(|e| match error_text(&e).contains("unknown command") {
            true => Failure::TooOld(at),
            false => e.into(),
        });
        land(app, reply, tx);
    });
}

/// Reads `server`'s bots again, after a write. A list that will not come is no
/// failure of the write.
pub fn refresh_bots(app: &mut App, server: &str, tx: &mut Tx, then: impl FnOnce(&mut App, &mut Tx) + Send + 'static) {
    let local = server == LOCAL;
    call(app, server, "list_bots", json!({}), tx, move |app, reply, tx| {
        match reply {
            // The store holds This Mac's alone until `machines` merges the lists.
            Ok(list) if local => {
                app.store.land_bots(list);
                app.read(ui_base::store::Read::Previews);
            }
            // As React does, or a delete would wait for ever on a list that will not come.
            Err(_) if local => app.store.land_bots(json!([])),
            _ => {}
        }
        then(app, tx);
    });
}

/// Wakes `server` where it is a Cloud machine asleep, so what follows can wait on it.
pub fn wake(app: &mut App, server: &str, tx: &mut Tx, then: Then<()>) {
    let asleep = servers(app).iter().any(|s| s.id == server && s.cloud && !s.connected());
    if !asleep {
        return then(app, Ok(()), tx);
    }
    call(
        app,
        LOCAL,
        "resume_boat",
        json!({ "id": server }),
        tx,
        |app, reply, tx| {
            then(app, reply.map(drop).map_err(Failure::from), tx);
        },
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_remote_path_names_its_server() {
        assert_eq!(server_of("/home/ada/.dray/bots/x"), LOCAL);
        assert_eq!(server_of("dray://s1/home/ada/.dray/bots/x"), "s1");
        assert_eq!(server_of("dray://s1"), "s1");
    }
}

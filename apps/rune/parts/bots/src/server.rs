//! Asking one of the servers a bot can live on for something.
//!
//! The app is on one connection today, This Mac's. [`call`] is where
//! `ui_machines` will send down the others (PARTS.md, "machines").

use rune::Tx;
use serde_json::{Value, json};
use ui_base::cloud::{Error, LOCAL, Server};
use ui_base::{App, Reply, error_text};

/// New bot's Cloud pick: no server yet, since the bot's machine is made on Create.
pub const CLOUD: &str = "cloud:";

/// The remotes a bot can be put on. Every Cloud machine is under Cloud: a
/// task's is no place for a bot, and the bots' own is the Cloud entry.
pub fn remotes(app: &App) -> Vec<Server> {
    let mut servers = app.cloud.servers();
    servers.retain(|s| s.on && !s.cloud);
    servers
}

/// Whether `id` is the Cloud machine the reader's bots share.
pub fn is_cloud_bots(app: &App, id: &str) -> bool {
    app.cloud.server(id).is_some_and(|s| s.cloud_bot)
}

/// What the reader calls it.
pub fn name(app: &App, id: &str) -> String {
    match id == CLOUD {
        true => "Cloud".into(),
        false => app.cloud.server_name(id),
    }
}

/// A failure of the dialog's own, in its words.
pub fn said(text: impl Into<String>) -> Error {
    Error {
        text: text.into(),
        too_old: None,
    }
}

/// What a server refused with.
pub fn refused(err: Value) -> Error {
    said(error_text(&err))
}

/// What runs once a step is done, or has failed.
pub type Then<T> = Box<dyn FnOnce(&mut App, Result<T, Error>, &mut Tx) + Send>;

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

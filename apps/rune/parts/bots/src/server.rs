//! Asking one of the servers a bot can live on for something.

use rune::Tx;
use serde_json::{Value, json};
use ui_base::cloud::{Error, Server};
use ui_base::store::LOCAL;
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
    land: impl FnOnce(&mut App, Reply, &mut Tx) + Send + 'static,
) {
    app.call_to(Some(server), cmd, args, land);
}

/// Reads `server`'s bots again, after a write. A list that will not come is no
/// failure of the write.
pub fn refresh_bots(app: &mut App, server: &str, then: impl FnOnce(&mut App, &mut Tx) + Send + 'static) {
    let of = server.to_string();
    call(app, server, "list_bots", json!({}), move |app, reply, tx| {
        // This machine's failing reads as none, as in React, or a delete would
        // wait for ever on a list that will not come. So does one from a server
        // with no bots yet.
        match reply {
            Ok(list) => app.land_bots(&of, list),
            Err(e) if of == LOCAL || error_text(&e).contains("unknown command") => app.land_bots(&of, json!([])),
            Err(_) => {}
        }
        then(app, tx);
    });
}

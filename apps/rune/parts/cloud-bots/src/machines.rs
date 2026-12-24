//! Calls to a server besides this machine's, for what `ui_cloud` has no word
//! for. `crates/machines` will own them (PARTS.md): there is no second
//! connection in this app yet, so nothing here runs outside a snapshot.

use rune::Tx;
use ui_base::{App, Value, error_text, json};

/// Runs `cmd` on `server`, as React's `invoke(cmd, args, server)` does.
pub fn call_on(
    app: &mut App,
    server: &str,
    cmd: &str,
    args: Value,
    land: impl FnOnce(&mut App, Result<Value, String>, &mut Tx) + Send + 'static,
) {
    let args = json!({ "server": server, "cmd": cmd, "args": args, "ticket": null });
    app.call("server_invoke", args, |app, reply, tx| {
        land(app, reply.map_err(|e| error_text(&e)), tx);
    });
}

//! Servers for tests and snapshots, built through serde so a field the core
//! adds with a default needs no change here.

use dray_core::servers::ServerInfo;
use serde_json::{Value, json};

/// A remote as `servers_changed` lists it, connected. `more` overrides any field.
pub fn server_json(id: &str, more: Value) -> Value {
    let mut info = json!({
        "id": id, "name": id, "named": false, "url": format!("wss://{id}.example.com"), "ssh": null, "on": true,
        "status": "connected", "stage": null, "error": null, "fix": null, "release": null, "beta": false,
        "latest": null, "app": false, "transcription": false, "restarting": false, "terminalTabs": true,
        "boat": null, "cloud": false, "cloudBot": false, "via": null, "viaMachine": null, "kind": "linux",
    });
    if let (Some(info), Value::Object(more)) = (info.as_object_mut(), more) {
        info.extend(more);
    }
    info
}

pub fn server(id: &str, more: Value) -> ServerInfo {
    serde_json::from_value(server_json(id, more)).expect("a server")
}

//! The connections on a `DRAY_HOME` of their own, which a process has one of.

use std::collections::HashMap;

use serde_json::json;
use ui_machines::{LOCAL, Net};
use ui_wire::Wire;

#[test]
fn a_saved_server_is_there_as_the_connections_start_though_none_answers() {
    let home = std::env::temp_dir().join(format!("dray-saved-{}", uuid::Uuid::new_v4()));
    std::fs::create_dir_all(&home).unwrap();
    let saved = json!([{ "id": "box", "name": "box", "url": "ws://127.0.0.1:9" }]);
    std::fs::write(home.join("servers.json"), saved.to_string()).unwrap();
    // SAFETY: the only test of this process, before any thread is started.
    unsafe { std::env::set_var("DRAY_HOME", &home) };

    let net = Net::start(&Wire::fixture(HashMap::new()));
    let saved = net.saved().expect("read");
    let ids: Vec<_> = saved.iter().map(|s| s.id.as_str()).collect();
    assert_eq!(ids, ["box"], "this machine ({LOCAL}) is no remote");

    // An app that reloads takes over the same connections.
    let wire = Wire::fixture(HashMap::new());
    let again = Net::start(&wire).saved().expect("read long ago");
    assert_eq!(again.len(), 1, "and opens none of them twice");
    assert!(wire.reaches_others());
    std::fs::remove_dir_all(home).unwrap();
}

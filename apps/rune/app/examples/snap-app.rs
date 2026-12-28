//! `./snap app`: the whole window, every part in it, on a made-up world.

use ui_base::{Action, App, Value, json, snapshot};

#[path = "../src/emulator.rs"]
mod emulator;
#[path = "../src/parts.rs"]
mod parts;
#[path = "../src/world.rs"]
mod world;

/// Past setup and the sign-in gate, which stand over the window from the start.
fn chat(app: &mut App) {
    app.prefs.set("dray.onboarded", "1");
    app.prefs.set("dray.signInSkipped", "1");
    world::fill(app);
}

/// Settings' MCP tab as `user` sees it, with the first `count` of the fixture's assistants.
fn mcp(app: &mut App, user: Value, count: usize) {
    chat(app);
    let held = include_str!("../../parts/assistants/fixtures/assistants.json");
    let mut held: Value = serde_json::from_str(held).expect("the fixture is JSON");
    held["assistants"].as_array_mut().expect("a list").truncate(count);
    app.answers(&[
        ("account_state", json!({ "user": user })),
        ("org_link_state", json!({ "linked": null })),
        ("mcp_assistants", held),
    ]);
    app.act(Action::OpenSettings("mcp"), &mut ui_base::rune::Tx::default());
}

fn ada() -> Value {
    json!({ "id": "u1", "name": "Ada Lovelace", "email": "ada@example.com", "providers": ["github"] })
}

fn main() {
    // SAFETY: nothing else runs yet.
    unsafe { std::env::set_var("VITE_DRAY_SIGN_IN", "1") };
    snapshot::run(&[
        ("chat", chat),
        ("mcp", |app| mcp(app, ada(), 2)),
        ("mcp-none", |app| mcp(app, ada(), 0)),
        ("mcp-signed-out", |app| mcp(app, Value::Null, 0)),
    ]);
}

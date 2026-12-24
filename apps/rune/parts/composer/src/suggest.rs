//! The agent's guess at the reader's next prompt, drawn in the empty box
//! (`lib/promptSuggestions.ts`).

use std::collections::HashMap;

use ui_base::servers::SERVER_CONNECTED;
use ui_base::store::place::LOCAL;
use ui_base::{App, Value, json};

const SWITCH: &str = "set_prompt_suggestions";

#[derive(Default)]
struct Suggested {
    by_session: HashMap<String, String>,
    /// Settings' switch, off. Unread counts as on.
    off: bool,
    read: bool,
}

pub fn of<'a>(app: &'a App, session: &str) -> Option<&'a str> {
    let held = app.part::<Suggested>().filter(|s| !s.off)?;
    held.by_session.get(session).map(String::as_str)
}

pub fn connected(app: &mut App) {
    app.call("prompt_suggestions", json!({}), |app, reply, _| {
        if let Some(on) = reply.ok().and_then(|on| on.as_bool()) {
            switch(app, on);
            app.part_mut::<Suggested>().read = true;
            app.tell_remotes(SWITCH, json!({ "on": on }));
        }
    });
}

/// Off drops what is held, so switching it back on draws nothing stale.
fn switch(app: &mut App, on: bool) {
    let held = app.part_mut::<Suggested>();
    held.off = !on;
    if !on {
        held.by_session.clear();
    }
}

pub fn event(app: &mut App, server: &str, name: &str, payload: &Value) {
    let guess = |p: &Value| Some((p["sessionId"].as_str()?.to_string(), p["text"].as_str()?.to_string()));
    match name {
        "prompt_suggestion" => app.part_mut::<Suggested>().by_session.extend(guess(payload)),
        "session_status" if payload["status"] == "in_progress" => {
            let id = payload["sessionId"].as_str().unwrap_or_default();
            app.part_mut::<Suggested>().by_session.remove(id);
        }
        // An older server sends no list, and knows of none.
        "live_state" => {
            let all = payload["suggestions"].as_array().into_iter().flatten();
            let mut held = std::mem::take(&mut app.part_mut::<Suggested>().by_session);
            held.retain(|id, _| app.store.servers.of(id) != server);
            held.extend(all.filter_map(guess));
            app.part_mut::<Suggested>().by_session = held;
        }
        // It spawns its own agents, so it is told This Mac's switch as it connects.
        SERVER_CONNECTED if server != LOCAL => {
            if let Some(held) = app.part::<Suggested>().filter(|s| s.read) {
                let on = !held.off;
                app.call_to(Some(server), SWITCH, json!({ "on": on }), |_, _, _| {});
            }
        }
        // Every other server keeps its own copy of the switch.
        "prompt_suggestions_changed" if server == LOCAL => switch(app, *payload != Value::Bool(false)),
        _ => {}
    }
}

//! Index entries and projects for tests and snapshots, built through serde so a
//! field the core adds with a default needs no change here.

use dray_core::projects::Project;
use dray_core::store::SessionIndexItem;
use serde_json::{Value, json};

/// A session as `list_session_index_items` sends it. `more` overrides any field.
pub fn session_json(id: &str, title: &str, modified: &str, more: Value) -> Value {
    let mut item = json!({
        "sessionId": id,
        "harness": "claude_code",
        "cwd": "/repo",
        "projectPath": "/repo",
        "branch": null,
        "worktreeName": null,
        "title": title,
        "model": "haiku",
        "created": modified,
        "modified": modified,
        "archived": false,
        "pinned": false,
    });
    if let (Some(item), Value::Object(more)) = (item.as_object_mut(), more) {
        item.extend(more);
    }
    item
}

pub fn session(id: &str, title: &str, modified: &str) -> SessionIndexItem {
    serde_json::from_value(session_json(id, title, modified, Value::Null)).expect("a session entry")
}

pub fn project(path: &str) -> Project {
    let name = path.rsplit('/').next().unwrap_or(path);
    serde_json::from_value(json!({ "path": path, "name": name, "space": null, "lastSelected": "" })).expect("a project")
}

#[cfg(test)]
pub fn event(id: &str, seq: u64, payload: Value) -> dray_core::events::AgentEvent {
    serde_json::from_value(event_json("s", id, seq, payload)).expect("an event")
}

/// One transcript event of session `session`.
pub fn event_json(session: &str, id: &str, seq: u64, payload: Value) -> Value {
    json!({
        "id": id, "sessionId": session, "harness": "claude_code", "seq": seq,
        "ts": "2026-01-01T00:00:00Z", "turnId": null, "subagent": null, "payload": payload,
    })
}

/// Carries effects out against a server made of `answers`: what each command
/// says, in order. Returns every call made, then what was left for the app.
#[cfg(test)]
pub fn run(
    store: &mut crate::Store,
    effects: Vec<crate::Effect>,
    mut answers: impl FnMut(&str, &str, &Value) -> Result<Value, String>,
) -> (Vec<String>, Vec<String>) {
    use crate::Effect;
    let mut queue: std::collections::VecDeque<Effect> = effects.into();
    let (mut calls, mut said) = (Vec::new(), Vec::new());
    while let Some(effect) = queue.pop_front() {
        let more = match effect {
            Effect::Ask(ask) => {
                let on = if ask.server == crate::path::LOCAL {
                    String::new()
                } else {
                    format!("{}: ", ask.server)
                };
                // The key order depends on which crates are built together.
                let sorted: std::collections::BTreeMap<_, _> = ask.args.as_object().into_iter().flatten().collect();
                calls.push(format!("{on}{} {}", ask.cmd, json!(sorted)));
                let reply = answers(&ask.server, ask.cmd, &ask.args);
                ask.answer(store, reply)
            }
            Effect::Later(_, then) => then(store),
            Effect::Anew => Vec::new(),
            other => {
                said.push(match other {
                    Effect::Open(id) => format!("open {id}"),
                    Effect::Leave(id) => format!("leave {id}"),
                    Effect::Fail(e) => format!("fail: {e}"),
                    Effect::FailHere(e) => format!("fail here: {e}"),
                    Effect::CleanupFailed { title, reason, .. } => format!("cleanup of {title}: {reason}"),
                    Effect::Keep(key, value) => format!("keep {key} {value}"),
                    Effect::Done(landed) => format!("done {landed}"),
                    Effect::Hold(n) => format!("hold {n}"),
                    Effect::Release(n, landed) => format!("release {n} {landed}"),
                    Effect::Read(read) => format!("read {read:?}"),
                    Effect::Ask(_) | Effect::Later(..) | Effect::Anew => unreachable!(),
                });
                Vec::new()
            }
        };
        queue.extend(more);
    }
    (calls, said)
}

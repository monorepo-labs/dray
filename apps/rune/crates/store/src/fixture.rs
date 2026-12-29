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

/// One call the store made, for a test to answer.
#[cfg(test)]
pub struct Asked {
    pub cmd: &'static str,
    pub args: Value,
    land: crate::effect::Land,
}

#[cfg(test)]
impl Asked {
    pub(crate) fn made(cmd: &'static str, args: Value, land: crate::effect::Land) -> Asked {
        Asked { cmd, args, land }
    }

    /// The calls made since the last look, everything else asked for let go.
    pub fn all(store: &mut crate::Store) -> Vec<Asked> {
        let mut calls = Vec::new();
        let mut effects = store.take_effects();
        while !effects.is_empty() {
            for effect in effects {
                match effect {
                    crate::effect::Effect::Call { cmd, args, land, .. } => calls.push(Asked { cmd, args, land }),
                    crate::effect::Effect::Aside(work) => work()(store),
                    _ => {}
                }
            }
            effects = store.take_effects();
        }
        calls
    }

    /// The only call made.
    pub fn next(store: &mut crate::Store) -> Asked {
        let mut calls = Asked::all(store);
        let names: Vec<_> = calls.iter().map(|c| c.cmd).collect();
        assert_eq!(calls.len(), 1, "one call, not {names:?}");
        calls.remove(0)
    }

    /// Lets what was put off come round, everything else asked for let go.
    pub fn tick(store: &mut crate::Store) {
        for effect in store.take_effects() {
            if let crate::effect::Effect::Later(_, tick) = effect {
                tick(store);
            }
        }
    }

    /// The calls made once whatever was put off has come round.
    pub fn in_time(store: &mut crate::Store) -> Vec<Asked> {
        let mut calls = Vec::new();
        while calls.is_empty() {
            let effects = store.take_effects();
            if effects.is_empty() {
                break;
            }
            for effect in effects {
                match effect {
                    crate::effect::Effect::Call { cmd, args, land, .. } => calls.push(Asked { cmd, args, land }),
                    crate::effect::Effect::Later(_, tick) => tick(store),
                    crate::effect::Effect::Aside(work) => work()(store),
                    _ => {}
                }
            }
        }
        calls
    }

    pub fn answers(self, store: &mut crate::Store, reply: Value) {
        (self.land)(store, Ok(reply));
    }

    pub fn fails(self, store: &mut crate::Store, why: &str) {
        (self.land)(store, Err(why.into()));
    }
}

/// A session's tail as a read answers it.
#[cfg(test)]
pub fn tail(id: &str, events: Vec<Value>, before: Option<u64>) -> Value {
    let mut tail = session_json(id, id, "2026-01-01T00:00:00Z", Value::Null);
    (tail["events"], tail["olderBefore"]) = (events.into(), before.into());
    tail
}

/// Loads a session holding these events through an ordinary read.
#[cfg(test)]
pub fn holding(store: &mut crate::Store, id: &str, events: Vec<Value>, before: Option<u64>) {
    store.ensure_loaded(id, true);
    Asked::next(store).answers(store, tail(id, events, before));
}

/// Assistant text whose words are its id.
#[cfg(test)]
pub fn said(session: &str, id: &str, seq: u64) -> Value {
    event_json(session, id, seq, json!({ "type": "assistant_text", "text": id }))
}

/// A prompt whose words are its id: what a turn opens on.
#[cfg(test)]
pub fn asks(session: &str, id: &str, seq: u64) -> Value {
    event_json(session, id, seq, json!({ "type": "user_message", "text": id }))
}

/// The ids a session's transcript holds, in order.
#[cfg(test)]
pub fn ids(store: &crate::Store, session: &str) -> String {
    let events = store.chats[session].events.iter();
    events.map(|e| e.id.as_str()).collect::<Vec<_>>().join(" ")
}

/// Carries out what the store asks for against a server made of `answers`, until
/// it asks for nothing more. Every call made, then what the app was told.
#[cfg(test)]
pub fn run(
    store: &mut crate::Store,
    mut answers: impl FnMut(&str, &str, &Value) -> Result<Value, String>,
) -> (Vec<String>, Vec<String>) {
    use crate::Effect;
    let mut queue: std::collections::VecDeque<Effect> = store.take_effects().into();
    let (mut calls, mut told) = (Vec::new(), Vec::new());
    loop {
        told.extend(store.error.take().map(|e| format!("error: {e}")));
        let Some(effect) = queue.pop_front() else {
            return (calls, told);
        };
        match effect {
            Effect::Call {
                server,
                cmd,
                args,
                land,
                ..
            } => {
                let on = if server == crate::LOCAL {
                    String::new()
                } else {
                    format!("{server}: ")
                };
                // The key order depends on which crates are built together.
                let sorted: std::collections::BTreeMap<_, _> = args.as_object().into_iter().flatten().collect();
                calls.push(format!("{on}{cmd} {}", json!(sorted)));
                let reply = answers(&server, cmd, &args);
                land(store, reply);
            }
            Effect::Later(_, tick) => tick(store),
            Effect::Aside(work) => work()(store),
            Effect::Select(to) => told.push(format!("select {}", to.as_deref().unwrap_or("nothing"))),
            Effect::Remember(key, value) => told.push(format!("remember {key} {value}")),
            Effect::Done(_, went) => told.push(format!("done {went}")),
            Effect::CleanupFailed { title, why, .. } => told.push(format!("cleanup of {title}: {why}")),
            Effect::CleanedUp(id) => told.push(format!("{id} has no tree")),
            Effect::Landed { .. }
            | Effect::Cancel(_)
            | Effect::GiveBack(_)
            | Effect::Sent(_)
            | Effect::NotPlaced(_)
            | Effect::Errand(..) => {}
        }
        queue.extend(store.take_effects());
    }
}

//! What the store holds at each step of the cases in `port/store.md`, as text:
//! it draws nothing itself. `cargo run -p ui-store --example store-dump`.

use serde_json::{Value, json};
use ui_store::fixture::{event_json, session_json};
use ui_store::{Effect, Looking, Prompt, Store};

const AT: &str = "2026-01-01T12:00:00Z";
const NOW: i64 = 1_767_268_800_000;

type Answer = fn(&str, &Value) -> Result<Value, String>;

/// A store whose calls are answered at once by `answer`.
struct Scene {
    store: Store,
    answer: Answer,
}

impl Scene {
    fn new(name: &str, answer: Answer) -> Scene {
        println!("\n{name}");
        let mut store = Store::default();
        store.look(Looking::default(), NOW);
        store.connected();
        store.take_effects();
        Scene { store, answer }
    }

    fn hears(&mut self, event: Value) {
        self.store.event("agent_event", &event);
    }

    /// Answers what was asked for, and names it.
    fn answers(&mut self) {
        for effect in self.store.take_effects() {
            if let Effect::Call { cmd, args, land, .. } = effect {
                let reply = (self.answer)(cmd, &args);
                println!("  < {cmd}{}", if reply.is_err() { " failed" } else { "" });
                land(&mut self.store, reply);
            }
        }
    }

    fn shows(&self, step: &str, id: &str) {
        println!("  {step}");
        println!(
            "    status {:?}, asking {}",
            self.store.status_of(id),
            self.store.asking(id)
        );
        let Some(chat) = self.store.chats.get(id) else {
            return println!("    not loaded");
        };
        for e in &chat.events {
            let made_here = if ui_store::is_provisional(e) {
                " (not confirmed)"
            } else {
                ""
            };
            let payload = serde_json::to_value(&e.payload).unwrap_or_default();
            let said = payload["text"]
                .as_str()
                .or(payload["toolName"].as_str())
                .unwrap_or_default();
            println!(
                "    {:>3} {} {said:?}{made_here}",
                e.seq,
                payload["type"].as_str().unwrap_or_default()
            );
        }
        if let Some(live) = &chat.streaming {
            println!("    ... {live:?}");
        }
        for row in self.store.queued.get(id).into_iter().flatten() {
            println!("    waiting: {:?}", row.message.text);
        }
    }
}

fn said(id: &str, seq: u64) -> Value {
    event_json("s", id, seq, json!({ "type": "assistant_text", "text": id }))
}

fn card() -> Value {
    event_json(
        "s",
        "card",
        3,
        json!({ "type": "permission_requested", "requestId": "r", "toolUseId": "t", "toolName": "Bash", "input": {}, "options": [] }),
    )
}

/// `id` with two events in its log.
fn tail(id: &str) -> Value {
    let mut tail = session_json(id, "A task", AT, Value::Null);
    tail["events"] = json!([said("one", 1), said("two", 2)]);
    tail
}

fn server(cmd: &str, args: &Value) -> Result<Value, String> {
    match cmd {
        "get_session_by_id" => Ok(tail(args["sessionId"].as_str().unwrap_or("s"))),
        "get_session_since" => Ok(json!([said("three", 3), said("four", 4)])),
        "send_msg" => Ok(json!({ "snapshot": null, "queued": null, "issues": [] })),
        _ => Ok(Value::Null),
    }
}

fn opened(name: &str) -> Scene {
    let mut scene = Scene::new(name, server);
    scene
        .store
        .land_sessions(json!([session_json("s", "A task", AT, Value::Null)]));
    scene.store.select("s");
    scene.answers();
    scene
}

fn prompt(text: &str) -> Prompt {
    Prompt {
        session: Some("s".into()),
        text: text.into(),
        ..Prompt::default()
    }
}

fn send() {
    let mut scene = opened("store-send");
    scene.store.send(prompt("Fix the login test"));
    scene.shows("sent", "s");
    scene.answers();
    scene.hears(event_json(
        "s",
        "prompt",
        3,
        json!({ "type": "user_message", "text": "Fix the login test" }),
    ));
    scene.shows("confirmed", "s");
}

fn streaming() {
    let mut scene = opened("store-streaming");
    let block = |index: u32| json!({ "messageId": "m", "index": index });
    let mut frame = |index: u32, mut payload: Value| {
        payload["type"] = json!("delta");
        payload["block"] = block(index);
        scene.hears(event_json("s", "d", 3, payload));
    };
    frame(0, json!({ "delta": "block_start", "blockType": { "type": "text" } }));
    frame(0, json!({ "delta": "text_delta", "text": "I'll write the te" }));
    scene.shows("half a reply", "s");
    scene.hears(said("I'll write the test.", 3));
    let mut frame = |mut payload: Value| {
        payload["type"] = json!("delta");
        payload["block"] = block(1);
        scene.hears(event_json("s", "d", 4, payload));
    };
    let tool = json!({ "type": "tool_use", "id": "t", "name": "Write" });
    frame(json!({ "delta": "block_start", "blockType": tool }));
    frame(json!({ "delta": "input_delta", "partialJson": "{\"file_path\":\"login.test.ts\",\"content\":\"im" }));
    scene.shows("then half a file", "s");
}

fn queued() {
    let mut scene = opened("store-queued");
    scene
        .store
        .event("session_status", &json!({ "sessionId": "s", "status": "in_progress" }));
    let waiting = |id: &str, text: &str| json!({ "id": id, "sessionId": "s", "text": text, "attachmentPaths": [] });
    let queue = [waiting("q1", "And the logout one"), waiting("q2", "Then open a PR")];
    scene
        .store
        .event("queue_changed", &json!({ "sessionId": "s", "queued": queue }));
    scene.shows("two sent during a turn", "s");
}

fn card_before_load() {
    let mut scene = Scene::new("store-card-before-load", server);
    scene
        .store
        .land_sessions(json!([session_json("s", "A task", AT, Value::Null)]));
    scene.hears(card());
    scene.shows("the card came first", "s");
    scene.store.select("s");
    scene.answers();
    scene.shows("opened", "s");
}

fn resync() {
    let mut scene = opened("store-resync");
    scene.hears(said("three", 3));
    scene.shows("before the drop", "s");
    scene.store.dropped("the server closed the connection".into());
    scene.store.connected();
    scene
        .store
        .event("live_state", &json!({ "asks": [], "tasks": [], "queued": [] }));
    scene.answers();
    scene.shows("caught up", "s");
}

fn eviction() {
    let mut scene = Scene::new("store-eviction", server);
    let ids: Vec<String> = (0..10).map(|n| format!("t{n}")).collect();
    let row = |id: &String| {
        let status = if id == "t1" { "in_progress" } else { "idle" };
        session_json(id, id, AT, json!({ "status": status }))
    };
    scene.store.land_sessions(ids.iter().map(row).collect());
    for (n, id) in (0..).zip(&ids) {
        let here = Looking {
            session: Some(id.clone()),
            ..Looking::default()
        };
        scene.store.look(here, NOW + n * 1000);
        let effects = scene.store.take_effects();
        for effect in effects {
            if let Effect::Call { cmd, args, land, .. } = effect {
                land(&mut scene.store, server(cmd, &args));
            }
        }
    }
    let mut held: Vec<_> = scene.store.chats.keys().cloned().collect();
    held.sort();
    println!("  ten opened, t1 running, t9 on screen: {held:?}");
    scene.store.new_task();
    scene.store.look(Looking::default(), NOW + 11 * 60_000);
    scene.store.sweep();
    held = scene.store.chats.keys().cloned().collect();
    println!("  eleven minutes later: {held:?}");
}

fn main() {
    send();
    streaming();
    queued();
    card_before_load();
    resync();
    eviction();
}

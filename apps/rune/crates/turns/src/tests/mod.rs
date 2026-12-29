mod other;
mod runs;
mod todos;
mod tools;
mod turns;

use std::collections::HashSet;
use std::sync::Arc;

use serde_json::{Value, json};

use crate::{Event, Item, Transcript};

fn event(seq: u64, payload: Value) -> Event {
    of("claude_code", None, seq, payload)
}

fn of(harness: &str, by: Option<(&str, &str)>, seq: u64, payload: Value) -> Event {
    let value = json!({
        "id": format!("e-{seq}"), "sessionId": "s", "harness": harness, "seq": seq,
        "ts": "2026-08-13T00:00:00Z", "turnId": null,
        "subagent": by.map(|(id, label)| json!({"id": id, "label": label})),
        "payload": payload,
    });
    Arc::new(serde_json::from_value(value).expect("an event"))
}

/// An event of the run `call` spawned.
fn inside(call: &str, seq: u64, payload: Value) -> Event {
    of("claude_code", Some((call, "Explore")), seq, payload)
}

fn prompt(seq: u64, text: &str) -> Event {
    event(seq, json!({"type": "user_message", "text": text}))
}

fn queued(seq: u64, text: &str) -> Event {
    event(seq, json!({"type": "user_message", "text": text, "queued": true}))
}

fn call_json(name: &str, id: &str, input: Value) -> Value {
    json!({"type": "tool_call_started", "callId": id, "name": name, "toolType": "other", "input": input,
        "rawInput": null, "title": null})
}

fn call(seq: u64, id: &str) -> Event {
    event(seq, call_json("Bash", id, json!({})))
}

fn result_json(id: &str, text: &str, images: usize) -> Value {
    let images: Vec<_> = (0..images)
        .map(|i| json!({"path": format!("/archived/{id}-{i}.png"), "url": null, "mimeType": "image/png"}))
        .collect();
    json!({"type": "tool_call_completed", "callId": id, "result": {"text": text, "isError": false,
        "structured": null, "exitCode": null, "durationMs": null, "images": images}})
}

fn result(seq: u64, id: &str) -> Event {
    event(seq, result_json(id, "", 0))
}

fn said(seq: u64, text: &str) -> Event {
    event(seq, json!({"type": "assistant_text", "block": null, "text": text}))
}

fn closed(seq: u64, status: &str, text: Option<&str>, reason: Option<&str>) -> Event {
    event(
        seq,
        json!({"type": "turn_completed", "status": status, "stopReason": reason, "finalText": text,
            "usage": null, "durationMs": null}),
    )
}

fn completed(seq: u64) -> Event {
    closed(seq, "success", None, None)
}

fn build(log: &[Event], live: bool) -> Transcript {
    Transcript::build(log, live, &HashSet::new())
}

fn holding(log: &[Event], live: bool, tasks: &[&str]) -> Transcript {
    Transcript::build(log, live, &tasks.iter().map(|t| t.to_string()).collect())
}

/// Each row of a turn's work by its kind, "group" for a run of calls.
fn kinds(items: &[Item]) -> Vec<String> {
    items
        .iter()
        .map(|i| match i {
            Item::Group(_) => "group".into(),
            Item::Event(e) => serde_json::to_value(&e.payload).unwrap()["type"]
                .as_str()
                .unwrap()
                .into(),
        })
        .collect()
}

fn abandoned(t: &Transcript, id: &str) -> bool {
    t.result(id).is_some_and(|r| r.text.contains("session ended"))
}

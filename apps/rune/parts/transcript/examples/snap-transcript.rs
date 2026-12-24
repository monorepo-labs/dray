//! `./snap transcript`

use ui_base::store::fixture::event_json;
use ui_base::{App, Page, Place, Value, View, fixture, json, snapshot};

/// The turn the fixture file holds, as events of `idle`.
fn setup(app: &mut App) {
    let payloads: Vec<Value> = serde_json::from_str(include_str!("../fixtures/turn.json")).expect("the fixture");
    let events: Vec<Value> = payloads
        .into_iter()
        .enumerate()
        .map(|(i, p)| event_json("idle", &format!("e{i}"), i as u64, p))
        .collect();
    app.use_parts(&[&part_transcript::Transcript]);
    fixture::world(app);
    let item = serde_json::to_value(app.store.session("idle")).expect("an entry");
    app.answers(&[
        ("get_session_by_id", snapshot_of(item, events)),
        ("mark_session_read", Value::Null),
    ]);
    app.open("idle");
    app.stage((860.0, 700.0), |app| {
        app.draw(Place::View(View::Chat, "idle")).unwrap_or_else(rune::el)
    });
}

/// A `SessionSnapshot`: the index entry with the events beside its fields.
fn snapshot_of(mut item: Value, events: Vec<Value>) -> Value {
    item["events"] = json!(events);
    item["olderBefore"] = Value::Null;
    item
}

fn main() {
    snapshot::run(&[
        ("turn", setup),
        ("streaming", |app| {
            setup(app);
            app.nav.page = Page::Task;
            for payload in [
                json!({ "type": "delta", "delta": "block_start", "block": { "messageId": "m", "index": 0 }, "blockType": { "type": "text" } }),
                json!({ "type": "delta", "delta": "text_delta", "block": { "messageId": "m", "index": 0 }, "text": "Looking at the **" }),
            ] {
                app.store.event("agent_event", &event_json("idle", "d", 99, payload));
            }
        }),
        ("loading", |app| {
            setup(app);
            app.store.chats.clear();
            app.store.open("idle");
        }),
    ]);
}

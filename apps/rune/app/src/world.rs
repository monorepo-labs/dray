//! The whole app on a made-up world, for the tests and `./snap app`: a bot, tasks with a
//! panel and without, one with a subtask, and chats long enough to scroll.

use ui_base::store::fixture::event_json;
use ui_base::{App, Prefs, Value, fixture, json};

use crate::parts::PARTS;

/// Each chat with something of its own to say, so one drawn under another reads as wrong.
const CHATS: [(&str, &str); 6] = [
    ("bot-chat", "The relay"),
    ("working", "The settings page"),
    ("done", "The login test"),
    ("idle", "The sidebar"),
    ("site", "The pricing page"),
    ("asking", "The old branch"),
];

fn talk(id: &str, about: &str) -> Vec<Value> {
    let said = |i: u64| {
        let user = json!({ "type": "user_message", "text": format!("{about}: question {i}?"), "images": [],
            "issues": [], "baseline": null, "queued": false, "from": null, "cwd": null });
        let text = format!(
            "{about}, answer {i}. It took two reads of the log, and the second one said why.\n\n- One thing\n- And another"
        );
        [user, json!({ "type": "assistant_text", "block": null, "text": text })]
    };
    let ended = json!({ "type": "turn_completed", "stopReason": null, "finalText": null, "usage": null,
        "durationMs": 900, "status": "success" });
    let turns = (0..8).flat_map(|i| said(i).into_iter().chain([ended.clone()]));
    let mut log: Vec<Value> = turns.collect();
    if id == "working" {
        log.pop();
    }
    let event = |(i, p): (usize, Value)| event_json(id, &format!("{id}-{i}"), i as u64, p);
    log.into_iter().enumerate().map(event).collect()
}

/// `app` with every part of the real one, on the bot's chat.
pub fn fill(app: &mut App) {
    app.use_parts(PARTS);
    fixture::world(app);
    app.prefs = Prefs::default();
    app.prefs.set("dray.onboarded", true);
    app.prefs.set("dray.signInSkipped", true);
    app.answers(&[
        ("mark_session_read", Value::Null),
        ("pr_marks", json!([])),
        ("existing_files", json!([])),
    ]);
    for (id, about) in CHATS {
        let mut held = serde_json::to_value(app.store.session(id)).expect("a session");
        held["events"] = talk(id, about).into();
        app.open(id);
        app.store.land_transcript(id, Ok(held));
    }
    app.open("bot-chat");
}

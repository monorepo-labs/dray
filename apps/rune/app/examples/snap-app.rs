//! `./snap app`: the whole window, every part in it, on a made-up world.

use ui_base::rune::Tx;
use ui_base::store::fixture::event_json;
use ui_base::{Action, App, Page, Value, json, snapshot};
use ui_dictation::recorder::{self, Recorder};

#[path = "../src/emulator.rs"]
mod emulator;
#[path = "../src/parts.rs"]
mod parts;
#[path = "../src/world.rs"]
mod world;

/// A few screens of what chats hold: prose, code, a table, a list and tool calls.
fn long(app: &mut App, id: &str) {
    let code = "fn step(&mut self, on: bool, target: f32) {\n    // Fast to rise, slow to fall.\n    let rate = if target > self.v { 0.5 } else { 0.12 };\n    self.v += (target - self.v) * rate;\n    let shown = if on { \"lit\" } else { \"out\" };\n    log::info!(\"{shown} at {}\", self.v);\n}";
    let said = |i: usize| {
        let read = json!({ "file_path": "src/level.rs" });
        let tool = format!("call-{id}-{i}");
        [
            json!({ "type": "user_message", "text": format!("Why does step {i} sink so slowly, and where is `rate` set?"), "images": [],
                "issues": [], "baseline": null, "queued": false, "from": null, "cwd": null }),
            json!({ "type": "tool_call_started", "callId": tool, "name": "Read", "toolType": "file_read", "input": read, "rawInput": null, "title": null }),
            json!({ "type": "tool_call_completed", "callId": tool, "result": { "text": "ok", "isError": false, "structured": null, "exitCode": null, "durationMs": 40, "images": [] } }),
            json!({ "type": "assistant_text", "block": null, "text": format!(
                "It falls at a quarter of the speed it rises, so a pause between words does not read as silence. The rate is picked in `step`:\n\n```rust\n{code}\n```\n\n| Voice | Height |\n|---|---|\n| Normal | 41% |\n| Loud | 49% |\n\n- **Rise**: two frames\n- **Fall**: about half a second, see [level.rs](/src/level.rs)") }),
            json!({ "type": "turn_completed", "stopReason": null, "finalText": null, "usage": null, "durationMs": 900, "status": "success" }),
        ]
    };
    let events = (0..12).flat_map(said).enumerate();
    let events: Vec<Value> = events
        .map(|(i, p)| event_json(id, &format!("{id}-long-{i}"), i as u64, p))
        .collect();
    let mut held = serde_json::to_value(app.store.session(id)).expect("a session");
    held["events"] = events.into();
    app.store.land_transcript(id, Ok(held));
}

/// [`dictated`] in a chat, `beside` it in a grid when named.
fn chat(app: &mut App, id: &str, beside: Option<&str>, peak: f32) {
    world::fill(app);
    if let Ok(mode) = std::env::var("DRAY_UI_MODE") {
        app.prefs.set("ade.mode", mode);
    }
    if let Some(other) = beside {
        let group = json!([{ "id": 1, "columns": [[id], [other]], "space": null }]);
        app.prefs.set(ui_base::store::split::GROUPS_KEY, group);
        long(app, other);
    }
    app.answers(&[("start_transcription", Value::Null), ("list_branches", Value::Null)]);
    app.open(id);
    long(app, id);
    recorder::toggle(app, &mut Tx::default());
    app.part_mut::<Recorder>().hold_beam(peak);
}

/// A new task, or a running one, with a voice this loud held in its composer.
fn dictated(app: &mut App, page: Page, peak: f32) {
    world::fill(app);
    if let Ok(mode) = std::env::var("DRAY_UI_MODE") {
        app.prefs.set("ade.mode", mode);
    }
    app.answers(&[("start_transcription", Value::Null)]);
    let tx = &mut Tx::default();
    let go = match page {
        Page::NewTask => Action::Go(page),
        _ => Action::Open("done".into()),
    };
    app.act(go, tx);
    recorder::toggle(app, tx);
    app.part_mut::<Recorder>().hold_beam(peak);
}

/// [`dictated`] on the new task page with the Christmas scene at rest.
fn festive(app: &mut App, peak: f32) {
    dictated(app, Page::NewTask, peak);
    app.prefs.set("dray.pretendHoliday", true);
    app.prefs.set("dray.holidayMoves", true);
    let (seconds, cursor) = (22.0, |_| None);
    part_holiday::pose(app, part_holiday::Moment { seconds, cursor });
}

fn main() {
    snapshot::run(&[
        ("chat", world::fill),
        ("new-task", |app| {
            world::fill(app);
            app.act(Action::Go(Page::NewTask), &mut Tx::default());
        }),
        ("new-task-quiet", |app| dictated(app, Page::NewTask, 0.0)),
        ("new-task-heard", |app| dictated(app, Page::NewTask, 0.03)),
        ("new-task-spoken", |app| dictated(app, Page::NewTask, 0.08)),
        ("new-task-loud", |app| dictated(app, Page::NewTask, 1.0)),
        ("new-task-holiday-quiet", |app| festive(app, 0.0)),
        ("new-task-holiday-spoken", |app| festive(app, 0.08)),
        ("new-task-holiday-loud", |app| festive(app, 1.0)),
        ("task-loud", |app| dictated(app, Page::Task, 1.0)),
        ("chat-task-quiet", |app| chat(app, "done", None, 0.0)),
        ("chat-task-spoken", |app| chat(app, "done", None, 0.08)),
        ("chat-task-loud", |app| chat(app, "done", None, 1.0)),
        ("chat-bot-spoken", |app| chat(app, "bot-chat", None, 0.08)),
        ("chat-bot-loud", |app| chat(app, "bot-chat", None, 1.0)),
        ("chat-grid-loud", |app| chat(app, "done", Some("idle"), 1.0)),
    ]);
}

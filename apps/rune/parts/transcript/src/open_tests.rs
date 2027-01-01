//! What a reader opens in a chat opens under the line they pressed.

use rune::Runtime;
use ui_base::store::fixture::event_json;
use ui_base::{App, Page, Place, Value, View, fixture, json, offscreen};

use crate::{State, Transcript};

/// The chat "idle", holding `said`, its turn running or not.
fn chat(said: Vec<Value>, busy: bool) -> Runtime<App> {
    let mut app = App::with_parts(&[&Transcript]);
    fixture::world(&mut app);
    let mut item = serde_json::to_value(app.store.session("idle")).expect("an entry");
    let events = said.into_iter().enumerate();
    let events = events.map(|(i, said)| event_json("idle", &format!("e{i}"), i as u64, said));
    item["events"] = events.collect();
    item["olderBefore"] = Value::Null;
    app.answers(&[("get_session_by_id", item), ("mark_session_read", Value::Null)]);
    app.open("idle");
    app.nav.page = Page::Task;
    if busy {
        status(&mut app, "in_progress");
    }
    app.stage((860.0, 700.0), |app| {
        app.draw(Place::View(View::Chat, "idle")).unwrap_or_else(rune::el)
    });
    let mut w = offscreen(app);
    rest(&mut w);
    w
}

fn status(app: &mut App, status: &str) {
    app.store
        .event("session_status", &json!({ "sessionId": "idle", "status": status }));
}

fn rest(w: &mut Runtime<App>) {
    for _ in 0..30 {
        w.frame(1.0 / 60.0);
    }
}

fn prompt(text: &str) -> Value {
    json!({ "type": "user_message", "text": text })
}

/// A call of a tool of its own, or they would be a group.
fn call(n: usize) -> Value {
    json!({ "type": "tool_call_started", "callId": format!("c{n}"), "name": format!("Tool{n}"),
        "toolType": "other", "input": {}, "rawInput": null, "title": null })
}

fn done(text: &str) -> Value {
    json!({ "type": "turn_completed", "status": "success", "stopReason": "end_turn",
        "finalText": text, "usage": null, "durationMs": 1 })
}

/// A finished turn of `calls` calls.
fn finished(calls: usize) -> Vec<Value> {
    let mut said = vec![prompt("Go")];
    said.extend((0..calls).map(call));
    said.push(done("All done."));
    said
}

/// Whether the reader is away from the chat's end.
fn up(w: &Runtime<App>) -> bool {
    let state = w.state.part::<State>().expect("made in init");
    state.scroll.of("idle").expect("shown").up
}

fn at(w: &Runtime<App>, row: &str) -> f32 {
    let all = w.elements();
    all.iter()
        .find(|e| e.path == row)
        .unwrap_or_else(|| panic!("{row} is drawn"))
        .rect[1]
}

/// Presses `row` where it stands. `Runtime::click` would first take the chat to its end.
fn tap(w: &mut Runtime<App>, row: &str) {
    let all = w.elements();
    let [x, y, _, h] = all.iter().find(|e| e.path == row).expect("it is drawn").rect;
    let (x, y) = (x + 6.0, y + h / 2.0);
    w.pointer_move(x, y);
    w.pointer_down(x, y);
    w.pointer_up(x, y);
}

fn press(w: &mut Runtime<App>, row: &str) {
    tap(w, row);
    rest(w);
}

/// The path of the line `name` ends: its button, within a row of that name.
fn line(w: &Runtime<App>, name: &str) -> String {
    let all = w.elements();
    let line = all.iter().rfind(|e| e.path.ends_with(name));
    line.unwrap_or_else(|| panic!("{name} is drawn")).path.clone()
}

#[test]
fn a_finished_turns_work_opens_under_its_line() {
    let mut w = chat(finished(100), false);
    let fold = line(&w, "%2Ffold");
    let was = at(&w, &fold);
    tap(&mut w, &fold);
    w.frame(1.0 / 60.0);
    assert_eq!(at(&w, &fold), was, "at once");
    rest(&mut w);
    assert_eq!(at(&w, &fold), was);
    assert!(up(&w));
}

fn hear(w: &mut Runtime<App>, id: &str, seq: u64, said: Value) {
    let event = event_json("idle", id, seq, said);
    w.update(move |app, tx| app.heard_from("local", "agent_event", event, tx));
    w.frame(1.0 / 60.0);
}

fn thought(lines: usize) -> Value {
    json!({ "type": "reasoning", "text": "A thought.\n\n".repeat(lines), "encrypted": false })
}

#[test]
fn work_folded_again_leaves_the_line_at_the_top() {
    let mut w = chat(finished(100), false);
    let fold = line(&w, "%2Ffold");
    let was = at(&w, &fold);
    press(&mut w, &fold);
    assert!(up(&w));
    press(&mut w, &fold);
    assert_eq!(at(&w, &fold), was);
    assert!(!up(&w));
}

/// Its window takes the height of what opened in it a frame after the row does.
#[test]
fn a_thought_in_a_running_turns_window_opens_under_its_line() {
    let mut said = vec![prompt("Go")];
    said.extend((0..7).map(call));
    said.extend([thought(60), call(8)]);
    let mut w = chat(said, true);
    let head = line(&w, "/head");
    let was = at(&w, &head);
    press(&mut w, &head);
    assert_eq!(at(&w, &head), was);
    assert!(up(&w));
}

#[test]
fn a_running_turn_is_followed_after_something_that_fits_was_opened() {
    let mut w = chat(vec![prompt("Go"), thought(2), call(0)], true);
    let head = line(&w, "/head");
    press(&mut w, &head);
    assert!(!up(&w));
    for n in 0..30 {
        let said = json!({ "type": "user_message", "text": format!("And {n}") });
        hear(&mut w, &format!("n{n}"), 100 + n, said);
    }
    rest(&mut w);
    assert!(!up(&w));
    assert!(at(&w, &line(&w, "n29%2Fprompt")) < 700.0);
}

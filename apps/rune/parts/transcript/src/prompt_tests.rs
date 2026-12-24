//! Prompts drawn and pressed as a reader would.

use rune::{Runtime, Tx};
use ui_base::store::fixture::event_json;
use ui_base::{Action, App, Part, Place, Value, View, fixture, json, offscreen};

use crate::Transcript;

const PNG: &str = "data:image/svg+xml;base64,PHN2ZyB4bWxucz0iaHR0cDovL3d3dy53My5vcmcvMjAwMC9zdmciIHdpZHRoPSI3IiBoZWlnaHQ9IjUiPjxyZWN0IHdpZHRoPSI3IiBoZWlnaHQ9IjUiLz48L3N2Zz4=";

/// Stands in for what a prompt asks of the rest of the app.
struct Hears;

#[derive(Default)]
struct Heard(Vec<String>);

impl Part for Hears {
    fn id(&self) -> &'static str {
        "hears"
    }

    fn act(&self, action: &Action, app: &mut App, _: &mut Tx) -> bool {
        let said = match action {
            Action::OpenTask { id, .. } => format!("task {id}"),
            Action::OpenFile { path, line, .. } => format!("file {path} {line:?}"),
            Action::OpenUrl(url) => format!("url {url}"),
            _ => return false,
        };
        app.part_mut::<Heard>().0.push(said);
        true
    }
}

/// `idle` open on these payloads.
fn window(payloads: Vec<Value>) -> Runtime<App> {
    let events = payloads.into_iter().enumerate();
    let events: Vec<_> = events
        .map(|(i, p)| event_json("idle", &format!("e{i}"), i as u64, p))
        .collect();
    let mut app = App::with_parts(&[&Transcript, &Hears]);
    fixture::world(&mut app);
    let mut item = serde_json::to_value(app.store.session("idle")).expect("an entry");
    item["events"] = json!(events);
    item["olderBefore"] = Value::Null;
    app.answers(&[("get_session_by_id", item), ("mark_session_read", Value::Null)]);
    app.open("idle");
    app.stage((860.0, 700.0), |app| {
        app.draw(Place::View(View::Chat, "idle")).unwrap_or_else(rune::el)
    });
    let mut window = offscreen(app);
    wait(&mut window);
    window
}

fn wait(window: &mut Runtime<App>) {
    // Long enough that the next click is no double click.
    for _ in 0..10 {
        window.frame(0.1);
    }
}

fn prompt(text: &str) -> Value {
    json!({ "type": "user_message", "text": text })
}

fn texts(window: &Runtime<App>) -> Vec<String> {
    window.elements().into_iter().filter_map(|e| e.text).collect()
}

/// How many pictures there are to press.
fn pictures(window: &Runtime<App>) -> usize {
    let all = window.elements();
    let named = |e: &&rune::ElementInfo| e.role == "button" && e.accessible_name.as_deref() == Some("image");
    all.iter().filter(named).count()
}

#[test]
fn what_a_prompt_names_opens() {
    const TASK: &str = "5eed0001-0000-4000-8000-000000000005";
    let said = format!("See src/list.ts:12, &Fix it ({TASK}) and https://x.y/z");
    let mut w = window(vec![prompt(&said)]);
    let cwd = w.state.store.session("idle").expect("it is open").cwd.clone();
    for id in [
        format!("file:12:{cwd}/src/list.ts"),
        format!("task:{TASK}"),
        "url:https://x.y/z".into(),
    ] {
        w.click(&id);
        wait(&mut w);
    }
    let heard = &w.state.part::<Heard>().expect("something opened").0;
    let file = format!("file {cwd}/src/list.ts Some(12)");
    assert_eq!(heard, &[file, format!("task {TASK}"), "url https://x.y/z".into()]);
}

#[test]
fn a_bot_is_only_named_in_a_tasks_chat() {
    const BOT: &str = "5eed0002-0000-4000-8000-000000000b08";
    let w = window(vec![prompt(&format!("Ask @Ops Bot ({BOT}) first"))]);
    assert!(w.find(&format!("bot:{BOT}")).is_none());
}

#[test]
fn the_spaces_in_a_prompt_are_kept() {
    let w = window(vec![prompt("top() {\n    return   1;\n}")]);
    let all = texts(&w);
    assert!(all.iter().any(|t| t == "top() {\n    return   1;\n}"), "{all:?}");
}

#[test]
fn a_prompt_that_wraps_takes_all_the_width_it_may() {
    let long = "word ".repeat(40);
    let w = window(vec![prompt(&long), prompt("short")]);
    let wide = |words: &str| {
        let all = w.elements();
        let found = all
            .iter()
            .find(|e| e.text.as_deref().is_some_and(|t| t.starts_with(words)));
        found.expect("it is drawn").rect[2]
    };
    assert!(wide("word") > 560.0, "{}", wide("word"));
    assert!(wide("short") < 60.0);
}

#[test]
fn a_picture_with_no_file_is_said_in_a_word() {
    let mut sent = prompt("");
    let lost = json!({ "path": null, "url": null, "mimeType": "image/png" });
    let there = json!({ "path": null, "url": PNG, "mimeType": "image/svg+xml" });
    sent["images"] = json!([there, lost]);
    let w = window(vec![sent]);
    assert_eq!(pictures(&w), 1);
    assert_eq!(texts(&w).iter().filter(|t| *t == "image").count(), 1);
}

#[test]
fn what_folded_work_made_shows_under_its_line() {
    let call = |n: usize, images: Value| {
        [
            json!({ "type": "tool_call_started", "callId": format!("c{n}"), "name": "Bash", "toolType": "shell",
                "input": { "command": "ls" }, "rawInput": null, "title": null }),
            json!({ "type": "tool_call_completed", "callId": format!("c{n}"), "result": { "text": "ok",
                "isError": false, "structured": null, "exitCode": null, "durationMs": 1, "images": images } }),
        ]
    };
    let image = json!([{ "path": null, "url": PNG, "mimeType": "image/svg+xml" }]);
    let mut all = vec![prompt("Go")];
    all.extend(call(0, json!([])));
    all.extend(call(1, image));
    all.extend(call(2, json!([])));
    all.push(json!({ "type": "assistant_text", "text": "Done.", "block": { "messageId": "m", "index": 0 } }));
    all.push(json!({ "type": "turn_completed", "status": "success", "finalText": "Done.", "durationMs": 1 }));
    assert_eq!(pictures(&window(all)), 1);
}

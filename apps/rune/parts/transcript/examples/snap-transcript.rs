//! `./snap transcript`

use rune::{El, Tx};
use ui_base::store::fixture::event_json;
use ui_base::{App, Page, Part, Place, Value, View, fixture, json, snapshot};

/// A stand-in for the `cards` part: how tall one is, and which.
struct Cards;

impl Part for Cards {
    fn id(&self) -> &'static str {
        "cards"
    }

    fn draw(&self, place: Place, app: &App) -> Option<El> {
        let Place::Ask(ask) = place else { return None };
        let c = &app.look().c;
        let card = rune::col().w_full().h(120.0).center().radius(12.0).fill(c.card);
        Some(card.child(rune::text(ask.id.clone()).color(c.foreground)))
    }
}

/// Opens `idle` on these payloads, in a pane as wide as the app's own.
fn open(app: &mut App, payloads: Vec<Value>, running: bool) {
    let events: Vec<Value> = payloads
        .into_iter()
        .enumerate()
        .map(|(i, p)| event_json("idle", &format!("e{i}"), i as u64, p))
        .collect();
    app.use_parts(&[&part_transcript::Transcript, &Cards]);
    fixture::world(app);
    let mut item = serde_json::to_value(app.store.session("idle")).expect("an entry");
    item["events"] = json!(events);
    item["olderBefore"] = Value::Null;
    app.answers(&[("get_session_by_id", item), ("mark_session_read", Value::Null)]);
    app.open("idle");
    app.nav.page = Page::Task;
    if running {
        app.store.event(
            "session_status",
            &json!({ "sessionId": "idle", "status": "in_progress" }),
        );
    }
    app.stage((860.0, 700.0), |app| {
        app.draw(Place::View(View::Chat, "idle")).unwrap_or_else(rune::el)
    });
}

fn queue(app: &mut App, queued: Value) {
    let changed = json!({ "sessionId": "idle", "queued": queued });
    app.chats(|store| store.event("queue_changed", &changed));
}

fn live(app: &mut App, payload: Value) {
    let id = format!("live{}", app.now);
    app.now += 1;
    app.store.event(
        "agent_event",
        &event_json("idle", &id, 900 + app.now as u64 % 1000, payload),
    );
}

fn turn() -> Vec<Value> {
    serde_json::from_str(include_str!("../fixtures/turn.json")).expect("the fixture")
}

fn asked(text: &str) -> Value {
    json!({ "type": "user_message", "text": text })
}

fn said(text: &str) -> Value {
    json!({ "type": "assistant_text", "text": text })
}

fn done() -> Value {
    json!({ "type": "turn_completed", "status": "success", "stopReason": "end_turn", "finalText": null, "usage": null, "durationMs": 1 })
}

/// A call to a tool of its own, so no two fold into a group.
fn call(n: usize) -> [Value; 2] {
    let (name, input) = [
        ("Read", json!({ "file_path": format!("/home/ada/dray/src/part{n}.ts") })),
        ("Bash", json!({ "command": format!("pnpm test part{n}") })),
        ("Grep", json!({ "pattern": format!("useThing{n}") })),
    ][n % 3]
        .clone();
    [
        json!({ "type": "tool_call_started", "callId": format!("c{n}"), "name": name, "toolType": "other", "input": input, "rawInput": null, "title": null }),
        json!({ "type": "tool_call_completed", "callId": format!("c{n}"), "result": { "text": "ok", "isError": false, "structured": null, "exitCode": null, "durationMs": 1 } }),
    ]
}

fn calls(n: usize) -> Vec<Value> {
    (0..n).flat_map(call).collect()
}

const LONG: &str = "The list jumps while I read it.\n\nSteps:\n1. Open a long chat\n2. Scroll up a little\n3. Merge something\n\nIt should stay where it is.";

/// Thirty turns, the last a question.
fn long() -> Vec<Value> {
    let turn = |t: usize| {
        [
            asked(&format!("Question {t}")),
            said(&format!("Answer {t}\n\n{LONG}")),
            done(),
        ]
    };
    (0..30).flat_map(turn).chain([asked("And now?")]).collect()
}

/// A corner no one sees, pressed by a script.
fn hidden(key: &str, x: f32, press: impl Fn(&mut App, &mut Tx) + 'static) -> El {
    rune::el().key(key).absolute(x, 0.0).size(8.0, 8.0).on_press(press)
}

/// A live event as the app hears one: the store first, then the part.
fn hear(app: &mut App, payload: Value, tx: &mut Tx) {
    app.now += 1;
    let event = event_json(
        "idle",
        &format!("live{}", app.now),
        900 + app.now as u64 % 1000,
        payload,
    );
    app.store.event("agent_event", &event);
    part_transcript::Transcript.event("agent_event", &event, app, tx);
}

fn ask(id: &str) -> Value {
    json!({ "type": "permission_requested", "requestId": id, "toolName": "Bash", "toolUseId": id, "input": { "command": "rm -r dist" }, "options": [] })
}

fn answer(id: &str) -> Value {
    json!({ "type": "permission_decided", "requestId": id, "toolUseId": id, "behavior": "allow", "label": "Allow" })
}

/// Two long chats, for a script to scroll: `./snap transcript scrolling --script
/// parts/transcript/fixtures/scroll-follow.json --video out/scroll.mp4`.
fn scrolling(app: &mut App) {
    open(app, long(), true);
    let mut other = serde_json::to_value(app.store.session("working")).expect("an entry");
    other["events"] = json!([event_json("working", "w0", 0, asked("The other chat"))]);
    other["olderBefore"] = Value::Null;
    app.answers(&[("get_session_by_id", other), ("mark_session_read", Value::Null)]);
    app.open("working");
    app.open("idle");
    app.stage((860.0, 700.0), |app| {
        let id = app.nav.session.as_deref().unwrap_or("idle");
        let chat = app.draw(Place::View(View::Chat, id)).unwrap_or_else(rune::el);
        rune::col()
            .w_full()
            .h_full()
            .child(chat)
            .child(hidden("other", 0.0, |app, _| app.open("working")))
            .child(hidden("back", 10.0, |app, _| app.open("idle")))
            .child(hidden("say", 20.0, |app, tx| hear(app, said(LONG), tx)))
            .child(hidden("ask", 30.0, |app, tx| hear(app, ask("a"), tx)))
            .child(hidden("answer", 40.0, |app, tx| hear(app, answer("a"), tx)))
            .child(hidden("again", 50.0, |app, tx| hear(app, ask("b"), tx)))
    });
}

/// Runs `scenes` with the pictures' own fixtures standing where Dray's are read from.
fn with_pictures(scenes: impl FnOnce()) {
    let home = std::env::temp_dir().join(format!("snap-transcript-{}", std::process::id()));
    let shots = home.join("attachments");
    std::fs::create_dir_all(&shots).expect("a folder to draw from");
    let from = concat!(env!("CARGO_MANIFEST_DIR"), "/../../crates/pictures/fixtures");
    for file in std::fs::read_dir(from).expect("the fixtures").flatten() {
        std::fs::copy(file.path(), shots.join(file.file_name())).expect("a fixture copied");
    }
    // SAFETY: nothing else runs yet.
    unsafe { std::env::set_var("DRAY_HOME", &home) };
    scenes();
    let _ = std::fs::remove_dir_all(&home);
}

/// One of them, as an event names it.
fn picture(name: &str) -> Value {
    let home = std::env::var("DRAY_HOME").expect("set for the scenes");
    json!({ "path": format!("{home}/attachments/{name}"), "url": null, "mimeType": "image/png" })
}

fn sent(text: &str, names: &[&str]) -> Value {
    let images: Vec<Value> = names.iter().map(|name| picture(name)).collect();
    json!({ "type": "user_message", "text": text, "images": images })
}

/// Every kind of word a prompt draws apart, and the pictures sent with one.
fn prompts() -> Vec<Value> {
    let mut tagged = asked("Fix #DRA-12 List jumps when it moves and #ENG-9 after it.");
    tagged["issues"] = json!([{ "tracker": "linear", "id": "x", "identifier": "DRA-12",
        "title": "List jumps when it moves", "url": "https://linear.app/acme/issue/DRA-12" }]);
    let words = "Look at @src/main.ts and src/deep/list.ts:12, then http://localhost:3000/a/long/address/that/has/to/break/somewhere/in/the/middle?of=it. Make it **bold**, `inline code`, ~~gone~~ and [the docs](https://example.com/docs).";
    vec![
        asked(words),
        said("On it."),
        done(),
        tagged,
        said("Yes."),
        done(),
        sent("", &["square.png", "tall.png", "banner.png", "small.png", "wide.png"]),
        said("Yes."),
        done(),
        asked("function top() {\n    return   list.rows[0];\n}\n\nand a line\nand another"),
    ]
}

/// What folded work made: one picture whole, and several as tiles.
fn lifted() -> Vec<Value> {
    let work = |id: &str, names: &[&str]| {
        let images = sent("", names)["images"].take();
        let mut work = calls(2);
        work.extend([
            json!({ "type": "tool_call_started", "callId": id, "name": "Bash", "toolType": "shell",
                "input": { "command": "pnpm shots" }, "rawInput": null, "title": null }),
            json!({ "type": "tool_call_completed", "callId": id, "result": { "text": "ok", "isError": false,
                "structured": null, "exitCode": null, "durationMs": 1, "images": images } }),
            said("Looking at them."),
        ]);
        work
    };
    let mut all = vec![asked("Take one")];
    all.extend(work("one", &["banner.png"]));
    all.extend([said("There it is."), done(), asked("Take five")]);
    all.extend(work(
        "five",
        &["square.png", "tall.png", "banner.png", "small.png", "wide.png"],
    ));
    all.extend([said("There they are."), done()]);
    all
}

fn main() {
    with_pictures(|| {
        snapshot::run(&[
            ("turn", |app| open(app, turn(), false)),
            ("folded", |app| {
                let mut all = vec![asked("Make the list keep its place")];
                all.extend(calls(4));
                all.extend([
                    said("Found it."),
                    json!({ "type": "user_message", "text": "Check the bot rows too", "queued": true }),
                ]);
                all.extend(calls(7).split_off(8));
                all.extend([
                    said("Both lists keep their place now."),
                    done(),
                    asked("And the tests?"),
                    said("They pass."),
                    done(),
                ]);
                open(app, all, false);
            }),
            ("bubbles", |app| {
                let from = |title: &str, more: Value| {
                    let mut m = json!({ "type": "user_message", "text": "One line shows of another agent's message, however long it goes on for, and the rest waits behind a button.",
                    "from": { "sessionId": "working", "title": title } });
                    m["from"]
                        .as_object_mut()
                        .unwrap()
                        .extend(more.as_object().unwrap().clone());
                    m
                };
                open(
                    app,
                    vec![
                        asked(LONG),
                        said("Looking."),
                        done(),
                        from("Developer", json!({ "botId": "bot" })),
                        said("Yes."),
                        done(),
                        from("Port the settings page", json!({ "machine": "vps" })),
                        said("Yes."),
                        done(),
                        asked("/greptile:review this pull request"),
                        said("On it."),
                        done(),
                        json!({ "type": "user_message", "text": "", "images": [{ "path": null, "url": null, "mimeType": "image/png" }] }),
                    ],
                    false,
                );
            }),
            ("replies", |app| {
                let to = |text: &str, reply: Value| json!({ "type": "user_message", "text": text, "replyTo": reply });
                let long = "The row changes group when it merges, so its place in the list moves. ".repeat(3);
                open(
                    app,
                    vec![
                        asked("Why does it jump?"),
                        said(&long),
                        done(),
                        to("And then?", json!({ "eventId": "e1", "text": long })),
                        said("It is drawn again from the top."),
                        done(),
                        to(
                            "Yes",
                            json!({ "eventId": "e4", "text": "It is drawn again from the top." }),
                        ),
                        to("Keep it", json!({ "questionId": "q", "text": "Drop the old list?" })),
                        to(
                            "Do that one first",
                            json!({ "taskId": "working", "text": "Port the list" }),
                        ),
                        said("On it."),
                        done(),
                    ],
                    false,
                );
            }),
            ("prompts", |app| open(app, prompts(), false)),
            ("lifted", |app| open(app, lifted(), false)),
            ("notes", |app| {
                let mut denied = done();
                denied["status"] = json!("error");
                denied["stopReason"] = json!("stop_sequence");
                open(
                    app,
                    vec![
                        asked("Try it"),
                        json!({ "type": "notice", "text": "Fast mode is not on for this model." }),
                        json!({ "type": "context_compacted", "trigger": null, "preTokens": 141_200, "postTokens": 12_800, "durationMs": null }),
                        done(),
                        asked("Again"),
                        json!({ "type": "rate_limited", "status": "rejected", "resetsAt": "2026-01-02T15:45:00Z", "limitType": null, "usingOverage": false, "overageStatus": null, "overageDisabledReason": "org_level_disabled" }),
                        json!({ "type": "permission_denied", "toolName": "Bash", "toolUseId": "t", "message": "This command is outside the folder you allowed, so it was refused before it ran and nothing changed on disk\nmore" }),
                        denied,
                    ],
                    false,
                );
            }),
            ("window", |app| {
                let mut all = vec![asked("Port the list")];
                all.extend(calls(9));
                open(app, all, true);
                live(app, json!({ "type": "model_request_started" }));
            }),
            ("arriving", |app| {
                let mut all = vec![asked("Port the list")];
                all.extend(calls(7));
                open(app, all, true);
                app.stage((860.0, 700.0), |app| {
                    let chat = app.draw(Place::View(View::Chat, "idle")).unwrap_or_else(rune::el);
                    rune::col().w_full().h_full().child(chat).child(
                        rune::el()
                            .key("more")
                            .absolute(0.0, 0.0)
                            .size(20.0, 20.0)
                            .on_press(|app: &mut App| {
                                let n = app.now as usize % 1000 + 20;
                                call(n).into_iter().for_each(|p| live(app, p));
                            }),
                    )
                });
            }),
            ("waiting", |app| {
                open(app, vec![asked("Port the list"), said("Starting with the rows.")], true);
                live(app, json!({ "type": "model_request_started" }));
                live(
                    app,
                    json!({ "type": "background_tasks_changed", "tasks": [
                { "taskId": "a", "taskType": "local_bash", "description": "pnpm dev" },
                { "taskId": "b", "taskType": "local_bash", "description": "tail" },
            ] }),
                );
                queue(
                    app,
                    json!([
                        { "id": "q1", "sessionId": "idle", "text": "Then the composer", "attachmentPaths": ["/tmp/a.png", "/tmp/notes.pdf", "/tmp/b.jpg"] },
                        { "id": "q2", "sessionId": "idle", "text": LONG, "attachmentPaths": [] },
                    ]),
                );
            }),
            ("send-now", |app| {
                open(app, vec![asked("Port the list")], true);
                app.store
                    .sessions
                    .iter_mut()
                    .for_each(|s| s.harness = ui_base::dray_core::harness::Harness::Fx);
                live(app, json!({ "type": "model_request_started" }));
                queue(
                    app,
                    json!([{ "id": "q", "sessionId": "idle", "text": "Then the composer", "attachmentPaths": [] }]),
                );
            }),
            ("retrying", |app| {
                open(app, vec![asked("Port the list")], true);
                live(
                    app,
                    json!({ "type": "api_retry", "attempt": 2, "maxRetries": 10, "status": 529, "reason": "overloaded" }),
                );
            }),
            ("thinking", |app| {
                open(app, vec![asked("Why does it jump?")], true);
                for (kind, more) in [
                    ("block_start", json!({ "blockType": { "type": "thinking" } })),
                    (
                        "text_delta",
                        json!({ "text": "The row changes group when it merges, so its place in the list moves. ".repeat(6) }),
                    ),
                ] {
                    let mut p = json!({ "type": "delta", "delta": kind, "block": { "messageId": "m", "index": 0 } });
                    p.as_object_mut().unwrap().extend(more.as_object().unwrap().clone());
                    live(app, p);
                }
            }),
            ("streaming", |app| {
                open(app, vec![asked("Why does it jump?")], true);
                for payload in [
                    json!({ "type": "delta", "delta": "block_start", "block": { "messageId": "m", "index": 0 }, "blockType": { "type": "text" } }),
                    json!({ "type": "delta", "delta": "text_delta", "block": { "messageId": "m", "index": 0 }, "text": "Looking at the **" }),
                ] {
                    live(app, payload);
                }
            }),
            ("scrolling", scrolling),
            ("skeleton", |app| {
                open(app, turn(), false);
                app.store.chats.clear();
                app.store.open("idle");
                app.store.dropped("the server is away".into());
            }),
            ("asleep", |app| {
                open(app, turn(), false);
                app.store.chats.clear();
                app.store.open("idle");
                app.store.dropped("the server is away".into());
                app.cloud
                    .hold_through_resume(Some("idle"), "Run the tests again once you are up");
                app.cloud.hold_through_resume(Some("idle"), LONG);
            }),
        ]);
    });
}

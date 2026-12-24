//! Prompts drawn and pressed as a reader would.

use rune::{El, Runtime, Tx};
use ui_base::store::Link;
use ui_base::store::fixture::event_json;
use ui_base::{Action, App, Part, Place, Value, View, fixture, json, offscreen};

use crate::Transcript;

const PNG: &str = "data:image/svg+xml;base64,PHN2ZyB4bWxucz0iaHR0cDovL3d3dy53My5vcmcvMjAwMC9zdmciIHdpZHRoPSI3IiBoZWlnaHQ9IjUiPjxyZWN0IHdpZHRoPSI3IiBoZWlnaHQ9IjUiLz48L3N2Zz4=";

/// Stands in for what a prompt asks of the rest of the app, and for the cards.
struct Hears;

#[derive(Default)]
struct Heard(Vec<String>);

impl Part for Hears {
    fn id(&self) -> &'static str {
        "hears"
    }

    fn draw(&self, place: Place, app: &App) -> Option<El> {
        let word = match place {
            Place::Waiting(_) if app.nav.group.is_none() => "Waiting on you",
            Place::Ask(_) => "A card",
            _ => return None,
        };
        Some(rune::text(word))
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

/// These payloads as a log has them. A prompt numbered by its words is that event.
fn events(payloads: Vec<Value>) -> Vec<Value> {
    let number = |p: &Value| p["text"].as_str()?.strip_prefix("Turn ")?.parse().ok();
    let events = payloads.into_iter().enumerate();
    let events = events.map(|(i, p)| (number(&p).unwrap_or(i as u64), p));
    events
        .map(|(seq, p)| event_json("idle", &format!("e{seq}"), seq, p))
        .collect()
}

/// `idle` open on these payloads.
fn window(payloads: Vec<Value>) -> Runtime<App> {
    let events = events(payloads);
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
fn a_forks_copied_prompt_names_files_where_its_server_has_them() {
    let mut said = prompt("See src/list.ts:12");
    said["cwd"] = json!("/srv/app");
    let mut w = window(vec![said]);
    w.update(|app, _| app.chats(|store| store.servers.note("idle", "vps")));
    wait(&mut w);
    let file = ui_base::store::place::qualify("/srv/app/src/list.ts", "vps");
    w.click(&format!("file:12:{file}"));
    wait(&mut w);
    let heard = &w.state.part::<Heard>().expect("something opened").0;
    assert_eq!(heard, &[format!("file {file} Some(12)")]);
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

/// Where the words `text` stand, from the top.
fn top(w: &Runtime<App>, text: &str) -> Option<f32> {
    let all = w.elements();
    let found = all.iter().find(|e| e.text.as_deref() == Some(text));
    found.map(|e| e.rect[1])
}

#[test]
fn a_queued_picture_is_the_one_the_composer_had() {
    let mut w = window(vec![prompt("Go")]);
    let file = |path: &str, is_image: bool, preview: Option<&str>| json!({ "path": path, "name": path, "mimeType": null, "size": 1, "isImage": is_image, "preview": preview });
    // One too big to be sent as a picture is a file, whatever its name ends in.
    let files = json!([file("/gone.png", true, Some(PNG)), file("/big.png", false, None)]);
    w.state.answers(&[("read_attachments", files)]);
    let row = json!({ "id": "q", "sessionId": "idle", "text": "And this", "attachmentPaths": ["/gone.png", "/big.png"], "from": null });
    let changed = json!({ "sessionId": "idle", "queued": [row] });
    w.update(|app, _| app.chats(|store| store.event("queue_changed", &changed)));
    wait(&mut w);
    assert_eq!(pictures(&w), 1);
    let held = |w: &Runtime<App>| crate::said::queued(&w.state, "idle");
    assert!(std::rc::Rc::ptr_eq(&held(&w), &held(&w)), "read once for every draw");
    let before = held(&w);
    w.state.store.chats.get_mut("idle").expect("it is open").version += 1;
    let after = held(&w);
    assert!(!std::rc::Rc::ptr_eq(&before, &after));
    assert!(
        before[0].shares_pictures(&after[0]),
        "nor hashed again as the turn goes on"
    );

    let changed = json!({ "sessionId": "idle", "queued": [] });
    w.update(|app, _| app.chats(|store| store.event("queue_changed", &changed)));
    wait(&mut w);
    assert_eq!((pictures(&w), top(&w, "And this")), (0, None));
}

#[test]
fn what_waits_for_a_machine_to_wake_stands_under_the_skeleton() {
    let mut w = window(vec![]);
    w.update(|app, _| {
        app.store.chats.insert("idle".into(), Default::default());
        app.store.link = Link::Down("asleep".into());
        app.cloud.hold_through_resume(Some("idle"), "Wake up");
        app.cloud.hold_through_resume(Some("working"), "Not here");
        app.cloud.hold_through_resume(None, "Nor here");
    });
    wait(&mut w);
    assert!(top(&w, "Wake up").is_some_and(|y| y > 600.0), "{:?}", texts(&w));
    let all = texts(&w);
    let not = ["Not here", "Nor here", "Esc to cancel"];
    assert!(!all.iter().any(|t| not.contains(&t.as_str())), "{all:?}");
}

#[test]
fn waiting_on_you_stands_over_the_open_cards() {
    let ask = json!({ "type": "questions_asked", "requestId": "r", "toolUseId": "t", "questions": [] });
    let mut w = window(vec![prompt("Go"), ask]);
    let (waiting, card) = (top(&w, "Waiting on you"), top(&w, "A card"));
    assert!(waiting.is_some() && waiting < card, "{waiting:?} {card:?}");
    w.update(|app, _| app.nav.group = Some("split".into()));
    wait(&mut w);
    assert_eq!(top(&w, "Waiting on you"), None);
}

#[test]
fn a_worktrees_first_prompt_keeps_its_projects_commands() {
    let mut w = window(vec![prompt("Then /ship it")]);
    let lit = |w: &Runtime<App>| {
        let said = crate::body::Said {
            session: "idle",
            cwd: None,
            issues: &[],
            held: true,
        };
        said.segments(&w.state, "Then /ship it").len() > 1
    };
    assert!(!lit(&w));
    let item = w.state.store.session("idle").expect("it is open").clone();
    let list = json!([{ "name": "ship", "description": "Ships it (user)", "argumentHint": "", "aliases": [] }]);
    w.state.answers(&[("list_slash_commands", list)]);
    w.update(|app, _| ui_base::ask_slash_commands(app, item.harness, &item.cwd));
    wait(&mut w);
    assert!(lit(&w));
    let tree = format!("{}/.claude/worktrees/calm-owl", item.cwd);
    let mut moved = serde_json::to_value(&item).expect("an entry");
    moved["cwd"] = json!(tree);
    w.update(|app, _| app.chats(|store| store.event("session_changed", &moved)));
    assert_eq!(w.state.store.session("idle").map(|s| s.cwd.clone()), Some(tree));
    assert!(lit(&w));
}

#[test]
fn coming_back_to_the_end_lets_the_old_pages_go() {
    let turns = |w: &Runtime<App>| w.state.store.chats["idle"].events.len();
    let long = |from: usize, to: usize| (from..to).map(|i| prompt(&format!("Turn {i}"))).collect::<Vec<_>>();
    let press = |app: &App| {
        let to_end = |app: &mut App, tx: &mut Tx| crate::scroll::to_end(app, "idle", tx);
        let sent = |app: &mut App, tx: &mut Tx| crate::scroll::sent(app, "idle", "row".into(), tx);
        let button = |key: &'static str| rune::el().key(key).size(20.0, 20.0);
        let chat = app.draw(Place::View(View::Chat, "idle")).unwrap_or_else(rune::el);
        let chat = rune::el().w(860.0).h(600.0).child(chat);
        rune::col()
            .child(chat)
            .child(button("to-end").on_press(to_end))
            .child(button("sent").on_press(sent))
    };
    // A reader already at the end keeps what fills the pane.
    for (by, up, left) in [
        ("to-end", true, 30),
        ("sent", true, 30),
        ("to-end", false, 60),
        ("sent", false, 60),
    ] {
        let mut w = window(long(30, 60));
        w.update(|app, _| {
            app.stage((860.0, 700.0), press);
            let older = json!({ "events": events(long(0, 30)), "olderBefore": null });
            app.answers(&[("get_session_page", older)]);
            app.store.chats.get_mut("idle").expect("it is open").older_before = Some(30);
            app.read_older("idle");
            let running = json!({ "sessionId": "idle", "status": "in_progress" });
            app.store.event("session_status", &running);
        });
        // Mounting reads where the chat was left, so the reader goes up after it.
        wait(&mut w);
        assert_eq!(turns(&w), 60, "{by}");
        w.state.part_mut::<crate::State>().scroll.up = up;
        w.click(by);
        wait(&mut w);
        assert_eq!(turns(&w), left, "{by}, up: {up}");
    }
}

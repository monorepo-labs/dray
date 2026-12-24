//! Prompts drawn and pressed as a reader would.

use rune::{El, Runtime, Tx};
use ui_base::store::Link;
use ui_base::store::fixture::event_json;
use ui_base::{Action, App, Page, Part, Place, Value, View, fixture, json, offscreen};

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
        w.state.part_mut::<crate::State>().scroll.of_mut("idle").up = up;
        w.click(by);
        wait(&mut w);
        assert_eq!(turns(&w), left, "{by}, up: {up}");
    }
}

/// Two chats of 40 prompts each, "idle" on the left and "done" on the right, both at their end.
fn side_by_side() -> Runtime<App> {
    const IDS: [&str; 2] = ["idle", "done"];
    let mut app = App::with_parts(&[&Transcript, &Hears]);
    fixture::world(&mut app);
    for id in IDS {
        let mut item = serde_json::to_value(app.store.session(id)).expect("an entry");
        let turn = |n: u64| event_json(id, &format!("{id}{n}"), n, prompt(&format!("{id} {n}")));
        item["events"] = json!((0..40).map(turn).collect::<Vec<_>>());
        item["olderBefore"] = Value::Null;
        app.store.open(id);
        app.store.land_transcript(id, Ok(item));
    }
    app.stage((1200.0, 600.0), |app| {
        let pane = |id| {
            let chat = app.draw(Place::View(View::Chat, id)).unwrap_or_else(rune::el);
            rune::el().key(id).w(600.0).h(600.0).child(chat)
        };
        rune::row().children(IDS.map(pane))
    });
    let mut w = offscreen(app);
    wait(&mut w);
    w
}

#[test]
fn chats_side_by_side_scroll_on_their_own() {
    let mut w = side_by_side();
    let to_end = |w: &Runtime<App>| {
        let all = w.elements();
        let named = |e: &&rune::ElementInfo| e.accessible_name.as_deref() == Some("Scroll to bottom");
        all.iter().filter(named).map(|e| e.rect[0] < 600.0).collect::<Vec<_>>()
    };
    let last = top(&w, "done 39").expect("it opens at its end");
    w.wheel(300.0, 300.0, 900.0);
    wait(&mut w);
    assert_eq!(to_end(&w), [true], "only over the one scrolled up");

    let more = event_json("done", "done40", 40, prompt("done 40"));
    w.update(|app, _| app.chats(|store| store.event("agent_event", &more)));
    wait(&mut w);
    assert_eq!(top(&w, "done 40"), Some(last), "the other keeps to its end");
    w.wheel(900.0, 300.0, 900.0);
    wait(&mut w);
    assert_eq!(to_end(&w), [true, false]);
    w.wheel(300.0, 300.0, -9000.0);
    wait(&mut w);
    assert_eq!(to_end(&w), [false]);
}

#[test]
fn a_chat_being_written_keeps_its_end_as_the_one_beside_it_is_scrolled() {
    let mut w = side_by_side();
    let hear = |w: &mut Runtime<App>, n: u64, mut delta: Value| {
        delta["type"] = json!("delta");
        delta["block"] = json!({ "messageId": "m", "index": 0 });
        let event = event_json("done", &format!("d{n}"), 40 + n, delta);
        w.update(|app, _| app.chats(|store| store.event("agent_event", &event)));
    };
    hear(
        &mut w,
        0,
        json!({ "delta": "block_start", "blockType": { "type": "text" } }),
    );
    w.wheel(300.0, 300.0, 900.0);
    wait(&mut w);
    let up = top(&w, "idle 30").expect("scrolled up to it");
    for n in 1..30 {
        hear(
            &mut w,
            n,
            json!({ "delta": "text_delta", "text": format!("line {n}\n\n") }),
        );
        wait(&mut w);
        let line = top(&w, &format!("line {n}")).expect("it is drawn");
        assert!((400.0..600.0).contains(&line), "line {n} is at {line}");
    }
    assert_eq!(top(&w, "idle 30"), Some(up), "nor does it pull the other down");
}

fn said(text: &str) -> Value {
    json!({ "type": "assistant_text", "text": text })
}

/// A prompt answering the message `event`.
fn answer(text: &str, event: &str, quote: &str) -> Value {
    json!({ "type": "user_message", "text": text, "replyTo": { "eventId": event, "text": quote } })
}

/// How many messages offer a reply.
fn replies(w: &Runtime<App>) -> usize {
    let all = w.elements();
    let named = |e: &&rune::ElementInfo| e.accessible_name.as_deref() == Some("Reply");
    all.iter().filter(named).count()
}

fn press_label(w: &mut Runtime<App>, label: &str) {
    w.click_by_role("button", label);
    wait(w);
}

/// Presses the only Reply there is, from beside the message: seen as the pointer
/// gets there, and through the gap before it.
fn press_reply(w: &mut Runtime<App>) {
    let shown = |w: &Runtime<App>| {
        let all = w.elements();
        let e = all.iter().find(|e| e.accessible_name.as_deref() == Some("Reply"));
        let e = e.expect("it is drawn");
        ([e.rect[0], e.rect[1] + 14.0], e.opacity * e.layer_opacity)
    };
    let ([x, y], at_rest) = shown(w);
    assert_eq!(at_rest, 0.0);
    for x in [x + 14.0, x - 4.0, x - 200.0, x - 4.0] {
        w.pointer_move(x, y);
        wait(w);
        assert_eq!(shown(w).1, 1.0, "with the pointer at {x}");
    }
    press_label(w, "Reply");
}

#[test]
fn a_message_is_replied_to_from_beside_it() {
    let mut w = window(vec![prompt("Go"), said("On it.")]);
    assert_eq!(replies(&w), 1);
    press_reply(&mut w);
    let to = ui_base::reply(&w.state, "idle").expect("it is in the composer");
    assert_eq!((to.event_id.as_deref(), to.text.as_str()), (Some("e1"), "On it."));

    let mut settled = serde_json::to_value(w.state.store.session("idle")).expect("an entry");
    settled["archived"] = json!(true);
    w.update(|app, _| app.chats(|store| store.event("session_changed", &settled)));
    wait(&mut w);
    assert_eq!(replies(&w), 0, "nothing can be sent there");
}

#[test]
fn a_folded_turns_last_words_carry_their_own_message() {
    let mut all = vec![prompt("Go")];
    all.extend((0..4).map(|i| said(&format!("Step {i}."))));
    all.push(json!({ "type": "turn_completed", "status": "success", "finalText": "Step 3.", "durationMs": 1 }));
    let mut w = window(all);
    assert_eq!(replies(&w), 1);
    press_reply(&mut w);
    let to = ui_base::reply(&w.state, "idle").expect("it is in the composer");
    assert_eq!(to.event_id.as_deref(), Some("e4"));
}

#[test]
fn a_quote_goes_to_what_it_answers() {
    let long = |from: usize, to: usize| (from..to).map(|i| prompt(&format!("Turn {i}"))).collect::<Vec<_>>();
    let mut held = long(30, 60);
    held.push(answer("Turn 60", "e5", "The old one"));
    held.push(answer("Turn 61", "e58", "Turn 58"));
    let mut w = window(held);
    let older = json!({ "events": events(long(0, 30)), "olderBefore": null });
    w.update(|app, _| {
        app.answers(&[("get_session_page", older)]);
        app.store.chats.get_mut("idle").expect("it is open").older_before = Some(30);
    });
    wait(&mut w);
    let view = |w: &Runtime<App>| top(w, "Turn 5").filter(|y| (0.0..700.0).contains(y));
    assert_eq!(view(&w), None);
    // One further back than what is held is read back to.
    press_label(&mut w, "The old one");
    for _ in 0..10 {
        wait(&mut w);
    }
    assert_eq!(w.state.store.chats["idle"].events.len(), 62);
    assert!(view(&w).is_some(), "it is in view");
    assert!(
        w.state
            .part::<crate::State>()
            .is_some_and(|s| s.jump.is_none() && s.scroll.of("idle").is_some_and(|s| s.up))
    );
}

#[test]
fn a_quote_of_folded_work_moves_nothing() {
    let mut all = vec![prompt("Go")];
    all.extend((0..4).map(|i| said(&format!("Step {i}."))));
    all.push(json!({ "type": "turn_completed", "status": "success", "finalText": "Step 3.", "durationMs": 1 }));
    all.push(answer("Why?", "e2", "Step 1."));
    all.push(json!({ "type": "user_message", "text": "Hm", "replyTo": { "text": "A question", "questionId": "q" } }));
    let mut w = window(all);
    let before = top(&w, "Why?");
    press_label(&mut w, "Step 1.");
    assert_eq!(top(&w, "Why?"), before);
    assert!(w.state.part::<crate::State>().is_some_and(|s| s.jump.is_none()));
    let all = w.elements();
    let quote = all.iter().find(|e| e.text.as_deref() == Some("A question"));
    let bubble = quote.expect("it is drawn whole").rect[2];
    assert!(bubble > 50.0, "{bubble}");
}

/// Selects everything the words under `text` are one selection with.
fn select_all(w: &mut Runtime<App>, text: &str) {
    let all = w.elements();
    let found = all.iter().find(|e| e.text.as_deref() == Some(text));
    let [x, y, _, h] = found.expect("it is drawn").rect;
    let (x, y) = (x + 4.0, y + h / 2.0);
    w.pointer_move(x, y);
    w.pointer_down(x, y);
    w.pointer_up(x, y);
    wait(w);
    let mods = rune::Mods {
        cmd: true,
        ctrl: cfg!(not(target_os = "macos")),
        ..Default::default()
    };
    let key = rune::Key::Command('a');
    w.key(rune::KeyEvent { key, mods });
    wait(w);
}

#[test]
fn a_selection_runs_on_from_one_message_into_the_next() {
    let mut w = window(vec![
        prompt("Go"),
        said("# One\n\nTwo.\n\nThree.\n\n- a\n- b"),
        prompt("And then"),
        said("Done."),
    ]);
    select_all(&mut w, "Done.");
    let all = w.selected_text().expect("it is selected");
    assert_eq!(all, "Go\nOne\nTwo.\n\nThree.\n\na\nb\nAnd then\nDone.");
}

#[test]
fn what_scrolled_out_of_view_is_copied_with_the_rest() {
    let mut w = window((0..60).map(|i| prompt(&format!("Turn {i}"))).collect());
    assert_eq!(top(&w, "Turn 0"), None, "it is not drawn");
    select_all(&mut w, "Turn 59");
    let all: Vec<String> = (0..60).map(|i| format!("Turn {i}")).collect();
    assert_eq!(w.selected_text(), Some(all.join("\n")));
}

#[test]
fn a_held_prompt_offers_its_keys_in_the_open_chat_alone() {
    let mut w = window(vec![prompt("Go")]);
    let row = json!({ "id": "q", "sessionId": "idle", "text": "next", "attachmentPaths": [] });
    let changed = json!({ "sessionId": "idle", "queued": [row] });
    w.update(|app, _| app.chats(|store| store.event("queue_changed", &changed)));
    wait(&mut w);
    let hint = "Esc to cancel".to_string();
    assert!(texts(&w).contains(&hint));
    // Another pane of the grid is the one in use.
    w.update(|app, _| app.nav.session = Some("done".into()));
    wait(&mut w);
    assert!(texts(&w).contains(&"next".into()) && !texts(&w).contains(&hint));
}

#[test]
fn a_long_chat_is_as_long_on_the_way_in_as_once_it_is_read() {
    let para = "It did not save the mill, and the owners sold the building the year after. ".repeat(6);
    let turns = (0..40).flat_map(|i| {
        let done = json!({ "type": "turn_completed", "status": "success", "stopReason": "end_turn",
            "finalText": null, "usage": null, "durationMs": 1 });
        [
            prompt(&format!("Turn {}", i * 3)),
            said(&format!("{para}\n\n{para}\n\n{para}")),
            done,
        ]
    });
    let mut w = window(turns.collect());
    let long = |w: &mut Runtime<App>| {
        w.update(|_, tx| {
            let key = crate::scroll::key("idle");
            tx.read_scroll_offset(key, |app: &mut App, pos, _| {
                let max = pos.expect("it is drawn").max[1];
                app.part_mut::<Heard>().0 = vec![max.to_string()];
            });
        });
        wait(w);
        w.state.part::<Heard>().unwrap().0[0].parse::<f32>().unwrap()
    };
    let first = long(&mut w);
    for _ in 0..80 {
        w.wheel(400.0, 300.0, 400.0);
        w.frame(0.1);
    }
    let read = long(&mut w);
    assert!(
        (first / read - 1.0).abs() < 0.15,
        "{first} on the way in, {read} once read"
    );
}

#[test]
fn the_arrows_and_space_move_the_chat_after_a_click_in_it() {
    let mut w = window((0..60).map(|i| prompt(&format!("Turn {i}"))).collect());
    let press = |w: &mut Runtime<App>, key: rune::Key, shift: bool| {
        let mods = rune::Mods {
            shift,
            ..rune::Mods::default()
        };
        w.key(rune::KeyEvent { key, mods });
        wait(w);
    };
    let at = |w: &Runtime<App>| top(w, "Turn 55").expect("it is drawn");
    let space = || rune::Key::Text(" ".into());
    let end = at(&w);
    // Both before a frame, as a held key's come.
    w.key(rune::KeyEvent {
        key: rune::Key::Up,
        mods: rune::Mods::default(),
    });
    press(&mut w, rune::Key::Up, false);
    assert_eq!(at(&w), end + 80.0);
    assert!(
        w.state
            .part::<crate::State>()
            .is_some_and(|s| s.scroll.of("idle").is_some_and(|s| s.up))
    );
    press(&mut w, rune::Key::Down, false);
    assert_eq!(at(&w), end + 40.0);
    press(&mut w, space(), true);
    assert!(top(&w, "Turn 55").is_none_or(|y| y > end + 400.0));
    press(&mut w, space(), false);
    press(&mut w, space(), false);
    assert_eq!(at(&w), end);
}

#[test]
fn a_fold_shuts_on_leaving_the_task_and_not_on_leaving_its_chat() {
    let mut all = vec![prompt("Go")];
    all.extend((0..4).map(|i| said(&format!("Step {i}."))));
    all.push(json!({ "type": "turn_completed", "status": "success", "finalText": "Step 3.", "durationMs": 1 }));
    let mut w = window(all);
    let open = |w: &Runtime<App>| texts(w).iter().any(|t| t == "Step 1.");
    assert!(!open(&w));
    press_label(&mut w, "3 messages");
    assert!(open(&w));
    for view in [View::Changes, View::Chat] {
        w.update(|app, _| app.set_view("idle", view));
        wait(&mut w);
    }
    // The other pane of a split takes the keyboard, and gives it back.
    for id in ["busy", "idle"] {
        w.update(|app, _| app.select(id));
        wait(&mut w);
    }
    // Back by its row from a page that covered it.
    w.update(|app, _| app.nav.page = Page::Issues);
    wait(&mut w);
    w.update(|app, _| app.open("idle"));
    wait(&mut w);
    assert!(open(&w));
    for id in ["busy", "idle"] {
        w.update(|app, _| app.open(id));
        wait(&mut w);
    }
    assert!(!open(&w));
}

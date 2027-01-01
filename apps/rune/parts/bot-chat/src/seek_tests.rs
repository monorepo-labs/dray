use rune::{Env, Runtime};
use ui_base::store::fixture::{event_json, session_json};
use ui_base::{Page, Part, Value, View, json};

use super::*;
use crate::BotChat;

const AT: &str = "2026-01-01T00:00:00Z";

/// A bot's chat holding `log`, whose events are named `e0` on, with more above it.
fn world(log: &[Value], older_before: Option<u64>) -> App {
    let mut app = App::bare();
    app.part_mut::<State>();
    app.store
        .land_bots(json!([{ "id": "bot", "name": "Developer", "path": "/bots/dev", "created": AT }]));
    let own = |id: &str, cwd: &str| session_json(id, id, AT, json!({ "cwd": cwd }));
    app.store
        .land_sessions(json!([own("s", "/bots/dev"), own("task", "/repo")]));
    let events = log.iter().enumerate();
    let events = events.map(|(i, p)| event_json("s", &format!("e{i}"), i as u64, p.clone()));
    let mut item = own("s", "/bots/dev");
    item["events"] = events.collect();
    item["olderBefore"] = json!(older_before);
    app.store.open("s");
    app.store.land_transcript("s", Ok(item));
    app.nav.session = Some("s".into());
    app
}

fn user(text: &str) -> Value {
    json!({ "type": "user_message", "text": text })
}

fn reply(text: &str) -> Value {
    json!({ "type": "assistant_text", "text": text })
}

fn report() -> Value {
    json!({ "type": "user_message", "text": "Done.", "from": { "sessionId": "task", "title": "Docs" } })
}

fn hunting(app: &App) -> bool {
    app.part::<State>().unwrap().seek.hunt.is_some()
}

#[test]
fn a_message_on_screen_is_lit_at_once() {
    let mut app = world(&[user("Go."), reply("Done.")], None);
    start(&mut app, "s", For::Message("e1".into()), &mut Tx::default());
    assert!(!hunting(&app));
}

#[test]
fn one_above_is_read_back_to_and_one_that_draws_nothing_is_let_go() {
    let mut app = world(&[user("Go."), json!({ "type": "turn_started" })], Some(40));
    start(&mut app, "s", For::Message("gone".into()), &mut Tx::default());
    assert!(hunting(&app), "a page is on its way");
    start(&mut app, "s", For::Message("e1".into()), &mut Tx::default());
    assert!(!hunting(&app), "held, and drawn by nothing");
}

#[test]
fn a_tasks_reply_is_lit_with_the_labels_over_it() {
    let app = world(
        &[user("Go."), report(), reply("It is up."), reply("Merge?"), user("Yes.")],
        None,
    );
    let chat = chat(&app, "s");
    // The time, the prompt, two replies and the answer.
    assert_eq!(chat.lines.len(), 5);
    assert_eq!(context(&chat, "task"), Some(2..4));
    assert_eq!(context(&chat, "other"), None);
}

fn lesson(path: &str) -> Value {
    json!({ "type": "learned", "commit": "c",
        "files": [{ "path": path, "kind": "memory", "change": "added", "summary": path }] })
}

fn started(id: &str) -> Value {
    json!({ "type": "task_started", "taskId": id, "title": format!("Task {id}") })
}

#[test]
fn a_jump_opens_the_runs_it_lands_on_and_no_other() {
    let log = [
        started("a"),
        started("b"),
        report(),
        reply("Two more."),
        started("c"),
        started("d"),
        lesson("one"),
        lesson("two"),
    ];
    let mut app = world(&log, None);
    start(&mut app, "s", For::Task("task".into()), &mut Tx::default());
    let opened = &app.part::<State>().unwrap().opened;
    let mut opened: Vec<&str> = opened.iter().map(String::as_str).collect();
    opened.sort_unstable();
    assert_eq!(opened, ["e4", "e6:one"]);
}

/// Every label on screen, in the order drawn.
fn labels(rt: &mut Runtime<App>) -> Vec<String> {
    for _ in 0..4 {
        rt.frame(1.0 / 60.0);
    }
    rt.elements().into_iter().filter_map(|e| e.label).collect()
}

fn press(rt: &mut Runtime<App>, label: &str) {
    labels(rt);
    let on = rt.elements().into_iter().find(|e| e.label.as_deref() == Some(label));
    let [x, y, _, h] = on.expect("it is drawn").rect;
    let (x, y) = (x + 6.0, y + h / 2.0);
    rt.pointer_move(x, y);
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
}

fn lands(rt: &mut Runtime<App>, n: u64, payload: Value) {
    let e = event_json("s", &format!("e{n}"), n, payload);
    rt.state.store.event("agent_event", &e);
}

fn running(log: &[Value]) -> Runtime<App> {
    let mut app = world(log, None);
    app.answers(&[(
        "bot_learned_diff",
        json!({ "path": "one", "before": "", "after": "A fact.\n" }),
    )]);
    let view = |app: &App, _: &mut rune::Cx<App>| crate::view::view(app, "s");
    Runtime::new(app, view, (600.0, 600.0), Env::new(true, 1.0))
}

#[test]
fn a_run_opened_stays_open_as_it_grows() {
    let mut rt = running(&[lesson("one"), lesson("two")]);
    assert!(!labels(&mut rt).contains(&"New memory one".into()));
    press(&mut rt, "Memory 2 updates");
    lands(&mut rt, 2, lesson("three"));
    let now = labels(&mut rt);
    for want in ["Memory 3 updates", "New memory one", "New memory three"] {
        assert!(now.contains(&want.into()), "{want} in {now:?}");
    }
    press(&mut rt, "Memory 3 updates");
    assert!(!labels(&mut rt).contains(&"New memory one".into()));
}

/// Folded away, the change being read would go from under the reader.
#[test]
fn a_lesson_open_alone_is_still_open_in_the_run_it_joins() {
    let mut rt = running(&[lesson("one")]);
    press(&mut rt, "New memory one");
    lands(&mut rt, 1, lesson("two"));
    let now = labels(&mut rt);
    assert!(now.contains(&"New memory one".into()), "{now:?}");
    assert!(now.contains(&"Undo".into()), "its change too: {now:?}");
}

#[test]
fn a_run_of_started_tasks_opens_to_a_line_each() {
    let mut rt = running(&[started("a"), started("b"), started("c")]);
    press(&mut rt, "3 tasks");
    let now = labels(&mut rt);
    assert!(
        now.contains(&"Task a".into()) && now.contains(&"Task c".into()),
        "{now:?}"
    );
}

#[test]
fn a_task_with_no_reply_opens_instead() {
    let mut app = world(&[user("Go.")], None);
    start(&mut app, "s", For::Task("task".into()), &mut Tx::default());
    assert!(!hunting(&app));
    assert_eq!(app.nav.session.as_deref(), Some("task"));
}

#[test]
fn a_hunt_ends_with_its_chat() {
    let mut app = world(&[user("Go.")], Some(40));
    start(&mut app, "s", For::Message("gone".into()), &mut Tx::default());
    assert!(!go_on(&mut app, "task", &mut Tx::default()));
    assert!(!hunting(&app));
}

#[test]
fn a_hunt_ends_as_its_chat_leaves_the_screen() {
    let leave: [fn(&mut App); 3] = [
        |app| app.nav.page = Page::Settings,
        |app| app.nav.view = View::Run,
        |app| app.nav.session = None,
    ];
    for leave in leave {
        let mut app = world(&[user("Go.")], Some(40));
        (app.nav.page, app.nav.view) = (Page::Task, View::Chat);
        app.replies(&[("get_session_page", ui_base::snapshot::WAITING)]);
        start(&mut app, "s", For::Task("task".into()), &mut Tx::default());
        BotChat.frame(0.0, &mut app, &mut Tx::default());
        assert!(hunting(&app));
        leave(&mut app);
        BotChat.frame(0.0, &mut app, &mut Tx::default());
        assert!(!hunting(&app));
    }
}

/// A label may be gone on the way back, and the place with it.
#[test]
fn the_place_kept_is_a_message_never_the_label_over_it() {
    let says: Vec<Value> = (0..30).map(|i| user(&format!("Message {i}"))).collect();
    let mut app = world(&says, None);
    app.part_mut::<State>().unread = crate::chat::Unread::opened(Some("s".into()));
    let view = |app: &App, _: &mut rune::Cx<App>| crate::view::view(app, "s");
    let mut rt = Runtime::new(app, view, (600.0, 300.0), Env::new(true, 1.0));
    let draw = |rt: &mut Runtime<App>| {
        for _ in 0..4 {
            rt.frame(1.0 / 60.0);
        }
    };
    draw(&mut rt);
    rt.wheel(300.0, 150.0, 9000.0);
    draw(&mut rt);
    let kept = rt.state.part::<State>().unwrap().scroll.spot("s").cloned();
    let (row, at) = kept.expect("the reader is up");
    assert_eq!(row, "e0", "the time over it is at the top");
    assert!(at > 24.0, "{at}");
}

/// Everything one selection with the words `on`, as Ctrl+A over them takes it.
fn selected(app: App, on: &str) -> String {
    let view = |app: &App, _: &mut rune::Cx<App>| crate::view::view(app, "s");
    let mut rt = Runtime::new(app, view, (600.0, 300.0), Env::new(true, 1.0));
    let draw = |rt: &mut Runtime<App>| {
        for _ in 0..4 {
            rt.frame(1.0 / 60.0);
        }
    };
    draw(&mut rt);
    let words = rt.elements().into_iter().find(|e| e.text.as_deref() == Some(on));
    let [x, y, _, h] = words.expect("it is drawn").rect;
    let (x, y) = (x + 4.0, y + h / 2.0);
    rt.pointer_move(x, y);
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    let mods = rune::Mods {
        cmd: true,
        ctrl: cfg!(not(target_os = "macos")),
        ..Default::default()
    };
    let key = rune::Key::Command('a');
    rt.key(rune::KeyEvent { key, mods });
    draw(&mut rt);
    rt.selected_text().expect("it is selected")
}

#[test]
fn the_chat_is_one_selection_with_who_its_lines_name() {
    let from = json!({ "type": "user_message", "text": "Ready?",
        "from": { "sessionId": "ops-chat", "title": "Ops Bot", "botId": "ops" } });
    let log = [user("Go."), reply("Two are done.\n\nOne is not."), from, user("Fine.")];
    let all = selected(world(&log, None), "Fine.");
    let (_, said) = all.split_once("\n\n").expect("the time is first");
    assert_eq!(
        said,
        "Go.\nTwo are done.\n\nOne is not.\n\nMessage from\tOps Bot\nReady?\nFine."
    );
}

#[test]
fn a_selection_copies_the_messages_scrolled_out_of_the_list() {
    let says: Vec<Value> = (0..60).map(|i| user(&format!("Message {i}"))).collect();
    let all = selected(world(&says, None), "Message 59");
    let whole: Vec<String> = (0..60).map(|i| format!("Message {i}")).collect();
    assert_eq!(all.split_once("\n\n").expect("the time is first").1, whole.join("\n"));
}

fn top(rt: &Runtime<App>, label: &str) -> f32 {
    let on = rt.elements().into_iter().find(|e| e.label.as_deref() == Some(label));
    on.unwrap_or_else(|| panic!("{label} is drawn")).rect[1]
}

#[test]
fn what_is_opened_opens_under_its_line() {
    let log: Vec<Value> = (0..40).map(|n| started(&format!("t{n}"))).collect();
    let mut rt = running(&log);
    rt.state.store.select("s");
    labels(&mut rt);
    let was = top(&rt, "40 tasks");
    press(&mut rt, "40 tasks");
    labels(&mut rt);
    assert_eq!(top(&rt, "40 tasks"), was);
    assert!(rt.state.part::<State>().unwrap().scroll.is_up());
}

/// Its change is asked for, and comes a while after the press.
#[test]
fn a_lesson_opens_under_its_line() {
    let mut rt = running(&[user("Go."), lesson("one")]);
    let after = "A fact.\n".repeat(200);
    rt.state.answers(&[(
        "bot_learned_diff",
        json!({ "path": "one", "before": "", "after": after }),
    )]);
    rt.state.store.select("s");
    labels(&mut rt);
    let was = top(&rt, "New memory one");
    press(&mut rt, "New memory one");
    labels(&mut rt);
    assert_eq!(top(&rt, "New memory one"), was);
    assert!(rt.state.part::<State>().unwrap().scroll.is_up());
}

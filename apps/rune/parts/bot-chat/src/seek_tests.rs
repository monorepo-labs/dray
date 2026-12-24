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

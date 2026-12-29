use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

use ui_base::store::fixture::{event_json, session_json};
use ui_base::{Value, json};

use super::*;
use crate::items::Commands;

fn event(n: u64, at: &str, payload: Value) -> Event {
    let mut e = event_json("s", &format!("e{n}"), n, payload);
    e["ts"] = format!("2026-01-01T{at}:00Z").into();
    Arc::new(serde_json::from_value(e).expect("an event"))
}

fn user(n: u64, at: &str) -> Event {
    event(n, at, json!({ "type": "user_message", "text": "Go." }))
}

fn reply(n: u64, at: &str) -> Event {
    event(n, at, json!({ "type": "assistant_text", "text": "Done." }))
}

/// Each line by its kind and the event under it, a tight one with a `^`.
fn drawn(events: &[Event], new_from: Option<&str>) -> Vec<String> {
    let items = items(events, &mut Commands::default());
    let of = lines(&items, new_from, &HashSet::new(), |e| e.id.clone());
    let name = |line: &Line| match line {
        Line::New => "new".into(),
        Line::Time { row, .. } => format!("time {row}"),
        Line::Row { key, tight, .. } => format!("{}{key}", if *tight { "^" } else { "" }),
    };
    of.iter().map(name).collect()
}

#[test]
fn a_reply_stacks_on_the_one_before_it_unless_the_time_comes_between() {
    let events = [
        user(0, "10:00"),
        reply(1, "10:01"),
        reply(2, "10:02"),
        reply(3, "10:30"),
        user(4, "10:31"),
        reply(5, "10:31"),
    ];
    let want = ["time e0", "e0", "e1", "^e2", "time e3", "e3", "e4", "e5"];
    assert_eq!(drawn(&events, None), want);
}

#[test]
fn new_stands_over_the_time() {
    let events = [user(0, "10:00"), reply(1, "10:30")];
    assert_eq!(drawn(&events, Some("e1")), ["time e0", "e0", "new", "time e1", "e1"]);
}

#[test]
fn a_tasks_own_messages_are_left_out() {
    let report = json!({ "type": "user_message", "text": "Done.",
        "from": { "sessionId": "t", "title": "Docs" } });
    let events = [user(0, "10:00"), event(1, "10:01", report), reply(2, "10:02")];
    assert_eq!(drawn(&events, None), ["time e0", "e0", "e2"]);
}

/// A bot's chat after its card and the reader's yes: the card is a row, the
/// approval none.
#[test]
fn is_a_card_in_a_bots_chat_and_its_approval_no_row() {
    let card = json!({ "type": "issue_card", "tracker": "github", "repo": "acme/site",
        "issues": [{ "number": 142, "title": "Docs search", "url": "https://github.com/acme/site/issues/142", "labels": [], "state": "open" }] });
    let approved = json!({ "type": "issue_approved", "cardId": "e1", "number": 142 });
    let read = |n, p| {
        let e = event_json("s", &format!("e{n}"), n, p);
        serde_json::from_value(e).map(Arc::new)
    };
    let events: Vec<Event> = vec![
        user(0, "10:00"),
        read(1, card).expect("a card"),
        read(2, approved).expect("an approval"),
    ];
    let items = items(&events, &mut Commands::default());
    assert_eq!(items.iter().map(Item::key).collect::<Vec<_>>(), ["e0", "e1"]);
    assert!(matches!(items[1], Item::Card(_)));
}

/// A chat of two sessions, each read back to `older` or to its start.
fn two(older: [Option<u64>; 2]) -> App {
    let mut app = App::bare();
    app.part_mut::<State>();
    let at = |day| format!("2026-01-0{day}T00:00:00Z");
    app.store
        .land_bots(json!([{ "id": "bot", "name": "Developer", "path": "/bots/dev", "created": at(1) }]));
    let own = |id: &str, day| session_json(id, id, &at(day), json!({ "cwd": "/bots/dev" }));
    app.store.land_sessions(json!([own("old", 1), own("new", 2)]));
    for ((id, day), older) in [("old", 1), ("new", 2)].into_iter().zip(older) {
        let mut item = own(id, day);
        let said = json!({ "type": "user_message", "text": "Go." });
        item["events"] = json!([event_json(id, &format!("{id}0"), 0, said)]);
        item["olderBefore"] = json!(older);
        app.store.open(id);
        app.store.land_transcript(id, Ok(item));
    }
    app
}

/// The page asked for is the one above what is drawn, not above the oldest
/// session held.
#[test]
fn reads_back_from_the_oldest_session_drawn() {
    let mut app = two([Some(7), Some(9)]);
    app.replies(&[("get_session_page", ui_base::snapshot::WAITING)]);
    assert_eq!(chat(&app, "new").items.len(), 1, "the earlier one stays undrawn");
    assert_eq!(cursor(&app, "new"), Some(("new".into(), Some(9))));
    assert_eq!(read_further(&mut app, "new", None), Further::Asked);
    assert!(app.store.chats["new"].loading_older);
    assert!(!app.store.chats["old"].loading_older);

    let app = two([Some(7), None]);
    assert_eq!(chat(&app, "new").items.len(), 2);
    assert_eq!(cursor(&app, "new"), Some(("old".into(), Some(7))));

    let mut app = two([None, None]);
    assert!(!chat(&app, "new").more);
    assert_eq!(cursor(&app, "new"), None);
    assert_eq!(read_further(&mut app, "new", None), Further::Done);
}

/// Drawn under the one that followed it, it read as that one's own history.
#[test]
fn a_settled_chat_draws_alone() {
    let mut app = two([None, None]);
    let at = |day| format!("2026-01-0{day}T00:00:00Z");
    let own = |id: &str, day, settled: bool| {
        session_json(id, id, &at(day), json!({ "cwd": "/bots/dev", "archived": settled }))
    };
    app.store
        .land_sessions(json!([own("old", 1, false), own("new", 2, false)]));
    app.store.land_settled(json!([own("over", 3, true)]));
    assert_eq!(earlier_ids(&app, "new"), ["old"]);
    assert!(earlier_ids(&app, "over").is_empty());
}

/// One that can't be read was asked for on every frame, and a hunt went on
/// waiting for it.
#[test]
fn an_earlier_session_that_cannot_be_read_is_asked_for_once() {
    let mut app = two([None, None]);
    app.store.chats.remove("old");
    let asked = Arc::new(AtomicUsize::new(0));
    let count = asked.clone();
    app.answer_with(&["get_session_by_id"], move |_, args| {
        count.fetch_add(usize::from(args["sessionId"] == "old"), Ordering::Relaxed);
        Err("no".into())
    });
    for _ in 0..5 {
        keep_earlier(&mut app, Some("new"));
    }
    assert_eq!(asked.load(Ordering::Relaxed), 1);
    assert!(chat(&app, "new").more);
    assert_eq!(read_further(&mut app, "new", None), Further::Done);
    keep_earlier(&mut app, None);
    keep_earlier(&mut app, Some("new"));
    assert_eq!(asked.load(Ordering::Relaxed), 2, "come back to");
}

#[test]
fn an_earlier_session_on_its_way_is_waited_for() {
    let mut app = two([None, None]);
    app.store.chats.remove("old");
    app.replies(&[("get_session_by_id", ui_base::snapshot::WAITING)]);
    keep_earlier(&mut app, Some("new"));
    assert_eq!(read_further(&mut app, "new", None), Further::Asked);
}

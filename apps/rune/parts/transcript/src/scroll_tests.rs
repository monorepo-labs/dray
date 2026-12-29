//! What turning the wheel in a long chat costs.

use std::cell::Cell;

use rune::Runtime;
use ui_base::store::fixture::event_json;
use ui_base::{App, Page, Place, Value, View, fixture, json, offscreen};

use crate::Transcript;

thread_local! {
    static DRAWN: Cell<usize> = const { Cell::new(0) };
}

/// A chat of `turns`, open at its end.
fn long(turns: usize) -> Runtime<App> {
    let mut app = App::with_parts(&[&Transcript]);
    fixture::world(&mut app);
    let mut item = serde_json::to_value(app.store.session("idle")).expect("an entry");
    let mut events = Vec::new();
    for turn in 0..turns {
        let words = match turn % 5 {
            0 => "```ts\nconst a = 1;\nconst b = 2;\n```".into(),
            1 => "| a | b |\n| --- | --- |\n| 1 | `2` |".into(),
            n => "a line of the reply that is long enough to wrap in a column this wide ".repeat(n),
        };
        let said = [
            json!({ "type": "user_message", "text": format!("Question {turn}") }),
            json!({ "type": "assistant_text", "text": words, "block": { "messageId": format!("m{turn}"), "index": 0 } }),
            json!({ "type": "turn_completed", "status": "success" }),
        ];
        for payload in said {
            let at = events.len() as u64;
            events.push(event_json("idle", &format!("e{at}"), at, payload));
        }
    }
    item["events"] = Value::Array(events);
    item["olderBefore"] = Value::Null;
    app.answers(&[("get_session_by_id", item), ("mark_session_read", Value::Null)]);
    app.open("idle");
    app.nav.page = Page::Task;
    app.stage((860.0, 700.0), |app| {
        DRAWN.set(DRAWN.get() + 1);
        app.draw(Place::View(View::Chat, "idle")).unwrap_or_else(rune::el)
    });
    let mut window = offscreen(app);
    for _ in 0..30 {
        window.frame(1.0 / 60.0);
    }
    window
}

/// Rune draws the window again by itself to look for what a quiet handler left stale.
#[test]
fn nothing_is_left_stale() {
    let mut window = long(60);
    for down in [40.0, -40.0] {
        for _ in 0..150 {
            window.wheel(430.0, 300.0, down);
            window.frame(1.0 / 60.0);
        }
    }
    assert_eq!(window.live_only_warnings(), [""; 0]);
}

#[test]
fn turning_the_wheel_draws_no_view() {
    let mut window = long(200);
    window.check_live_only(false);
    let mut turn = |down: f32, notches: usize| {
        let before = DRAWN.get();
        for _ in 0..notches {
            window.wheel(430.0, 300.0, down);
            window.frame(1.0 / 60.0);
        }
        DRAWN.get() - before
    };
    // Leaving the end brings the button to go back to it.
    assert_eq!(turn(40.0, 10), 1);
    // Rows come and go all the way, each on its own.
    assert_eq!(turn(40.0, 200), 0);
    assert_eq!(turn(-40.0, 150), 0);
}

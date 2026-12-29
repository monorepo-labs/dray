//! What the reader selected in the bot's reply stays as it streams in and lands.

use rune::{Runtime, Tx};
use ui_base::store::fixture::{event_json, session_json};
use ui_base::{App, Page, Place, Value, View, json, offscreen};

use crate::BotChat;

const NAME: &str = "live/s/m1/0";
const SAID: &str = "# One\n\nTwo **words** here.\n\n- a\n- b\n\nAnd";

struct Talking {
    w: Runtime<App>,
    seq: u64,
}

impl Talking {
    fn new() -> Talking {
        let mut app = App::with_parts(&[&BotChat]);
        let at = "2026-01-01T00:00:00Z";
        app.store
            .land_bots(json!([{ "id": "bot", "name": "Developer", "path": "/bots/dev", "created": at }]));
        let mut item = session_json("s", "s", at, json!({ "cwd": "/bots/dev" }));
        app.store.land_sessions(json!([item]));
        item["events"] = json!([event_json(
            "s",
            "e0",
            0,
            json!({ "type": "user_message", "text": "Go" })
        )]);
        app.answers(&[("get_session_by_id", item.clone()), ("mark_session_read", Value::Null)]);
        app.open("s");
        app.store.land_transcript("s", Ok(item));
        app.nav.page = Page::Task;
        let busy = json!({ "sessionId": "s", "status": "in_progress" });
        app.store.event("session_status", &busy);
        app.stage((860.0, 700.0), |app| {
            app.draw(Place::View(View::Chat, "s")).unwrap_or_else(rune::el)
        });
        let mut w = offscreen(app);
        for _ in 0..5 {
            w.frame(0.1);
        }
        Talking { w, seq: 0 }
    }

    /// The id of the event it came as.
    fn hear(&mut self, payload: Value) -> String {
        self.seq += 1;
        let id = format!("e{}", self.seq);
        let mut event = event_json("s", &id, self.seq, payload);
        event["ts"] = json!("2026-01-01T12:00:00Z");
        self.w
            .update(move |app, tx| app.heard_from("local", "agent_event", event, tx));
        for _ in 0..3 {
            self.w.frame(0.1);
        }
        id
    }

    fn write(&mut self, message: &str, text: &str) {
        let block = json!({ "messageId": message, "index": 0 });
        self.hear(json!({ "type": "delta", "delta": "block_start", "block": block, "blockType": { "type": "text" } }));
        self.hear(json!({ "type": "delta", "delta": "text_delta", "block": block, "text": text }));
    }

    fn land(&mut self, message: &str, text: &str) -> String {
        let block = json!({ "messageId": message, "index": 0 });
        self.hear(json!({ "type": "assistant_text", "text": text, "block": block }))
    }

    fn done(&mut self) {
        self.hear(
            json!({ "type": "turn_completed", "status": "success", "stopReason": "end_turn",
            "finalText": null, "usage": null, "durationMs": 1 }),
        );
    }
}

#[test]
fn a_selection_stays_as_a_reply_lands() {
    let mut t = Talking::new();
    t.write("m1", SAID);
    t.w.update(|_, tx: &mut Tx| tx.select_all_text(NAME));
    t.w.frame(0.1);
    let all = t.w.selected_text();
    assert_eq!(all.as_deref(), Some("One\nTwo words here.\n\na\nb\nAnd"));
    let id = t.land("m1", SAID);
    assert_eq!(t.w.selected_text(), all, "as it lands");
    t.write("m2", "Another");
    assert_eq!(t.w.selected_text(), all, "with another written");
    t.land("m2", "Another");
    t.done();
    assert_eq!(t.w.selected_text(), all, "as the turn ends");

    t.w.update(|_, tx: &mut Tx| tx.clear_text_selection());
    t.w.frame(0.1);
    t.hear(json!({ "type": "user_message", "text": "And" }));
    assert!(t.w.find(NAME).is_none() && t.w.find(&id).is_some());
}

#[test]
fn a_reply_that_kept_its_name_is_jumped_to() {
    let mut t = Talking::new();
    t.write("m1", SAID);
    t.w.update(|_, tx: &mut Tx| tx.select_all_text(NAME));
    t.w.frame(0.1);
    let id = t.land("m1", SAID);
    for _ in 0..12 {
        t.land("m2", "One line.\n\nAnother.\n\nA third.");
    }
    let top = |t: &Talking| {
        let row = t.w.elements().into_iter().find(|e| e.key.as_deref() == Some(NAME));
        row.map(|e| e.rect[1])
    };
    assert!(top(&t).is_none_or(|y| y < 0.0), "{:?}", top(&t));
    t.w.update(move |app, tx| crate::seek::start(app, "s", crate::seek::For::Message(id), tx));
    for _ in 0..10 {
        t.w.frame(0.1);
    }
    assert!(top(&t).is_some_and(|y| y > 0.0), "{:?}", top(&t));
}

impl Talking {
    fn seen(&self) -> Vec<(String, [f32; 4])> {
        let all = self.w.elements().into_iter();
        let texts = all.filter(|e| !e.exiting && e.path.contains("/rows/") && e.rect[1] > 0.0 && e.rect[1] < 700.0);
        let said = texts.filter_map(|e| Some((e.text.clone()?, e.rect)));
        said.filter(|(said, _)| said != "Working").collect()
    }
}

#[test]
fn a_reply_is_written_where_it_lands() {
    let long = "A sentence that goes on for as long as it takes to wrap. ".repeat(6);
    let mut t = Talking::new();
    // The prompt is of another day, so the reply opens with a time.
    t.write("m1", &long);
    let was = t.seen();
    assert!(
        was.iter()
            .any(|(said, _)| said.starts_with("Today") || said.contains(':')),
        "{was:?}"
    );
    t.land("m1", &long);
    assert_eq!(t.seen(), was, "under a time");
    t.write("m2", &long);
    let was = t.seen();
    t.land("m2", &long);
    assert_eq!(t.seen(), was, "tight under another");
}

#[test]
fn a_reader_scrolled_up_stays_put_as_a_reply_lands() {
    let long =
        "## A heading\n\nWords, and more of them, to wrap in the bubble it is in.\n\n- a\n- b\n\n---\n\n".repeat(30);
    for up in [300.0, 1500.0] {
        let mut t = Talking::new();
        t.write("m1", &long);
        t.w.wheel_event(rune::WheelEvent::new(0.0, up).at(400.0, 300.0).precise(true));
        for _ in 0..5 {
            t.w.frame(0.1);
        }
        let was = t.seen();
        t.land("m1", &long);
        assert_eq!(t.seen(), was, "landed, {up} up");
        t.done();
        assert_eq!(t.seen(), was, "the turn over, {up} up");
    }
}

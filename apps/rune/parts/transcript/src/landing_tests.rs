//! What the reader selected in a reply stays as it streams in and lands.

use rune::{Runtime, Tx};
use ui_base::store::fixture::event_json;
use ui_base::{App, Page, Place, Value, View, fixture, json, offscreen};

use crate::Transcript;

struct Talking {
    w: Runtime<App>,
    seq: u64,
}

const NAME: &str = "live/idle/m1/0";

impl Talking {
    fn new() -> Talking {
        let mut app = App::with_parts(&[&Transcript]);
        fixture::world(&mut app);
        let mut item = serde_json::to_value(app.store.session("idle")).expect("an entry");
        item["events"] = json!([event_json(
            "idle",
            "e0",
            0,
            json!({ "type": "user_message", "text": "Go" })
        )]);
        item["olderBefore"] = Value::Null;
        app.answers(&[("get_session_by_id", item), ("mark_session_read", Value::Null)]);
        app.open("idle");
        app.nav.page = Page::Task;
        let busy = json!({ "sessionId": "idle", "status": "in_progress" });
        app.store.event("session_status", &busy);
        app.stage((860.0, 700.0), |app| {
            app.draw(Place::View(View::Chat, "idle")).unwrap_or_else(rune::el)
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
        let event = event_json("idle", &id, self.seq, payload);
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
        self.write_on(message, text);
    }

    fn write_on(&mut self, message: &str, text: &str) {
        let block = json!({ "messageId": message, "index": 0 });
        self.hear(json!({ "type": "delta", "delta": "text_delta", "block": block, "text": text }));
    }

    fn land(&mut self, message: &str, text: &str) -> String {
        let block = json!({ "messageId": message, "index": 0 });
        self.hear(json!({ "type": "assistant_text", "text": text, "block": block }))
    }

    fn call(&mut self, n: usize) {
        self.hear(
            json!({ "type": "tool_call_started", "callId": format!("c{n}"), "name": format!("Tool{n}"),
            "toolType": "other", "input": {}, "rawInput": null, "title": null }),
        );
    }

    fn done(&mut self, text: &str) {
        self.hear(
            json!({ "type": "turn_completed", "status": "success", "stopReason": "end_turn",
            "finalText": text, "usage": null, "durationMs": 1 }),
        );
    }

    fn select(&mut self, name: &str) -> String {
        let name = name.to_string();
        self.w.update(move |_, tx: &mut Tx| tx.select_all_text(name));
        self.w.frame(0.1);
        self.w.selected_text().expect("it is selected")
    }
}

const SAID: &str = "# One\n\nTwo **words** here.\n\n- a\n- b\n\nAnd";
const MORE: &str = " more, `and` on.";

#[test]
fn a_selection_stays_as_a_reply_lands() {
    let mut t = Talking::new();
    (0..7).for_each(|n| t.call(n));
    t.write("m1", SAID);
    let all = t.select(NAME);
    assert_eq!(all, "One\nTwo words here.\n\na\nb\nAnd");
    let held = |t: &Talking, when: &str| assert_eq!(t.w.selected_text().as_ref(), Some(&all), "{when}");
    t.write_on("m1", MORE);
    held(&t, "as it grows");
    let said = format!("{SAID}{MORE}");
    t.land("m1", &said);
    held(&t, "as it lands");
    t.call(8);
    held(&t, "with a call under it");
    t.write("m2", "Another");
    held(&t, "with another written");
    t.land("m2", "Another");
    held(&t, "with another landed");
    t.done("Another");
    held(&t, "under the fold of its turn");
}

#[test]
fn a_selection_stays_as_the_turn_ends() {
    for calls in [0, 7] {
        let mut t = Talking::new();
        (0..calls).for_each(|n| t.call(n));
        t.write("m1", SAID);
        let all = t.select(NAME);
        t.land("m1", SAID);
        t.done(SAID);
        assert_eq!(t.w.selected_text(), Some(all), "after {calls} calls");
    }
}

#[test]
fn a_reply_goes_back_to_its_window_once_let_go() {
    let mut t = Talking::new();
    t.write("m1", SAID);
    t.select(NAME);
    let id = t.land("m1", SAID);
    assert!(t.w.find(NAME).is_some());
    t.w.update(|_, tx: &mut Tx| tx.clear_text_selection());
    t.w.frame(0.1);
    t.call(1);
    assert!(t.w.find(NAME).is_none());
    assert!(t.w.find(&id).is_some());
}

#[test]
fn a_reply_before_a_queued_prompt_has_one_row_of_its_name() {
    let mut t = Talking::new();
    t.write("m1", SAID);
    let all = t.select(NAME);
    t.land("m1", SAID);
    t.hear(json!({ "type": "user_message", "text": "and this", "queued": true }));
    (0..4).for_each(|n| t.call(n));
    t.done(SAID);
    assert_eq!(t.w.selected_text(), Some(all));
    let all = t.w.elements();
    let rows = all
        .iter()
        .filter_map(|e| Some(e.path.split_once("/rows/")?.1).filter(|row| !row.contains('/')));
    let rows: Vec<_> = rows.collect();
    let named = rows.iter().filter(|row| row.contains("m1"));
    assert_eq!(named.count(), 1, "{rows:?}");
}

#[test]
fn a_message_of_no_block_takes_no_name() {
    let mut t = Talking::new();
    t.write("m1", SAID);
    let all = t.select(NAME);
    let printed = t.hear(json!({ "type": "assistant_text", "text": "Printed.", "block": null }));
    assert!(t.w.find(&printed).is_some());
    t.land("m1", SAID);
    assert_eq!(t.w.selected_text(), Some(all));
}

#[test]
fn a_reply_nobody_selected_in_lands_as_ever() {
    let mut t = Talking::new();
    t.write("m1", SAID);
    let id = t.land("m1", SAID);
    assert!(t.w.find(NAME).is_none());
    assert!(t.w.find(&id).is_some());
}

//! What the reader selected in a reply stays as it streams in and lands.

use rune::{Runtime, Tx};
use ui_base::store::fixture::event_json;
use ui_base::{App, Page, Place, Value, View, fixture, json, offscreen, type_};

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

/// A reply several screens long, with all that a landing one could lay out anew.
fn mixed() -> String {
    let part = |n: usize| {
        format!(
            "## Part {n}\n\nFirst words of {n} with **some** `code` in them.\n\n- one {n}\n- two {n}\n\n---\n\n\
             ```rust\nfn part_{n}() {{}}\nlet a = {n};\n```\n\n### Under {n}\n\n| A | B |\n|---|---|\n| cell {n} | 2 |\n\n\
             Last words of {n}.\n\n"
        )
    };
    (0..12).map(part).collect()
}

/// The tall block a reply opens on, over enough to scroll the chat past it.
fn boxed() -> String {
    let lines: String = (0..60).map(|n| format!("line {n} {}\n", "wide ".repeat(40))).collect();
    format!("```\n{lines}```\n\nUnder it.")
}

impl Talking {
    /// Where each text on screen stands.
    fn seen(&self) -> Vec<(String, f32)> {
        let all = self.w.elements().into_iter();
        let texts = all.filter(|e| !e.exiting && e.path.contains("/rows/") && e.rect[1] > 0.0 && e.rect[1] < 700.0);
        texts.filter_map(|e| Some((e.text.clone()?, e.rect[1]))).collect()
    }

    /// Scrolls the chat from beside its column, where no box takes it.
    fn page(&mut self, by: f32) {
        self.wheel_at(20.0, 0.0, by);
    }

    fn wheel(&mut self, dx: f32, dy: f32) {
        self.wheel_at(400.0, dx, dy);
    }

    fn wheel_at(&mut self, x: f32, dx: f32, dy: f32) {
        self.w
            .wheel_event(rune::WheelEvent::new(dx, dy).at(x, 300.0).precise(true));
        for _ in 0..5 {
            self.w.frame(0.1);
        }
    }

    /// Where the code is scrolled to, off the text in its box.
    fn code(&self) -> [f32; 2] {
        let all = self.w.elements();
        let text = |e: &&rune::ElementInfo| !e.exiting && e.text.as_ref().is_some_and(|t| t.starts_with("line 0"));
        let text = all.iter().find(text).expect("the code");
        let card = all
            .iter()
            .filter(|e| e.role == "code" && text.path.starts_with(&e.path));
        let card = card.max_by_key(|e| e.path.len()).expect("its box");
        [card.rect[0] + 17.0 - text.rect[0], card.rect[1] + 17.0 - text.rect[1]]
    }

    /// Presses the summary of the turn's work.
    fn fold(&mut self) {
        let all = self.w.elements();
        let fold = all.iter().find(|e| e.role == "button" && e.path.contains("fold"));
        let [x, y, ..] = fold.expect("a fold").rect;
        // Not `click`, which takes the chat back to its end first.
        self.w.pointer_down(x + 10.0, y + 10.0);
        self.w.pointer_up(x + 10.0, y + 10.0);
        for _ in 0..5 {
            self.w.frame(0.1);
        }
    }
}

#[test]
fn a_reader_scrolled_up_stays_put_as_a_reply_lands() {
    let mixed = mixed();
    for calls in [0, 2, 7] {
        for up in [300.0, 1500.0, 3000.0] {
            let mut t = Talking::new();
            (0..calls).for_each(|n| t.call(n));
            t.write("m1", &mixed);
            t.page(up);
            let was = t.seen();
            assert!(was.len() > 5, "{was:?}");
            t.land("m1", &mixed);
            assert_eq!(t.seen(), was, "landed after {calls} calls, {up} up");
            t.call(20);
            assert_eq!(t.seen(), was, "with a call under it, after {calls}, {up} up");
            t.done(&mixed);
            assert_eq!(t.seen(), was, "the turn over, after {calls} calls, {up} up");
        }
    }
}

#[test]
fn a_reply_goes_back_to_its_window_once_the_reader_is_at_the_end() {
    let mut t = Talking::new();
    (0..7).for_each(|n| t.call(n));
    t.write("m1", &mixed());
    t.page(900.0);
    let id = t.land("m1", &mixed());
    assert!(t.w.find(NAME).is_some());
    t.page(-9000.0);
    t.call(8);
    assert!(t.w.find(NAME).is_none() && t.w.find(&id).is_some());
}

#[test]
fn code_scrolled_in_a_reply_keeps_its_place() {
    let said = boxed();
    for calls in [0, 7] {
        let mut t = Talking::new();
        (0..calls).for_each(|n| t.call(n));
        t.write("m1", &said);
        assert_eq!(t.code(), [0.0, 0.0], "its end was only followed");
        t.wheel(0.0, -200.0);
        t.wheel(-120.0, 0.0);
        let at = [120.0, 200.0];
        assert_eq!(t.code(), at);
        t.write_on("m1", " And more.");
        assert_eq!(t.code(), at, "as it goes on");
        let said = format!("{said} And more.");
        t.land("m1", &said);
        assert_eq!(t.code(), at, "landed after {calls} calls");
        t.done(&said);
        assert_eq!(t.code(), at, "the turn over, after {calls}");
        if calls > 0 {
            t.page(9000.0);
            t.fold();
            t.page(-9000.0);
            assert_eq!(t.code(), at, "with its work shown");
            t.page(9000.0);
            t.fold();
            assert_eq!(t.code(), at, "and put away");
        }
    }
}

#[test]
fn code_still_written_follows_its_newest_line_and_then_stands_at_its_top() {
    let said = boxed();
    let open = &said[..said.rfind("```").expect("its end")];
    let end = 60.0 * type_::CODE.line_height + 34.0 - 402.0;
    let mut t = Talking::new();
    t.write("m1", open);
    let bar = t.code()[1] - end;
    assert!((0.0..10.0).contains(&bar), "{bar} past its last line");
    t.wheel(0.0, 100.0);
    assert_eq!(t.code()[1], end + bar - 100.0);
    t.write_on("m1", "line\n");
    assert_eq!(t.code()[1], end + bar - 100.0, "left where the reader has it");
    t.wheel(0.0, -900.0);
    t.write_on("m1", "```\n\nUnder it.");
    assert_eq!(t.code()[1], 0.0, "its end was no place of theirs");
    t.wheel(0.0, -9000.0);
    let last = t.code();
    assert!(last[1] > end);
    t.land("m1", &format!("{open}line\n```\n\nUnder it."));
    assert_eq!(t.code(), last, "but it is once they went there");
}

#[test]
fn code_a_reply_ends_on_stands_at_its_top_once_landed() {
    let said = boxed();
    let code = said.strip_suffix("\n\nUnder it.").expect("the code alone");
    let said = format!("{}{code}", mixed());
    let mut t = Talking::new();
    t.write("m1", &said);
    assert!(t.code()[1] > 0.0);
    t.page(90.0);
    t.land("m1", &said);
    assert!(t.w.find(NAME).is_some(), "held for the reader");
    assert_eq!(t.code(), [0.0, 0.0]);
}

#[test]
fn code_scrolled_before_a_queued_prompt_keeps_its_place_at_the_foot() {
    let said = boxed();
    let mut t = Talking::new();
    t.write("m1", &said);
    t.wheel(0.0, -200.0);
    t.land("m1", &said);
    t.hear(json!({ "type": "user_message", "text": "and this", "queued": true }));
    (0..4).for_each(|n| t.call(n));
    t.done(&said);
    t.page(-9000.0);
    assert_eq!(t.code(), [0.0, 200.0]);
}

#[test]
fn a_wide_table_scrolled_in_a_reply_keeps_its_place() {
    let cells = (0..12).map(|n| format!("| a cell of number {n} ")).collect::<String>();
    let said = format!("{cells}|\n{}|\n{cells}|\n\nUnder it.", "|---".repeat(12));
    let first = |t: &Talking| {
        let all = t.w.elements().into_iter();
        let mut of = all.filter(|e| !e.exiting && e.text.as_deref() == Some("a cell of number 0"));
        of.next().expect("a cell").rect
    };
    let mut t = Talking::new();
    t.write("m1", &said);
    let was = first(&t);
    t.w.wheel_event(rune::WheelEvent::new(-150.0, 0.0).at(400.0, was[1] + 5.0).precise(true));
    t.w.frame(0.1);
    let left = first(&t)[0];
    assert_eq!(left, was[0] - 150.0);
    t.land("m1", &said);
    assert_eq!(first(&t)[0], left, "as it lands");
    t.done(&said);
    assert_eq!(first(&t)[0], left, "as the turn ends");
}

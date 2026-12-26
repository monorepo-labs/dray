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

fn long(n: usize) -> String {
    let lines: String = (0..14).map(|i| format!("Line {i} of {n}.\n\n")).collect();
    format!("Thought {n}.\n\n{lines}")
}

impl Talking {
    fn scroll(&self) -> &crate::scroll::Scroll {
        let state = self.w.state.part::<crate::State>().expect("made");
        state.scroll.of("idle").expect("shown")
    }

    /// Hears `payload` without a frame after it.
    fn tell(&mut self, payload: Value) {
        self.seq += 1;
        let event = event_json("idle", &format!("e{}", self.seq), self.seq, payload);
        self.w
            .update(move |app, tx| app.heard_from("local", "agent_event", event, tx));
    }

    /// Where the text starting with `words` stands, if it is drawn.
    fn at(&self, words: &str) -> Option<f32> {
        let all = self.w.elements().into_iter();
        let mut texts = all.filter(|e| !e.exiting && e.path.contains("/rows/"));
        texts.find_map(|e| e.text.is_some_and(|t| t.starts_with(words)).then_some(e.rect[1]))
    }

    /// Every place `words` stood in over the next half second.
    fn passes(&mut self, words: &str) -> Vec<Option<f32>> {
        let mut seen: Vec<_> = (0..30)
            .map(|_| {
                self.w.frame(1.0 / 60.0);
                self.at(words)
            })
            .collect();
        seen.dedup();
        seen
    }

    fn lands(&mut self, message: &str, text: &str) {
        let block = json!({ "messageId": message, "index": 0 });
        self.tell(json!({ "type": "assistant_text", "text": text, "block": block }));
    }

    fn ends(&mut self, text: &str) {
        self.tell(
            json!({ "type": "turn_completed", "status": "success", "stopReason": "end_turn",
            "finalText": text, "usage": null, "durationMs": 1 }),
        );
    }

    /// A turn at work under another, with messages between its calls that fill the view.
    fn at_work() -> Talking {
        let mut t = Talking::new();
        let old = long(90).repeat(4);
        t.write("old", &old);
        t.land("old", &old);
        t.done(&old);
        t.hear(json!({ "type": "user_message", "text": "Again" }));
        for n in 0..6 {
            t.write(&format!("w{n}"), &long(n));
            t.land(&format!("w{n}"), &long(n));
            t.call(n);
        }
        t
    }
}

#[test]
fn a_reply_written_at_the_end_lands_where_it_was() {
    for said in ["Short words.\n\nand more.".to_string(), mixed()] {
        let mut t = Talking::at_work();
        t.write("m1", &said);
        let last = if said.starts_with("Short") {
            "and more"
        } else {
            "Last words of 11"
        };
        let was = t.at(last);
        assert!(was.is_some_and(|y| y > 0.0 && y < 700.0));
        t.lands("m1", &said);
        assert_eq!(t.passes(last), [was]);
        t.ends(&said);
        assert_eq!(t.passes(last), [was]);
    }
}

#[test]
fn a_reader_in_the_work_stays_put_as_it_goes_on() {
    let mut t = Talking::at_work();
    t.write("m1", &mixed());
    // The page has room above for what the window loses.
    t.page(6000.0);
    let was = t.at("Line 1 of 4");
    assert!(was.is_some_and(|y| y > 0.0 && y < 100.0), "{was:?}");
    t.lands("m1", &mixed());
    assert_eq!(t.passes("Line 1 of 4"), [was], "a reply");
    t.tell(json!({ "type": "tool_call_started", "callId": "c9", "name": "Tool9",
        "toolType": "other", "input": {}, "rawInput": null, "title": null }));
    assert_eq!(t.passes("Line 1 of 4"), [was], "a call");
}

#[test]
fn work_folding_puts_what_follows_before_a_reader_in_it() {
    for (up, stays) in [(5100.0, true), (6000.0, false)] {
        let mut t = Talking::at_work();
        t.write("m1", &mixed());
        t.page(up);
        assert!(t.at("Line 13 of 5").is_some_and(|y| y > 0.0) || !stays);
        let was = t.at("Part 0").unwrap();
        assert_eq!(was < 700.0, stays, "{was}");
        t.lands("m1", &mixed());
        t.passes("Part 0");
        t.ends(&mixed());
        let to = if stays { was } else { 700.0 / 3.0 };
        let passed = t.passes("Part 0");
        assert!(
            passed.len() == 1 && (passed[0].unwrap() - to).abs() < 1.0,
            "{passed:?}, not {to}"
        );
    }
}

#[test]
fn a_reader_in_a_reply_landed_since_stays_put_as_the_turn_ends() {
    let mut t = Talking::at_work();
    t.write("m1", &mixed());
    t.land("m1", &mixed());
    t.page(1500.0);
    let was = t.seen();
    t.ends(&mixed());
    t.passes("Part 0");
    assert_eq!(t.seen(), was);
}

#[test]
fn a_jump_to_a_message_goes_on_as_the_turn_does() {
    for up in [0.0, 6000.0] {
        let mut t = Talking::at_work();
        t.write("m1", &mixed());
        if up > 0.0 {
            t.page(up);
        }
        t.w.update(|app, tx| crate::jump::start(app, "idle", "e0", tx));
        t.w.frame(1.0 / 60.0);
        t.lands("m1", &mixed());
        t.w.frame(1.0 / 60.0);
        t.ends(&mixed());
        t.w.frame(1.0 / 60.0);
        for _ in 0..180 {
            t.w.frame(1.0 / 60.0);
        }
        assert!(t.at("Go").is_some_and(|y| y > 0.0 && y < 700.0), "{:?}", t.seen());
    }
}

#[test]
fn a_reader_under_a_reply_that_goes_back_to_its_window_stays_put() {
    for ends in [false, true] {
        let mut t = Talking::at_work();
        t.write("m1", &long(6));
        t.page(300.0);
        t.land("m1", &long(6));
        assert!(t.w.find(NAME).is_some());
        for n in 7..10 {
            t.write(&format!("w{n}"), &long(n));
            t.land(&format!("w{n}"), &long(n));
        }
        t.write("m2", &mixed());
        // Down past that reply, which lets go of it with what is heard next.
        t.page(-1500.0);
        assert!(t.seen().iter().all(|(text, _)| !text.ends_with("of 6.")));
        // The turn's last words alone are drawn once it is over.
        let words = if ends { "Thought 9." } else { "Line 6 of 8" };
        let was = t.at(words);
        assert!(was.is_some_and(|y| y > 0.0 && y < 700.0), "{was:?}");
        if ends {
            t.ends(&long(9));
        } else {
            t.tell(json!({ "type": "tool_call_started", "callId": "c9", "name": "Tool9",
                "toolType": "other", "input": {}, "rawInput": null, "title": null }));
        }
        assert_eq!(t.passes(words), [was], "ended: {ends}");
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

#[test]
fn a_reader_with_the_folds_line_at_the_top_keeps_what_outlasts_the_work() {
    let mut t = Talking::new();
    let old = long(90).repeat(4);
    t.write("old", &old);
    t.land("old", &old);
    t.done(&old);
    t.hear(json!({ "type": "user_message", "text": "Again" }));
    (0..7).for_each(|n| t.call(n));
    t.write("m1", &mixed());
    let fold = |t: &Talking| {
        let all = t.w.elements().into_iter();
        let mut folds = all.filter(|e| !e.exiting && e.role == "button" && e.path.contains("fold"));
        folds.next_back().map(|e| e.rect[1])
    };
    // Up to where that line is the first thing in view.
    while fold(&t).is_none_or(|y| y < -10.0) {
        t.page(20.0);
    }
    assert!(fold(&t).is_some_and(|y| y < 20.0), "{:?}", fold(&t));
    let was = t.at("Part 0");
    assert!(was.is_some_and(|y| y > 100.0 && y < 400.0), "{was:?}");
    t.lands("m1", &mixed());
    assert_eq!(t.passes("Part 0"), [was], "a reply");
    t.ends(&mixed());
    assert_eq!(t.passes("Part 0"), [was], "the turn over");
}

#[test]
fn a_reply_whose_last_words_take_a_line_more_lands_whole() {
    let said = mixed();
    let whole = format!("{said}\n\nThe very last.");
    for frames in 0..3 {
        let mut t = Talking::at_work();
        t.write("m1", &said);
        t.tell(
            json!({ "type": "delta", "delta": "text_delta", "block": { "messageId": "m1", "index": 0 },
            "text": "\n\nThe very last." }),
        );
        for _ in 0..frames {
            t.w.frame(1.0 / 60.0);
        }
        t.lands("m1", &whole);
        let passed = t.passes("Last words of 11");
        let end = t.at("The very last.");
        assert!(end.is_some_and(|y| y < 700.0), "{end:?}");
        assert_eq!(passed.len(), 1, "{passed:?} after {frames} frames");
    }
}

/// Where a notch takes `words` in each frame, for a reader `up` in the work, with `then` heard
/// while it eases.
fn notched(up: f32, words: &str, then: impl FnOnce(&mut Talking)) -> Vec<f32> {
    let mut t = Talking::at_work();
    t.write("m1", &mixed());
    t.page(up);
    // Rune counts a notch that comes sooner as one of the swipe's.
    for _ in 0..30 {
        t.w.frame(0.1);
    }
    t.w.wheel_event(rune::WheelEvent::new(0.0, -120.0).at(20.0, 300.0).notch(true));
    for _ in 0..4 {
        t.w.frame(1.0 / 60.0);
    }
    then(&mut t);
    (0..40)
        .map(|_| {
            t.w.frame(1.0 / 60.0);
            t.at(words).expect("drawn")
        })
        .collect()
}

#[test]
fn a_wheel_still_easing_goes_on_as_the_work_does() {
    let lands = |t: &mut Talking| t.lands("m1", &mixed());
    let folds = |t: &mut Talking| {
        t.lands("m1", &mixed());
        t.ends(&mixed());
    };
    let alone = notched(6000.0, "Line 1 of 4", |_| {});
    assert!(alone[0] - alone.last().unwrap() > 50.0, "{alone:?}");
    let seen = notched(6000.0, "Line 1 of 4", lands);
    // The frame the rows move in is held where the last one was.
    let step = alone.windows(2).map(|w| w[0] - w[1]).fold(0.0, f32::max);
    assert!(seen.is_sorted_by(|a, b| a >= b), "landed: {seen:?}");
    let short = seen.last().unwrap() - alone.last().unwrap();
    assert!(short <= step + 0.1, "landed: {seen:?}, not {alone:?}");
    let alone = notched(5100.0, "Part 0", |_| {});
    let seen = notched(5100.0, "Part 0", folds);
    let same = seen.iter().zip(&alone).all(|(a, b)| (a - b).abs() < 1.0);
    assert!(same, "folded: {seen:?}, not {alone:?}");
}

#[test]
fn a_reply_scrolled_out_of_view_leaves_the_work_where_it_was_as_the_turn_ends() {
    let seen = |ends: bool| {
        let mut t = Talking::at_work();
        t.write("m1", &mixed());
        t.page(5400.0);
        let at = t.at("Part 0").expect("drawn");
        t.page(690.0 - at);
        t.land("m1", &mixed());
        for _ in 0..30 {
            t.w.frame(0.1);
        }
        t.w.wheel_event(rune::WheelEvent::new(0.0, 240.0).at(20.0, 300.0).notch(true));
        for _ in 0..5 {
            t.w.frame(1.0 / 60.0);
        }
        assert!(t.at("Part 0").is_none_or(|y| y > 700.0), "{:?}", t.seen());
        if ends {
            t.ends(&mixed());
        }
        (0..40)
            .map(|_| {
                t.w.frame(1.0 / 60.0);
                t.seen()
            })
            .collect::<Vec<_>>()
    };
    let (alone, seen) = (seen(false), seen(true));
    // Till the scroll rests, and the work with it.
    let eases = alone.iter().take_while(|at| Some(*at) != alone.last()).count();
    assert!(eases > 3, "{eases} frames");
    assert_eq!(seen[..eases], alone[..eases]);
}

#[test]
fn a_press_for_the_end_gets_there_while_the_work_waits_to_fold() {
    let mut t = Talking::at_work();
    t.write("m1", &long(9));
    // So near the end that a glide to it starts in the work.
    t.page(1000.0);
    t.land("m1", &long(9));
    for _ in 0..30 {
        t.w.frame(0.1);
    }
    t.w.wheel_event(rune::WheelEvent::new(0.0, 120.0).at(20.0, 300.0).notch(true));
    for _ in 0..3 {
        t.w.frame(1.0 / 60.0);
    }
    t.ends(&long(9));
    t.w.update(|app, _| {
        let done = json!({ "sessionId": "idle", "status": "completed" });
        app.store.event("session_status", &done);
    });
    t.w.frame(1.0 / 60.0);
    let all = t.w.elements();
    let button = all
        .iter()
        .find(|e| e.accessible_name.as_deref() == Some("Scroll to bottom"));
    let [x, y, ..] = button.expect("the button").rect;
    t.w.pointer_down(x + 8.0, y + 8.0);
    t.w.pointer_up(x + 8.0, y + 8.0);
    for _ in 0..120 {
        t.w.frame(1.0 / 60.0);
    }
    assert!(!t.scroll().up, "{:?}", t.seen());
}

#[test]
fn a_turn_scrolled_in_is_let_go_of_once_the_scroll_rests() {
    let mut t = Talking::at_work();
    t.page(300.0);
    let up = rune::WheelEvent::new(0.0, 20.0).at(20.0, 300.0).precise(true);
    t.w.wheel_event(up);
    t.w.frame(1.0 / 60.0);
    assert!(t.scroll().keeps_a_turn());
    t.passes("Thought 5");
    assert!(!t.scroll().keeps_a_turn());
}

#[test]
fn a_notch_at_any_time_around_the_fold_counts() {
    let rests = |apart: usize, ends: bool| {
        let mut t = Talking::at_work();
        t.write("m1", &mixed());
        t.page(5100.0);
        t.land("m1", &mixed());
        for _ in 0..30 {
            t.w.frame(0.1);
        }
        let notch = |t: &mut Talking| {
            t.w.wheel_event(rune::WheelEvent::new(0.0, -60.0).at(20.0, 300.0).notch(true));
        };
        notch(&mut t);
        for n in 0..apart {
            if n == 16 && ends {
                t.ends(&mixed());
            }
            t.w.frame(1.0 / 240.0);
        }
        notch(&mut t);
        // One that comes before the wheel has moved a thing.
        t.w.frame(0.0);
        t.w.frame(1.0 / 240.0);
        t.passes("Part 0");
        t.at("Part 0").expect("drawn")
    };
    // The scroll comes to rest, and the work folds, 67 frames after the first.
    let alone = rests(80, false);
    let lost = (64..70).filter(|apart| (rests(*apart, true) - alone).abs() > 1.0);
    assert_eq!(lost.collect::<Vec<_>>(), [0; 0], "frames apart");
}

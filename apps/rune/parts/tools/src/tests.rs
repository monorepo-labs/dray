//! Open rows on a screen: what they keep between draws, and what must move them.

use rune::{Runtime, ScrollSpec, col};
use ui_base::store::fixture::event_json;
use ui_base::turns::Item;
use ui_base::{App, Place, Value, fixture, json, offscreen};

use crate::{State, Tools};

/// What has come of a call still being written.
#[derive(Default)]
struct Written(String);

type Window = Runtime<App>;

fn patch(name: &str, lines: usize) -> Value {
    let body: String = (0..lines).map(|i| format!("\n+{name} line {i}")).collect();
    let diff = format!("--- a/{name}\n+++ b/{name}\n@@ -1 +1,{lines} @@{body}");
    json!({ "path": format!("/r/{name}"), "change": "add", "unifiedDiff": diff })
}

/// A turn that wrote two files in one patch, and one that wrote its own.
fn window(lines: usize) -> Window {
    let payloads = [
        json!({ "type": "user_message", "text": "Go" }),
        json!({ "type": "tool_call_started", "callId": "c0", "name": "apply_patch", "toolType": "file_edit",
            "input": {}, "rawInput": null, "title": "2 files" }),
        json!({ "type": "tool_call_completed", "callId": "c0",
            "result": { "text": "Done", "isError": false, "structured": null, "exitCode": null, "durationMs": 1 } }),
        json!({ "type": "file_edits", "callId": "c0", "edits": [patch("one.rs", lines), patch("two.rs", 3)] }),
        json!({ "type": "file_edits", "callId": null, "edits": [patch("alone.rs", lines), patch("last.rs", 3)] }),
    ];
    let events = payloads.into_iter().enumerate();
    let events: Vec<_> = events
        .map(|(i, p)| event_json("idle", &format!("e{i}"), i as u64, p))
        .collect();
    let mut app = App::bare();
    app.use_parts(&[&Tools]);
    fixture::world(&mut app);
    let mut item = serde_json::to_value(app.store.session("idle")).expect("an entry");
    item["events"] = json!(events);
    item["olderBefore"] = Value::Null;
    app.answers(&[("get_session_by_id", item), ("mark_session_read", Value::Null)]);
    app.open("idle");
    app.stage((784.0, 760.0), |app| {
        let turns = app.transcript("idle").expect("it is open");
        let work: &[Item] = turns.turns.last().map_or(&[], |t| &t.work);
        let rows = work.iter().filter_map(|i| app.draw(Place::Work("idle", &turns, i)));
        let live = app
            .part::<Written>()
            .and_then(|w| app.draw(Place::LiveCall("Write", &w.0)));
        col()
            .key("page")
            .h_full()
            .scroll(ScrollSpec { stick_bottom: false })
            .child(col().children(rows).children(live))
    });
    let mut window = offscreen(app);
    wait(&mut window);
    window
}

fn wait(window: &mut Window) {
    for _ in 0..30 {
        window.frame(1.0 / 60.0);
    }
}

fn shows(window: &Window, words: &str) -> bool {
    let all = window.elements();
    all.iter()
        .any(|e| !e.exiting && e.text.as_deref().is_some_and(|t| t.contains(words)))
}

/// How often the page is drawn while a turn runs: nothing in a row moved.
fn draw_again(window: &mut Window) {
    window.update(|app, _| *app.store.working.entry("busy".into()).or_default() += 1);
    wait(window);
}

fn fold(window: &mut Window, row: &str, open: bool) {
    let row = row.to_string();
    window.update(move |app, _| app.part_mut::<State>().set_open(&row, open));
    wait(window);
}

fn toggle(window: &mut Window, row: &str, file: &str) {
    let (row, path) = (row.to_string(), format!("/r/{file}"));
    window.update(move |app, _| {
        let edit = ui_code::FileEdit {
            path,
            change: "Add".into(),
            unified_diff: None,
        };
        app.part_mut::<State>().toggle(&row, &edit.key());
    });
    wait(window);
}

#[test]
fn a_patch_kept_between_draws_still_opens_and_shuts_its_files() {
    let mut w = window(40);
    fold(&mut w, "e1", true);
    for (row, file) in [("e1", "one.rs"), ("e4", "alone.rs")] {
        let line = format!("{file} line 39");
        assert!(!shows(&w, &line));
        toggle(&mut w, row, file);
        assert!(shows(&w, &line));
        draw_again(&mut w);
        assert!(shows(&w, &line));
        toggle(&mut w, row, file);
        assert!(!shows(&w, &line));
    }
    toggle(&mut w, "e1", "two.rs");
    assert!(shows(&w, "two.rs line 2"));
    fold(&mut w, "e1", false);
    assert!(!shows(&w, "two.rs line 2"));
}

#[test]
fn a_call_being_written_counts_on_as_it_grows() {
    let mut w = window(3);
    let write = |w: &mut Window, lines: usize| {
        let json = format!(
            r#"{{"file_path":"/r/x.rs","content":"{}"#,
            r"let a = 1;\n".repeat(lines)
        );
        w.update(move |app, _| app.part_mut::<Written>().0 = json);
        wait(w);
    };
    for lines in [2, 3, 400] {
        write(&mut w, lines);
        assert!(shows(&w, &format!("+{lines}")), "{lines}");
    }
}

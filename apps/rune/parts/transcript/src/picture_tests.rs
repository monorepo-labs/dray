//! Pictures an agent opens while its turn runs.

use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use rune::{El, Runtime};
use ui_base::dray_core::events::{AgentEventPayload as P, ImageRef};
use ui_base::store::fixture::event_json;
use ui_base::{App, Page, Part, Place, Value, View, fixture, json, offscreen};
use ui_pictures::{Picture, Root, Side, image_row};
use ui_turns::Item;

use crate::Transcript;

const VIEW: (f32, f32) = (860.0, 700.0);
const TALL: &[u8] = include_bytes!("../../../crates/pictures/fixtures/tall.png");

/// Stands in for `parts/tools`, which draws a call and the pictures it came back with.
struct Tools;

impl Part for Tools {
    fn id(&self) -> &'static str {
        "tools"
    }

    fn draw(&self, place: Place, app: &App) -> Option<El> {
        let Place::Work(session, turns, Item::Event(event)) = place else {
            return None;
        };
        let P::ToolCallStarted { call_id, .. } = &event.payload else {
            return None;
        };
        let made = turns.result(call_id).map_or(&[][..], |r| &r.images);
        let made: Vec<_> = made.iter().filter_map(Picture::of).collect();
        let root = Root::of(session, event);
        let pictures = image_row(app, &event.id, root.as_ref(), &made, Side::Returned);
        Some(rune::col().w_full().child(rune::text("Read")).children(pictures))
    }
}

/// The `n`th picture, unlike every other.
fn url(n: usize) -> String {
    format!("data:image/png;n={n};base64,{}", STANDARD.encode(TALL))
}

fn is_drawn(w: &Runtime<App>, n: usize) -> bool {
    ui_pictures::shown(&w.state, &Picture::url(&url(n)).key).image.is_some()
}

struct Turn {
    w: Runtime<App>,
    seq: u64,
}

impl Turn {
    fn new() -> Turn {
        let mut app = App::with_parts(&[&Transcript, &Tools]);
        fixture::world(&mut app);
        let mut item = serde_json::to_value(app.store.session("idle")).expect("an entry");
        let prompt = json!({ "type": "user_message", "text": "Go" });
        item["events"] = json!([event_json("idle", "e0", 0, prompt)]);
        item["olderBefore"] = Value::Null;
        app.answers(&[("get_session_by_id", item), ("mark_session_read", Value::Null)]);
        app.open("idle");
        app.nav.page = Page::Task;
        let busy = json!({ "sessionId": "idle", "status": "in_progress" });
        app.store.event("session_status", &busy);
        app.stage(VIEW, |app| {
            app.draw(Place::View(View::Chat, "idle")).unwrap_or_else(rune::el)
        });
        let mut turn = Turn {
            w: offscreen(app),
            seq: 0,
        };
        turn.wait();
        turn
    }

    /// Longer than the window over the turn takes to slide.
    fn wait(&mut self) {
        for _ in 0..8 {
            self.w.frame(0.1);
        }
    }

    fn hear(&mut self, payload: Value) {
        self.seq += 1;
        let event = event_json("idle", &format!("e{}", self.seq), self.seq, payload);
        self.w
            .update(move |app, tx| app.heard_from("local", "agent_event", event, tx));
        self.wait();
    }

    /// The agent opens picture `n`. Each call has a name of its own, or they would be a group.
    fn read(&mut self, n: usize) {
        let call = format!("c{n}");
        self.hear(
            json!({ "type": "tool_call_started", "callId": call, "name": format!("Read{n}"),
            "toolType": "other", "input": {}, "rawInput": null, "title": null }),
        );
        let image = ImageRef {
            path: None,
            url: Some(url(n)),
            mime_type: None,
        };
        self.hear(json!({ "type": "tool_call_completed", "callId": call,
            "result": { "text": "", "isError": false, "structured": null, "exitCode": null,
                "durationMs": 1, "images": [image] } }));
    }
}

#[test]
fn every_picture_a_running_turn_opens_is_drawn_while_in_view() {
    let mut turn = Turn::new();
    for n in 0..24 {
        turn.read(n);
        assert!(is_drawn(&turn.w, n), "picture {n}, just opened");
    }
}

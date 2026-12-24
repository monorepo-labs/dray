//! How long one very long reply holds the window up as it streams in, for each
//! thing it can be made of: `long-reply [lines] [kind…]`. Nothing is drawn to a
//! screen, so a frame here is all but what the graphics card does with it.

use std::time::Instant;

use ui_base::rune::{self, Runtime};
use ui_base::store::fixture::event_json;
use ui_base::{App, Page, Place, Value, View, fixture, json, snapshot};

const WORDS: &str = "the quick agent reads each file and writes a short note about what it found";
const BLOCK: &str = "m1";

fn line(i: usize) -> String {
    let words: Vec<_> = WORDS.split(' ').skip(i % 7).take(7).collect();
    format!("Line {i} {} with `code_{i}` and **bold {i}** text", words.join(" "))
}

fn text(kind: &str, n: usize) -> String {
    let many = |one: &dyn Fn(usize) -> String| (1..=n).map(one).collect::<Vec<_>>().join("\n");
    match kind {
        "lines" => many(&line),
        "list" => many(&|i| format!("- {}", line(i))),
        "table" => {
            let rows = many(&|i| format!("| {i} | {} | `x{i}` |", line(i)));
            format!("| # | What | Name |\n|---|---|---|\n{rows}")
        }
        "code" => {
            let code = many(&|i| format!("const v{i} = f({i}, \"text\"); // line {i}"));
            format!("```ts\n{code}\n```")
        }
        _ => panic!("no such kind: {kind}"),
    }
}

fn app() -> App {
    let mut app = App::bare();
    app.use_parts(&[&part_transcript::Transcript]);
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
    app
}

struct Bench {
    rt: Runtime<App>,
    seq: u64,
}

impl Bench {
    fn say(&mut self, payload: Value) {
        self.seq += 1;
        let event = event_json("idle", &format!("live{}", self.seq), self.seq, payload);
        self.rt.update(move |app, _| app.store.event("agent_event", &event));
    }

    fn delta(&mut self, kind: &str, more: (&str, Value)) {
        let mut delta = json!({ "type": "delta", "delta": kind, "block": { "messageId": BLOCK, "index": 0 } });
        delta[more.0] = more.1;
        self.say(delta);
    }

    /// One frame, in milliseconds.
    fn frame(&mut self) -> f64 {
        let from = Instant::now();
        self.rt.frame(1.0 / 60.0);
        from.elapsed().as_secs_f64() * 1000.0
    }
}

fn most(all: &[f64]) -> f64 {
    all.iter().copied().fold(0.0, f64::max)
}

fn main() {
    let mut args = std::env::args().skip(1);
    let lines = args.next().map_or(3000, |n| n.parse().expect("how many lines"));
    let kinds: Vec<String> = args.collect();
    let all = ["lines", "list", "table", "code"];
    let kinds = if kinds.is_empty() {
        all.map(String::from).to_vec()
    } else {
        kinds
    };
    for kind in kinds {
        let said = text(&kind, lines);
        let mut b = Bench {
            rt: snapshot::runtime(app(), (860.0, 700.0)),
            seq: 1,
        };
        for _ in 0..5 {
            b.frame();
        }
        b.delta("block_start", ("blockType", json!({ "type": "text" })));
        let (mut frames, mut clicks) = (Vec::new(), Vec::new());
        let letters: Vec<char> = said.chars().collect();
        for (i, piece) in letters.chunks(1000).enumerate() {
            b.delta("text_delta", ("text", piece.iter().collect::<String>().into()));
            let drawn = b.frame();
            // Pressed as a frame begins, it waits that one out and shows in the next.
            if i % 20 == 19 {
                let from = Instant::now();
                b.rt.pointer_down(400.0, 300.0);
                b.rt.pointer_up(400.0, 300.0);
                b.delta("text_delta", ("text", "".into()));
                b.rt.frame(1.0 / 60.0);
                clicks.push(drawn + from.elapsed().as_secs_f64() * 1000.0);
            }
            frames.push(drawn);
        }
        let tail = &frames[frames.len().saturating_sub(10)..];
        let last = tail.iter().sum::<f64>() / tail.len() as f64;
        b.say(json!({ "type": "assistant_text", "text": said, "block": { "messageId": BLOCK, "index": 0 } }));
        let mut landed = vec![b.frame()];
        landed.extend((0..5).map(|_| b.frame()));
        b.say(
            json!({ "type": "turn_completed", "status": "success", "stopReason": "end_turn",
            "finalText": said, "usage": null, "durationMs": 1 }),
        );
        landed.extend((0..5).map(|_| b.frame()));
        println!(
            "{kind:6} {lines} lines: longest frame {:.0}ms (last ten {last:.0}ms), landing {:.0}ms, click {:.0}ms, all {:.1}s",
            most(&frames),
            most(&landed),
            most(&clicks),
            frames.iter().sum::<f64>() / 1000.0,
        );
    }
}

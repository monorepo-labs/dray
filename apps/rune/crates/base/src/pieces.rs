//! A streamed piece of a reply waits for the keys that came with it. Rune draws the
//! window between a change and the key after it, so a key met by a piece had it drawn
//! twice, and came to the screen that much later.

use rune::Tx;
use ui_wire::Event;

use crate::App;

#[derive(Default)]
pub(crate) struct Pieces {
    held: Vec<Event>,
    /// Whether any may wait: never with no window to draw them later.
    on: bool,
    /// The frame whose keys they last waited for.
    after: f64,
}

impl Pieces {
    /// Those of an app with a window.
    pub(crate) fn live() -> Pieces {
        Pieces {
            on: true,
            ..Pieces::default()
        }
    }
}

impl App {
    /// Keeps `event` for the next frame where it can wait, or gives it back.
    pub(crate) fn hold_piece(&mut self, event: Event, tx: &mut Tx) -> Option<Event> {
        let piece = event.name == "agent_event" && event.payload["payload"]["type"] == "delta";
        // One for a chat not held draws nothing, so no frame should come of it.
        let of = event.payload["sessionId"].as_str().filter(|_| piece);
        let drawn = of.is_some_and(|id| self.store.chats.contains_key(id));
        if !drawn || !self.pieces.on || self.out_of_sight() {
            return Some(event);
        }
        // A timer of nothing would run between frames, before a key that is waiting.
        // This is the one ask that has Rune draw a frame without a change to draw.
        if self.pieces.held.is_empty() {
            tx.after_presented(|_: &mut App, _, tx| tx.live_only());
        }
        self.pieces.held.push(event);
        None
    }

    /// Takes in what waited, once the keys of the frame at `clock` have run. True
    /// where there was any.
    pub(crate) fn frame_pieces(&mut self, clock: f64, tx: &mut Tx) -> bool {
        if self.pieces.held.is_empty() {
            return false;
        }
        // Rune asks before the keys, and again after them at the same clock.
        if tx.input_waiting() && self.pieces.after != clock {
            self.pieces.after = clock;
            tx.request_poll();
            return false;
        }
        self.take_pieces(tx)
    }

    /// Takes in what waited, before anything that came after it. True where there was any.
    pub(crate) fn take_pieces(&mut self, tx: &mut Tx) -> bool {
        let held = std::mem::take(&mut self.pieces.held);
        let any = !held.is_empty();
        for Event { server, name, payload } in held {
            self.heard_from(&server, &name, payload, tx);
        }
        any
    }
}

#[cfg(test)]
mod tests {
    use std::cell::Cell;

    use rune::{El, Env, Runtime, el};
    use serde_json::{Value, json};
    use ui_store::fixture::event_json;
    use ui_wire::{LOCAL, Signal};

    use super::*;
    use crate::window::view;

    thread_local! {
        static DRAWN: Cell<usize> = const { Cell::new(0) };
    }

    fn page(app: &App) -> El {
        DRAWN.set(DRAWN.get() + 1);
        el().key(format!("written/{}", written(app).len()))
    }

    fn written(app: &App) -> String {
        let chat = app.store.chats.get("s").and_then(|c| c.streaming.as_ref());
        chat.map(|s| s.text.clone()).unwrap_or_default()
    }

    /// A window on the chat `s`, open and with a reply begun.
    fn writing() -> Runtime<App> {
        let mut app = App::bare();
        app.answers(&[(
            "get_session_by_id",
            json!({ "sessionId": "s", "cwd": "/p", "projectPath": "/p", "events": [] }),
        )]);
        app.open("s");
        app.pieces = Pieces::live();
        app.stage = Some(((400.0, 300.0), page));
        let mut rt = Runtime::new(app, view, (400.0, 300.0), Env::new(true, 1.0));
        rt.poll = Some(crate::window::poll);
        rt.on_key = Some(|app, _, _| {
            app.nav.visit += 1;
            true
        });
        hear(
            &mut rt,
            json!({ "delta": "block_start", "blockType": { "type": "text" } }),
        );
        for _ in 0..3 {
            rt.frame(1.0 / 60.0);
        }
        // With no screen to reach, what the first piece asked for waits for ever.
        rt.core_mut().take_after_presented_inline();
        rt
    }

    fn event(mut payload: Value) -> Signal {
        if payload["type"].is_null() {
            payload["type"] = json!("delta");
            payload["block"] = json!({ "messageId": "m", "index": 0 });
        }
        Signal::Event(Event {
            server: LOCAL.into(),
            name: "agent_event".into(),
            payload: event_json("s", "e", 1, payload),
        })
    }

    /// Whether it had the window drawn again.
    fn heard(rt: &mut Runtime<App>, signal: Signal) -> bool {
        let mut drew = false;
        rt.update_if(|app, tx| {
            drew = app.signal(signal, tx);
            drew
        });
        drew
    }

    fn hear(rt: &mut Runtime<App>, payload: Value) -> bool {
        heard(rt, event(payload))
    }

    fn piece(rt: &mut Runtime<App>, text: &str) {
        let drew = hear(rt, json!({ "delta": "text_delta", "text": text }));
        assert_eq!(drew, rt.state.out_of_sight(), "it waits where it can be seen");
        assert_eq!(
            rt.core().has_pending_after_presented(),
            !drew,
            "for a frame it asked for"
        );
    }

    #[test]
    fn a_key_and_the_piece_that_came_with_it_are_drawn_once() {
        let mut rt = writing();
        let before = (DRAWN.get(), rt.state.nav.visit);
        piece(&mut rt, "a word");
        rt.key(rune::Key::Text("a".into()).into());
        rt.frame(1.0 / 60.0);
        assert_eq!(written(&rt.state), "a word");
        assert_eq!((DRAWN.get(), rt.state.nav.visit), (before.0 + 1, before.1 + 1));
    }

    #[test]
    fn a_piece_alone_is_in_the_next_frame() {
        let mut rt = writing();
        let before = DRAWN.get();
        piece(&mut rt, "one ");
        piece(&mut rt, "two");
        rt.frame(1.0 / 60.0);
        assert_eq!((written(&rt.state).as_str(), DRAWN.get()), ("one two", before + 1));
    }

    #[test]
    fn one_for_a_chat_not_held_still_shows_what_waited() {
        let mut rt = writing();
        piece(&mut rt, "a word");
        let Signal::Event(mut other) = event(json!({ "delta": "text_delta", "text": "b" })) else {
            return;
        };
        other.payload["sessionId"] = json!("elsewhere");
        let drew = heard(&mut rt, Signal::Event(other));
        assert_eq!((written(&rt.state).as_str(), drew), ("a word", true));
    }

    #[test]
    fn nothing_overtakes_a_piece() {
        let mut rt = writing();
        hear(
            &mut rt,
            json!({ "delta": "block_start", "blockType": { "type": "text" } }),
        );
        piece(&mut rt, "a word");
        hear(
            &mut rt,
            json!({ "type": "assistant_text", "text": "a word more", "block": { "messageId": "m", "index": 0 } }),
        );
        assert_eq!(written(&rt.state), "", "what it was a preview of has landed");
        rt.frame(1.0 / 60.0);
        assert_eq!(written(&rt.state), "", "and it does not come back");
    }

    #[test]
    fn a_window_out_of_sight_holds_none() {
        let mut rt = writing();
        rt.update(|app, tx| app.shown(false, tx));
        piece(&mut rt, "a word");
        assert_eq!(written(&rt.state), "a word");
    }
}

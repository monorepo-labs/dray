//! What the page hears of chats nobody has open. Each event is a script the
//! webview compiles and runs, and a bot's tasks stream hundreds a second, so an
//! event only an open chat draws waits here and goes with the others, one
//! script every [`HOLD`]. Nothing is dropped, and each server's events keep
//! their order.

use std::collections::{HashMap, HashSet};
use std::sync::{LazyLock, Mutex};
use std::time::Duration;

use serde_json::{json, Value};

use crate::sink::Sink;

/// Longer saves little more: what is left by then is the page reading them.
const HOLD: Duration = Duration::from_secs(1);

#[derive(Default)]
struct Waiting {
    events: Vec<Value>,
    /// Where each chat's newest event sits in `events`.
    newest: HashMap<String, usize>,
}

#[derive(Default)]
struct Batches {
    /// The chats on screen, by the page's word: none while its window is
    /// hidden, and `None` until it has said, when everything goes at once.
    shown: Option<HashSet<String>>,
    waiting: HashMap<String, Waiting>,
    due: bool,
}

static BATCHES: LazyLock<Mutex<Batches>> = LazyLock::new(Default::default);

fn batches() -> std::sync::MutexGuard<'static, Batches> {
    BATCHES.lock().unwrap_or_else(|e| e.into_inner())
}

/// Which chats are on screen. What waited goes now, so one just opened is whole.
///
/// Not async: Tauri runs these in the order the page sent them, and the last
/// must win. The flush is spawned, since an emit from the main thread runs at
/// once, ahead of events other threads have posted to it.
#[tauri::command]
pub fn set_shown_chats(sink: Sink, session_ids: HashSet<String>) {
    batches().shown = Some(session_ids);
    tauri::async_runtime::spawn(async move { batches().flush(&sink) });
}

/// Hands the page one event of `server`'s, now or with the next batch.
pub fn send(sink: &Sink, server: &str, event: &str, payload: Value) {
    let mut batches = batches();
    // Under the lock, or a batch could overtake the event that sent it on.
    batches.take(sink, server, event, payload);
    if !batches.due && !batches.waiting.is_empty() {
        batches.due = true;
        let sink = sink.clone();
        tokio::spawn(async move {
            tokio::time::sleep(HOLD).await;
            self::batches().flush(&sink);
        });
    }
}

impl Batches {
    fn take(&mut self, sink: &Sink, server: &str, event: &str, payload: Value) {
        let chat = drawn_in_chat(event, &payload);
        if chat.is_some_and(|id| self.shown.as_ref().is_some_and(|shown| !shown.contains(id))) {
            self.waiting.entry(server.to_string()).or_default().push(server, event, payload);
            return;
        }
        // An open chat's stream sends on only what waits of its own, or every
        // word of it would empty the queue.
        let behind = |w: &Waiting| chat.is_none_or(|id| w.newest.contains_key(id));
        if self.waiting.get(server).is_some_and(behind) {
            let before = self.waiting.remove(server).unwrap_or_default();
            let _ = sink.emit("server_events", before.events);
        }
        let _ = sink.emit("server_event", frame(server, event, payload));
    }

    fn flush(&mut self, sink: &Sink) {
        self.due = false;
        let events: Vec<Value> = self.waiting.drain().flat_map(|(_, w)| w.events).collect();
        if !events.is_empty() {
            let _ = sink.emit("server_events", events);
        }
    }
}

/// The chat an event belongs to, where only that chat, open, draws it. Every
/// other kind moves something outside the transcript: a card, a row, a count.
fn drawn_in_chat<'a>(event: &str, payload: &'a Value) -> Option<&'a str> {
    const KINDS: [&str; 7] = [
        "delta",
        "usage_update",
        "model_request_started",
        "assistant_text",
        "reasoning",
        "tool_call_started",
        "tool_call_completed",
    ];
    let kind = payload["payload"]["type"].as_str()?;
    (event == "agent_event" && KINDS.contains(&kind)).then(|| payload["sessionId"].as_str())?
}

fn frame(server: &str, event: &str, payload: Value) -> Value {
    json!({ "server": server, "event": event, "payload": payload })
}

impl Waiting {
    /// Streamed words that follow each other join, being most of what waits.
    fn push(&mut self, server: &str, event: &str, payload: Value) {
        let id = payload["sessionId"].as_str().unwrap_or_default();
        let before = self.newest.get(id).and_then(|at| self.events.get_mut(*at));
        if before.is_some_and(|b| join(&mut b["payload"]["payload"], &payload["payload"])) {
            return;
        }
        self.newest.insert(id.to_string(), self.events.len());
        self.events.push(frame(server, event, payload));
    }
}

/// Adds `next`'s words to `before` where both are pieces of one block.
fn join(before: &mut Value, next: &Value) -> bool {
    let words = match next["delta"].as_str() {
        Some("text_delta") => "text",
        Some("input_delta") => "partialJson",
        _ => return false,
    };
    if before["delta"] != next["delta"] || before["block"] != next["block"] {
        return false;
    }
    let (Some(Value::String(held)), Some(more)) = (before.get_mut(words), next[words].as_str()) else {
        return false;
    };
    held.push_str(more);
    true
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Arc;

    type Sent = Arc<Mutex<Vec<(String, Value)>>>;

    fn heard() -> (Sink, Sent) {
        let sent = Sent::default();
        let into = sent.clone();
        (Sink::new(move |event, payload| into.lock().unwrap().push((event.into(), payload))), sent)
    }

    fn event(session: &str, payload: Value) -> Value {
        json!({ "sessionId": session, "payload": payload })
    }

    fn words(session: &str, index: u32, text: &str) -> Value {
        event(session, json!({ "type": "delta", "delta": "text_delta", "block": { "messageId": "m", "index": index }, "text": text }))
    }

    fn showing(ids: &[&str]) -> Batches {
        Batches { shown: Some(ids.iter().map(|id| id.to_string()).collect()), ..Default::default() }
    }

    #[test]
    fn words_nobody_reads_go_together_and_joined() {
        let (sink, sent) = heard();
        let mut batches = showing(&["open"]);
        batches.take(&sink, "vps", "agent_event", words("a", 0, "one "));
        batches.take(&sink, "vps", "agent_event", words("b", 0, "other"));
        batches.take(&sink, "vps", "agent_event", words("a", 0, "two"));
        batches.take(&sink, "vps", "agent_event", words("a", 1, "next block"));
        assert!(sent.lock().unwrap().is_empty());
        batches.flush(&sink);
        batches.flush(&sink);
        let sent = sent.lock().unwrap();
        assert_eq!(sent.len(), 1);
        assert_eq!(sent[0].0, "server_events");
        let texts: Vec<_> = sent[0].1.as_array().unwrap().iter().map(|e| e["payload"]["payload"]["text"].as_str().unwrap()).collect();
        assert_eq!(texts, ["one two", "other", "next block"]);
    }

    #[test]
    fn an_open_chat_waits_for_nothing() {
        let (sink, sent) = heard();
        let mut batches = showing(&["open"]);
        batches.take(&sink, "vps", "agent_event", words("open", 0, "hi"));
        Batches::default().take(&sink, "vps", "agent_event", words("a", 0, "before the page has said"));
        assert_eq!(sent.lock().unwrap().iter().filter(|(e, _)| e == "server_event").count(), 2);
    }

    /// An open chat's stream leaves the others waiting, but never overtakes its
    /// own events from before it was opened.
    #[test]
    fn an_open_chat_sends_on_only_its_own() {
        let (sink, sent) = heard();
        let mut batches = showing(&["open"]);
        batches.take(&sink, "vps", "agent_event", words("a", 0, "waits"));
        batches.take(&sink, "vps", "agent_event", words("open", 0, "hi"));
        assert_eq!(sent.lock().unwrap().len(), 1);
        batches.shown = Some(HashSet::from(["a".to_string()]));
        batches.take(&sink, "vps", "agent_event", words("a", 0, "now"));
        let names: Vec<_> = sent.lock().unwrap().iter().map(|(e, _)| e.clone()).collect();
        assert_eq!(names, ["server_event", "server_events", "server_event"]);
    }

    /// A card, a status or anything else outside the chat goes at once, after
    /// what its own server said before it.
    #[test]
    fn nothing_overtakes_what_came_before_it() {
        let (sink, sent) = heard();
        let mut batches = showing(&[]);
        batches.take(&sink, "vps", "agent_event", event("a", json!({ "type": "model_request_started" })));
        batches.take(&sink, "other", "agent_event", words("b", 0, "still waiting"));
        batches.take(&sink, "vps", "session_status", json!({ "sessionId": "a", "status": "completed" }));
        batches.take(&sink, "vps", "agent_event", event("a", json!({ "type": "permission_requested" })));
        let names: Vec<_> = sent.lock().unwrap().iter().map(|(e, _)| e.clone()).collect();
        assert_eq!(names, ["server_events", "server_event", "server_event"]);
        batches.flush(&sink);
        assert_eq!(sent.lock().unwrap().last().unwrap().1[0]["server"], "other");
    }
}

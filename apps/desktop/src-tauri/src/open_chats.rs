//! What only an open chat draws, for a client that says which chats those are
//! (`set_open_chats`): it is sent none of it for the rest. Such an event is in
//! no log and nothing but an open transcript reads it, so leaving it out costs
//! the client nothing, until it opens the chat. Then [`Tails`] gives back what
//! it missed. See SERVE-PLAN.md.

use std::collections::HashMap;

use serde_json::{json, Value};

/// The chat an event belongs to, where only that chat, open, draws it. A kind
/// that is logged, or that moves anything outside the transcript, never
/// belongs here.
pub fn drawn_only_open<'a>(event: &str, payload: &'a Value) -> Option<&'a str> {
    let kind = payload["payload"]["type"].as_str()?;
    (event == "agent_event" && matches!(kind, "delta" | "usage_update" | "model_request_started"))
        .then(|| payload["sessionId"].as_str())?
}

/// Each running turn's last events of that kind: the few that, sent again in
/// this order, leave a client drawing what one that heard them all draws. The
/// open block is one opening and one delta holding all its text so far.
///
/// Rules are the frontend's own (`useSessions.ts`), and a finished turn has
/// none, since its `turn_completed` reaches every client.
#[derive(Default)]
pub struct Tails(HashMap<String, Vec<Value>>);

impl Tails {
    pub fn note(&mut self, event: &str, payload: &Value) {
        let Some(session) = payload["sessionId"].as_str() else { return };
        let ends = match event {
            "session_status" => payload["status"] != "in_progress",
            crate::orchestration::SESSION_DELETED => true,
            // A subagent's stream is not the chat's own, and draws no preview.
            "agent_event" if payload["subagent"].is_null() => payload["payload"]["type"] == "turn_completed",
            _ => return,
        };
        if ends {
            self.0.remove(session);
            return;
        }
        if event != "agent_event" {
            return;
        }
        let body = &payload["payload"];
        match body["type"].as_str().unwrap_or_default() {
            "model_request_started" => {
                let tail = self.0.entry(session.to_string()).or_default();
                tail.retain(|e| !is(e, "model_request_started") && !is(e, "usage_update"));
                tail.push(payload.clone());
            }
            // The one reading of it a transcript draws: how much a thinking
            // block has thought.
            "usage_update" if body["reasoningTokens"].is_number() => {
                let tail = self.0.entry(session.to_string()).or_default();
                tail.retain(|e| !is(e, "usage_update"));
                tail.push(payload.clone());
            }
            "delta" => self.delta(session, payload),
            // A committed event replaces its preview, a line before the
            // `block_stop` that says so.
            "assistant_text" | "reasoning" => {
                self.close(session, |open| !body["block"].is_null() && open["block"]["index"] == body["block"]["index"]);
            }
            "tool_call_started" => self.close(session, |open| open["blockType"]["id"] == body["callId"]),
            // Sets the wait itself, and an older block's opening would clear it.
            "user_message" => {
                if let Some(tail) = self.0.get_mut(session).filter(|t| opening(t).is_none()) {
                    tail.retain(|e| is_delta(e, "block_stop"));
                }
            }
            _ => {}
        }
    }

    fn delta(&mut self, session: &str, payload: &Value) {
        let body = &payload["payload"];
        match body["delta"].as_str().unwrap_or_default() {
            "block_start" => {
                let tail = self.0.entry(session.to_string()).or_default();
                // fx waits through a block's opening, so the wait stays behind it.
                tail.retain(|e| is(e, "model_request_started"));
                tail.push(payload.clone());
            }
            "text_delta" | "input_delta" => {
                let Some(tail) = self.0.get_mut(session) else { return };
                if !opening(tail).is_some_and(|open| open["payload"]["block"] == body["block"]) {
                    return;
                }
                if !tail.iter_mut().rev().any(|e| join(&mut e["payload"], body)) {
                    tail.push(payload.clone());
                }
            }
            "block_stop" => self.close(session, |_| true),
            _ => {}
        }
    }

    /// Closes the open block where `closes` says so of its opening. What is left
    /// still takes a preview down, for a client that saw it open and no more.
    fn close(&mut self, session: &str, closes: impl Fn(&Value) -> bool) {
        let Some(tail) = self.0.get_mut(session) else { return };
        let Some(open) = opening(tail).filter(|open| closes(&open["payload"])) else { return };
        let mut stop = open.clone();
        stop["payload"] = json!({ "type": "delta", "delta": "block_stop", "block": open["payload"]["block"] });
        tail.retain(|e| !is_delta(e, "text_delta") && !is_delta(e, "input_delta"));
        tail.push(stop);
    }

    /// What to send a client that has just opened `session`, oldest first.
    pub fn of(&self, session: &str) -> &[Value] {
        self.0.get(session).map_or(&[], Vec::as_slice)
    }
}

fn is(event: &Value, kind: &str) -> bool {
    event["payload"]["type"] == kind
}

fn is_delta(event: &Value, delta: &str) -> bool {
    event["payload"]["delta"] == delta
}

/// The opening of the block still being written.
fn opening(tail: &[Value]) -> Option<&Value> {
    let stopped = tail.iter().any(|e| is_delta(e, "block_stop"));
    tail.iter().find(|e| !stopped && is_delta(e, "block_start"))
}

/// Adds `next`'s words to `before` where both are pieces of one block.
pub fn join(before: &mut Value, next: &Value) -> bool {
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

    fn event(payload: Value) -> Value {
        json!({ "id": "e", "sessionId": "s", "harness": "claude_code", "seq": 0, "subagent": null, "payload": payload })
    }

    fn block(index: u32) -> Value {
        json!({ "messageId": "m", "index": index })
    }

    fn start(index: u32, kind: Value) -> Value {
        event(json!({ "type": "delta", "delta": "block_start", "block": block(index), "blockType": kind }))
    }

    fn text() -> Value {
        json!({ "type": "text" })
    }

    fn words(index: u32, text: &str) -> Value {
        event(json!({ "type": "delta", "delta": "text_delta", "block": block(index), "text": text }))
    }

    fn stop(index: u32) -> Value {
        event(json!({ "type": "delta", "delta": "block_stop", "block": block(index) }))
    }

    fn request() -> Value {
        event(json!({ "type": "model_request_started" }))
    }

    /// The tail after `events`, each named by its delta or its type, words by
    /// their text.
    fn after(events: &[Value]) -> Vec<String> {
        let mut tails = Tails::default();
        for e in events {
            tails.note("agent_event", e);
        }
        named(&tails)
    }

    fn named(tails: &Tails) -> Vec<String> {
        let name = |e: &Value| {
            let body = &e["payload"];
            let words = body["text"].as_str().or(body["partialJson"].as_str()).map(|w| format!("\"{w}\""));
            words.unwrap_or_else(|| body["delta"].as_str().or(body["type"].as_str()).unwrap().to_string())
        };
        tails.of("s").iter().map(name).collect()
    }

    #[test]
    fn an_open_block_is_its_opening_and_all_its_text() {
        let thought = |tokens: Value| event(json!({ "type": "usage_update", "reasoningTokens": tokens }));
        let events = [
            request(),
            start(0, json!({ "type": "thinking" })),
            words(0, "hm "),
            thought(json!(12)),
            words(0, "so"),
            thought(json!(40)),
            thought(Value::Null),
        ];
        assert_eq!(after(&events), ["model_request_started", "block_start", "\"hm so\"", "usage_update"]);
        assert_eq!(after(&[start(0, text()), words(0, "old"), stop(0), start(1, text()), words(1, "new")]), [
            "block_start", "\"new\""
        ]);
        // Heard from halfway, as by a server started mid-block.
        assert!(after(&[words(3, "no opening")]).is_empty());
        assert_eq!(after(&[start(0, text()), words(1, "another block's")]), ["block_start"]);
    }

    /// Between the committed event and its `block_stop` the text is in the log:
    /// drawn as a preview too, it would be on screen twice.
    #[test]
    fn a_committed_block_leaves_no_words() {
        let open = [start(1, text()), words(1, "reply")];
        let said = |index: u32| event(json!({ "type": "assistant_text", "block": block(index), "text": "reply" }));
        assert_eq!(after(&[&open[..], &[said(1)]].concat()), ["block_start", "block_stop"]);
        assert_eq!(after(&[&open[..], &[said(1), stop(1)]].concat()), ["block_start", "block_stop"]);
        assert_eq!(after(&[&open[..], &[said(0)]].concat()), ["block_start", "\"reply\""], "another block's");
        let unplaced = event(json!({ "type": "assistant_text", "block": null, "text": "x" }));
        assert_eq!(after(&[&open[..], &[unplaced]].concat()), ["block_start", "\"reply\""]);

        let tool = start(0, json!({ "type": "tool_use", "id": "t1", "name": "Write" }));
        let arguments = event(json!({ "type": "delta", "delta": "input_delta", "block": block(0), "partialJson": "{" }));
        let call = |id: &str| event(json!({ "type": "tool_call_started", "callId": id }));
        assert_eq!(after(&[tool.clone(), arguments.clone(), call("t1")]), ["block_start", "block_stop"]);
        assert_eq!(after(&[tool, arguments, call("t0")]), ["block_start", "\"{\""]);
    }

    #[test]
    fn a_wait_outlives_the_block_before_it() {
        let closed = [start(0, text()), stop(0)];
        assert_eq!(after(&[&closed[..], &[request(), request()]].concat()), [
            "block_start", "block_stop", "model_request_started"
        ]);
        let prompt = event(json!({ "type": "user_message", "text": "next" }));
        assert_eq!(after(&[&closed[..], &[prompt]].concat()), ["block_stop"]);
    }

    #[test]
    fn a_turn_that_ended_leaves_nothing() {
        let open = [start(0, text()), words(0, "cut")];
        assert!(after(&[&open[..], &[event(json!({ "type": "turn_completed" }))]].concat()).is_empty());
        let mut tails = Tails::default();
        for e in &open {
            tails.note("agent_event", e);
        }
        tails.note("session_status", &json!({ "sessionId": "s", "status": "in_progress" }));
        let mut child = event(json!({ "type": "turn_completed" }));
        child["subagent"] = json!({ "id": "a" });
        tails.note("agent_event", &child);
        assert_eq!(named(&tails), ["block_start", "\"cut\""]);
        tails.note("session_status", &json!({ "sessionId": "s", "status": "idle" }));
        assert!(tails.0.is_empty());
    }

    #[test]
    fn only_what_no_log_holds_is_left_out() {
        let kind = |name: &str| event(json!({ "type": name }));
        for name in ["delta", "usage_update", "model_request_started"] {
            assert_eq!(drawn_only_open("agent_event", &kind(name)), Some("s"), "{name}");
        }
        for name in ["assistant_text", "tool_call_started", "permission_requested", "questions_asked", "turn_completed", "repo_changed", "api_retry"] {
            assert_eq!(drawn_only_open("agent_event", &kind(name)), None, "{name}");
        }
        assert_eq!(drawn_only_open("session_status", &json!({ "sessionId": "s", "payload": { "type": "delta" } })), None);
    }
}

use std::sync::Arc;

use serde_json::{Value, json};
use ui_base::store::fixture::event_json;

use super::*;

fn log(payloads: &[Value]) -> Vec<Event> {
    let one = |(i, p): (usize, &Value)| {
        let e = event_json("s", &format!("e{i}"), i as u64, p.clone());
        Arc::new(serde_json::from_value(e).expect("an event"))
    };
    payloads.iter().enumerate().map(one).collect()
}

fn call(id: &str, command: &str) -> Value {
    json!({ "type": "tool_call_started", "callId": id, "name": "Bash", "toolType": "shell",
        "input": { "command": command }, "rawInput": null, "title": null })
}

fn done(id: &str) -> Value {
    json!({ "type": "tool_call_completed", "callId": id, "result": { "text": "", "isError": false } })
}

fn asked() -> Value {
    json!({ "type": "user_message", "text": "Look at it." })
}

#[test]
fn it_names_the_newest_call_still_out() {
    let calls = [asked(), call("a", "ls"), call("b", "cargo test"), done("b")];
    assert_eq!(current_tool(&log(&calls[..3])).as_deref(), Some("Bash cargo test"));
    assert_eq!(current_tool(&log(&calls)).as_deref(), Some("Bash ls"));
}

#[test]
fn a_call_left_open_by_an_earlier_turn_is_not_running() {
    assert_eq!(current_tool(&log(&[asked(), call("a", "ls"), asked()])), None);
    assert_eq!(current_tool(&log(&[asked(), call("a", "ls"), done("a")])), None);
}

#[test]
fn a_call_being_composed_says_what_it_can() {
    assert_eq!(composing("Write", "{\"file_pa"), tools::streaming_label("Write"));
    let open = composing("Write", "{\"file_path\": \"/a/b.rs\", \"content\": \"one\\ntwo\\n");
    assert!(open.contains("b.rs +"), "{open}");
}

#[test]
fn a_retry_counts_and_says_why_or_uses_the_agents_own_words() {
    let of = |attempt, max_retries, message: Option<&str>| Retry {
        attempt,
        max_retries,
        status: Some(529),
        reason: Some("overloaded".into()),
        message: message.map(String::from),
    };
    assert_eq!(retry(&of(2, 10, None)), "Retrying — attempt 2 of 10 (529 overloaded)");
    assert_eq!(retry(&of(2, 0, None)), "Retrying — attempt 2 (529 overloaded)");
    assert_eq!(retry(&of(0, 0, Some("Gateway error"))), "Gateway error");
}

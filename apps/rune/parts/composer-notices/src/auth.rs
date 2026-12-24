//! `lib/auth.ts`.

use std::sync::Arc;

use ui_base::dray_core::events::{AgentEvent, AgentEventPayload as P};

/// The turn that died for want of a login, if the session stands there now.
///
/// Only the newest turn counts: any turn since means the login works, so
/// nothing has to say when it does.
pub fn failed_turn(events: &[Arc<AgentEvent>]) -> Option<&str> {
    events.iter().rev().find_map(|e| match &e.payload {
        P::TurnCompleted { auth_failed, .. } => Some(auth_failed.then_some(e.id.as_str())),
        _ => None,
    })?
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::{Value, json};
    use ui_base::store::fixture::event_json;

    fn event(id: &str, payload: Value) -> Arc<AgentEvent> {
        let event: AgentEvent = serde_json::from_value(event_json("s", id, 0, payload)).expect("an event");
        Arc::new(event)
    }

    fn turn(id: &str, failed: bool) -> Arc<AgentEvent> {
        let status = if failed { "error" } else { "success" };
        event(
            id,
            json!({ "type": "turn_completed", "status": status, "stopReason": null, "authFailed": failed,
                    "finalText": null, "usage": null, "durationMs": null, "head": null }),
        )
    }

    fn message(id: &str) -> Arc<AgentEvent> {
        event(id, json!({ "type": "assistant_text", "text": "hi", "block": null }))
    }

    #[test]
    fn names_the_failing_turn_by_its_own_id() {
        assert_eq!(failed_turn(&[turn("a", true)]), Some("a"));
    }

    #[test]
    fn answers_none_for_a_session_that_never_failed() {
        assert_eq!(failed_turn(&[turn("a", false)]), None);
        assert_eq!(failed_turn(&[]), None);
    }

    #[test]
    fn forgets_a_failure_once_any_later_turn_completes() {
        assert_eq!(failed_turn(&[turn("a", true), turn("b", false)]), None);
    }

    #[test]
    fn raises_again_when_a_later_turn_fails_under_a_new_id() {
        let events = [turn("a", true), turn("b", false), turn("c", true)];
        assert_eq!(failed_turn(&events), Some("c"));
    }

    #[test]
    fn looks_past_events_that_are_not_turn_endings() {
        assert_eq!(failed_turn(&[turn("a", true), message("m")]), Some("a"));
    }
}

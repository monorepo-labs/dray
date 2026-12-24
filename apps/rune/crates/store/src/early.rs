//! Events for a session whose transcript is not held yet, kept until it is.
//!
//! A card is never written to the log, so for one raised before its transcript
//! landed this is the only copy. Reading is not taking: the hold goes only once
//! the transcript that takes it is in place.

use dray_core::events::{AgentEvent, AgentEventPayload as P};

const MAX_EVENTS: usize = 200;
/// A send that failed leaves a hold under an id nothing will ever claim.
const MAX_SESSIONS: usize = 32;

#[derive(Debug, Default)]
pub struct Early(Vec<(String, Vec<AgentEvent>)>);

impl Early {
    pub fn hold(&mut self, event: AgentEvent) {
        let at = self.0.iter().position(|(id, _)| *id == event.session_id);
        let at = at.unwrap_or_else(|| {
            self.0.push((event.session_id.clone(), Vec::new()));
            self.0.len() - 1
        });
        let held = &mut self.0[at].1;
        match held.iter_mut().find(|e| e.id == event.id) {
            Some(same) => *same = event,
            None => held.push(event),
        }
        if held.len() > MAX_EVENTS {
            held.remove(0);
        }
        if self.0.len() > MAX_SESSIONS {
            self.0.remove(0);
        }
    }

    /// What is held for a session, oldest first.
    pub fn of(&self, session: &str) -> &[AgentEvent] {
        self.0
            .iter()
            .find(|(id, _)| id == session)
            .map_or(&[], |(_, held)| held)
    }

    pub fn forget(&mut self, session: &str) {
        self.0.retain(|(id, _)| id != session);
    }

    /// Lets go of the sessions `ours` names, their server having opened a new
    /// connection: what the old one never delivered is missing after these.
    pub fn stale(&mut self, ours: impl Fn(&str) -> bool) {
        self.0.retain(|(id, _)| !ours(id));
    }
}

/// A card only the child that raised it can answer.
pub fn is_ask(event: &AgentEvent) -> bool {
    matches!(event.payload, P::PermissionRequested { .. } | P::QuestionsAsked { .. })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fixture::event_json;
    use serde_json::json;

    fn event(id: &str, session: &str) -> AgentEvent {
        let said = json!({ "type": "user_message", "text": "hi" });
        serde_json::from_value(event_json(session, id, 0, said)).unwrap()
    }

    fn ids(early: &Early, session: &str) -> Vec<String> {
        early.of(session).iter().map(|e| e.id.clone()).collect()
    }

    #[test]
    fn what_arrives_early_is_held_once_and_reading_does_not_take_it() {
        let mut early = Early::default();
        early.hold(event("e1", "s"));
        early.hold(event("e1", "s"));
        assert_eq!(ids(&early, "s"), ["e1"]);
        assert_eq!(ids(&early, "s"), ["e1"]);
        early.hold(event("e2", "s"));
        assert_eq!(ids(&early, "s"), ["e1", "e2"]);
        assert!(early.of("other").is_empty());
        early.forget("s");
        assert!(early.of("s").is_empty());
    }

    #[test]
    fn one_sessions_hold_is_capped_oldest_out_first() {
        let mut early = Early::default();
        (0..205).for_each(|i| early.hold(event(&format!("e{i}"), "s")));
        let held = ids(&early, "s");
        assert_eq!((held.len(), held[0].as_str(), held[199].as_str()), (200, "e5", "e204"));
    }

    #[test]
    fn so_is_how_many_sessions_are_held() {
        let mut early = Early::default();
        (0..40).for_each(|i| early.hold(event("e", &format!("s{i}"))));
        assert!(early.of("s0").is_empty());
        assert_eq!(early.of("s39").len(), 1);
    }

    #[test]
    fn a_new_connection_drops_what_its_server_held() {
        let mut early = Early::default();
        early.hold(event("e1", "s"));
        early.hold(event("e2", "other"));
        early.stale(|id| id == "s");
        assert!(early.of("s").is_empty());
        assert_eq!(early.of("other").len(), 1);
    }
}

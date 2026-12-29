//! What the agents asked and nobody has answered (`lib/questions.ts`), by
//! session. Nothing is ever merged: a connect's `live_state` carries the whole
//! list, `questions_changed` one session's, and each replaces what it covers.

use std::collections::HashMap;

pub use dray_core::questions::{OpenQuestion, QuestionSource};
use serde_json::Value;

use crate::read;

#[derive(Default)]
pub struct Questions(HashMap<String, Vec<OpenQuestion>>);

impl Questions {
    /// A server's whole list, for the sessions that are `its`. One too old to
    /// keep questions sends none.
    pub(crate) fn connected(&mut self, all: &Value, its: impl Fn(&str) -> bool) {
        self.0.retain(|id, _| !its(id));
        for question in asked(all) {
            self.0.entry(question.session_id.clone()).or_default().push(question);
        }
    }

    pub(crate) fn changed(&mut self, session: &str, now: &Value) {
        self.0.insert(session.into(), asked(now).collect());
    }

    pub(crate) fn forget(&mut self, session: &str) {
        self.0.remove(session);
    }

    /// A session's, in the order the server keeps them.
    pub fn of(&self, session: &str) -> &[OpenQuestion] {
        self.0.get(session).map_or(&[], Vec::as_slice)
    }

    /// Takes one off, ahead of the server saying so.
    pub fn dismiss(&mut self, session: &str, id: &str) {
        if let Some(held) = self.0.get_mut(session) {
            held.retain(|q| q.id != id);
        }
    }
}

fn asked(list: &Value) -> impl Iterator<Item = OpenQuestion> + '_ {
    let list = list.as_array().into_iter().flatten();
    list.filter_map(|q| read("an open question", q.clone()))
}

/// Those the "Waiting on you" card shows, newest first. While the session is
/// `asking` through a question card, that card answers its own.
pub fn card_questions(questions: &[OpenQuestion], asking: bool) -> Vec<&OpenQuestion> {
    let mut shown: Vec<_> = questions
        .iter()
        .filter(|q| !(asking && q.request_id.as_ref().is_some_and(|r| !r.is_empty())))
        .collect();
    shown.sort_by(|a, b| b.asked_at.cmp(&a.asked_at));
    shown
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;
    use crate::Store;

    fn q(id: &str, at: &str, request: Option<&str>) -> Value {
        let source = if request.is_some() { "tool" } else { "filed" };
        json!({
            "id": id, "sessionId": "s", "text": id, "requestId": request, "source": source,
            "askedAt": format!("2026-12-09T{at}:00:00Z"),
        })
    }

    fn shown(store: &Store, asking: bool) -> Vec<&str> {
        let all = card_questions(store.questions.of("s"), asking);
        all.into_iter().map(|q| q.id.as_str()).collect()
    }

    #[test]
    fn puts_the_newest_first() {
        let mut store = Store::default();
        let questions = json!([q("old", "08", None), q("new", "09", None)]);
        store.event("live_state", &json!({ "questions": questions }));
        assert_eq!(shown(&store, false), ["new", "old"]);
    }

    #[test]
    fn leaves_a_tools_questions_to_its_card_while_the_session_is_behind_one() {
        let mut store = Store::default();
        let questions = json!([q("filed", "08", None), q("tool", "09", Some("req"))]);
        store.event(
            "questions_changed",
            &json!({ "sessionId": "s", "questions": questions }),
        );
        assert_eq!(shown(&store, true), ["filed"]);
        assert_eq!(shown(&store, false), ["tool", "filed"]);
    }

    #[test]
    fn each_answer_replaces_the_last() {
        let mut store = Store::default();
        store.event(
            "live_state",
            &json!({ "questions": [q("a", "08", None), q("b", "09", None)] }),
        );
        store.questions.dismiss("s", "b");
        assert_eq!(shown(&store, false), ["a"]);
        let now = json!({ "sessionId": "s", "questions": [q("c", "10", None)] });
        store.event("questions_changed", &now);
        assert_eq!(shown(&store, false), ["c"]);
        store.event("live_state", &json!({}));
        assert!(shown(&store, false).is_empty());
    }
}

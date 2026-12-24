//! The reader's own prompt, drawn before the server has answered for it: a send
//! can wait seconds on a worktree, a spawn or a resume.

use std::collections::{HashMap, VecDeque};
use std::sync::Arc;

use dray_core::events::{AgentEvent, AgentEventPayload as P, ImageRef};

const PREFIX: &str = "provisional:";

/// Pictures carried over to a real prompt. Each can be megabytes, and only a
/// just-sent row gains from one.
const CARRIED_MAX: usize = 12;

pub type Events = Vec<Arc<AgentEvent>>;

pub fn is_provisional(event: &AgentEvent) -> bool {
    event.id.starts_with(PREFIX)
}

/// One per send, never one per session: a second prompt can go out while the
/// first is still waiting.
pub fn provisional_id() -> String {
    format!("{PREFIX}{}", uuid::Uuid::new_v4())
}

/// Past every main-thread event held. A subagent numbers its own from 0, so its
/// `seq` says nothing here.
pub fn next_main_seq(events: &[Arc<AgentEvent>]) -> u64 {
    let main = events.iter().filter(|e| e.subagent.is_none());
    main.map(|e| e.seq + 1).max().unwrap_or(0)
}

/// Whether `pending` is the provisional row of the real prompt `real`, by its
/// text, which a logged prompt can carry its attachments' mentions beside.
pub fn provisional_of(pending: &AgentEvent, real: &AgentEvent) -> bool {
    match (&pending.payload, &real.payload) {
        (P::UserMessage { text, .. }, P::UserMessage { text: whole, .. }) => {
            is_provisional(pending) && !text.is_empty() && whole.contains(text.as_str())
        }
        _ => false,
    }
}

/// Takes out the row the real prompt `by` replaces: its own, else the oldest,
/// since prompts are delivered in the order they were sent. Never all of them:
/// the others still wait on sends of their own.
pub fn retire(events: &mut Events, by: &AgentEvent) -> Option<Arc<AgentEvent>> {
    let own = events.iter().position(|e| provisional_of(e, by));
    let at = own.or_else(|| events.iter().position(|e| is_provisional(e)))?;
    Some(events.remove(at))
}

/// What a real prompt took from the provisional one it replaced.
#[derive(Clone, Debug, Default)]
pub struct Handover {
    /// Real prompt's id → the row it is drawn under.
    rows: HashMap<String, String>,
    /// Archived path → the `data:` URL the composer already drew it from, oldest first.
    carried: VecDeque<(String, String)>,
}

impl Handover {
    /// The key a prompt's row is drawn under. On its own id the row would be a
    /// new one the moment the real prompt landed, its pictures blank again.
    pub fn row_id<'a>(&'a self, event: &'a AgentEvent) -> &'a str {
        self.rows.get(&event.id).unwrap_or(&event.id)
    }

    /// The real prompt `to` takes over `from`'s row and pictures.
    pub fn take_over(&mut self, from: &AgentEvent, to: &AgentEvent) {
        self.rows.insert(to.id.clone(), from.id.clone());
        if let P::UserMessage { images, .. } = &from.payload {
            self.carry(images, to);
        }
    }

    /// Lets the real prompt's archived pictures draw from bytes already held.
    /// Paired by place: a count that differs says the two are not one send.
    pub fn carry(&mut self, from: &[ImageRef], to: &AgentEvent) {
        let P::UserMessage { images, .. } = &to.payload else {
            return;
        };
        if from.len() != images.len() {
            return;
        }
        for (held, image) in from.iter().zip(images) {
            let url = held.url.as_deref().filter(|u| u.starts_with("data:"));
            if let (Some(path), Some(url)) = (&image.path, url) {
                self.carried.retain(|(p, _)| p != path);
                self.carried.push_back((path.clone(), url.into()));
            }
        }
        while self.carried.len() > CARRIED_MAX {
            self.carried.pop_front();
        }
    }

    /// The picture already held for an archived attachment.
    pub fn preview(&self, path: &str) -> Option<&str> {
        self.carried
            .iter()
            .find(|(p, _)| p == path)
            .map(|(_, url)| url.as_str())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fixture::event_json;
    use serde_json::{Value, json};

    fn with(id: &str, seq: u64, subagent: Value, payload: Value) -> AgentEvent {
        let mut event = event_json("s", id, seq, payload);
        event["subagent"] = subagent;
        serde_json::from_value(event).unwrap()
    }

    fn said(id: &str, seq: u64, text: &str) -> AgentEvent {
        with(id, seq, Value::Null, json!({ "type": "user_message", "text": text }))
    }

    fn event(id: &str, seq: u64) -> AgentEvent {
        said(id, seq, "hi")
    }

    fn sub(id: &str, seq: u64) -> AgentEvent {
        let payload = json!({ "type": "user_message", "text": "hi" });
        with(id, seq, json!({ "id": "task-1", "label": null }), payload)
    }

    fn held(events: Vec<AgentEvent>) -> Events {
        events.into_iter().map(Arc::new).collect()
    }

    /// What is left once `by` has retired its row.
    fn left(events: Vec<AgentEvent>, by: AgentEvent) -> Vec<String> {
        let mut events = held(events);
        retire(&mut events, &by);
        events.iter().map(|e| e.id.clone()).collect()
    }

    #[test]
    fn the_next_seq_is_past_the_main_threads_alone() {
        assert_eq!(next_main_seq(&[]), 0, "a session with no events");
        assert_eq!(next_main_seq(&held(vec![event("a", 40), event("b", 41)])), 42);
        assert_eq!(
            next_main_seq(&held(vec![event("a", 41), sub("t", 1)])),
            42,
            "a subagent's appended last"
        );
        assert_eq!(next_main_seq(&held(vec![event("a", 5), sub("t", 900)])), 6);
    }

    #[test]
    fn a_real_prompt_takes_the_first_provisional_and_leaves_the_rest() {
        let events = vec![event("real", 1), event("provisional:a", 2), event("provisional:b", 3)];
        assert_eq!(left(events, said("new", 4, "other")), ["real", "provisional:b"]);
        assert_eq!(left(vec![event("real", 1)], event("new", 2)), ["real"], "none to take");
    }

    #[test]
    fn a_real_prompt_is_handed_the_provisional_ones_row() {
        let mut rows = Handover::default();
        let real = event("real-row", 4);
        rows.take_over(&event("provisional:row", 4), &real);
        assert_eq!(rows.row_id(&real), "provisional:row");
        assert_eq!(rows.row_id(&event("other", 5)), "other");
    }

    #[test]
    fn a_real_prompt_takes_its_own_row_where_an_older_one_is_pending() {
        let events = || vec![said("provisional:a", 1, "first"), said("provisional:b", 2, "second")];
        assert_eq!(left(events(), said("real", 3, "second")), ["provisional:a"]);
        assert_eq!(left(events(), said("real", 3, "neither")), ["provisional:b"]);
        let blank = vec![event("provisional:a", 1), said("provisional:b", 1, "")];
        assert_eq!(left(blank, said("real", 1, "")), ["provisional:b"], "no text to match");
    }

    #[test]
    fn each_send_mints_an_id_of_its_own() {
        let (a, b) = (provisional_id(), provisional_id());
        assert_ne!(a, b);
        assert!(is_provisional(&event(&a, 0)));
        assert!(!is_provisional(&event("real", 0)));
    }

    fn pictures(id: &str, images: Value) -> AgentEvent {
        let payload = json!({ "type": "user_message", "text": "hi", "images": images });
        with(id, 1, Value::Null, payload)
    }

    fn preview(n: usize) -> Value {
        json!({ "path": null, "url": format!("data:image/png;base64,{n}"), "mimeType": "image/png" })
    }

    fn archived(name: &str) -> Value {
        json!({ "path": format!("/a/{name}"), "url": null, "mimeType": "image/png" })
    }

    #[test]
    fn each_archived_picture_gets_the_preview_at_its_place() {
        let mut rows = Handover::default();
        let real = pictures("real", json!([archived("a.png"), archived("b.png")]));
        rows.take_over(&pictures("provisional:x", json!([preview(1), preview(2)])), &real);
        assert_eq!(rows.preview("/a/a.png"), Some("data:image/png;base64,1"));
        assert_eq!(rows.preview("/a/b.png"), Some("data:image/png;base64,2"));
    }

    #[test]
    fn nothing_is_carried_between_two_sends_or_from_another_url() {
        let mut rows = Handover::default();
        let two = pictures("real", json!([archived("c.png"), archived("d.png")]));
        rows.take_over(&pictures("provisional:x", json!([preview(3)])), &two);
        assert_eq!(rows.preview("/a/c.png"), None);
        let web = json!([{ "path": null, "url": "https://example.com/e.png", "mimeType": null }]);
        let one = pictures("real", json!([archived("e.png")]));
        rows.take_over(&pictures("provisional:x", web), &one);
        assert_eq!(rows.preview("/a/e.png"), None);
    }

    #[test]
    fn a_dozen_pictures_are_kept_and_the_oldest_dropped() {
        let mut rows = Handover::default();
        for n in 0..13 {
            let real = pictures("real", json!([archived(&format!("cap{n}.png"))]));
            rows.take_over(&pictures("provisional:x", json!([preview(n)])), &real);
        }
        assert_eq!(rows.preview("/a/cap0.png"), None);
        assert_eq!(rows.preview("/a/cap12.png"), Some("data:image/png;base64,12"));
    }
}

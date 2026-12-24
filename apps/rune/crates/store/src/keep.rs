//! Evicted transcripts of sessions on another machine, so a return draws at once
//! and asks only for what is new. This Mac reads its own disk in milliseconds
//! and keeps nothing.
//!
//! Held as JSON, whose length is what it costs.

use dray_core::store::SessionSnapshot;

use crate::Chat;
use crate::provisional::is_provisional;

/// What the copies may hold between them, in bytes.
const BUDGET: usize = 32 * 1024 * 1024;

/// Least recently kept first.
#[derive(Debug, Default)]
pub struct Kept(Vec<(String, String)>);

impl Kept {
    pub fn keep(&mut self, snapshot: SessionSnapshot) {
        self.keep_within(snapshot, BUDGET);
    }

    /// An open transcript being let go.
    pub fn keep_chat(&mut self, chat: Chat) {
        if let Some(snapshot) = chat.into_snapshot() {
            self.keep(snapshot);
        }
    }

    /// A pending prompt's row is left out: the real one, or its failure, lands
    /// while this is kept and finds no row here to retire.
    fn keep_within(&mut self, mut snapshot: SessionSnapshot, budget: usize) {
        let id = snapshot.index_item.session_id.clone();
        self.forget(&id);
        snapshot.events.retain(|e| !is_provisional(e));
        let Ok(json) = serde_json::to_string(&snapshot) else {
            return;
        };
        if json.len() > budget {
            return;
        }
        self.0.push((id, json));
        while self.0.iter().map(|(_, json)| json.len()).sum::<usize>() > budget {
            self.0.remove(0);
        }
    }

    /// The kept copy, handed back and no longer held.
    pub fn take(&mut self, session: &str) -> Option<SessionSnapshot> {
        let at = self.0.iter().position(|(id, _)| id == session)?;
        serde_json::from_str(&self.0.remove(at).1).ok()
    }

    pub fn forget(&mut self, session: &str) {
        self.0.retain(|(id, _)| id != session);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fixture::{event, session};
    use serde_json::json;

    fn snap(id: &str, text: &str) -> SessionSnapshot {
        SessionSnapshot {
            index_item: session(id, id, "2026-01-01T00:00:00Z"),
            events: vec![event("e", 1, json!({ "type": "assistant_text", "text": text }))],
            older_before: Some(12),
            lite: false,
        }
    }

    fn size(snapshot: &SessionSnapshot) -> usize {
        serde_json::to_string(snapshot).unwrap().len()
    }

    #[test]
    fn a_copy_is_handed_back_once_and_whole() {
        let mut kept = Kept::default();
        kept.keep(snap("a", "hi"));
        let back = kept.take("a").unwrap();
        assert_eq!(size(&back), size(&snap("a", "hi")));
        assert_eq!(back.older_before, Some(12));
        assert!(kept.take("a").is_none());
    }

    #[test]
    fn a_prompt_still_pending_is_left_out() {
        let mut kept = Kept::default();
        let mut pending = snap("p", "hi");
        let said = json!({ "type": "user_message", "text": "hi" });
        pending.events.push(event("provisional:1", 2, said));
        kept.keep(pending);
        assert_eq!(kept.take("p").unwrap().events.len(), 1);
    }

    #[test]
    fn the_least_recently_kept_goes_past_the_budget() {
        let mut kept = Kept::default();
        let budget = size(&snap("a", "")) * 2;
        for id in ["a", "b", "c"] {
            kept.keep_within(snap(id, ""), budget);
        }
        assert!(kept.take("a").is_none());
        assert!(kept.take("b").is_some() && kept.take("c").is_some());
    }

    #[test]
    fn nothing_larger_than_the_budget_is_kept() {
        let mut kept = Kept::default();
        kept.keep_within(snap("big", &"x".repeat(100)), 50);
        assert!(kept.take("big").is_none());
        kept.keep(snap("d", ""));
        kept.forget("d");
        assert!(kept.take("d").is_none());
    }
}
